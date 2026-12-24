import AVFoundation
import Photos
import PhotosUI
import SongbirdCore
import SwiftUI
import UniformTypeIdentifiers

// Chat scenes: a picture or a short muted video behind a chat's
// messages, framed by its owner (the point kept in view, the zoom, how strongly it shows), for
// you or for both people of a direct chat.

// MARK: - What a chat shows

/// Picture `object` of scene pack `pack`, framed.
struct SceneRef: Hashable {
    let pack: Data
    let object: UInt32
    let frame: SceneFrame

    init(pack: Data, object: UInt32, frame: SceneFrame) {
        self.pack = pack
        self.object = object
        self.frame = frame
    }

    init?(chat: ChatEntry?) {
        guard let chat, let pack = chat.scene else { return nil }
        self.init(pack: pack, object: chat.sceneObject, frame: chat.sceneFrame)
    }
}

extension SceneFrame {
    /// The whole picture, as scenes always showed (the app's own faint strength).
    static let whole = SceneFrame(x: 500, y: 500, zoom: 100, strength: 0)

    /// How strongly it shows, 0 to 1: its own, or the faint 14 % packs always had.
    var opacity: Double { strength == 0 ? 0.14 : min(1, Double(strength) / 100) }
}

enum SceneLayout {
    /// Where a picture of `image` size is drawn in `box` for `frame`: covering the box, zoomed,
    /// its focus point as near the middle as the edges allow.
    static func rect(image: CGSize, in box: CGSize, frame: SceneFrame) -> CGRect {
        guard box.width.isFinite, box.height.isFinite, box.width > 0, box.height > 0 else { return .zero }
        guard image.width.isFinite, image.height.isFinite, image.width > 0, image.height > 0 else {
            return CGRect(origin: .zero, size: box)
        }
        let zoom = min(500, max(100, CGFloat(frame.zoom)))
        let scale = max(box.width / image.width, box.height / image.height) * zoom / 100
        let size = CGSize(width: image.width * scale, height: image.height * scale)
        let fx = CGFloat(frame.x) / 1000 * size.width
        let fy = CGFloat(frame.y) / 1000 * size.height
        let x = min(0, max(box.width - size.width, box.width / 2 - fx))
        let y = min(0, max(box.height - size.height, box.height / 2 - fy))
        return CGRect(origin: CGPoint(x: x, y: y), size: size)
    }

    /// Start from the visible crop, not an offscreen focus point. Even the first
    /// small drag back from a pinned edge should move the picture.
    static func panned(_ frame: SceneFrame, by translation: CGSize, image: CGSize, box: CGSize) -> SceneFrame {
        let rect = rect(image: image, in: box, frame: frame)
        func focus(_ original: UInt16, _ delta: CGFloat, _ origin: CGFloat, _ size: CGFloat, _ extent: CGFloat) -> UInt16 {
            guard size > extent, delta.isFinite, delta != 0 else { return original }
            let center = min(size - extent / 2, max(extent / 2, extent / 2 - origin - delta))
            return clamp(center / size * 1000, 0, 1000)
        }
        var result = frame
        result.x = focus(frame.x, translation.width, rect.minX, rect.width, box.width)
        result.y = focus(frame.y, translation.height, rect.minY, rect.height, box.height)
        return result
    }

    static func clamp(_ v: Double, _ lo: Double, _ hi: Double) -> UInt16 {
        UInt16(min(hi, max(lo, v.rounded())))
    }
}

// MARK: - The artwork

/// Only the owner of a picked preview removes it. A pack import, cancelled
/// picker, or interrupted editor can release the last copy without ever showing it.
final class SceneMovie {
    let url: URL
    private let temporary: Bool
    private let expectedBytes: Int?

    // A readable but truncated copy can leave AVPlayer stuck on a blank frame.
    var available: Bool {
        guard FileManager.default.isReadableFile(atPath: url.path),
              let size = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize,
              size > 0 else { return false }
        return expectedBytes == nil || size == expectedBytes
    }

    init(installed url: URL, expectedBytes: Int? = nil) {
        self.url = url
        self.expectedBytes = expectedBytes
        temporary = false
    }

    init(preview data: Data) throws {
        url = FileManager.default.temporaryDirectory.appendingPathComponent("scene-preview-\(UUID().uuidString).mp4")
        temporary = true
        expectedBytes = data.count
        try data.write(to: url, options: [.atomic, .completeFileProtection])
    }

    deinit {
        if temporary { try? FileManager.default.removeItem(at: url) }
    }
}

/// A scene's artwork as this device draws it: a picture, or a video kept in a protected file.
enum SceneArt {
    case picture(UIImage)
    case video(SceneMovie, poster: UIImage, size: CGSize)

    var size: CGSize {
        switch self {
        case .picture(let image): image.size
        case .video(_, _, let size): size
        }
    }

    /// The poster can survive a sweep of its on-disk playback copy.
    var available: Bool {
        guard case .video(let movie, _, _) = self else { return true }
        return movie.available
    }

    var poster: UIImage? {
        switch self {
        case .picture(let image): image
        case .video(_, let poster, _): poster
        }
    }
}

