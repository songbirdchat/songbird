import CoreLocation
import SongbirdCore
import SwiftUI

// Location sharing: the location sheet, a live location's card in the chat,
// the full-screen live map, and the banner over a chat this device shares its location with.
//
// Privacy: the map, nearby places and a pinned point's name all come from Songbird's own map
// tiles, read on the device; only a typed search goes to Songbird's own geocoder (no account,
// the bias point rounded to ~10 km). Where the person is goes end-to-end encrypted to the chat.

/// "120 m", "1.2 km", "34 km".
func distanceText(_ metres: Double) -> String {
    switch metres {
    case ..<1_000: "\(Int((metres / 10).rounded()) * 10) m"
    case ..<10_000: String(format: "%.1f km", metres / 1_000)
    default: "\(Int((metres / 1_000).rounded())) km"
    }
}

/// "just now", "3 min ago", "2 h ago".
func agoText(_ ms: UInt64) -> String {
    let secs = Times.nowMs > ms ? (Times.nowMs - ms) / 1_000 : 0
    switch secs {
    case ..<60: return "just now"
    case ..<3_600: return "\(secs / 60) min ago"
    default: return "\(secs / 3_600) h ago"
    }
}

/// The device's language for place names (two letters; the server knows en, de, fr, it).
private var placeLanguage: String { String((Locale.current.language.languageCode?.identifier ?? "en").prefix(2)) }

@MainActor private func openSettings() {
    if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
}

// MARK: - The sheet

/// Attach → Location, as people know it from other messengers: a search on top, the map around
/// where the person is, then share live location, send the current location, send the point
/// the map was moved to, and the places nearby. A tap sends at once and closes the sheet.
struct LocationPicker: View {
    let chatId: Data
    let done: () -> Void
    // A fixed overview of our map coverage while the OS finds a location.
    // The camera is neither a pin nor a source of search bias.
    private static let overview = GeoPoint(lat: 50, lon: 10)
    private static let overviewZoom = 4.0
    @State private var center = overview
    @State private var zoom = overviewZoom
    @State private var browsing = false
    @State private var selectedPoint = false
    @Environment(\.scenePhase) private var phase
    @State private var finder: LocationFinder?
    @State private var fix: CLLocation?
    @State private var denied = false
    @State private var locating = true
    @State private var query = ""
    @State private var response: (query: PlaceQuery, places: [FoundPlace]?)?
    @State private var nearby: [FoundPlace] = []
    @State private var nearbyLoaded = false
    @State private var nearbyFailed = false
    @State private var descriptionAt: GeoPoint?
    @State private var descriptionText = ""
    private var pinnedName: String { descriptionAt == center ? descriptionText : "" }
    @State private var askingLive = false
    @Environment(\.sb) private var sb

    private var request: PlaceQuery {
        PlaceQuery(query, zoom: zoom, moved: selectedPoint, browsing: browsing, hasFix: fix != nil)
    }
    private var model: AppModel { AppModel.shared }

    /// Only a deliberate map move offers a pin separate from the current location.
    private var moved: Bool {
        guard selectedPoint else { return false }
        guard let fix else { return true }
        return CLLocation(latitude: center.lat, longitude: center.lon).distance(from: fix) > 20
    }

    var body: some View {
        VStack(spacing: 0) {
            searchField
            if request.active {
                searchResults
            } else {
                ScrollView {
                    VStack(spacing: 0) {
                        map
                        rows
                    }
                }
            }
        }
        .background(sb.bg.ignoresSafeArea())
        .navigationTitle("Location")
        .navigationBarTitleDisplayMode(.inline)
        .task { await locate() }
        .task(id: Key(center, zoom, ready: selectedPoint || !browsing && fix != nil)) { await settle() }
        .task(id: request) { await find(request) }
        .onChange(of: phase) { _, next in
            if next == .active && !locating && denied { Task { await locate() } }
        }
        .confirmationDialog("Share live location", isPresented: $askingLive, titleVisibility: .visible) {
            Button("For 15 minutes") { startLive(900) }
            Button("For 1 hour") { startLive(3_600) }
            Button("For 8 hours") { startLive(28_800) }
        } message: {
            Text("Only people in this chat see where you are, end-to-end encrypted. Updates stop at the end, or when you stop them.")
        }
    }

