import CoreLocation
import MapKit
import Observation
import SongbirdCore
import SwiftUI

// Maps (D-0142, MSG-37, MSG-53, MSG-98, BE-23): OpenStreetMap vector tiles from Songbird's own
// server, decoded and styled by the core (`core.mapTile`) and drawn here on a canvas. No map
// company is asked anything; the server sees which tiles an address asks for, never which
// account. A port of the NSH app's `features/maps.rs`.
//
// - `SongbirdMap`: a map at a centre and zoom; interactive (pan, zoom buttons) or a still
//   preview (a location bubble).
// - `LocationPicker`: the user moves the map under a fixed pin and sends that place.
// - `PlaceMap`: a place's map, full screen, with its pin.

/// A place on Earth, in degrees.
struct GeoPoint: Equatable, Sendable {
    var lat: Double
    var lon: Double
}

/// Web Mercator, as `crates/app-core/src/maps.rs` has it: tile coordinates at zoom `z`.
enum WebMercator {
    /// Tile size in points.
    static let tile: Double = 256

    static func project(_ p: GeoPoint, _ z: Double) -> (x: Double, y: Double) {
        let n = pow(2, z)
        let lat = min(max(p.lat, -85.051_128), 85.051_128) * .pi / 180
        let x = (p.lon + 180) / 360 * n
        let y = (1 - log(tan(lat) + 1 / cos(lat)) / .pi) / 2 * n
        return (x, y)
    }

    /// The inverse of `project`.
    static func unproject(_ x: Double, _ y: Double, _ z: Double) -> GeoPoint {
        let n = pow(2, z)
        let lon = x / n * 360 - 180
        let lat = atan(sinh(.pi * (1 - 2 * y / n))) * 180 / .pi
        return GeoPoint(lat: lat, lon: lon)
    }

    /// Where the centre is once the map has been dragged by `t` points at `zoom` (NSH's pan end).
    static func moved(_ center: GeoPoint, by t: CGSize, zoom: Double) -> GeoPoint {
        let fz = zoom.rounded(.down)
        let scale = tile * pow(2, zoom - fz)
        let (x, y) = project(center, fz)
        return unproject(x - Double(t.width) / scale, y - Double(t.height) / scale, fz)
    }
}

// MARK: - Tiles

/// Decoded tiles, kept in memory (bounded) and asked of the core once each.
@MainActor
@Observable
final class MapTiles {
    static let shared = MapTiles()

    struct Key: Hashable {
        let z: UInt8
        let x: UInt32
        let y: UInt32
    }

    private enum Slot {
        case loading
        case ready([MapShape])
        /// The server has no such tile, or it didn't parse: nothing to draw, not asked again.
        case unknown
        /// The ask failed (offline, a server error): asked again once a while has passed.
        case failed(ContinuousClock.Instant)
    }

    /// Bumps when a tile arrives, so maps draw again.
    private(set) var revision: UInt64 = 0
    @ObservationIgnored private var slots: [Key: Slot] = [:]

    /// How long a failed tile waits before it's asked again.
    private static let retryAfter: Duration = .seconds(15)

    /// A tile's shapes if it's here; else asks for it (once) and answers nil for now.
    func shapes(_ key: Key, from core: SongbirdCore) -> [MapShape]? {
        switch slots[key] {
        case .ready(let shapes): return shapes
        case .loading, .unknown: return nil
        case .failed(let at) where at.duration(to: .now) < Self.retryAfter: return nil
        case .failed, nil:
            slots[key] = .loading
            Task { await fetch(key, from: core) }
            return nil
        }
    }

    private func fetch(_ key: Key, from core: SongbirdCore) async {
        let slot: Slot
        do {
            let tile = try await core.mapTile(z: key.z, x: key.x, y: key.y)
            slot = tile.known ? .ready(tile.shapes) : .unknown
        } catch {
            slot = .failed(.now)
        }
        // Keep the cache bounded: past 512 tiles, drop all but those on their way.
        if slots.count > 512 {
            slots = slots.filter { if case .loading = $0.value { true } else { false } }
        }
        slots[key] = slot
        revision &+= 1
        // A failed tile is asked again once the wait is over: draw again then, so a map that
        // opened offline fills in without being touched.
        if case .failed = slot {
            try? await Task.sleep(for: Self.retryAfter)
            revision &+= 1
        }
    }