/// Opens scenes' artwork from the core, once each. A video goes to a file of its own (AVPlayer
/// plays files) in Application Support, under complete file protection and out of backups;
/// files no scene uses go when the chats are read again.
@MainActor
enum SceneArtwork {
    private final class Cached {
        let art: SceneArt
        init(_ art: SceneArt) { self.art = art }
    }
    private static let cache: NSCache<NSString, Cached> = {
        let cache = NSCache<NSString, Cached>()
        cache.totalCostLimit = 32 * 1024 * 1024
        cache.countLimit = 24
        return cache
    }()
    private static weak var owner: SongbirdCore?

    static func key(_ pack: Data, _ object: UInt32) -> String {
        pack.map { String(format: "%02x", $0) }.joined() + "-\(object)"
    }

    static func art(_ ref: SceneRef) async -> SceneArt? {
        await art(pack: ref.pack, object: ref.object)
    }

    static func art(pack: Data, object: UInt32) async -> SceneArt? {
        guard let core = AppModel.shared.core,
              let info = try? await core.packs().first(where: { $0.id == pack && $0.kind == .scene }),
              let item = object == 0 ? info.items.first : info.items.first(where: { $0.object == object }) else { return nil }
        guard !Task.isCancelled, AppModel.shared.core === core else { return nil }
        if owner !== core {
            cache.removeAllObjects()
            owner = core
        }
        let k = key(pack, item.object)
        if let hit = cache.object(forKey: k as NSString) {
            if hit.art.available { return hit.art }
            cache.removeObject(forKey: k as NSString)
        }
        guard let data = try? await core.packItem(pack: pack, object: item.object),
              !Task.isCancelled, AppModel.shared.core === core else { return nil }
        let art: SceneArt?
        if item.contentType.hasPrefix("video/") {
            art = await video(data, key: k, type: item.contentType)
        } else {
            art = UIImage(data: data).map(SceneArt.picture)
        }
        guard let art, !Task.isCancelled, AppModel.shared.core === core else { return nil }
        let pixels = art.poster?.cgImage
        let cost = pixels.map { $0.bytesPerRow * $0.height } ?? data.count
        cache.setObject(Cached(art), forKey: k as NSString, cost: cost)
        return art
    }

    private static var dir: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return base.appendingPathComponent("scenes", isDirectory: true)
    }

    private static func video(_ data: Data, key: String, type: String) async -> SceneArt? {
        let fm = FileManager.default
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true, attributes: [.protectionKey: FileProtectionType.complete])
        var folder = dir
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? folder.setResourceValues(values)
        let url = dir.appendingPathComponent(key + (type == "video/quicktime" ? ".mov" : ".mp4"))
        let movie = SceneMovie(installed: url, expectedBytes: data.count)
        if !movie.available {
            do {
                try data.write(to: url, options: [.atomic, .completeFileProtection])
            } catch {
                return nil
            }
        }
        let (poster, size) = await SceneMedia.poster(of: url)
        guard let poster, fm.fileExists(atPath: url.path) else {
            try? fm.removeItem(at: url)
            return nil
        }
        return .video(movie, poster: poster, size: size)
    }

    /// Takes away the video files no chat's scene uses any more.
    static func sweep(keeping chats: [ChatEntry]) {
        let used = Set(chats.compactMap { c in c.scene.map { key($0, c.sceneObject) } })
        let first = Set(chats.compactMap { chat in
            chat.sceneObject == 0 ? chat.scene.map { key($0, 0).dropLast() } : nil
        })
        guard let files = try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil) else { return }
        for f in files where !used.contains(f.deletingPathExtension().lastPathComponent) {
            // A scene's object 0 means its first picture: keep anything a chat could mean.
            if first.contains(where: { f.lastPathComponent.hasPrefix($0) }) { continue }
            try? FileManager.default.removeItem(at: f)
            cache.removeObject(forKey: f.deletingPathExtension().lastPathComponent as NSString)
        }
    }
}

// MARK: - Drawing

/// The artwork drawn for `frame` in whatever space it is given: a picture, or a video playing
/// muted in a loop (resting on its first frame when Reduce Motion or Low Power Mode is on).
struct SceneCanvas: View {
    let art: SceneArt
    let frame: SceneFrame
    /// Plays a video (the scene behind a chat); off for thumbnails.
    var live = true
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var phase
    @State private var visible = false
    @State private var lowPower = ProcessInfo.processInfo.isLowPowerModeEnabled

    static func plays(live: Bool, visible: Bool, phase: ScenePhase, reduced: Bool, lowPower: Bool) -> Bool {
        live && visible && phase == .active && !reduced && !lowPower
    }