    // MARK: Parts

    private var searchField: some View {
        HStack(spacing: 8) {
            Glyph(.search, size: 16).foregroundStyle(sb.mutedFg)
            TextField("Search places", text: $query)
                .sbFont(.body)
                .submitLabel(.search)
                .autocorrectionDisabled()
            if !query.isEmpty {
                IconButton(.close, "Clear search", size: 16) { query = "" }
            }
        }
        .padding(.horizontal, 12)
        .frame(height: 40)
        .background(sb.muted, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
        .padding(.horizontal, 16)
        .padding(.top, 8)
        .padding(.bottom, 8)
    }

    @ViewBuilder private var searchResults: some View {
        if !request.valid {
            EmptyState(icon: .search, title: "Check your search", message: "Try a shorter name or address on one line.")
        } else if response?.query != request {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if let results = response?.places, !results.isEmpty {
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(Array(results.enumerated()), id: \.offset) { _, place in
                        placeRow(place, distance: fix.map { CLLocation(latitude: place.lat, longitude: place.lon).distance(from: $0) })
                    }
                }
                Text("Search by Photon, from OpenStreetMap data")
                    .sbFont(.caption)
                    .foregroundStyle(sb.mutedFg)
                    .padding(.vertical, 12)
            }
            .scrollDismissesKeyboard(.immediately)
        } else if response?.places == nil {
            EmptyState(icon: .wifiOff, title: "Search isn't available", message: "Check your connection, or move the map to the place and send it.")
        } else {
            EmptyState(icon: .search, title: "Nothing found", message: "Try another name or an address.")
        }
    }