    /// What a map at `center` and `zoom`, `size` points large, draws now: the tiles at the
    /// integer zoom below `zoom` (at most the server's deepest) that are here, scaled for the
    /// fraction.
    func scene(center: GeoPoint, zoom: Double, size: CGSize, dark: Bool) -> MapScene {
        guard let core = AppModel.shared.core else {
            return MapScene(dark: dark, iz: 0, scale: WebMercator.tile, cx: 0, cy: 0, tiles: [], widths: [:])
        }
        let maxZoom = Double(core.mapMaxZoom())
        let iz = min(max(zoom.rounded(.down), 0), maxZoom)
        let scale = WebMercator.tile * pow(2, zoom - iz)
        let (cx, cy) = WebMercator.project(center, iz)
        var tiles: [MapScene.Tile] = []
        if size.width >= 1, size.height >= 1 {
            let n = pow(2, iz)
            let (w, h) = (Double(size.width), Double(size.height))
            let x0 = Int(max((cx - w / 2 / scale).rounded(.down), 0))
            let x1 = Int(min((cx + w / 2 / scale).rounded(.down), n - 1))
            let y0 = Int(max((cy - h / 2 / scale).rounded(.down), 0))
            let y1 = Int(min((cy + h / 2 / scale).rounded(.down), n - 1))
            if x0 <= x1, y0 <= y1 {
                for ty in y0...y1 {
                    for tx in x0...x1 {
                        let key = Key(z: UInt8(iz), x: UInt32(tx), y: UInt32(ty))
                        if let shapes = shapes(key, from: core) {
                            tiles.append(MapScene.Tile(x: tx, y: ty, shapes: shapes))
                        }
                    }
                }
            }
        }
        var widths: [MapClass: CGFloat] = [:]
        for c in MapClass.allCases {
            widths[c] = CGFloat(core.mapLineWidth(class: c, zoom: Float(zoom)))
        }
        return MapScene(dark: dark, iz: iz, scale: scale, cx: cx, cy: cy, tiles: tiles, widths: widths)
    }
}

// MARK: - Painting

/// One frame of a map, ready to paint.
struct MapScene {
    struct Tile {
        let x: Int
        let y: Int
        let shapes: [MapShape]
    }

    let dark: Bool
    /// The tiles' integer zoom, and how many points a tile spans at the shown zoom.
    let iz: Double
    let scale: Double
    /// The centre in tile coordinates at `iz`.
    let cx: Double
    let cy: Double
    let tiles: [Tile]
    let widths: [MapClass: CGFloat]

    /// Where `p` falls in a map `size` points large.
    func point(_ p: GeoPoint, in size: CGSize) -> CGPoint {
        let (x, y) = WebMercator.project(p, iz)
        return CGPoint(x: (x - cx) * scale + Double(size.width) / 2, y: (y - cy) * scale + Double(size.height) / 2)
    }

    static func color(_ c: MapClass, dark: Bool) -> Color {
        let (light, night): (UInt32, UInt32) = switch c {
        case .water, .waterway: (0xA9C8E8, 0x22374D)
        case .green: (0xCFE5C2, 0x1F3324)
        case .urban: (0xEDE7DF, 0x2A2A2E)
        case .building: (0xDCD5CC, 0x34343A)
        case .motorway: (0xF2B36B, 0x9C6B2E)
        case .primary: (0xF7D58C, 0x8A7440)
        case .secondary, .minor, .path: (0xFFFFFF, 0x55555D)
        case .rail: (0xB4B0AA, 0x6C6C72)
        case .boundary: (0xA58FB5, 0x7E6A8E)
        case .place: (0x3A3540, 0xE6E1EA)
        }
        return SBColor(((dark ? night : light) << 8) | 0xFF).color
    }