    var body: some View {
        GeometryReader { geo in
            let rect = SceneLayout.rect(image: art.size, in: geo.size, frame: frame)
            ZStack(alignment: .topLeading) {
                switch art {
                case .picture(let image):
                    Image(uiImage: image).resizable()
                        .frame(width: rect.width, height: rect.height)
                        .offset(x: rect.minX, y: rect.minY)
                case .video(let movie, let poster, _):
                    // A decoded poster also covers start-up and decoder failures.
                    Image(uiImage: poster).resizable()
                        .overlay {
                            if Self.plays(live: live && AppModel.shared.settings?.animations != false,
                                          visible: visible && !Shield.shared.showing, phase: phase,
                                          reduced: reduceMotion, lowPower: lowPower) {
                                // A repaired file can have exactly the same URL as a failed item.
                                LoopingVideo(url: movie.url).id(ObjectIdentifier(movie))
                            }
                        }
                        // Apply scene opacity once, after the video covers its fallback poster.
                        .compositingGroup()
                        .frame(width: rect.width, height: rect.height)
                        .offset(x: rect.minX, y: rect.minY)
                }
            }
            .frame(width: geo.size.width, height: geo.size.height, alignment: .topLeading)
            .clipped()
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
        .onAppear {
            lowPower = ProcessInfo.processInfo.isLowPowerModeEnabled
            visible = true
        }
        .onDisappear { visible = false }
        .onReceive(NotificationCenter.default.publisher(for: .NSProcessInfoPowerStateDidChange)) { _ in
            lowPower = ProcessInfo.processInfo.isLowPowerModeEnabled
        }
    }
}

/// A muted video playing in a loop, filling its frame.
struct LoopingVideo: UIViewRepresentable {
    let url: URL

    final class PlayerView: UIView {
        override static var layerClass: AnyClass { AVPlayerLayer.self }
        var playerLayer: AVPlayerLayer { layer as! AVPlayerLayer }
        private var looper: AVPlayerLooper?
        private(set) var url: URL?

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if window == nil { stop() } else { startIfNeeded() }
        }

        func setSource(_ source: URL?) {
            guard url != source else { return }
            stop()
            url = source
            startIfNeeded()
        }

        private func stop() {
            playerLayer.player?.pause()
            looper?.disableLooping()
            looper = nil
            (playerLayer.player as? AVQueuePlayer)?.removeAllItems()
            playerLayer.player = nil
        }

        private func startIfNeeded() {
            guard window != nil, let url, playerLayer.player == nil else { return }
            let player = AVQueuePlayer()
            player.isMuted = true
            player.preventsDisplaySleepDuringVideoPlayback = false
            player.audiovisualBackgroundPlaybackPolicy = .pauses
            looper = AVPlayerLooper(player: player, templateItem: AVPlayerItem(url: url))
            playerLayer.player = player
            player.play()
        }
    }

    func makeUIView(context: Context) -> PlayerView {
        let view = PlayerView()
        view.playerLayer.videoGravity = .resize
        view.isUserInteractionEnabled = false
        view.setSource(url)
        return view
    }

    func updateUIView(_ view: PlayerView, context: Context) { view.setSource(url) }

    static func dismantleUIView(_ view: PlayerView, coordinator: ()) { view.setSource(nil) }
}

/// A notification can open the chat before the store has reopened or its
/// scene pack has arrived. Keep a valid poster through that handoff, but
/// never reuse another account's or another scene's result.
struct SceneBackdrop: View {
    private struct Request: Equatable {
        let scene: SceneRef
        let account: Data?
        let generation: Int
    }

    let scene: SceneRef
    let account: Data?
    let generation: Int
    let ready: Bool
    var load: @MainActor (SceneRef) async -> SceneArt? = SceneArtwork.art
    @Environment(\.scenePhase) private var phase
    @State private var loaded: (Request, SceneArt)?

    var body: some View {
        let request = Request(scene: scene, account: account, generation: generation)
        Color.clear.overlay {
            if let (prior, art) = loaded, prior.account == account, prior.scene == scene {
                SceneCanvas(art: art, frame: scene.frame, live: ready).opacity(scene.frame.opacity)
            }
        }
        .task(id: ready && phase == .active ? request : nil) {
            guard ready, phase == .active else { return }
            if let (prior, art) = loaded, prior == request, art.available { return }
            // A pack fetch can finish after the first ready chat snapshot. Bound
            // retries to each wake and cancel the wait on any change of target.
            for delay in [0, 200, 500, 1000, 2000, 4000, 8000, 15000] {
                if delay > 0 { try? await Task.sleep(for: .milliseconds(delay)) }
                guard !Task.isCancelled else { return }
                if let art = await load(scene) {
                    guard !Task.isCancelled else { return }
                    loaded = (request, art)
                    return
                }
            }
        }
    }
}

/// The chat's background: the theme's canvas or the app's; the Settings → Chats
/// wallpaper's wash while the chat keeps the default theme; and the chat's scene over both.
struct ChatWallpaper: View {
    let ink: BubbleInk
    var themed = false
    var scene: SceneRef?
    @Environment(\.sb) private var sb

    var body: some View {
        let index = Int(AppModel.shared.settings?.chatWallpaper ?? 0)
        ZStack {
            ink.canvas
            if index > 0, !themed {
                sb.avatarHue(index - 1).opacity(Tokens.wallpaperOpacity)
            }
            if let scene {
                let model = AppModel.shared
                SceneBackdrop(scene: scene, account: model.me, generation: model.storeGeneration, ready: model.ready)
            }
        }
        .clipped()
    }
}

/// Two bubbles over a scene, so its owner sees how text reads on it.
struct SceneSampleBubbles: View {
    let ink: BubbleInk
    var name = "them"

    var body: some View {
        VStack(spacing: 8) {
            HStack {
                bubble("Morning! Coffee later?", fill: ink.inFill, text: ink.inText)
                Spacer(minLength: 48)
            }
            HStack {
                Spacer(minLength: 48)
                bubble("On my way ☀️", fill: ink.outFill, text: ink.outText)
            }
        }
        .padding(.horizontal, 12)
        .accessibilityHidden(true)
    }