    private var map: some View {
        ZStack {
            // Mount the map on the first frame. Permission, GPS, place names
            // and nearby results can arrive independently of the tile renderer.
            SongbirdMap(center: Binding(get: { center }, set: { point in
                if point != center { selectedPoint = true; center = point }
            }), zoom: $zoom, interactive: browsing || fix != nil, marks: you, fixedPin: true)
            if moved { PinGlyph() }
            if fix == nil && !browsing {
                VStack(spacing: 4) {
                    HStack(spacing: 8) {
                        if locating { ProgressView().controlSize(.small) }
                        else { Glyph(.mapPin, size: 18).foregroundStyle(sb.mutedFg) }
                        Text(locating ? "Finding your location…" : denied ? "Location access is off" : "Location unavailable")
                            .sbFont(.small).foregroundStyle(sb.fg)
                    }
                    Button("Choose on map") { browsing = true }
                        .frame(minHeight: 44)
                }
                .padding(.horizontal, 16).padding(.top, 12)
                .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.control))
                .padding(.horizontal, 10).padding(.bottom, 22)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
            }
            if fix != nil, moved || browsing {
                IconButton(.mapPin, "Back to my location", filled: true) {
                    if let fix {
                        selectedPoint = false
                        browsing = false
                        center = GeoPoint(lat: fix.coordinate.latitude, lon: fix.coordinate.longitude)
                        zoom = max(zoom, 16)
                    }
                }
                .padding(10)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
            }
        }
        .frame(height: 300)
        .clipShape(RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
        .padding(.horizontal, 16)
        .padding(.bottom, 8)
    }

    private var you: [MapMark] {
        guard let fix else { return [] }
        return [MapMark(id: "you", at: GeoPoint(lat: fix.coordinate.latitude, lon: fix.coordinate.longitude), accuracyM: fix.horizontalAccuracy, kind: .you)]
    }

    @ViewBuilder private var rows: some View {
        VStack(spacing: 0) {
            if let share = LiveLocationService.shared.share(in: chatId.composerRecipient) {
                SBRow("Stop sharing live location", icon: .placeNavigation, subtitle: "Until \(Times.clock(share.endsMs))", danger: true) {
                    Task { await LiveLocationService.shared.stop(share.id) }
                }
            } else {
                SBRow("Share live location", icon: .placeNavigation, subtitle: denied ? "Location is off for Songbird" : "Updates as you move, for as long as you choose") {
                    if denied { openSettings() } else if fix != nil { askingLive = true } else { Task { await locate(thenLive: true) } }
                }
            }
            SBRow("Send your current location", icon: .mapPin, subtitle: currentSubtitle) {
                if denied { openSettings() } else if let fix { sendCurrent(fix) } else { Task { await locate() } }
            }
            SBRow("Request location", icon: .users, subtitle: requestSubtitle) { requestLocation() }
            if moved, zoom >= 10 {
                SBRow("Send this location", icon: .mapPin, subtitle: pinnedName.isEmpty ? coordinates(center) : pinnedName) {
                    send(name: pinnedName, address: "", at: center)
                }
            }
        }
        .padding(.vertical, 4)
        .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .padding(.horizontal, 16)
        if zoom >= 12 && (selectedPoint || !browsing && fix != nil) {
            SectionTitle("Nearby places", inset: 32)
                .frame(maxWidth: .infinity, alignment: .leading)
            if !nearbyLoaded {
                ProgressView().padding(.vertical, 20)
            } else if nearby.isEmpty {
                Text(nearbyFailed ? "Places nearby couldn't be loaded. Move the map to try again." : "The map names no places near here.")
                    .sbFont(.small)
                    .foregroundStyle(sb.mutedFg)
                    .padding(.vertical, 16)
            } else {
                LazyVStack(spacing: 0) {
                    ForEach(Array(nearby.enumerated()), id: \.offset) { _, place in
                        placeRow(place, distance: Double(place.distanceM))
                    }
                }
            }
        }
        Text("Map data © OpenStreetMap contributors")
            .sbFont(.caption)
            .foregroundStyle(sb.mutedFg)
            .padding(.vertical, 16)
    }

    private var requestSubtitle: String {
        let group = model.chats.first { $0.id == chatId.composerRecipient }.map { $0.kind != .direct } ?? false
        return group ? "Ask everyone here to share where they are" : "Ask \(model.name(of: chatId.composerRecipient)) to share where they are"
    }

    private var currentSubtitle: String {
        if denied { return "Location is off for Songbird. Open Settings to allow it." }
        if locating, fix == nil { return "Finding where you are…" }
        guard let fix else { return "Your location isn't available right now" }
        return "Accurate to \(distanceText(max(fix.horizontalAccuracy, 5)))"
    }

    private func placeRow(_ place: FoundPlace, distance: Double?) -> some View {
        let detail = [place.detail, distance.map(distanceText) ?? ""].filter { !$0.isEmpty }.joined(separator: " · ")
        return SBRow(title: place.name, subtitle: detail, action: {
            send(name: place.name, address: place.detail, at: GeoPoint(lat: place.lat, lon: place.lon))
        }, leading: {
            KindTile(kind: place.kind)
        }, trailing: { EmptyView() })
    }

    // MARK: Work

    private struct Key: Equatable {
        let lat: Int
        let lon: Int
        let zoom: Int
        // A returned fix can be identical to the preview camera.
        let ready: Bool
        init(_ c: GeoPoint, _ z: Double, ready: Bool) {
            lat = Int(c.lat * 10_000)
            lon = Int(c.lon * 10_000)
            zoom = Int(z)
            self.ready = ready
        }
    }

    /// One fix for the map, the "you" dot and the current location; the system asks permission
    /// the first time.
    private func locate(thenLive: Bool = false) async {
        locating = true
        defer { locating = false }
        // Construct one manager after navigation instead of one per body
        // evaluation. The system may already have a fresh authorized reading.
        let locator: LocationFinder
        if let finder { locator = finder }
        else {
            locator = LocationFinder()
            finder = locator
        }
        if !browsing, !selectedPoint, fix == nil, let hint = locator.preview {
            center = GeoPoint(lat: hint.coordinate.latitude, lon: hint.coordinate.longitude)
            zoom = 16
        }
        let answer = await locator.locate()
        guard !Task.isCancelled else { return }
        switch answer {
        case .found(let lat, let lon, let accuracy):
            denied = false
            fix = CLLocation(coordinate: CLLocationCoordinate2D(latitude: lat, longitude: lon), altitude: 0, horizontalAccuracy: accuracy, verticalAccuracy: -1, timestamp: Date())
            if !browsing && !selectedPoint {
                center = GeoPoint(lat: lat, lon: lon)
                zoom = 16
            }
            if thenLive { askingLive = true }
        case .denied:
            denied = true
            fix = nil
        default:
            denied = false
            fix = nil
        }
        if fix == nil && !browsing {
            center = Self.overview
            zoom = Self.overviewZoom
        }
    }

    /// Once the map rests: the places near its centre and the pinned point's name, from the
    /// tiles on this device.
    private func settle() async {
        nearbyLoaded = false
        guard selectedPoint || !browsing && fix != nil else { return }
        try? await Task.sleep(for: .milliseconds(350))
        guard !Task.isCancelled, zoom >= 10 else { return }
        guard let core = model.core else {
            nearby = []
            nearbyFailed = true
            nearbyLoaded = true
            return
        }
        let at = center
        let name = (try? await core.describePlace(lat: at.lat, lon: at.lon)) ?? ""
        guard !Task.isCancelled else { return }
        descriptionAt = at
        descriptionText = name
        guard zoom >= 12 else { return }
        let found = try? await core.nearbyPlaces(lat: at.lat, lon: at.lon)
        guard !Task.isCancelled else { return }
        nearbyFailed = found == nil
        nearby = found ?? []
        nearbyLoaded = true
    }

    /// A typed search, 350 ms after the typing stops, near the map's centre when it shows a
    /// town or closer.
    private func find(_ input: PlaceQuery) async {
        guard !Task.isCancelled, request == input else { return }
        response = nil
        guard input.active, input.valid else { return }
        try? await Task.sleep(for: .milliseconds(350))
        guard !Task.isCancelled, request == input else { return }
        let found = try? await model.core?.searchPlaces(query: input.text, near: input.near,
                                                        nearLat: center.lat, nearLon: center.lon, lang: placeLanguage)
        guard !Task.isCancelled, request == input else { return }
        response = (input, found)
    }

    private func coordinates(_ p: GeoPoint) -> String { String(format: "%.5f, %.5f", p.lat, p.lon) }

    private func sendCurrent(_ fix: CLLocation) {
        let at = GeoPoint(lat: fix.coordinate.latitude, lon: fix.coordinate.longitude)
        Task {
            let name = (try? await model.core?.describePlace(lat: at.lat, lon: at.lon)) ?? ""
            send(name: name, address: "", at: at)
        }
    }

    private func send(name: String, address: String, at: GeoPoint) {
        let id = chatId
        done()
        Task {
            await AppModel.shared.run {
                _ = try await $0.sendLocation(chat: id, lat: at.lat, lon: at.lon, name: name.isEmpty ? String(format: "%.5f, %.5f", at.lat, at.lon) : name, address: address)
            }
        }
    }

    /// Asks the chat where they are: a card each person answers in one tap.
    private func requestLocation() {
        let id = chatId
        done()
        Task { await AppModel.shared.run { _ = try await $0.requestLocation(chat: id) } }
    }

    private func startLive(_ seconds: UInt32) {
        guard let fix else { return }
        let id = chatId
        done()
        Task {
            if await LiveLocationService.shared.start(chat: id, at: fix, seconds: seconds) == false {
                toast("Live location couldn't start. Try again.")
            }
        }
    }
}