    /// Fills first, then lines with their class's width, then place names: the most important
    /// first, none within 90 × 22 points of one already placed.
    func paint(_ ctx: inout GraphicsContext, size: CGSize) {
        let (w, h) = (Double(size.width), Double(size.height))
        ctx.fill(Path(CGRect(origin: .zero, size: size)), with: .color(SBColor(((dark ? 0x1B1B1F : 0xF3EFE8) << 8) | 0xFF).color))
        guard w >= 1, h >= 1 else { return }
        var labels: [(rank: UInt32, order: Int, text: String, at: CGPoint)] = []
        for pass in 0..<2 {
            for tile in tiles {
                let ox = (Double(tile.x) - cx) * scale + w / 2
                let oy = (Double(tile.y) - cy) * scale + h / 2
                func at(_ points: [Float], _ i: Int) -> CGPoint {
                    CGPoint(x: ox + Double(points[2 * i]) * scale, y: oy + Double(points[2 * i + 1]) * scale)
                }
                for s in tile.shapes {
                    if s.class == .place {
                        if pass == 1, let text = s.label, s.points.count >= 2, (s.ends.first ?? 0) > 0 {
                            labels.append((s.rank, labels.count, text, at(s.points, 0)))
                        }
                        continue
                    }
                    if (pass == 0) != s.filled { continue }
                    var path = Path()
                    var start = 0
                    let count = s.points.count / 2
                    for end in s.ends {
                        let end = min(Int(end), count)
                        if start < end {
                            path.move(to: at(s.points, start))
                            for i in (start + 1)..<end { path.addLine(to: at(s.points, i)) }
                        }
                        start = max(start, end)
                    }
                    let color = Self.color(s.class, dark: dark)
                    if s.filled {
                        ctx.fill(path, with: .color(color))
                    } else {
                        ctx.stroke(path, with: .color(color), lineWidth: widths[s.class] ?? 1)
                    }
                }
            }
        }
        labels.sort { ($0.rank, $0.order) < ($1.rank, $1.order) }
        var placed: [CGPoint] = []
        let ink = Self.color(.place, dark: dark)
        for label in labels {
            if placed.contains(where: { abs($0.x - label.at.x) < 90 && abs($0.y - label.at.y) < 22 }) { continue }
            placed.append(label.at)
            ctx.draw(Text(label.text).font(.system(size: 12, weight: .semibold)).foregroundStyle(ink), at: label.at, anchor: .bottom)
        }
    }
}

// MARK: - The map

/// A map centred on `center` at `zoom`; `interactive` lets the person pan it (the centre follows
/// on release) and zoom with buttons (2…18). `pin` marks a place on it.
struct SongbirdMap: View {
    @Binding var center: GeoPoint
    @Binding var zoom: Double
    var interactive: Bool
    var pin: GeoPoint?
    @State private var drag: CGSize = .zero
    @Environment(\.sb) private var sb

    var body: some View {
        let tiles = MapTiles.shared
        let _ = tiles.revision
        GeometryReader { geo in
            let shown = drag == .zero ? center : WebMercator.moved(center, by: drag, zoom: zoom)
            let scene = tiles.scene(center: shown, zoom: zoom, size: geo.size, dark: sb.dark)
            ZStack(alignment: .bottomTrailing) {
                Canvas { ctx, size in scene.paint(&ctx, size: size) }
                    .accessibilityHidden(true)
                if let pin {
                    PinMark(at: scene.point(pin, in: geo.size))
                }
                Text("© OpenStreetMap contributors")
                    .font(.system(size: 9))
                    .foregroundStyle(sb.mutedFg)
                    .padding(.trailing, 4)
                    .padding(.bottom, 2)
                if interactive {
                    VStack(spacing: 8) {
                        IconButton(.zoomIn, "Zoom in", filled: true) { zoom = min(zoom + 1, 18) }
                        IconButton(.zoomOut, "Zoom out", filled: true) { zoom = max(zoom - 1, 2) }
                    }
                    .padding(.trailing, 10)
                    .padding(.top, 10)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
                }
            }
        }
        .clipped()
        .contentShape(Rectangle())
        .gesture(
            DragGesture()
                .onChanged { drag = $0.translation }
                .onEnded { value in
                    center = WebMercator.moved(center, by: value.translation, zoom: zoom)
                    drag = .zero
                },
            including: interactive ? .all : .subviews
        )
    }
}

/// A place's pin: its tip on the place, a soft shadow under it (the NSH bubble's pin).
private struct PinMark: View {
    let at: CGPoint
    @Environment(\.sb) private var sb