    private func bubble(_ text: String, fill: Color, text ink: Color) -> some View {
        Text(text)
            .sbFont(.body)
            .foregroundStyle(ink)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(fill, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
    }
}

// MARK: - Choosing a scene

/// What the editor frames: a picture of an installed pack, or a photo or video just picked.
struct SceneDraft: Identifiable {
    enum Source {
        case pack(Data, UInt32)
        /// A picked photo, and a Live Photo's moving version.
        case picked(still: SceneImage, moving: SceneImage?)
    }

    let id = UUID()
    let source: Source
    let art: SceneArt
    /// The moving version's artwork, for a Live Photo.
    var movingArt: SceneArt?
    let frame: SceneFrame
}

/// A chat's scene: every picture of every scene pack, a photo or video of
/// your own, your own packs to add to, and for a direct chat the choice to show it to both.
struct ChatScenePage: View {
    let chat: ChatEntry
    @State private var model = AppModel.shared
    @State private var packs: [PackInfo]?
    @State private var thumbs: [String: UIImage] = [:]
    @State private var draft: SceneDraft?
    @State private var picked: PhotosPickerItem?
    @State private var newPack: [PhotosPickerItem] = []
    @State private var adding: [PhotosPickerItem] = []
    @State private var addingTo: Data?
    @State private var naming: [SceneImage]?
    @State private var packName = "My scenes"
    @State private var busy: String?
    @State private var removing = false
    @State private var loaded: (SceneRef, SceneArt)?
    private var current: SceneArt? {
        guard let (ref, art) = loaded, ref == SceneRef(chat: entry) else { return nil }
        return art
    }
    @Environment(\.sb) private var sb

    /// The chat as the core has it now (the page outlives the entry it was opened with).
    private var entry: ChatEntry { model.chats.first { $0.id == chat.id } ?? chat }
    private var direct: Bool { chat.kind == .direct }

    var body: some View {
        let ink = BubbleInk.of(theme: entry.theme, sb: sb)
        let pickScene = SBRow("Choose a photo or video", icon: .camera, subtitle: "Move and zoom it to fit", end: .chevron)
        let newScenePack = SBRow("New scene pack", icon: .plus, subtitle: "Pictures to share as one pack", end: .chevron)
        SBPage {
            preview(ink)
                .padding(.horizontal, 16)
                .padding(.top, 16)
            if entry.sceneByThem {
                Banner(tone: .info, icon: .image, text: "\(entry.displayTitle) chose this scene for you both.", action: ("Use my own", { useOwn() }))
                    .padding(.horizontal, 16)
                    .padding(.top, 12)
            }
            SBGroup {
                PhotosPicker(selection: $picked, matching: .any(of: [.images, .videos, .livePhotos]), photoLibrary: .shared()) {
                    pickScene
                }
                .buttonStyle(.plain)
                SBRow(title: "No scene", subtitle: nil, end: .check(entry.scene == nil), action: { removeTapped() }, leading: { IconTile(icon: .close) }, trailing: { EmptyView() })
            }
            .padding(.top, 20)
            ForEach(listed, id: \.id) { pack in section(pack) }
            SBGroup {
                PhotosPicker(selection: $newPack, maxSelectionCount: 20, matching: .any(of: [.images, .videos]), photoLibrary: .shared()) {
                    newScenePack
                }
                .buttonStyle(.plain)
                if packs?.contains(where: { $0.kind == .scene && !$0.photo }) != true {
                    NavigationLink { PacksPage() } label: {
                        SBRow("Add a pack from a link", icon: .link, end: .chevron)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.top, 20)
            Footnote(direct
                ? "When you set a scene you can show it to \(entry.displayTitle) too. They can go back to their own. Scenes travel end-to-end encrypted."
                : "Only you see the scene you choose in a group.")
        }
        .navigationTitle("Chat scene")
        .onDisappear {
            // Presenting the editor can hide this page while its chosen file is in use.
            if draft == nil { SceneArtwork.sweep(keeping: model.chats) }
        }
        .overlay { if let busy { busyOverlay(busy) } }
        .task { await load() }
        .task(id: SceneRef(chat: entry)) {
            guard let ref = SceneRef(chat: entry) else { loaded = nil; return }
            let art = await SceneArtwork.art(ref)
            guard !Task.isCancelled else { return }
            loaded = art.map { (ref, $0) }
        }
        .onChange(of: picked) { _, item in
            guard let item else { return }
            Task { await openPicked(item) }
        }
        .onChange(of: newPack) { _, items in
            guard !items.isEmpty else { return }
            Task { await prepareNewPack(items) }
        }
        .onChange(of: adding) { _, items in
            guard !items.isEmpty, let pack = addingTo else { return }
            Task { await add(items, to: pack) }
        }
        .fullScreenCover(item: $draft) { d in
            SceneEditor(chat: entry, draft: d) { await load() }
        }
        .confirmationDialog("Remove the scene", isPresented: $removing, titleVisibility: .visible) {
            Button("Remove for you both", role: .destructive) { setNone(forBoth: true) }
            Button("Remove just for you") { setNone(forBoth: false) }
        } message: {
            Text("\(entry.displayTitle) sees this scene too.")
        }
        .alert("Name your scene pack", isPresented: Binding(get: { naming != nil }, set: { if !$0 { naming = nil } })) {
            TextField("Name", text: $packName)
            Button("Create") {
                // Taken now: closing the alert clears `naming` before a task would read it.
                if let images = naming { Task { await createPack(images, title: packName) } }
            }
            Button("Cancel", role: .cancel) { naming = nil }
        } message: {
            Text("Anyone you share a scene from it with can see the pack's pictures.")
        }
    }

    /// The scene packs to list (a single photo set as a scene isn't one).
    private var listed: [PackInfo] {
        (packs ?? []).filter { $0.kind == .scene && !$0.photo }
    }

    private func preview(_ ink: BubbleInk) -> some View {
        ZStack {
            ink.canvas
            if let current, let ref = SceneRef(chat: entry) {
                SceneCanvas(art: current, frame: ref.frame).opacity(ref.frame.opacity)
            }
            SceneSampleBubbles(ink: ink)
        }
        .frame(height: 220)
        .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 20, style: .continuous).strokeBorder(sb.border, lineWidth: 1))
        .contentShape(Rectangle())
        .onTapGesture { editCurrent() }
        .accessibilityElement()
        .accessibilityLabel(entry.scene == nil ? "No scene" : "The chat's scene")
        .accessibilityHint(entry.scene == nil ? "" : "Move and zoom it")
        .accessibilityAddTraits(entry.scene == nil ? [] : .isButton)
    }

