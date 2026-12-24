import CoreLocation
import MapKit
import Observation
import SongbirdCore
import SwiftUI
import UIKit

// Maps: OpenStreetMap vector tiles from Songbird's own
// server, decoded and styled by the core (`core.mapTile`) and drawn here on a canvas. No map
// company is asked anything; the server sees which tiles an address asks for, never which
// account. A port of the NSH app's `features/maps.rs`.
//
// - `SongbirdMap`: a map at a centre and zoom; interactive (pan, pinch, zoom buttons) or a still
//   preview (a location bubble).
// - `LocationPicker`: the user moves the map under a fixed pin and sends that place.
// - `PlaceMap`: a place's map, full screen, with its pin.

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
    /// When each tile was last drawn (a counter), so the least recently used go first.
    @ObservationIgnored private var used: [Key: UInt64] = [:]
    @ObservationIgnored private var clock: UInt64 = 0
    /// The line widths last asked of the core, for the zoom they were asked at.
    @ObservationIgnored private var widthsAt: (zoom: Double, widths: [MapClass: CGFloat])?

    /// Decoded tiles kept at most: a phone screen's tiles at about eight zooms (MapLibre keeps
    /// five), so panning back and zooming out draw at once; the core keeps more on disk.
    private static let keepTiles = 256

    /// How long a failed tile waits before it's asked again.
    private static let retryAfter: Duration = .seconds(15)

    /// A tile's shapes if it's here; else asks for it (once) and answers nil for now.
    func shapes(_ key: Key, from core: SongbirdCore) -> [MapShape]? {
        clock &+= 1
        used[key] = clock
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
        slots[key] = slot
        trim()
        revision &+= 1
        // A failed tile is asked again once the wait is over: draw again then, so a map that
        // opened offline fills in without being touched.
        if case .failed = slot {
            try? await Task.sleep(for: Self.retryAfter)
            revision &+= 1
        }
    }

    /// Past [`keepTiles`], forgets the least recently drawn down to three quarters of it (not
    /// those on their way).
    private func trim() {
        guard slots.count > Self.keepTiles else { return }
        let old = slots.keys
            .filter { if case .loading = slots[$0] { false } else { true } }
            .sorted { (used[$0] ?? 0) < (used[$1] ?? 0) }
            .prefix(slots.count - Self.keepTiles * 3 / 4)
        for key in old {
            slots[key] = nil
            used[key] = nil
        }
    }

    /// A tile's shapes if they're here, without asking for them.
    private func ready(_ key: Key) -> [MapShape]? {
        if case .ready(let shapes) = slots[key] {
            clock &+= 1
            used[key] = clock
            return shapes
        }
        return nil
    }

    /// What stands in for a tile still on its way (as MapLibre does): its four children when
    /// all are here (zooming out), else the nearest ancestor here, up to five zooms up (zooming
    /// in), drawn only over the missing tile.
    private func standIns(for key: Key) -> [MapScene.Tile] {
        let z = Int(key.z)
        let below = (0..<4).map { i in
            Key(z: key.z &+ 1, x: key.x * 2 + UInt32(i & 1), y: key.y * 2 + UInt32(i >> 1))
        }
        let children = below.compactMap { k in ready(k).map { (k, $0) } }
        if children.count == 4 {
            return children.map { MapScene.Tile(z: z + 1, x: Int($0.0.x), y: Int($0.0.y), shapes: $0.1, over: nil) }
        }
        for up in stride(from: 1, through: min(5, z), by: 1) {
            let k = Key(z: UInt8(z - up), x: key.x >> UInt32(up), y: key.y >> UInt32(up))
            if let shapes = ready(k) {
                return [MapScene.Tile(z: z - up, x: Int(k.x), y: Int(k.y), shapes: shapes,
                                      over: (Int(key.x), Int(key.y)))]
            }
        }
        return []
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
                // The centre's tiles are asked for first (MapLibre's order).
                let keys = (y0...y1).flatMap { ty in (x0...x1).map { (tx: $0, ty: ty) } }
                    .sorted { a, b in
                        let da = pow(Double(a.tx) + 0.5 - cx, 2) + pow(Double(a.ty) + 0.5 - cy, 2)
                        let db = pow(Double(b.tx) + 0.5 - cx, 2) + pow(Double(b.ty) + 0.5 - cy, 2)
                        return da < db
                    }
                var standing: [MapScene.Tile] = []
                for (tx, ty) in keys {
                    let key = Key(z: UInt8(iz), x: UInt32(tx), y: UInt32(ty))
                    if let shapes = shapes(key, from: core) {
                        tiles.append(MapScene.Tile(z: Int(iz), x: tx, y: ty, shapes: shapes, over: nil))
                    } else {
                        standing += standIns(for: key)
                    }
                }
                // Stand-ins first, so the real tiles' names are placed over theirs.
                tiles = standing + tiles
            }
        }
        let widths: [MapClass: CGFloat]
        if let w = widthsAt, w.zoom == zoom {
            widths = w.widths
        } else {
            var fresh: [MapClass: CGFloat] = [:]
            for c in MapClass.allCases {
                fresh[c] = CGFloat(core.mapLineWidth(class: c, zoom: Float(zoom)))
            }
            widthsAt = (zoom, fresh)
            widths = fresh
        }
        return MapScene(dark: dark, iz: iz, scale: scale, cx: cx, cy: cy, tiles: tiles, widths: widths)
    }
}