    var body: some View {
        ZStack {
            Ellipse().fill(.black.opacity(0.18)).frame(width: 14, height: 8).position(at)
            VStack(spacing: 0) {
                Glyph(.mapPin, size: 18)
                    .foregroundStyle(sb.onPrimary)
                    .frame(width: 34, height: 34)
                    .background(sb.primary, in: Circle())
                    .overlay(Circle().strokeBorder(.white, lineWidth: 2))
                    .shadow(color: .black.opacity(0.2), radius: 4, y: 2)
                Capsule().fill(sb.primary).frame(width: 3, height: 7)
            }
            // The stem's end (41 points down) on the place.
            .position(x: at.x, y: at.y - 41 / 2 + 1)
        }
        .accessibilityHidden(true)
    }
}

/// A place's still map (MSG-37): zoom 15, its pin at the centre.
struct StillMap: View {
    let place: GeoPoint

    var body: some View {
        SongbirdMap(center: .constant(place), zoom: .constant(15), interactive: false, pin: place)
    }
}

/// Hands a place to the maps app, only when the person chooses it.
@MainActor func openInMaps(_ place: GeoPoint, label: String) {
    let item = MKMapItem(placemark: MKPlacemark(coordinate: CLLocationCoordinate2D(latitude: place.lat, longitude: place.lon)))
    item.name = label.isEmpty ? nil : label
    item.openInMaps()
}

/// A place's map, full screen (MSG-98): pan and zoom around its pin; "Open in Maps" hands it to
/// the maps app.
struct PlaceMap: View {
    let label: String
    let place: GeoPoint
    @State private var center: GeoPoint
    @State private var zoom = 15.0
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    init(label: String, place: GeoPoint) {
        self.label = label
        self.place = place
        _center = State(initialValue: place)
    }

    var body: some View {
        NavigationStack {
            SongbirdMap(center: $center, zoom: $zoom, interactive: true, pin: place)
                .ignoresSafeArea(edges: .bottom)
                .safeAreaInset(edge: .bottom) {
                    Button("Open in Maps") { openInMaps(place, label: label) }
                        .buttonStyle(.sb(.secondary))
                        .padding(.horizontal, 16)
                        .padding(.vertical, 12)
                }
                .navigationTitle(label.isEmpty ? "Location" : label)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
    }
}

// MARK: - The picker

/// "Send a location" (MSG-53): the person moves the map under a fixed pin, then sends that place.
struct LocationPicker: View {
    let chatId: Data
    let done: () -> Void
    /// Where the map was last left, this session; else the middle of Europe at country scale.
    @MainActor private static var last = (center: GeoPoint(lat: 48, lon: 12), zoom: 5.0)
    @State private var center = LocationPicker.last.center
    @State private var zoom = LocationPicker.last.zoom
    @State private var finder = LocationFinder(accuracy: kCLLocationAccuracyHundredMeters)
    @State private var locating = false
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ZStack {
                SongbirdMap(center: $center, zoom: $zoom, interactive: true)
                Glyph(.mapPin, size: 34)
                    .foregroundStyle(sb.primary)
                    .padding(.bottom, 34)
                    .allowsHitTesting(false)
            }
            .frame(height: 380)
            .clipShape(RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
            Button("Use my location") { Task { await locate() } }
                .buttonStyle(.sb(.secondary, .medium))
                .disabled(locating)
            Text("Move the map so the pin marks the place. Only the person you send it to sees it.")
                .sbFont(.small)
                .foregroundStyle(sb.mutedFg)
                .fixedSize(horizontal: false, vertical: true)
            Button("Send this location") { send() }
                .buttonStyle(.sb(.primary, .large))
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 16)
        .padding(.top, 8)
        .background(sb.bg.ignoresSafeArea())
        .navigationTitle("Send a location")
        .navigationBarTitleDisplayMode(.inline)
        .onDisappear { Self.last = (center, zoom) }
    }

    /// Centres the map on where the device is: one fix, about a hundred metres precise.
    private func locate() async {
        locating = true
        defer { locating = false }
        switch await finder.locate() {
        case .found(let lat, let lon, _):
            center = GeoPoint(lat: lat, lon: lon)
            zoom = 16
        case .denied:
            toast("Songbird isn't allowed to use your location. Allow it in your device's settings.")
        default:
            toast("Your location isn't available right now. Move the map instead.")
        }
    }

    private func send() {
        let (id, at) = (chatId, center)
        Self.last = (at, zoom)
        done()
        Task {
            await AppModel.shared.run {
                _ = try await $0.sendLocation(chat: id, lat: at.lat, lon: at.lon, name: String(format: "%.5f, %.5f", at.lat, at.lon))
            }
        }
    }
}