    private func section(_ pack: PackInfo) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Text(pack.title).sbFont(.small, .semibold).foregroundStyle(sb.mutedFg)
                if pack.mine {
                    Text("Yours").sbFont(.caption, .semibold).foregroundStyle(sb.primary)
                        .padding(.horizontal, 6).padding(.vertical, 2)
                        .background(sb.primary.opacity(0.12), in: Capsule())
                }
                Spacer()
                if !pack.author.isEmpty { Text("By \(pack.author)").sbFont(.caption).foregroundStyle(sb.mutedFg) }
            }
            .padding(.horizontal, 32)
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 3), spacing: 8) {
                ForEach(pack.items, id: \.object) { item in tile(pack, item) }
                if pack.mine, pack.items.count < 200 {
                    PhotosPicker(selection: $adding, maxSelectionCount: 20, matching: .any(of: [.images, .videos]), photoLibrary: .shared()) {
                        AddSceneTile()
                    }
                    .simultaneousGesture(TapGesture().onEnded { addingTo = pack.id })
                    .accessibilityLabel("Add pictures to \(pack.title)")
                }
            }
            .padding(.horizontal, 16)
        }
        .padding(.top, 24)
    }

    private func tile(_ pack: PackInfo, _ item: PackItem) -> some View {
        let k = SceneArtwork.key(pack.id, item.object)
        let first = pack.items.first?.object
        let chosen = entry.scene == pack.id && (entry.sceneObject == item.object || (entry.sceneObject == 0 && item.object == first))
        return Button { Task { await openPack(pack.id, item.object) } } label: {
            // A fixed 9:16 base the picture fills, so its own size can't widen the cell.
            Color.clear
                .aspectRatio(9 / 16, contentMode: .fit)
                .overlay {
                    if let image = thumbs[k] {
                        Image(uiImage: image).resizable().scaledToFill()
                    } else {
                        sb.muted
                    }
                }
                .clipped()
                .overlay(alignment: .bottomTrailing) {
                    if item.contentType.hasPrefix("video/") {
                        Glyph(.play, size: 12)
                            .foregroundStyle(.white)
                            .padding(6)
                            .background(.black.opacity(0.45), in: Circle())
                            .padding(6)
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(chosen ? sb.primary : .clear, lineWidth: 3))
        }
        .buttonStyle(PressDim())
        .contextMenu {
            if pack.mine {
                Button(role: .destructive) { Task { await remove(item.object, from: pack) } } label: {
                    Label("Remove from pack", systemImage: "trash")
                }
            }
        }
        .accessibilityLabel(item.contentType.hasPrefix("video/") ? "Moving scene" : "Scene picture")
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    private func busyOverlay(_ text: String) -> some View {
        VStack(spacing: 12) {
            ProgressView()
            Text(text).sbFont(.small).foregroundStyle(sb.fg)
        }
        .padding(24)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.black.opacity(0.15).ignoresSafeArea())
    }

    // MARK: Actions

    private func load() async {
        guard let core = model.core else { return }
        let all = (try? await core.packs())?.filter { $0.kind == .scene } ?? []
        guard !Task.isCancelled, model.core === core else { return }
        packs = all
        for p in all where !p.photo {
            for item in p.items {
                guard !Task.isCancelled, model.core === core else { return }
                let k = SceneArtwork.key(p.id, item.object)
                if thumbs[k] != nil { continue }
                if let art = await SceneArtwork.art(pack: p.id, object: item.object), let poster = art.poster {
                    thumbs[k] = poster.fitted(maxSide: 360)
                }
            }
        }
    }

    private func editCurrent() {
        guard let ref = SceneRef(chat: entry), let current else { return }
        draft = SceneDraft(source: .pack(ref.pack, ref.object == 0 ? (packs?.first { $0.id == ref.pack }?.items.first?.object ?? 1) : ref.object), art: current, frame: ref.frame)
    }

    private func openPack(_ pack: Data, _ object: UInt32) async {
        guard let art = await SceneArtwork.art(pack: pack, object: object) else { toast("That scene couldn't be opened."); return }
        let same = entry.scene == pack && entry.sceneObject == object
        draft = SceneDraft(source: .pack(pack, object), art: art, frame: same ? entry.sceneFrame : .whole)
    }

    private func openPicked(_ item: PhotosPickerItem) async {
        defer { picked = nil }
        busy = "Getting it ready…"
        defer { busy = nil }
        guard let prepared = await SceneMedia.prepare(item) else { return }
        let start = SceneFrame(x: 500, y: 500, zoom: 100, strength: 40)
        draft = SceneDraft(source: .picked(still: prepared.still, moving: prepared.moving), art: prepared.stillArt, movingArt: prepared.movingArt, frame: start)
    }

    private func prepareNewPack(_ items: [PhotosPickerItem]) async {
        defer { newPack = [] }
        busy = "Getting them ready…"
        let images = await SceneMedia.prepareAll(items)
        busy = nil
        guard !images.isEmpty else { return }
        packName = "My scenes"
        naming = images
    }

    private func createPack(_ images: [SceneImage], title: String) async {
        naming = nil
        busy = "Uploading, encrypted…"
        defer { busy = nil }
        if await model.run({ _ = try await $0.createScenePack(title: title, images: images) }) {
            await load()
            toast("“\(title)” is ready. Tap a picture to use it.")
        }
    }

    private func add(_ items: [PhotosPickerItem], to pack: Data) async {
        defer { adding = []; addingTo = nil }
        busy = "Getting them ready…"
        let images = await SceneMedia.prepareAll(items)
        guard !images.isEmpty else { busy = nil; return }
        busy = "Uploading, encrypted…"
        defer { busy = nil }
        if await model.run({ _ = try await $0.editScenePack(pack: pack, title: nil, remove: [], add: images) }) {
            await load()
        }
    }

    private func remove(_ object: UInt32, from pack: PackInfo) async {
        guard pack.items.count > 1 else {
            toast("A pack keeps at least one picture.")
            return
        }
        busy = "Updating the pack…"
        defer { busy = nil }
        if await model.run({ _ = try await $0.editScenePack(pack: pack.id, title: nil, remove: [object], add: []) }) {
            await load()
        }
    }

    private func removeTapped() {
        guard entry.scene != nil else { return }
        if direct, entry.sceneShared { removing = true } else { setNone(forBoth: false) }
    }

    private func setNone(forBoth: Bool) {
        let id = chat.id
        Task { await model.run { try await $0.setChatScene(chat: id, pack: nil, object: 0, frame: .whole, forBoth: forBoth) } }
    }

    private func useOwn() {
        let id = chat.id
        Task { await model.run { try await $0.useOwnScene(chat: id) } }
    }
}