/// A place's kind as Songbird's glyph (the set Android and the desktop draw), in the row icons'
/// squircle.
private struct KindTile: View {
    let kind: String

    private var icon: Icon {
        switch kind.lowercased() {
        case "cafe", "coffee", "coffee_shop", "tea": .placeCoffee
        case "restaurant", "fast_food", "food_court", "bar", "pub", "biergarten", "ice_cream", "bakery", "pastry", "confectionery": .placeUtensils
        case "supermarket", "convenience", "mall", "department_store", "marketplace", "greengrocer", "butcher", "clothes", "shoes",
             "books", "electronics", "hardware", "doityourself", "florist", "gift", "kiosk", "shop", "variety_store", "chemist",
             "beverages", "alcohol", "furniture", "jewelry", "mobile_phone", "optician", "sports", "toys", "cosmetics": .placeCart
        case "hotel", "hostel", "guest_house", "motel", "apartment", "camp_site", "chalet": .placeBed
        case "hospital", "clinic", "doctors", "dentist", "pharmacy", "veterinary": .placeCross
        case "park", "garden", "nature_reserve", "forest", "wood", "playground", "zoo", "beach", "peak": .placeTree
        case "bus_stop", "bus_station", "station", "halt", "tram_stop", "subway_entrance", "subway", "train_station", "ferry_terminal",
             "aerodrome", "airport", "taxi", "platform", "stop_position": .placeBus
        case "museum", "attraction", "monument", "memorial", "castle", "place_of_worship", "church", "cathedral", "mosque",
             "synagogue", "temple", "theatre", "cinema", "townhall", "library", "school", "university", "college", "arts_centre",
             "gallery", "viewpoint", "ruins", "archaeological_site", "stadium", "courthouse", "embassy": .placeLandmark
        default: .mapPin
        }
    }