// MARK: - Painting

/// One frame of a map, ready to paint.
struct MapScene {
    struct Tile {
        /// The tile's own zoom: the scene's, or a stand-in's above or below it.
        let z: Int
        let x: Int
        let y: Int
        let shapes: [MapShape]
        /// For an ancestor standing in: the scene-zoom tile it's drawn over, and only there.
        let over: (x: Int, y: Int)?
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
                // A stand-in from another zoom is `f` scene tiles across.
                let f = pow(2, iz - Double(tile.z))
                let ox = (Double(tile.x) * f - cx) * scale + w / 2
                let oy = (Double(tile.y) * f - cy) * scale + h / 2
                let span = scale * f
                func at(_ points: [Float], _ i: Int) -> CGPoint {
                    CGPoint(x: ox + Double(points[2 * i]) * span, y: oy + Double(points[2 * i + 1]) * span)
                }
                var ctx = ctx
                if let over = tile.over {
                    ctx.clip(to: Path(CGRect(x: (Double(over.x) - cx) * scale + w / 2,
                                             y: (Double(over.y) - cy) * scale + h / 2,
                                             width: scale, height: scale)))
                }
                let standIn = tile.z != Int(iz)
                for s in tile.shapes {
                    if s.class == .place {
                        // A stand-in's names would sit where the real tile's go: left out.
                        if pass == 1, !standIn, let text = s.label, s.points.count >= 2, (s.ends.first ?? 0) > 0 {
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
/// on release) and zoom by pinching or with buttons (2…18). `pin` marks a place on it.
struct SongbirdMap: View {
    @Binding var center: GeoPoint
    @Binding var zoom: Double
    var interactive: Bool
    var pin: GeoPoint?
    /// People and this device drawn on the map (live locations, the "you" dot).
    var marks: [MapMark] = []
    /// The person moved the map by hand (a live map stops following someone then).
    var onPan: (() -> Void)?
    /// In the picker, pinch about the fixed pin. Only a drag may choose a new destination.
    var fixedPin = false
    @State private var preview: MapCamera?
    @Environment(\.sb) private var sb

    var body: some View {
        let tiles = MapTiles.shared
        GeometryReader { geo in
            // Read here, where the tiles are drawn: SwiftUI can update this view's body
            // without running the reader's content again, so a map already on screen (a
            // location bubble) stayed empty once its tiles had come.
            let _ = tiles.revision
            let shown = preview ?? MapCamera(center: center, zoom: zoom)
            let scene = tiles.scene(center: shown.center, zoom: shown.zoom, size: geo.size, dark: sb.dark)
            ZStack(alignment: .bottomTrailing) {
                Canvas { ctx, size in scene.paint(&ctx, size: size) }
                    .accessibilityHidden(true)
                ForEach(marks) { mark in
                    MarkView(mark: mark, at: scene.point(mark.at, in: geo.size), halo: halo(mark, zoom: shown.zoom))
                }
                if let pin {
                    PinMark(at: scene.point(pin, in: geo.size))
                }
                Text("© OpenStreetMap contributors")
                    .font(.system(size: 9))
                    .foregroundStyle(sb.mutedFg)
                    .padding(.trailing, 4)
                    .padding(.bottom, 2)
                if interactive {
                    MapGestures(camera: MapCamera(center: center, zoom: zoom), fixedPin: fixedPin,
                                preview: $preview) { result in
                        zoom = result.zoom
                        if center != result.center {
                            center = result.center
                            onPan?()
                        }
                    }
                    .accessibilityHidden(true)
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
        .onChange(of: interactive) { _, active in if !active { preview = nil } }
    }
}

/// Keep transient camera changes local so pin selection and nearby search only run on release.
private struct MapGestures: UIViewRepresentable {
    let camera: MapCamera
    let fixedPin: Bool
    @Binding var preview: MapCamera?
    let commit: (MapCamera) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.isMultipleTouchEnabled = true
        let handler = context.coordinator
        let drag = UIPanGestureRecognizer(target: handler, action: #selector(Coordinator.drag(_:)))
        drag.maximumNumberOfTouches = 1
        drag.delegate = handler
        view.addGestureRecognizer(drag)
        let pinch = UIPinchGestureRecognizer(target: handler, action: #selector(Coordinator.pinch(_:)))
        pinch.delegate = handler
        view.addGestureRecognizer(pinch)
        return view
    }

    func updateUIView(_ view: UIView, context: Context) { context.coordinator.map = self }

    @MainActor final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var map: MapGestures
        private var previous: CGPoint?
        init(_ map: MapGestures) { self.map = map }

        func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer,
                               shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
            gestureRecognizer.view === other.view
        }

        @objc func drag(_ gesture: UIPanGestureRecognizer) {
            guard previous == nil else { return }
            if gesture.state == .began || gesture.state == .changed {
                let t = gesture.translation(in: gesture.view)
                map.preview = map.camera.transformed(by: CGSize(width: t.x, height: t.y))
            } else {
                finish(gesture.state)
            }
        }

        @objc func pinch(_ gesture: UIPinchGestureRecognizer) {
            guard let view = gesture.view else { return }
            switch gesture.state {
            case .began, .changed:
                let location = gesture.location(in: view)
                let point = map.fixedPin ? CGPoint.zero :
                    CGPoint(x: location.x - view.bounds.midX, y: location.y - view.bounds.midY)
                let anchor = previous ?? point
                let pan = CGSize(width: point.x - anchor.x, height: point.y - anchor.y)
                map.preview = (map.preview ?? map.camera).transformed(by: pan, scale: gesture.scale, anchor: anchor)
                previous = point
                gesture.scale = 1
            default:
                previous = nil
                finish(gesture.state)
            }
        }

        private func finish(_ state: UIGestureRecognizer.State) {
            if state == .ended, let result = map.preview { map.commit(result) }
            map.preview = nil
        }
    }
}

/// People on a map glide from where they were to where they moved, as the eye expects,
/// rather than jumping every update: 1.8 s, eased. A jump of more than ~50 km, or Reduce Motion,
/// moves them at once. Read `position` inside a `TimelineView(.animation)` while `moving`.
@MainActor
final class Glides {
    private struct Glide {
        var from: GeoPoint
        var to: GeoPoint
        var start: Date
    }

    static let seconds = 1.8
    private var all: [String: Glide] = [:]

    /// `id` is now at `p`: it glides there from where it shows (the first time it's simply there).
    func aim(_ id: String, at p: GeoPoint, now: Date = .now) {
        guard let g = all[id] else {
            all[id] = Glide(from: p, to: p, start: .distantPast)
            return
        }
        guard g.to != p else { return }
        let here = position(id, now) ?? p
        let far = abs(here.lat - p.lat) + abs(here.lon - p.lon) > 0.5
        all[id] = (far || UIAccessibility.isReduceMotionEnabled)
            ? Glide(from: p, to: p, start: .distantPast)
            : Glide(from: here, to: p, start: now)
    }

    /// Forgets everyone not in `ids` (their shares ended).
    func keep(_ ids: Set<String>) { all = all.filter { ids.contains($0.key) } }

    /// Where `id` shows at `now`.
    func position(_ id: String, _ now: Date) -> GeoPoint? {
        guard let g = all[id] else { return nil }
        let t = min(max(now.timeIntervalSince(g.start) / Self.seconds, 0), 1)
        let e = t * t * (3 - 2 * t)
        return GeoPoint(lat: g.from.lat + (g.to.lat - g.from.lat) * e, lon: g.from.lon + (g.to.lon - g.from.lon) * e)
    }

    /// Someone is still on their way.
    func moving(_ now: Date) -> Bool { all.values.contains { now.timeIntervalSince($0.start) < Self.seconds } }
}

/// How many points an accuracy circle of `mark` spans at `zoom` (0: none drawn).
private func halo(_ mark: MapMark, zoom: Double) -> CGFloat {
    guard mark.accuracyM > (mark.isYou ? 0 : 30) else { return 0 }
    // Web Mercator: 156,543 m per 256-point tile's point at zoom 0 on the equator.
    let metresPerPoint = 156_543.033_92 * cos(mark.at.lat * .pi / 180) / pow(2, zoom)
    return CGFloat(min(mark.accuracyM / max(metresPerPoint, 0.001), 2_000))
}

/// Something drawn at a place on a map: this device, or a person sharing where they are.
struct MapMark: Identifiable {
    enum Kind {
        case you
        case person(name: String, account: Data, photo: UIImage?, ended: Bool)
    }

    let id: String
    let at: GeoPoint
    var accuracyM: Double = 0
    let kind: Kind

    var isYou: Bool { if case .you = kind { true } else { false } }
}

/// A mark: the blue "you" dot, or a person's round photo on a stem (grey once their live
/// location has ended), each in its accuracy circle.
private struct MarkView: View {
    let mark: MapMark
    let at: CGPoint
    let halo: CGFloat
    @Environment(\.sb) private var sb

    private static let you = Color(red: 0.0, green: 0.48, blue: 1.0)

    var body: some View {
        ZStack {
            switch mark.kind {
            case .you:
                if halo > 8 {
                    Circle().fill(Self.you.opacity(0.14)).frame(width: halo * 2, height: halo * 2).position(at)
                }
                Circle()
                    .fill(Self.you)
                    .frame(width: 16, height: 16)
                    .overlay(Circle().strokeBorder(.white, lineWidth: 3))
                    .shadow(color: .black.opacity(0.25), radius: 2, y: 1)
                    .position(at)
            case .person(let name, let account, let photo, let ended):
                if halo > 22, !ended {
                    Circle().fill(sb.primary.opacity(0.14)).frame(width: halo * 2, height: halo * 2).position(at)
                }
                VStack(spacing: 0) {
                    Avatar(name: name, id: account, size: 40, photo: photo)
                        .grayscale(ended ? 1 : 0)
                        .padding(3)
                        .background(ended ? sb.mutedFg : sb.primary, in: Circle())
                        .shadow(color: .black.opacity(0.22), radius: 4, y: 2)
                    Capsule().fill(ended ? sb.mutedFg : sb.primary).frame(width: 3, height: 8)
                }
                // The stem's end (54 points down) on the place.
                .position(x: at.x, y: at.y - 54 / 2 + 1)
            }
        }
        .accessibilityHidden(true)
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

/// A place's still map: zoom 15, its pin at the centre; with `person`, their photo
/// (or initials) marks it instead.
struct StillMap: View {
    let place: GeoPoint
    var person: MapMark.Kind?

    var body: some View {
        if let person {
            SongbirdMap(center: .constant(place), zoom: .constant(15), interactive: false,
                        marks: [MapMark(id: "place", at: place, kind: person)])
        } else {
            SongbirdMap(center: .constant(place), zoom: .constant(15), interactive: false, pin: place)
        }
    }
}

/// A maps app a place can be handed to: Apple Maps always, the others when installed.
enum MapApp: CaseIterable, Identifiable {
    case apple, google, waze, organic

    var id: Self { self }

    var name: String {
        switch self {
        case .apple: "Apple Maps"
        case .google: "Google Maps"
        case .waze: "Waze"
        case .organic: "Organic Maps"
        }
    }

    /// The app's scheme, asked of iOS to see whether it's installed (project.yml names each in
    /// LSApplicationQueriesSchemes).
    private var probe: URL? {
        switch self {
        case .apple: nil
        case .google: URL(string: "comgooglemaps://")
        case .waze: URL(string: "waze://")
        case .organic: URL(string: "om://")
        }
    }

    /// The link that shows `place` in the app (no route is started).
    private func link(_ place: GeoPoint, label: String) -> URL? {
        let ll = String(format: "%.6f,%.6f", place.lat, place.lon)
        var c: URLComponents
        switch self {
        case .apple: return nil
        case .google:
            c = URLComponents(string: "comgooglemaps://")!
            c.queryItems = [.init(name: "q", value: ll), .init(name: "center", value: ll), .init(name: "zoom", value: "16")]
        case .waze:
            c = URLComponents(string: "waze://")!
            c.queryItems = [.init(name: "ll", value: ll)]
        case .organic:
            c = URLComponents(string: "om://map")!
            c.queryItems = [.init(name: "v", value: "1"), .init(name: "ll", value: ll)]
                + (label.isEmpty ? [] : [.init(name: "n", value: label)])
        }
        return c.url
    }

    /// The ones on this phone, Apple Maps first.
    @MainActor static var installed: [MapApp] {
        allCases.filter { app in app.probe.map { UIApplication.shared.canOpenURL($0) } ?? true }
    }

    /// Hands the place over: the app learns it, and only because the person chose it.
    @MainActor func open(_ place: GeoPoint, label: String) {
        guard self != .apple else {
            let item = MKMapItem(placemark: MKPlacemark(coordinate: CLLocationCoordinate2D(latitude: place.lat, longitude: place.lon)))
            item.name = label.isEmpty ? nil : label
            item.openInMaps()
            return
        }
        if let url = link(place, label: label) { UIApplication.shared.open(url) }
    }
}

/// "Open in Maps": with one maps app on the phone it opens there; with more, the person picks
/// (Apple Maps, Google Maps, Waze, Organic Maps, those installed).
struct OpenInMapsButton: View {
    let place: GeoPoint
    let label: String
    var size: SBButtonSize = .large
    @State private var apps: [MapApp] = []
    @State private var choosing = false

    var body: some View {
        Button("Open in Maps") {
            let found = MapApp.installed
            if found.count == 1 {
                found[0].open(place, label: label)
            } else {
                apps = found
                choosing = true
            }
        }
        .buttonStyle(.sb(.secondary, size))
        .confirmationDialog("Open in", isPresented: $choosing, titleVisibility: .visible) {
            ForEach(apps) { app in Button(app.name) { app.open(place, label: label) } }
        } message: {
            Text("The app you choose will see this place.")
        }
    }
}

/// A place's map, full screen: pan and zoom around its pin; "Open in Maps" hands it to
/// the maps app.
struct PlaceMap: View {
    let label: String
    let place: GeoPoint
    /// Who sent it: their photo marks the place.
    var person: MapMark.Kind?
    @State private var center: GeoPoint
    @State private var zoom = 15.0
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    init(label: String, place: GeoPoint, person: MapMark.Kind? = nil) {
        self.label = label
        self.place = place
        self.person = person
        _center = State(initialValue: place)
    }

    var body: some View {
        NavigationStack {
            SongbirdMap(center: $center, zoom: $zoom, interactive: true, pin: person == nil ? place : nil,
                        marks: person.map { [MapMark(id: "place", at: place, kind: $0)] } ?? [])
                .ignoresSafeArea(edges: .bottom)
                .safeAreaInset(edge: .bottom) {
                    OpenInMapsButton(place: place, label: label)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 12)
                }
                .navigationTitle(label.isEmpty ? "Location" : label)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
    }
}