/// The tile that adds pictures to a pack of your own.
private struct AddSceneTile: View {
    @Environment(\.sb) private var sb

    var body: some View {
        Color.clear
            .aspectRatio(9 / 16, contentMode: .fit)
            .overlay {
                VStack(spacing: 6) {
                    Glyph(.plus, size: 20)
                    Text("Add").sbFont(.caption)
                }
                .foregroundStyle(sb.primary)
            }
            .background(sb.card, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(sb.border, style: StrokeStyle(lineWidth: 1, dash: [4])))
    }
}

// MARK: - Framing

/// Frames a scene full screen, as the chat will show it: drag to move, pinch to zoom, and how
/// strongly it shows; then for you, or for both people of a direct chat.
struct SceneEditor: View {
    let chat: ChatEntry
    let draft: SceneDraft
    var saved: () async -> Void = {}
    @State private var frame: SceneFrame = .whole
    @GestureState private var dragStart: SceneFrame?
    @GestureState private var pinchStart: UInt16?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var strength: Double = 40
    @State private var live = true
    @State private var asking = false
    @State private var saving = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    private var art: SceneArt { live ? (draft.movingArt ?? draft.art) : draft.art }

    var body: some View {
        NavigationStack { editor }
    }

    private var editor: some View {
        let ink = BubbleInk.of(theme: chat.theme, sb: sb, bubble: chat.bubble)
        return ZStack {
            GeometryReader { geo in
                ZStack {
                    ink.canvas
                    SceneCanvas(art: art, frame: framed).opacity(framed.opacity)
                    SceneSampleBubbles(ink: ink)
                        .frame(maxHeight: .infinity, alignment: .center)
                        .allowsHitTesting(false)
                }
                .contentShape(Rectangle())
                .gesture(pan(geo.size).simultaneously(with: pinch))
            }
            .ignoresSafeArea()
            // The controls stay clear of the home indicator; the bar above is the system's.
            VStack(spacing: 0) {
                Spacer(minLength: 0)
                controls
            }
        }
        .navigationTitle("Move and zoom")
        .interactiveDismissDisabled(saving)
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(.visible, for: .navigationBar)
        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button("Cancel") { dismiss() }.disabled(saving)
            }
            ToolbarItem(placement: .confirmationAction) {
                Button("Set") { done() }.fontWeight(.semibold).disabled(saving)
            }
        }
        .onAppear {
            frame = draft.frame
            strength = draft.frame.strength == 0 ? 14 : Double(draft.frame.strength)
        }
        .confirmationDialog("Who sees this scene?", isPresented: $asking, titleVisibility: .visible) {
            Button("For you and \(chat.displayTitle)") { save(forBoth: true) }
            Button("Just for you") { save(forBoth: false) }
        } message: {
            Text("\(chat.displayTitle) can go back to their own scene.")
        }
        .overlay { if saving { ProgressView().controlSize(.large).padding(24).background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16)) } }
    }

    /// The frame with the slider's strength.
    private var framed: SceneFrame {
        var f = frame
        f.strength = UInt16(min(100, max(5, strength.rounded())))
        return f
    }

    private var controls: some View {
        VStack(spacing: 12) {
            if draft.movingArt != nil {
                Toggle(isOn: $live) {
                    Label("Live", systemImage: "livephoto")
                }
                .toggleStyle(.button)
                .accessibilityHint("Plays the Live Photo's movement behind the chat, without sound")
            }
            HStack(spacing: 12) {
                Glyph(.sun, size: 16).foregroundStyle(sb.mutedFg).accessibilityHidden(true)
                Slider(value: $strength, in: 5...100, step: 1)
                    .accessibilityLabel("Visibility")
                    .accessibilityValue("\(Int(strength)) percent")
                Text("\(Int(strength))%").sbFont(.small).monospacedDigit().foregroundStyle(sb.mutedFg).frame(width: 44, alignment: .trailing)
            }
            HStack {
                Button("Reset") {
                    withAnimation(reduceMotion ? nil : .snappy) { frame = .whole; strength = 40 }
                }
                .disabled(frame.x == 500 && frame.y == 500 && frame.zoom == 100 && strength == 40)
                Spacer()
                Text("Drag to move · Pinch to zoom").sbFont(.caption).foregroundStyle(sb.mutedFg)
            }
        }
        .padding(16)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
    }

    private func pan(_ box: CGSize) -> some Gesture {
        DragGesture(minimumDistance: 1)
            .updating($dragStart) { _, origin, _ in if origin == nil { origin = frame } }
            .onChanged { g in
                let moved = SceneLayout.panned(dragStart ?? frame, by: g.translation, image: art.size, box: box)
                frame.x = moved.x
                frame.y = moved.y
            }
    }

    private var pinch: some Gesture {
        MagnifyGesture()
            .updating($pinchStart) { _, origin, _ in if origin == nil { origin = frame.zoom } }
            .onChanged { g in
                let z = SceneLayout.clamp(Double(pinchStart ?? frame.zoom) * g.magnification, 100, 500)
                if z != frame.zoom, z == 100 || z == 500 { UIImpactFeedbackGenerator(style: .light).impactOccurred() }
                frame.zoom = z
            }
    }

    private func done() {
        if chat.kind == .direct { asking = true } else { save(forBoth: false) }
    }

    private func save(forBoth: Bool) {
        guard !saving else { return }
        let (id, f, useLive) = (chat.id, framed, live)
        saving = true
        Task {
            defer { saving = false }
            let ok: Bool
            switch draft.source {
            case .pack(let pack, let object):
                ok = await AppModel.shared.run { try await $0.setChatScene(chat: id, pack: pack, object: object, frame: f, forBoth: forBoth) }
            case .picked(let still, let moving):
                let chosen = useLive ? (moving ?? still) : still
                ok = await AppModel.shared.run { _ = try await $0.sceneFromPhoto(chat: id, image: chosen, frame: f, forBoth: forBoth) }
            }
            if ok {
                await saved()
                dismiss()
            }
        }
    }
}