    var body: some View { IconTile(icon: icon) }
}

/// The centre pin over a map being moved: its tip on the centre.
private struct PinGlyph: View {
    @Environment(\.sb) private var sb

    var body: some View {
        Glyph(.mapPin, size: 34)
            .foregroundStyle(sb.primary)
            .padding(.bottom, 34)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

// MARK: - A live location in the chat

/// A live location's card: a map at where the person is now with their photo on it, until
/// when it runs and when it last moved; "Stop sharing" on the one this device sends. Ended, the
/// map turns grey and says so. A tap opens the chat's live map.
struct LiveLocationCard: View {
    let m: MessageEntry
    let lat: Double
    let lon: Double
    let endsMs: UInt64
    let updatedMs: UInt64
    let accuracyM: UInt32
    let running: Bool
    let ink: Color
    @State private var open = false
    @State private var glides = Glides()
    @State private var settled = 0
    @Environment(\.sb) private var sb

    private var model: AppModel { AppModel.shared }

    var body: some View {
        TimelineView(.periodic(from: .now, by: 30)) { _ in
            let live = running && endsMs > Times.nowMs
            let here = LiveLocationService.shared.shares.contains { $0.id == m.id }
            VStack(alignment: .leading, spacing: 8) {
                Button { open = true } label: {
                    let _ = settled
                    TimelineView(.animation(minimumInterval: 1 / 30, paused: !glides.moving(.now))) { t in
                        let at = glides.position("live", t.date) ?? GeoPoint(lat: lat, lon: lon)
                        SongbirdMap(center: .constant(at), zoom: .constant(15), interactive: false, marks: [mark(at, ended: !live)])
                    }
                    .grayscale(live ? 0 : 0.9)
                    .frame(width: 240, height: 140)
                    .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                }
                .buttonStyle(PressDim())
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(live ? "Live location of \(name), map" : "Live location ended")
                .accessibilityAddTraits(.isImage)
                .accessibilityHint("Opens the live map")
                VStack(alignment: .leading, spacing: 2) {
                    Text(live ? "Live location" : "Live location ended").sbFont(.small, .medium).foregroundStyle(ink)
                    Text(live ? "\(leftText(endsMs, capital: true)) · updated \(agoText(updatedMs))" : "Last updated \(Times.clock(updatedMs))")
                        .sbFont(.caption)
                        .foregroundStyle(ink.opacity(0.7))
                }
                if live, m.mine, here {
                    Button("Stop sharing") { Task { await LiveLocationService.shared.stop(m.id) } }
                        .buttonStyle(.sb(.secondary, .small))
                }
            }
            .frame(width: 240, alignment: .leading)
        }
        .fullScreenCover(isPresented: $open) {
            LiveMapScreen(chatId: m.chat, focus: m.author, fallback: GeoPoint(lat: lat, lon: lon))
        }
        .task(id: GeoKey(lat: lat, lon: lon)) {
            glides.aim("live", at: GeoPoint(lat: lat, lon: lon))
            guard glides.moving(.now) else { return }
            try? await Task.sleep(for: .seconds(Glides.seconds + 0.1))
            settled &+= 1
        }
    }

    private struct GeoKey: Equatable {
        let lat: Double
        let lon: Double
    }

    private var name: String { m.mine ? "you" : model.name(of: m.author) }

    private func mark(_ at: GeoPoint, ended: Bool) -> MapMark {
        let photo = m.mine ? model.myPhoto : model.photo(of: m.author)
        let shown = m.mine ? (model.profile.name.isEmpty ? "You" : model.profile.name) : model.name(of: m.author)
        return MapMark(id: "live", at: at, accuracyM: Double(accuracyM), kind: .person(name: shown, account: m.author, photo: photo, ended: ended))
    }
}

/// Everyone sharing their live location in a chat, on one map, as WhatsApp's:
/// each person's photo (or initials) where they are, gliding as they move; a list under it with
/// when each last moved, how long their share has left and how far from here; a tap centres on
/// them and follows them until the map is moved by hand. "Show everyone" fits them all, "Centre
/// on me" finds this device. At the bottom, this device's own share with Stop sharing, or Share
/// live location to join. Shares that end leave the map.
struct LiveMapScreen: View {
    let chatId: Data
    let focus: Data?
    let fallback: GeoPoint
    @State private var shares: [LiveShare] = []
    @State private var center: GeoPoint
    @State private var zoom = 15.0
    @State private var size = CGSize(width: 390, height: 500)
    @State private var placed = false
    @State private var fix: CLLocation?
    @State private var glides = Glides()
    /// Bumps when a glide ends, so the map stops redrawing every frame.
    @State private var settled = 0
    /// The person the map follows (a tapped row, or who it opened on), until it's moved by hand.
    @State private var following: Data?
    @State private var askingLive = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    init(chatId: Data, focus: Data?, fallback: GeoPoint) {
        self.chatId = chatId
        self.focus = focus
        self.fallback = fallback
        _center = State(initialValue: fallback)
        _following = State(initialValue: focus)
    }

    private var model: AppModel { AppModel.shared }
    private var mine: LiveShare? { shares.first { $0.here } ?? LiveLocationService.shared.share(in: chatId) }

    /// Changes whenever a live location in the open chat moves or ends, without waiting for the
    /// poll.
    private var liveStamp: UInt64 {
        model.conversation.messages.reduce(UInt64(model.conversation.messages.count)) { sum, m in
            if case .location(_, _, _, _, let secs, let ends, let updated, _, _) = m.body, secs > 0 { return sum &+ ends &+ updated }
            return sum
        }
    }

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                ZStack(alignment: .topLeading) {
                    let _ = settled
                    TimelineView(.animation(minimumInterval: 1 / 30, paused: !glides.moving(.now))) { t in
                        SongbirdMap(center: centre(at: t.date), zoom: $zoom, interactive: true, marks: marks(at: t.date),
                                    onPan: { following = nil })
                    }
                    .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
                    VStack(spacing: 8) {
                        if shares.count > 1 {
                            IconButton(.users, "Show everyone", filled: true) { following = nil; fitAll() }
                        }
                        if fix != nil || mine != nil {
                            IconButton(.placeNavigation, "Centre on me", filled: true) { centreOnMe() }
                        }
                    }
                    .padding(10)
                }
                list
                bottom
            }
            .background(sb.bg.ignoresSafeArea())
            .navigationTitle("Live location")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .task(id: liveStamp) { await load() }
        .task {
            // Who moved in another chat's screen, and shares ending, without a message to say so.
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(5))
                await load()
            }
        }
        .task {
            fix = LiveLocationService.shared.fix
            if fix == nil, [.authorizedWhenInUse, .authorizedAlways].contains(CLLocationManager().authorizationStatus),
               case .found(let lat, let lon, let accuracy) = await LocationFinder(accuracy: kCLLocationAccuracyHundredMeters).locate() {
                fix = CLLocation(coordinate: CLLocationCoordinate2D(latitude: lat, longitude: lon), altitude: 0, horizontalAccuracy: accuracy, verticalAccuracy: -1, timestamp: Date())
            }
        }
        .confirmationDialog("Share live location", isPresented: $askingLive, titleVisibility: .visible) {
            Button("For 15 minutes") { startLive(900) }
            Button("For 1 hour") { startLive(3_600) }
            Button("For 8 hours") { startLive(28_800) }
        } message: {
            Text("Only people in this chat see where you are, end-to-end encrypted. Updates stop at the end, or when you stop them.")
        }
    }

    /// The map's centre: on the person it follows, where they show now; else where it was left.
    private func centre(at now: Date) -> Binding<GeoPoint> {
        let followed = following.flatMap { who in shares.first { $0.author == who } }
            .flatMap { glides.position($0.id.base64EncodedString(), now) }
        return Binding(get: { followed ?? center }, set: { center = $0; following = nil })
    }

    private func marks(at now: Date) -> [MapMark] {
        var all: [MapMark] = []
        if let fix, !shares.contains(where: { $0.here }) {
            all.append(MapMark(id: "you", at: GeoPoint(lat: fix.coordinate.latitude, lon: fix.coordinate.longitude), accuracyM: fix.horizontalAccuracy, kind: .you))
        }
        // The followed person last, so they're drawn on top.
        for s in shares.sorted(by: { a, _ in a.author != following }) {
            let key = s.id.base64EncodedString()
            all.append(MapMark(id: key, at: glides.position(key, now) ?? GeoPoint(lat: s.lat, lon: s.lon), accuracyM: Double(s.accuracyM),
                               kind: .person(name: name(s), account: s.author, photo: photo(s), ended: false)))
        }
        return all
    }

    @ViewBuilder private var list: some View {
        TimelineView(.periodic(from: .now, by: 30)) { _ in
            ScrollView {
                VStack(spacing: 0) {
                    if shares.isEmpty {
                        Text("No one is sharing their live location in this chat now.")
                            .sbFont(.small)
                            .foregroundStyle(sb.mutedFg)
                            .multilineTextAlignment(.center)
                            .padding(24)
                    }
                    ForEach(shares, id: \.id) { s in
                        SBRow(title: s.author == model.me ? "You" : name(s), subtitle: detail(s), action: {
                            following = s.author
                            zoom = max(zoom, 16)
                        }, leading: {
                            Avatar(name: name(s), id: s.author, size: 40, photo: photo(s))
                        }, trailing: {
                            if following == s.author {
                                Glyph(.placeNavigation, size: 16).foregroundStyle(sb.primary).accessibilityLabel("Following")
                            }
                        })
                    }
                }
                .padding(.vertical, 8)
            }
            .frame(maxHeight: 280)
            .fixedSize(horizontal: false, vertical: true)
        }
    }

    /// This device's own share and its Stop, or a way to join the people sharing.
    @ViewBuilder private var bottom: some View {
        VStack(spacing: 0) {
            Divider()
            if let mine {
                Button("Stop sharing") { Task { await LiveLocationService.shared.stop(mine.id); await load() } }
                    .buttonStyle(.sb(.destructive, .large))
                    .padding(.horizontal, 16)
                    .padding(.vertical, 12)
            } else {
                Button("Share live location") {
                    if LiveLocationService.shared.denied {
                        toast("Songbird isn't allowed to use your location.", action: "Settings") { openSettings() }
                    } else {
                        Task { await locateThenAsk() }
                    }
                }
                .buttonStyle(.sb(.primary, .large))
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
            }
        }
    }

    private func name(_ s: LiveShare) -> String {
        s.author == model.me ? (model.profile.name.isEmpty ? "You" : model.profile.name) : model.name(of: s.author)
    }

    private func photo(_ s: LiveShare) -> UIImage? { s.author == model.me ? model.myPhoto : model.photo(of: s.author) }

    private func detail(_ s: LiveShare) -> String {
        var parts = ["Updated \(agoText(s.updatedMs))", leftText(s.endsMs)]
        if let fix, !s.here {
            parts.append(distanceText(CLLocation(latitude: s.lat, longitude: s.lon).distance(from: fix)))
        }
        return parts.joined(separator: " · ")
    }

    private func load() async {
        guard let core = model.core else { return }
        let now = (try? await core.liveSharesIn(chat: chatId)) ?? []
        for s in now { glides.aim(s.id.base64EncodedString(), at: GeoPoint(lat: s.lat, lon: s.lon)) }
        glides.keep(Set(now.map { $0.id.base64EncodedString() }))
        shares = now
        if glides.moving(.now) {
            Task {
                try? await Task.sleep(for: .seconds(Glides.seconds + 0.1))
                settled &+= 1
            }
        }
        if let following, !now.contains(where: { $0.author == following }) { self.following = nil }
        guard !placed, !now.isEmpty else { return }
        placed = true
        if let focus, let s = now.first(where: { $0.author == focus }) {
            center = GeoPoint(lat: s.lat, lon: s.lon)
        } else {
            following = nil
            fitAll()
        }
    }

    /// Centres on everyone sharing, zoomed so all fit.
    private func fitAll() {
        guard !shares.isEmpty else { return }
        let points = shares.map { WebMercator.project(GeoPoint(lat: $0.lat, lon: $0.lon), 0) }
        let (x0, x1) = (points.map(\.x).min() ?? 0, points.map(\.x).max() ?? 0)
        let (y0, y1) = (points.map(\.y).min() ?? 0, points.map(\.y).max() ?? 0)
        center = WebMercator.unproject((x0 + x1) / 2, (y0 + y1) / 2, 0)
        let span = max(x1 - x0, y1 - y0, 1e-9) * WebMercator.tile
        let fit = log2(Double(min(size.width, size.height)) * 0.7 / span)
        zoom = min(max(fit.rounded(.down), 2), 17)
    }

    private func centreOnMe() {
        if let mine {
            following = mine.author
        } else if let fix {
            following = nil
            center = GeoPoint(lat: fix.coordinate.latitude, lon: fix.coordinate.longitude)
        }
        zoom = max(zoom, 16)
    }

    private func locateThenAsk() async {
        if fix == nil || LiveLocationService.shared.fix == nil {
            switch await LocationFinder(accuracy: kCLLocationAccuracyNearestTenMeters).locate() {
            case .found(let lat, let lon, let accuracy):
                fix = CLLocation(coordinate: CLLocationCoordinate2D(latitude: lat, longitude: lon), altitude: 0, horizontalAccuracy: accuracy, verticalAccuracy: -1, timestamp: Date())
            case .denied:
                toast("Songbird isn't allowed to use your location.", action: "Settings") { openSettings() }
                return
            default:
                toast("Your location isn't available right now. Try again.")
                return
            }
        }
        askingLive = true
    }

    private func startLive(_ seconds: UInt32) {
        guard let fix else { return }
        let id = chatId
        Task {
            if await LiveLocationService.shared.start(chat: id, at: fix, seconds: seconds) == false {
                toast("Live location couldn't start. Try again.")
            }
            await load()
        }
    }
}

/// "12 min left", "1 h 20 min left", "8 h left".
func leftText(_ endsMs: UInt64, capital: Bool = false) -> String {
    let mins = endsMs > Times.nowMs ? (endsMs - Times.nowMs + 59_999) / 60_000 : 0
    let text = switch mins {
    case ..<1: "ending"
    case ..<60: "\(mins) min left"
    default: mins % 60 == 0 ? "\(mins / 60) h left" : "\(mins / 60) h \(mins % 60) min left"
    }
    return capital ? text.prefix(1).uppercased() + text.dropFirst() : text
}

/// Over a chat this device shares its location with: until when, and a way to stop.
struct LiveBanner: View {
    let share: LiveShare
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(spacing: 10) {
            Circle().fill(sb.primary).frame(width: 8, height: 8).accessibilityHidden(true)
            Text("Sharing live location · until \(Times.clock(share.endsMs))")
                .sbFont(.small, .medium)
                .foregroundStyle(sb.fg)
                .lineLimit(1)
                .layoutPriority(1)
            Spacer(minLength: 8)
            Button("Stop") { Task { await LiveLocationService.shared.stop(share.id) } }
                .buttonStyle(.sb(.secondary, .small))
                .fixedSize()
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 6)
        .background(sb.accent)
        .accessibilityElement(children: .combine)
    }
}