// MARK: - Preparing what was picked

/// Photos and videos made ready for a scene: photos scaled to 2560 px and saved again as JPEG
/// (which drops their place and device), videos cut to the first 15 s with no sound and no
/// metadata. Nothing picked is kept.
enum SceneMedia {
    struct Prepared {
        let still: SceneImage
        let stillArt: SceneArt
        var moving: SceneImage?
        var movingArt: SceneArt?
    }

    @MainActor
    static func prepare(_ item: PhotosPickerItem) async -> Prepared? {
        let types = item.supportedContentTypes
        if types.contains(where: { $0.conforms(to: .movie) }), !types.contains(where: { $0.conforms(to: .livePhoto) }) {
            guard let movie = try? await item.loadTransferable(type: PickedMovie.self) else { toast("That video couldn't be read."); return nil }
            defer { try? FileManager.default.removeItem(at: movie.url) }
            guard let video = await video(movie.url) else { return nil }
            return Prepared(still: video.image, stillArt: video.art)
        }
        guard let data = try? await item.loadTransferable(type: Data.self), let still = picture(data) else {
            toast("That photo couldn't be read.")
            return nil
        }
        var prepared = Prepared(still: still.image, stillArt: still.art)
        // A Live Photo's movement, when there is one.
        if types.contains(where: { $0.conforms(to: .livePhoto) }),
           let live = try? await item.loadTransferable(type: PHLivePhoto.self),
           let url = await pairedVideo(of: live) {
            defer { try? FileManager.default.removeItem(at: url) }
            if let video = await video(url, quiet: true) {
                prepared.moving = video.image
                prepared.movingArt = video.art
            }
        }
        return prepared
    }

    @MainActor
    static func prepareAll(_ items: [PhotosPickerItem]) async -> [SceneImage] {
        var out: [SceneImage] = []
        for item in items {
            if let p = await prepare(item) { out.append(p.still) }
        }
        return out
    }

    @MainActor
    static func picture(_ data: Data) -> (image: SceneImage, art: SceneArt)? {
        guard let image = UIImage(data: data) else { return nil }
        let fitted = image.fitted(maxSide: 2560)
        guard let jpeg = fitted.jpegData(compressionQuality: 0.85) else { return nil }
        let px = CGSize(width: fitted.size.width * fitted.scale, height: fitted.size.height * fitted.scale)
        return (SceneImage(bytes: jpeg, width: UInt32(px.width), height: UInt32(px.height)), .picture(fitted))
    }

    /// The first 15 s of the video at `url`, video only, re-encoded at up to 1080p with no
    /// metadata; with a still of its first frame to show while it loads.
    @MainActor
    static func video(_ url: URL, quiet: Bool = false) async -> (image: SceneImage, art: SceneArt)? {
        let limit = AppModel.shared.core?.maxLiveSceneBytes() ?? 12 << 20
        let secs = Double(AppModel.shared.core?.maxLiveSceneSecs() ?? 15)
        guard let out = await trimmed(url, seconds: secs) else {
            if !quiet { toast("That video couldn't be prepared.") }
            return nil
        }
        defer { try? FileManager.default.removeItem(at: out) }
        guard let data = try? Data(contentsOf: out) else { return nil }
        guard data.count <= Int(limit) else {
            if !quiet { toast("That video is too large for a scene. Try a shorter one.") }
            return nil
        }
        let (poster, size) = await poster(of: out)
        // The art plays from a copy of its own until it's set (then the core's copy plays).
        guard !Task.isCancelled, let poster, let preview = try? SceneMovie(preview: data) else {
            if !quiet && !Task.isCancelled { toast("That video couldn't be prepared.") }
            return nil
        }
        return (SceneImage(bytes: data, width: UInt32(size.width), height: UInt32(size.height)), .video(preview, poster: poster, size: size))
    }

    nonisolated static func trimmed(_ url: URL, seconds: Double) async -> URL? {
        let asset = AVURLAsset(url: url)
        guard let track = try? await asset.loadTracks(withMediaType: .video).first,
              let duration = try? await asset.load(.duration) else { return nil }
        let length = CMTimeMinimum(duration, CMTime(seconds: seconds, preferredTimescale: 600))
        let range = CMTimeRange(start: .zero, duration: length)
        let composition = AVMutableComposition()
        guard let video = composition.addMutableTrack(withMediaType: .video, preferredTrackID: kCMPersistentTrackID_Invalid),
              (try? video.insertTimeRange(range, of: track, at: .zero)) != nil else { return nil }
        video.preferredTransform = (try? await track.load(.preferredTransform)) ?? .identity
        guard let session = AVAssetExportSession(asset: composition, presetName: AVAssetExportPreset1920x1080) else { return nil }
        let out = FileManager.default.temporaryDirectory.appendingPathComponent("scene-\(UUID().uuidString).mp4")
        session.outputURL = out
        session.outputFileType = .mp4
        session.metadata = []
        session.metadataItemFilter = .forSharing()
        session.shouldOptimizeForNetworkUse = true
        await withCheckedContinuation { (c: CheckedContinuation<Void, Never>) in
            session.exportAsynchronously { c.resume() }
        }
        guard session.status == .completed else {
            try? FileManager.default.removeItem(at: out)
            return nil
        }
        return out
    }

    /// A video's first frame and its upright size in pixels.
    nonisolated static func poster(of url: URL) async -> (UIImage?, CGSize) {
        let asset = AVURLAsset(url: url)
        var size = CGSize(width: 1080, height: 1920)
        if let track = try? await asset.loadTracks(withMediaType: .video).first {
            let natural = (try? await track.load(.naturalSize)) ?? .zero
            let t = (try? await track.load(.preferredTransform)) ?? .identity
            let r = CGRect(origin: .zero, size: natural).applying(t)
            if r.width > 0, r.height > 0 { size = CGSize(width: abs(r.width), height: abs(r.height)) }
        }
        let generator = AVAssetImageGenerator(asset: asset)
        generator.appliesPreferredTrackTransform = true
        generator.maximumSize = CGSize(width: 1280, height: 1280)
        let image = try? await generator.image(at: .zero).image
        return (image.map { UIImage(cgImage: $0) }, size)
    }

    /// A Live Photo's moving part, written to a file of its own.
    nonisolated static func pairedVideo(of live: PHLivePhoto) async -> URL? {
        guard let resource = PHAssetResource.assetResources(for: live).first(where: { $0.type == .pairedVideo }) else { return nil }
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("live-\(UUID().uuidString).mov")
        let options = PHAssetResourceRequestOptions()
        options.isNetworkAccessAllowed = true
        do {
            try await PHAssetResourceManager.default().writeData(for: resource, toFile: url, options: options)
            return url
        } catch {
            try? FileManager.default.removeItem(at: url)
            return nil
        }
    }
}
