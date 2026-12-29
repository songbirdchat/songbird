import SwiftUI
import SongbirdCore
import PhotosUI
import AVKit
import Combine
import UniformTypeIdentifiers

private let colors: [Color] = [.indigo, .purple, .pink, .red, .orange, .brown, .green, .teal, .cyan, .blue, .gray, .black]
let storyStyles: [Font.Design] = [.rounded, .serif, .monospaced, .default]

func storyCanvas(_ index: Int) -> LinearGradient {
    let c = colors[index % colors.count]
    return LinearGradient(colors: [c.opacity(0.56), c.opacity(0.80), Color(red: 0.06, green: 0.055, blue: 0.1)], startPoint: .topLeading, endPoint: .bottomTrailing)
}

private let inks: [Color] = [.white, .black, .yellow, .pink, .mint, .cyan]
private let storyAlignments: [TextAlignment] = [.center, .leading, .trailing]


struct StoryPreference: View {
    static let changed = Notification.Name("songbird.stories.StoryPreference.changed")
    @State private var policy: UInt8?
    @State private var managing = false
    @State private var enabled: Bool?
    @State private var confirming = false
    @State private var busy = false
    var body: some View {
        VStack(alignment: .leading) {
            Toggle("Stories on this device", isOn: Binding(get: { enabled == true }, set: {
                if $0 { update(true) } else { confirming = true }
            })).disabled(enabled == nil || busy)
            Text("Read receipts tell authors when you view a story. Turning Stories off clears your feed and your posts here. Delete posts first to request removal elsewhere.").font(.footnote).foregroundStyle(.secondary)
            if enabled == true {
                if let policy {
                    Text("Replies on new stories").font(.subheadline.bold()).padding(.top, 8)
                    Picker("Replies on new stories", selection: Binding(get: { policy }, set: { setPolicy($0) })) {
                        Text("Story audience").tag(UInt8(3))
                        Text("Close friends only").tag(UInt8(2))
                        Text("Likes only").tag(UInt8(1))
                        Text("No likes or replies").tag(UInt8(0))
                    }.pickerStyle(.menu).labelsHidden().disabled(busy)
                    Text(policy >= 2 ? "Anyone you share with can like. Replies come to your chat." : "Applies to new posts from this device.")
                        .font(.footnote).foregroundStyle(.secondary)
                }
                Button("Story alerts and hidden stories") { managing = true }.padding(.top, 6)
            }
        }.padding()
        .sheet(isPresented: $managing) { StoryContacts() }
        .task {
            enabled = try? await AppModel.shared.core?.storiesEnabled()
            policy = try? await AppModel.shared.core?.storyPolicy()
        }
        .confirmationDialog("Clear Stories on this device?", isPresented: $confirming) {
            Button("Clear and turn off", role: .destructive) { update(false) }
        }
    }

    private func setPolicy(_ mode: UInt8) {
        busy = true
        Task {
            if await AppModel.shared.run({ try await $0.setStoryPolicy(mode: mode) }) { policy = mode }
            busy = false
        }
    }

    private func update(_ value: Bool) {
        busy = true
        Task {
            if await AppModel.shared.run({ try await $0.setStoriesEnabled(enabled: value) }) {
                enabled = value
                NotificationCenter.default.post(name: StoryPreference.changed, object: nil)
            }
            busy = false
        }
    }
}

private struct StoryContacts: View {
    @State private var overrides: [Data: UInt8]?
    @State private var busy = false
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        NavigationStack {
            List {
                Section {
                    ForEach(AppModel.shared.chats.filter { $0.storyEligible && $0.id != AppModel.shared.me &&
                        (query.isEmpty || $0.displayTitle.localizedCaseInsensitiveContains(query)) }, id: \.id) { chat in
                        Picker(chat.displayTitle, selection: Binding(get: { overrides?[chat.id] ?? 0 }, set: { mode in
                            let author = chat.id
                            busy = true
                            Task {
                                if await AppModel.shared.run({ try await $0.setStoryDelivery(author: author, mode: mode) }) {
                                    overrides?[author] = mode
                                    NotificationCenter.default.post(name: StoryPlaylist.changed, object: nil)
                                }
                                busy = false
                            }
                        })) {
                            Text("Show").tag(UInt8(0))
                            Text("Notify me").tag(UInt8(1))
                            Text("Hide").tag(UInt8(2))
                        }.disabled(busy || overrides == nil)
                    }
                } header: {
                    Text("Alerts are off by default. Choose Notify me for in-app alerts on this device. Hiding stories also turns alerts off.")
                        .textCase(nil)
                }
            }
            .searchable(text: $query)
            .navigationTitle("Story preferences").navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Done") { dismiss() } }
        }.task {
            guard let core = AppModel.shared.core else { return }
            do {
                var values: [Data: UInt8] = [:]
                for mode: UInt8 in [1, 2] {
                    for id in try await core.storyContacts(mode: mode) { values[id] = mode }
                }
                overrides = values
            } catch { toast("Couldn’t load story preferences.") }
        }
    }
}

struct StoryPlaylist: Identifiable {
    static let changed = Notification.Name("songbird.stories.framesChanged")
    let id = UUID()
    let title: String
    let frames: [StoryFrame]

    // The core supplies chronological order, including ties. Keep that
    // order identical in the ring, the viewer and its Previous button.
    static func grouped(_ frames: [StoryFrame], at now: UInt64) -> [Data: [StoryFrame]] {
        Dictionary(grouping: frames.lazy.filter { $0.expiresMs > now }, by: \.author)
    }
}

struct StoryProgress {
    let seen: [Bool]
    let mine: Bool

    init(_ frames: [StoryFrame], mine: Bool) {
        self.mine = mine
        seen = frames.map { !mine && $0.seen }
    }

    var start: Int { seen.firstIndex(of: false) ?? 0 }

    var description: String {
        let total = seen.count == 1 ? "1 post" : "\(seen.count) posts"
        guard !mine else { return total }
        let remaining = seen.filter { !$0 }.count
        return remaining == 0 ? "\(total), all seen" : "\(total), \(remaining) unseen"
    }
}

struct StoryRing: View {
    let seen: [Bool]
    @Environment(\.sb) private var sb

    // Radians measured from the right edge. Butt ends keep the visible
    // gap at three points, capped at a quarter of a dense segment.
    nonisolated static func arcs(count: Int, radius: Double) -> [Range<Double>] {
        guard count > 1, radius > 0 else { return [] }
        let pitch = 2 * Double.pi / Double(count)
        let inset = min(3 / radius, pitch / 4) / 2
        return (0..<count).map {
            let start = -Double.pi / 2 + Double($0) * pitch
            return (start + inset)..<(start + pitch - inset)
        }
    }

    var body: some View {
        let active = sb.primary
        let viewed = sb.mutedFg.opacity(0.65)
        Canvas { context, size in
            let center = CGPoint(x: size.width / 2, y: size.height / 2)
            let radius = min(center.x, center.y) - 1.5
            guard radius > 0 else { return }
            if seen.count == 1 {
                let circle = Path(ellipseIn: CGRect(origin: .zero, size: size).insetBy(dx: 1.5, dy: 1.5))
                context.stroke(circle, with: .color(seen[0] ? viewed : active), lineWidth: 3)
                return
            }
            for (index, arc) in Self.arcs(count: seen.count, radius: radius).enumerated() {
                var path = Path()
                // In SwiftUI's downwards Y axis, increasing angles turn clockwise.
                path.addArc(center: center, radius: radius, startAngle: .radians(arc.lowerBound),
                            endAngle: .radians(arc.upperBound), clockwise: false)
                context.stroke(path, with: .color(seen[index] ? viewed : active), lineWidth: 3)
            }
        }
        .accessibilityHidden(true)
        .allowsHitTesting(false)
    }
}

struct StoryAvatar: View {
    let name: String
    let id: Data
    let photo: UIImage?
    let progress: StoryProgress

    var body: some View {
        VStack {
            Avatar(name: name, id: id, size: 56, photo: photo)
                .padding(5.5)
                .overlay { StoryRing(seen: progress.seen) }
            if progress.mine {
                Text("Your story").font(.caption).lineLimit(1).frame(minWidth: 76)
            } else {
                Text(name).font(.caption).lineLimit(1).frame(width: 76)
            }
        }
    }
}

struct StoryOwnerBadge: View {
    let name: String
    let id: Data
    let photo: UIImage?
    let posts: [StoryFrame]
    /// Likes that came since the owner last looked.
    var likes: UInt32 = 0
    let create: () -> Void
    let watch: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        let own = StoryProgress(posts, mine: true)
        ZStack(alignment: .topTrailing) {
            Button(action: posts.isEmpty ? create : watch) {
                StoryAvatar(name: name, id: id, photo: photo, progress: own)
            }
            .accessibilityLabel(posts.isEmpty ? "Add story" : "Your story")
            .accessibilityValue(posts.isEmpty ? "" : own.description + (likes == 0 ? "" : ", \(likes) new \(likes == 1 ? "like" : "likes")"))
            .overlay(alignment: .topTrailing) {
                if likes > 0 {
                    HStack(spacing: 2) {
                        Image(systemName: "heart.fill")
                        if likes > 1 { Text("\(likes)").monospacedDigit() }
                    }
                    .font(.system(size: 11, weight: .bold)).foregroundStyle(.white)
                    .padding(.horizontal, 6).frame(height: 22).background(.pink, in: Capsule())
                    .overlay(Capsule().stroke(sb.bg, lineWidth: 2))
                    .accessibilityHidden(true)
                    .transition(.scale.combined(with: .opacity))
                }
            }
            Button(action: create) {
                Image(systemName: "plus").font(.system(size: 13, weight: .bold))
                    .foregroundStyle(.white).frame(width: 24, height: 24)
                    .background(sb.primary, in: Circle())
                    .overlay(Circle().stroke(sb.bg, lineWidth: 2))
                    .frame(width: 44, height: 44).contentShape(Rectangle())
            }
            .offset(x: 4, y: 33)
            .accessibilityLabel("Add story").accessibilityHidden(posts.isEmpty)
        }
    }
}

struct StoryRail: View {
    @State private var model = AppModel.shared
    @State private var enabled: Bool?
    @State private var frames = [StoryFrame]()
    @State private var likes: UInt32 = 0
    let create: () -> Void
    @State private var refreshID = UUID()
    let watch: (StoryPlaylist) -> Void
    @Environment(\.scenePhase) private var phase

    var body: some View {
        Group {
            if enabled ?? (model.core?.storiesEnabledNow() == true) {
                let byAuthor = StoryPlaylist.grouped(frames, at: Times.nowMs)
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 10) {
                        let own = model.me.flatMap { byAuthor[$0] } ?? []
                        if let me = model.me {
                            StoryOwnerBadge(name: model.profile.name, id: me, photo: model.myPhoto,
                                            posts: own, likes: likes, create: create) {
                                open("Your story", posts: own)
                            }
                        }
                        ForEach(model.chats.filter { c in
                            c.id != model.me && c.storyEligible && byAuthor[c.id] != nil
                        }, id: \.id) { c in
                            if let posts = byAuthor[c.id] {
                                story(name: c.displayTitle, id: c.id, photo: c.avatarPhoto, posts: posts)
                            }
                        }
                    }.padding(.horizontal, 18).padding(.vertical, 8)
                }.buttonStyle(.plain)
            } else { Color.clear.frame(height: 0) }
        }
        .onReceive(NotificationCenter.default.publisher(for: StoryPreference.changed)) { _ in
            enabled = nil; frames = []; refreshID = UUID()
        }
        .onReceive(NotificationCenter.default.publisher(for: StoryPlaylist.changed)) { _ in
            refreshID = UUID()
        }
        .onChange(of: phase) { _,_ in refreshID = UUID() }
        .task(id: refreshID) {
            guard phase == .active else { return }
            while !Task.isCancelled {
                guard let value = try? await model.core?.storiesEnabled(), !Task.isCancelled else {
                    do { try await Task.sleep(for: .seconds(3)) } catch { return }
                    continue
                }
                enabled = value
                guard value else { frames = []; return }
                if let fresh = try? await model.core?.stories(), !Task.isCancelled { frames = fresh }
                if let new = try? await model.core?.newStoryLikes(), !Task.isCancelled { likes = new }
                if !Shield.shared.showing, !Shield.shared.checking, let authors = try? await model.core?.takeStoryAlerts(),
                   !Task.isCancelled, phase == .active, !Shield.shared.showing, !Shield.shared.checking,
                   let author = authors.first {
                    toast(authors.count == 1 ? "\(model.name(of: author)) posted a story" : "\(authors.count) people posted stories")
                }
                // Changes arrive on their own. This drops a post once its day is over.
                let now = Times.nowMs
                let next = frames.map(\.expiresMs).filter { $0 > now }.min().map { Double($0 - now) / 1000 }
                try? await Task.sleep(for: .seconds(min(next ?? 60, 60) + 0.1))
            }
        }
    }

    private func open(_ title: String, posts: [StoryFrame]) {
        let now = Times.nowMs
        let live = posts.filter { $0.expiresMs > now }
        guard !live.isEmpty else { refreshID = UUID(); return }
        watch(StoryPlaylist(title: title, frames: live))
    }

    private func story(name: String, id: Data, photo: UIImage?, posts: [StoryFrame]) -> some View {
        let progress = StoryProgress(posts, mine: false)
        return Button { open(name, posts: posts) } label: {
            StoryAvatar(name: name, id: id, photo: photo, progress: progress)
        }
        .accessibilityLabel("Story from \(name)")
        .accessibilityValue(progress.description)
    }
}

/// Observe the playback event itself. A poster can load without playback,
/// and a short clip may finish between two viewer timer ticks.
struct StoryPlayer: View {
    let player: AVPlayer
    var controls = true
    let opened: () -> Void
    @Environment(\.scenePhase) private var phase

    var body: some View {
        Group {
            if controls { VideoPlayer(player: player) } else { StoryScreen(player: player) }
        }
            .onReceive(player.publisher(for: \.timeControlStatus).receive(on: RunLoop.main)) { status in
                if status == .playing && phase == .active { opened() }
            }
    }
}

/// Only the picture: in a story, touches go to the story.
private struct StoryScreen: UIViewRepresentable {
    final class Screen: UIView {
        override class var layerClass: AnyClass { AVPlayerLayer.self }
    }
    let player: AVPlayer
    func makeUIView(context: Context) -> Screen {
        let view = Screen()
        view.isUserInteractionEnabled = false
        (view.layer as? AVPlayerLayer)?.player = player
        return view
    }
    func updateUIView(_ view: Screen, context: Context) {}
}

/// `running`: a story plays it, from start to `ended`. Without, it has its own controls.
struct StoryDisplay: View {
    let mime: String
    let bytes: Data
    var opened: () -> Void = {}
    var playback: (AVPlayer) -> Void = { _ in }
    var running: Bool?
    var ended: () -> Void = {}
    /// The clip's shape, once known: only the picture gets the rounded corners.
    @State private var shape: CGFloat?
    @State private var still: UIImage?
    @State private var player: AVPlayer?
    @State private var path: URL?
    @State private var failed = false
    @Environment(\.scenePhase) private var phase
    var body: some View {
        ZStack {
            if let image = still {
                Image(uiImage: image).resizable().scaledToFit()
                    .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .onAppear { opened() }
            } else if let player {
                VStack {
                    let sound = mime.hasPrefix("audio/")
                    if sound {
                        Image(systemName: "waveform").font(.system(size: 64))
                            .symbolEffect(.variableColor.iterative, isActive: running == true)
                    }
                    StoryPlayer(player: player, controls: running == nil) {
                        if running != false { opened() }
                    }
                    .aspectRatio(running == nil || sound ? nil : shape, contentMode: .fit)
                    .clipShape(RoundedRectangle(cornerRadius: running == nil ? 0 : 16, style: .continuous))
                    .frame(maxHeight: sound ? (running == nil ? 140 : 1) : .infinity)
                }
            } else if failed { Text("Media unavailable") }
            else { ProgressView().tint(.white) }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task(id: bytes) {
            clear()
            failed = false
            if mime == "image/jpeg" {
                still = storyImage(bytes)
                failed = still == nil
            } else if !bytes.isEmpty {
                let ext = mime == "video/mp4" ? "mp4" : mime == "audio/mpeg" ? "mp3" : "m4a"
                let url = FileManager.default.temporaryDirectory.appendingPathComponent("story-\(UUID().uuidString).\(ext)")
                do {
                    try bytes.write(to: url, options: [.atomic, .completeFileProtection])
                    path = url
                    let item = AVPlayerItem(url: url)
                    let clip = AVPlayer(playerItem: item)
                    player = clip
                    playback(clip)
                    if running == true { clip.play() }
                    for await status in item.publisher(for: \.status).values {
                        if Task.isCancelled { return }
                        if status == .readyToPlay { break }
                        if status == .failed { failed = true; player = nil; break }
                    }
                } catch { failed = true }
            }
        }
        .onChange(of: phase) { _, value in if value != .active { player?.pause() } }
        .onChange(of: running) { _, go in if go == true { player?.play() } else { player?.pause() } }
        .onReceive(player.map { $0.publisher(for: \.currentItem?.presentationSize).receive(on: RunLoop.main).eraseToAnyPublisher() }
                    ?? Empty().eraseToAnyPublisher()) { size in
            if let size, size.width > 0, size.height > 0 { shape = size.width / size.height }
        }
        .onReceive(NotificationCenter.default.publisher(for: AVPlayerItem.didPlayToEndTimeNotification)) { note in
            if running != nil, let item = note.object as? AVPlayerItem, item === player?.currentItem { ended() }
        }
        .onDisappear { clear() }
    }

    private func clear() {
        player?.pause()
        player = nil
        still = nil
        shape = nil
        if let path { try? FileManager.default.removeItem(at: path) }
        path = nil
    }
}

private func storyImage(_ bytes: Data) -> UIImage? {
    guard let source = CGImageSourceCreateWithData(bytes as CFData, nil),
          let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 1600
          ] as CFDictionary) else { return nil }
    return UIImage(cgImage: image)
}

/// Accumulate visible playback only, using monotonic time across pauses.
struct StoryClock {
    private var elapsed: TimeInterval = 0
    private var start: TimeInterval?

    mutating func setRunning(_ running: Bool, at now: TimeInterval) {
        if running {
            if start == nil { start = now }
        } else {
            elapsed = seconds(at: now)
            start = nil
        }
    }

    func seconds(at now: TimeInterval) -> TimeInterval {
        elapsed + (start.map { max(0, now - $0) } ?? 0)
    }
}

/// Only the thin tracks redraw at display cadence. Network and receipt work never drive time.
private struct StoryTracks: View {
    let count: Int
    let index: Int
    let running: Bool
    let player: AVPlayer?
    let advance: () -> Void
    @State private var clock = StoryClock()
    private var seconds: TimeInterval {
        clock.seconds(at: ProcessInfo.processInfo.systemUptime)
    }
    private var fraction: Double {
        if let player {
            guard let length = player.currentItem?.duration.seconds, length.isFinite, length > 0 else { return 0 }
            let t = player.currentTime().seconds
            return t.isFinite ? min(1, max(0, t / length)) : 0
        }
        return min(1, max(0, seconds / 8))
    }
    var body: some View {
        TimelineView(.animation(paused: !running && player == nil)) { _ in
            let amount = fraction
            HStack(spacing: 4) {
                ForEach(0..<count, id: \.self) { i in
                    Capsule().fill(.white.opacity(0.3)).overlay(alignment: .leading) {
                        GeometryReader { geo in
                            Capsule().fill(.white).frame(width: geo.size.width * (i < index ? 1 : i == index ? amount : 0))
                        }
                    }
                }
            }.frame(height: 3)
        }.accessibilityHidden(true)
        .onChange(of: running, initial: true) { _, value in
            clock.setRunning(value, at: ProcessInfo.processInfo.systemUptime)
        }
        .task(id: running) {
            guard running else { return }
            do { try await Task.sleep(for: .seconds(max(0, 8 - seconds))) } catch { return }
            if !Task.isCancelled { advance() }
        }
    }
}

/// What the reply field in a story says to the story around it.
@MainActor @Observable final class StoryReplying {
    enum Engagement {
        case none
        /// The field is open and empty: a quick emoji is one tap away.
        case choosing
        case writing
        /// Something is attached, recorded or picked, or words are left in the field.
        case elsewhere
    }
    let placeholder: String
    var engagement = Engagement.none
    let sent: () -> Void
    init(to name: String, sent: @escaping () -> Void) {
        placeholder = "Reply to \(name)"
        self.sent = sent
    }
}

/// The one place to answer a story. Everything goes to the chat, with "Replied to your story".
struct StoryReplyBar: View {
    let author: Data
    let replying: StoryReplying
    private let address: Data
    @State private var state: ConversationState
    @Environment(\.accessibilityReduceMotion) private var reduce

    init(author: Data, story: Data, replying: StoryReplying) {
        self.author = author
        self.replying = replying
        address = .storyDestination(author: author, frame: story)
        _state = State(initialValue: ConversationState(chatId: author))
    }

    var body: some View {
        VStack(spacing: 0) {
            if replying.engagement == .choosing {
                ViewThatFits(in: .horizontal) {
                    emojis.frame(maxWidth: 420)
                    ScrollView(.horizontal, showsIndicators: false) { emojis }
                }
                .padding(.horizontal, 12).padding(.bottom, 10)
                .transition(reduce ? .opacity : .opacity.combined(with: .offset(y: 10)))
            }
            Composer(state: state, chat: nil, chatId: address, story: replying)
                .environment(\.sb, SBTheme.make(dark: true, highContrast: UIAccessibility.isDarkerSystemColorsEnabled))
        }
        .animation(reduce ? nil : .easeOut(duration: 0.2), value: replying.engagement)
    }

    private var emojis: some View {
        HStack(spacing: 0) {
            ForEach(["😍", "😂", "😮", "😢", "🙏", "👏", "🎉", "💯"], id: \.self) { emoji in
                Button { send(emoji) } label: {
                    Text(emoji).font(.system(size: 30)).frame(minWidth: 42, minHeight: 48).frame(maxWidth: .infinity)
                        .contentShape(Rectangle())
                }
                .buttonStyle(PressDim())
                .accessibilityLabel("Reply \(emoji)")
            }
        }
    }

    private func send(_ emoji: String) {
        Haptic.light()
        UIApplication.shared.endEditing()
        let address = address
        Task {
            if await AppModel.shared.run({ _ = try await $0.sendText(chat: address, text: emoji, replyAuthor: nil, replyId: nil) }) {
                replying.sent()
            }
        }
    }
}

extension UIApplication {
    func endEditing() {
        sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
    }
}

/// The likes given in this viewer. The heart answers the tap at once. What is sent follows the
/// last tap, one request after the other, and a failure puts the heart back.
@MainActor @Observable final class StoryLikes {
    private var shown = [Data: Bool]()
    private var busy = Set<Data>()

    func liked(_ frame: StoryFrame) -> Bool { shown[frame.id] ?? frame.liked }

    func toggle(_ frame: StoryFrame, send: @escaping (Bool) async -> Bool) {
        let id = frame.id
        var known = liked(frame)
        shown[id] = !known
        guard busy.insert(id).inserted else { return }
        Task {
            while let wanted = shown[id], wanted != known {
                guard await send(wanted) else { shown[id] = known; break }
                known = wanted
            }
            busy.remove(id)
        }
    }
}

struct StoryViewer: View {
    let title: String
    let frames: [StoryFrame]
    /// Starts another post of one's own, where that is offered.
    let add: (() -> Void)?
    @State private var activity = false
    @State private var people = [StoryPerson]()
    @State private var confirmDelete = false
    @State private var deleting = false
    @State private var readyID: Data?
    @GestureState private var holding = false
    @State private var pressStart: Date?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @Environment(\.accessibilityReduceMotion) private var reduce
    @State private var index: Int
    @State private var clip: AVPlayer?
    @State private var options = false
    @State private var alerts = false
    @State private var likes = StoryLikes()
    @State private var replying: StoryReplying
    @State private var paused = false
    @State private var media = Data()
    @State private var failed = false

    init(title: String, frames: [StoryFrame], add: (() -> Void)? = nil) {
        self.title = title
        self.frames = frames
        self.add = add
        let mine = frames.first?.author == AppModel.shared.me
        _index = State(initialValue: StoryProgress(frames, mine: mine).start)
        _replying = State(initialValue: StoryReplying(to: title) { toast("Sent to your chat") })
    }

    private var answering: Bool { replying.engagement != .none }
    @State private var counted = Set<Data>()
    private var typing: Bool { replying.engagement == .choosing || replying.engagement == .writing }
    /// Something is over the story, or about to be: it waits.
    private var suspended: Bool {
        answering || options || activity || confirmDelete || deleting || Shield.shared.checking || Shield.shared.showing
    }
    private var running: Bool { !holding && !paused && !suspended && phase == .active }

    var body: some View {
        if frames.indices.contains(index) {
            let frame = frames[index]
            let mine = frame.author == AppModel.shared.me
            let still = frame.mime.isEmpty || frame.mime == "image/jpeg"
            ZStack(alignment: .bottom) {
                VStack(spacing: 12) {
                    StoryTracks(count: frames.count, index: index,
                                running: running && !reduce && !UIAccessibility.isVoiceOverRunning && still
                                    && (frame.mime.isEmpty || readyID == frame.id),
                                player: clip) { move(1) }.id(frame.id)
                    header(frame, mine: mine)
                    content(frame, still: still)
                    // The bar below, which the keyboard lifts without moving the story.
                    Color.clear.frame(height: 56)
                }
                .padding(.horizontal, 16).padding(.top, 8)
                .ignoresSafeArea(.keyboard)
                .accessibilityHidden(typing)
                if typing {
                    Color.black.opacity(0.55).ignoresSafeArea()
                        .onTapGesture { UIApplication.shared.endEditing() }
                        .accessibilityLabel("Stop replying").accessibilityAddTraits(.isButton)
                        .transition(.opacity)
                }
                if mine { owner(frame) } else { answers(frame).id(frame.id) }
            }
            .animation(reduce ? nil : .easeOut(duration: 0.2), value: typing)
            .disabled(deleting).foregroundStyle(.white).privacySensitive()
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(storyCanvas(Int(frame.palette)).ignoresSafeArea()).background(Color.black.ignoresSafeArea())
            .animation(reduce ? nil : .easeOut(duration: 0.16), value: frame.palette)
            .sheet(isPresented: $activity) {
                StoryActivity(people: people).presentationDetents([.medium, .large]).presentationDragIndicator(.visible)
            }
            .confirmationDialog(title, isPresented: $options) {
                Button(alerts ? "Turn off story alerts" : "Notify me in the app") { delivery(frame.author, alerts ? 0 : 1) }
                Button("Hide stories", role: .destructive) { delivery(frame.author, 2) }
            }
            .alert("Delete this post?", isPresented: $confirmDelete) {
                Button("Cancel", role: .cancel) {}
                Button("Delete post", role: .destructive) { delete(frame) }
            } message: {
                Text("This removes only this post. Older apps and saved copies may still show it.")
            }
            .task(id: frame.id) {
                if mine {
                    people = []
                    while !Task.isCancelled {
                        if let now = try? await AppModel.shared.core?.storyActivity(id: frame.id), !Task.isCancelled { people = now }
                        do { try await Task.sleep(for: .seconds(2)) } catch { return }
                    }
                } else if let contacts = try? await AppModel.shared.core?.storyContacts(mode: 1), !Task.isCancelled {
                    alerts = contacts.contains(frame.author)
                }
            }
            .task(id: index) {
                if !frame.mime.isEmpty {
                    let result = try? await AppModel.shared.core?.storyMedia(author: frame.author, id: frame.id)
                    guard !Task.isCancelled else { return }
                    media = result ?? Data()
                    failed = media.isEmpty
                    if !failed { Task { [media] in await StoryPicture.keep(frame, media: media) } }
                }
            }
            .task(id: frame.id) { await watch(frame, mine: mine) }
        } else { Color.black.onAppear { dismiss() } }
    }

    private func header(_ frame: StoryFrame, mine: Bool) -> some View {
        HStack(spacing: 10) {
            let chat = AppModel.shared.chats.first { $0.id == frame.author }
            PresenceAvatar(name: mine ? AppModel.shared.profile.name : title, id: frame.author, size: 36,
                           photo: mine ? AppModel.shared.myPhoto : chat?.avatarPhoto, online: false, group: false)
            VStack(alignment: .leading, spacing: 1) {
                Text(title).font(.subheadline.weight(.semibold)).lineLimit(1)
                TimelineView(.everyMinute) { _ in
                    Text(StoryViewer.left(frame.expiresMs, at: Times.nowMs)).font(.caption).opacity(0.75)
                }
            }
            .accessibilityElement(children: .combine)
            .accessibilityValue("Post \(index + 1) of \(frames.count)")
            Spacer(minLength: 0)
            Group {
                Button { paused.toggle() } label: {
                    Image(systemName: paused ? "play.fill" : "pause.fill").frame(width: 44, height: 44).contentShape(Rectangle())
                }.accessibilityLabel(paused ? "Resume" : "Pause")
                if !mine {
                    Button { options = true } label: {
                        Image(systemName: "ellipsis").frame(width: 44, height: 44).contentShape(Rectangle())
                    }.accessibilityLabel("Story options")
                }
                Button { dismiss() } label: {
                    Image(systemName: "xmark").frame(width: 44, height: 44).contentShape(Rectangle())
                }.accessibilityLabel("Close")
            }.font(.body.weight(.semibold))
        }.frame(minHeight: 44).padding(.trailing, -10)
    }

    /// "5h left", "12m left".
    static func left(_ expiresMs: UInt64, at now: UInt64) -> String {
        let minutes = max(1, (expiresMs > now ? expiresMs - now : 0) / 60_000)
        return minutes >= 60 ? "\(minutes / 60)h left" : "\(minutes)m left"
    }

    private func content(_ frame: StoryFrame, still: Bool) -> some View {
        GeometryReader { area in
            VStack(spacing: 14) {
                if failed {
                    Label("This story can’t be shown", systemImage: "exclamationmark.circle").font(.callout).opacity(0.85)
                } else if !frame.mime.isEmpty {
                    if media.isEmpty { ProgressView().tint(.white) }
                    else {
                        StoryDisplay(mime: frame.mime, bytes: media, opened: { readyID = frame.id }, playback: { clip = $0 },
                                     running: running, ended: {
                                         // Over before the moment a view usually counts, and played all the same.
                                         if frame.author != AppModel.shared.me { opened(frame) }
                                         move(1)
                                     })
                            .id(frame.id)
                    }
                }
                if !frame.text.isEmpty {
                    Text(frame.text).font(.system(size: frame.mime.isEmpty ? 36 : 20, weight: frame.mime.isEmpty ? .bold : .semibold, design: storyStyles[Int(frame.font)]))
                        .minimumScaleFactor(0.32).multilineTextAlignment(.center).shadow(color: .black.opacity(0.35), radius: 3, y: 1)
                }
            }
            .frame(width: area.size.width, height: area.size.height)
            .contentShape(Rectangle())
            .simultaneousGesture(DragGesture(minimumDistance: 0)
                .updating($holding) { _, state, _ in state = true }
                .onEnded { v in
                    let delta = v.translation
                    if delta.height > 90 && delta.height > abs(delta.width) { dismiss() }
                    else if abs(delta.width) > 48 { move(delta.width < 0 ? 1 : -1) }
                    else if abs(delta.width) < 12 && abs(delta.height) < 12 &&
                                v.time.timeIntervalSince(pressStart ?? .distantPast) < 0.3 {
                        move(v.startLocation.x < area.size.width * 0.33 ? -1 : 1)
                    }
                    pressStart = nil
                }
                .onChanged { v in if pressStart == nil { pressStart = v.time } })
            .onChange(of: holding) { _, down in if !down { pressStart = nil } }
            .accessibilityElement(children: .combine)
            .accessibilityAction(named: "Next post") { move(1) }
            .accessibilityAction(named: "Previous post") { move(-1) }
        }
    }

    /// One field and a heart. While something is written the heart makes room.
    private func answers(_ frame: StoryFrame) -> some View {
        HStack(alignment: .bottom, spacing: 0) {
            if frame.allowReplies {
                StoryReplyBar(author: frame.author, story: frame.id, replying: replying)
            }
            if frame.allowLikes && !answering {
                let liked = likes.liked(frame)
                Button {
                    Haptic.light()
                    likes.toggle(frame) { wanted in
                        let ok = await AppModel.shared.run { try await $0.likeStory(author: frame.author, id: frame.id, liked: wanted) }
                        if ok { NotificationCenter.default.post(name: StoryPlaylist.changed, object: nil) }
                        return ok
                    }
                } label: {
                    Image(systemName: liked ? "heart.fill" : "heart").font(.system(size: 24, weight: .semibold))
                        .foregroundStyle(liked ? Color.pink : Color.white)
                        .symbolEffect(.bounce, options: .nonRepeating, value: !reduce && liked)
                        .contentTransition(.symbolEffect(.replace))
                        .frame(width: 44, height: 44).contentShape(Rectangle())
                }
                .buttonStyle(PressDim())
                .accessibilityLabel(liked ? "Unlike story" : "Like story")
                .padding(.trailing, 12).padding(.bottom, 8)
                .transition(reduce ? .opacity : .opacity.combined(with: .scale(scale: 0.8)))
            }
        }
        .frame(maxWidth: 560)
        .animation(reduce ? nil : .easeOut(duration: 0.2), value: answering)
    }

    private func owner(_ frame: StoryFrame) -> some View {
        HStack(spacing: 4) {
            Button { activity = true } label: { StorySummary(people: people) }
                .buttonStyle(PressDim())
            Spacer(minLength: 0)
            if let add {
                Button { add(); dismiss() } label: {
                    Image(systemName: "plus").frame(width: 44, height: 44).contentShape(Rectangle())
                }.accessibilityLabel("Add to your story")
            }
            if deleting { ProgressView().tint(.white).frame(width: 44, height: 44) }
            else {
                Button { confirmDelete = true } label: {
                    Image(systemName: "trash").frame(width: 44, height: 44).contentShape(Rectangle())
                }.accessibilityLabel("Delete this post")
            }
        }
        .font(.system(size: 20, weight: .semibold)).buttonStyle(.plain)
        .padding(.horizontal, 16).padding(.bottom, 8)
    }

    /// Follows one post while it is shown: closes when it is gone, and says once that it was opened.
    private func watch(_ frame: StoryFrame, mine: Bool) async {
        var tick = 0
        while !Task.isCancelled {
            guard frame.expiresMs > Times.nowMs, mine || AppModel.shared.chats.contains(where: {
                $0.id == frame.author && $0.storyEligible
            }) else { dismiss(); return }
            do { try await Task.sleep(for: .milliseconds(100)) } catch { return }
            guard phase == .active, !deleting else { continue }
            if tick % 20 == 0, let live = try? await AppModel.shared.core?.stories(),
               !live.contains(where: { $0.author == frame.author && $0.id == frame.id }) {
                guard !Task.isCancelled else { return }
                NotificationCenter.default.post(name: StoryPlaylist.changed, object: nil)
                dismiss(); return
            }
            tick += 1
            guard !Task.isCancelled, phase == .active, !suspended else { continue }
            if !mine && (frame.mime.isEmpty || readyID == frame.id) { opened(frame) }
        }
    }

    /// Says once that a post was opened.
    private func opened(_ frame: StoryFrame) {
        guard let core = AppModel.shared.core, counted.insert(frame.id).inserted else { return }
        Task {
            try? await core.viewStory(author: frame.author, id: frame.id)
            NotificationCenter.default.post(name: StoryPlaylist.changed, object: nil)
        }
    }

    private func delete(_ frame: StoryFrame) {
        deleting = true
        Task {
            defer { deleting = false }
            guard let core = AppModel.shared.core else { return }
            do {
                let missed = try await core.deleteStory(id: frame.id)
                NotificationCenter.default.post(name: StoryPlaylist.changed, object: nil)
                dismiss()
                if missed > 0 { toast("Deleted here. Couldn’t reach \(missed) people.") }
            } catch { toast("Couldn’t delete this story.") }
        }
    }

    private func delivery(_ author: Data, _ mode: UInt8) {
        Task {
            if await AppModel.shared.run({ try await $0.setStoryDelivery(author: author, mode: mode) }) {
                alerts = mode == 1
                NotificationCenter.default.post(name: StoryPlaylist.changed, object: nil)
                if mode == 2 { dismiss(); toast("Stories hidden. Manage them in Profile.") }
            }
        }
    }

    private func move(_ step: Int) {
        guard index + step >= 0 else { return }
        guard frames.indices.contains(index + step) else { dismiss(); return }
        readyID = nil; media = Data(); failed = false; clip = nil; paused = false
        replying.engagement = .none
        index += step
    }
}

/// "Seen by 4" and the likes, under one's own post.
struct StorySummary: View {
    let people: [StoryPerson]

    var body: some View {
        let seen = people.filter(\.seen).count, liked = people.filter(\.liked).count
        let faces = people.prefix(3).compactMap { p in AppModel.shared.chats.first { $0.id == p.peer } }
        HStack(spacing: 8) {
            if !faces.isEmpty {
                HStack(spacing: -10) {
                    ForEach(faces, id: \.id) { c in
                        Avatar(name: c.displayTitle, id: c.id, size: 28, photo: c.avatarPhoto)
                            .overlay(Circle().stroke(.black.opacity(0.45), lineWidth: 2))
                    }
                }
            }
            Text(StorySummary.words(seen: seen, people: people.count)).font(.subheadline.weight(.semibold))
            if liked > 0 {
                HStack(spacing: 3) {
                    Image(systemName: "heart.fill").foregroundStyle(.pink)
                    Text("\(liked)").monospacedDigit()
                }.font(.subheadline.weight(.semibold))
            }
        }
        .padding(.leading, faces.isEmpty ? 14 : 8).padding(.trailing, 14).frame(height: 44)
        .background(.white.opacity(0.14), in: Capsule()).contentShape(Capsule())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(StorySummary.words(seen: seen, people: people.count) + (liked == 0 ? "" : ", \(liked) \(liked == 1 ? "like" : "likes")"))
        .accessibilityHint("Shows who")
    }

    static func words(seen: Int, people: Int) -> String {
        seen > 0 ? "Seen by \(seen)" : people > 0 ? "Activity" : "No views yet"
    }
}

/// Who liked, answered or saw one's own post: one row each.
struct StoryActivity: View {
    let people: [StoryPerson]
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let model = AppModel.shared
        let rows = people.compactMap { p in model.chats.first { $0.id == p.peer && $0.storyEligible }.map { (p, $0) } }
        NavigationStack {
            Group {
                if rows.isEmpty {
                    ContentUnavailableView("Nothing yet", systemImage: "heart",
                                           description: Text("Likes and views show here. Replies come to your chats."))
                } else {
                    List {
                        Section {
                            ForEach(rows, id: \.1.id) { person, chat in
                                HStack(spacing: 12) {
                                    PresenceAvatar(name: chat.displayTitle, id: chat.id, size: 40, photo: chat.avatarPhoto, online: false, group: false)
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(chat.displayTitle).lineLimit(1)
                                        ForEach(person.answers.indices, id: \.self) {
                                            Text(person.answers[$0]).font(.subheadline).foregroundStyle(.secondary)
                                        }
                                    }
                                    Spacer(minLength: 8)
                                    if person.liked {
                                        Image(systemName: "heart.fill").foregroundStyle(.pink).accessibilityLabel("Liked it")
                                    }
                                }.accessibilityElement(children: .combine)
                            }
                        } footer: {
                            Text(model.settings?.readReceipts == true
                                 ? "Views show only for people who share read receipts."
                                 : "Turn on Read receipts in Privacy to also see who viewed it.")
                        }
                    }
                }
            }
            .navigationTitle("Activity").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
    }
}

private struct StoryLayer: Identifiable {
    var id = UUID()
    var text = ""
    var sticker: UIImage?
    var font = 0
    var highlight = false
    var ink = 0
    var alignment = 0
    var x = 0.5
    var y = 0.5
    var zoom = 1.0
    var angle = Angle.zero
}

private struct StoryCanvas: View {
    let palette: Int
    let image: UIImage?
    let layers: [StoryLayer]
    let select: (StoryLayer) -> Void
    let change: (StoryLayer) -> Void

    var body: some View {
        GeometryReader { geo in
            let size = geo.size
            ZStack {
                storyCanvas(palette)
                if let image { Image(uiImage: image).resizable().scaledToFit() }
                ForEach(layers) { item in
                    MovableLayer(item: item, size: size, select: select, change: change)
                }
            }.frame(width: size.width, height: size.height).clipped()
        }
    }
}

// Position against the rotated bounds, including when a word is added near
// an edge. Both the interactive canvas and ImageRenderer use the same layout.
private struct StoryPlacement: Layout {
    let point: CGPoint
    let scale: CGFloat
    let angle: Angle

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        proposal.replacingUnspecifiedDimensions()
    }
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let fit = ProposedViewSize(width: bounds.width * 0.9, height: bounds.height)
        let c = abs(cos(angle.radians)), s = abs(sin(angle.radians))
        for child in subviews {
            let size = child.sizeThatFits(fit)
            let x = min(bounds.width / 2, (size.width * c + size.height * s) * scale / 2 + 2)
            let y = min(bounds.height / 2, (size.height * c + size.width * s) * scale / 2 + 2)
            child.place(at: CGPoint(x: bounds.minX + max(x, min(point.x, bounds.width - x)),
                                    y: bounds.minY + max(y, min(point.y, bounds.height - y))),
                        anchor: .center, proposal: fit)
        }
    }
}

private struct MovableLayer: View {
    let item: StoryLayer
    let size: CGSize
    let select: (StoryLayer) -> Void
    let change: (StoryLayer) -> Void
    private struct Transform {
        var offset = CGSize.zero
        var scale: CGFloat = 1
        var rotation = Angle.zero
    }
    @GestureState private var transform = Transform()

    // Commit one combined value. Independent end callbacks can overwrite
    // the other finger's scale or angle with the layer from gesture start.
    private var manipulate: some Gesture {
        DragGesture(coordinateSpace: .global)
            .simultaneously(with: MagnifyGesture().simultaneously(with: RotateGesture()))
            .updating($transform) { value, state, _ in
                if let drag = value.first { state.offset = drag.translation }
                if let pinch = value.second?.first { state.scale = pinch.magnification }
                if let twist = value.second?.second { state.rotation = twist.rotation }
            }
            .onEnded { value in
                var next = item
                if let drag = value.first {
                    next.x = bound(item.x + drag.translation.width / max(1,size.width))
                    next.y = bound(item.y + drag.translation.height / max(1,size.height))
                }
                if let pinch = value.second?.first { next.zoom = zoom(item.zoom * pinch.magnification) }
                if let twist = value.second?.second { next.angle += twist.rotation }
                change(next)
            }
    }

    private func bound(_ value: Double) -> Double { max(0.06, min(0.94, value)) }
    private func zoom(_ factor: Double) -> Double { max(0.4, min(2.8, factor)) }
    var body: some View {
        let scale = zoom(item.zoom * transform.scale)
        let rotation = item.angle + transform.rotation
        let point = CGPoint(x: item.x * size.width + transform.offset.width,
                            y: item.y * size.height + transform.offset.height)
        StoryPlacement(point: point, scale: scale, angle: rotation) {
        Group {
            if let sticker = item.sticker {
                Image(uiImage: sticker).resizable().scaledToFit().frame(width: size.width * 0.33)
            } else {
                Text(item.text).font(.system(size: size.width * 0.083, weight: .bold, design: storyStyles[item.font]))
                    .foregroundStyle(item.highlight && item.ink == 0 ? Color.black : inks[item.ink])
                    .multilineTextAlignment(storyAlignments[item.alignment]).padding(size.width * 0.018)
                    .background(item.highlight ? (item.ink < 2 ? Color.white : Color.black) : .clear, in: RoundedRectangle(cornerRadius: size.width * 0.028))
                    .shadow(color: .black.opacity(0.5),radius: size.width * 0.01)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .scaleEffect(scale).rotationEffect(rotation)
        .onTapGesture { select(item) }
        .gesture(manipulate)
        .accessibilityLabel(item.sticker == nil ? item.text : "Sticker")
        }
    }
}

private struct StoryPackSheet: View {
    let add: (UIImage) -> Void
    @State private var packs = [PackInfo]()
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        NavigationStack {
            ScrollView {
                if let core = AppModel.shared.core {
                    Text(core.builtinPackName()).font(.headline)
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 68))]) {
                        ForEach(core.builtinStickers(), id: \.self) { emoji in
                            Button {
                                let renderer = ImageRenderer(content: Text(emoji).font(.system(size: 120)).padding(4))
                                renderer.scale = 3
                                if let image = renderer.uiImage { add(image); dismiss() }
                            } label: { Text(emoji).font(.system(size: 48)).frame(width: 68, height: 68) }
                        }
                    }.padding()
                }
                ForEach(packs, id: \.id) { pack in
                    Text(pack.title).font(.headline)
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 72))]) {
                        ForEach(pack.items, id: \.object) { item in
                            let key = ArtKey.pack(pack.id,item.object)
                            Button {
                                Task {
                                    if let art = await StickerArt.shared.artwork(key) {
                                        add(art.still); dismiss()
                                    } else { toast("Sticker unavailable") }
                                }
                            } label: { StickerArtView(key:key,emoji:item.emoji).frame(width:68,height:68) }
                        }
                    }.padding()
                }
            }.navigationTitle("Stickers").toolbar { Button("Done") { dismiss() } }.tint(.white)
        }.task { packs = ((try? await AppModel.shared.core?.packs()) ?? []).filter { $0.kind != .scene && $0.kind != .sounds } }
    }
}

struct StoryStudio: View {
    @State private var model = AppModel.shared
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @State private var text = ""
    @State private var layers = [StoryLayer]()
    @State private var selected: UUID?
    @State private var editing: UUID?
    @State private var draft = ""
    @State private var removed: StoryLayer?
    @State private var visible = false
    @State private var preview: UIImage?
    @Environment(\.accessibilityReduceMotion) private var reduced
    @State private var stickerSheet = false
    @State private var background: UIImage?
    private var still: Bool { mime.isEmpty || mime == "image/jpeg" }
    @State private var palette = 0
    @State private var font = 0
    @State private var recipients = Set<Data>()
    @State private var friends = Set<Data>()
    @State private var policy: UInt8?

    private var shareConfirmation: String {
        let selected = contacts.filter { recipients.contains($0.id) }
        let names = selected.map(\.displayTitle).joined(separator: ", ")
        return "\(responseSummary)\n\n\(names)"
    }

    private var responseSummary: String {
        switch policy {
        case 0: "Likes and replies are off."
        case 1: "Likes only. Replies are off."
        case 2: "Only close friends can reply. Everyone selected can like."
        case 3: "Everyone selected can like and reply."
        default: "Check story privacy in Profile."
        }
    }
    @State private var audience: AudienceDraft?
    private struct AudienceDraft: Identifiable {
        let id = UUID()
        let people: Set<Data>
    }
    private func pickAudience(_ people: Set<Data>) {
        typing = false
        audience = AudienceDraft(people: people)
    }
    @State private var busy = false
    @State private var confirm = false
    @State private var discard = false
    @State private var camera = false
    @State private var music = false
    @State private var crop = StoryCrop()
    @State private var cropping = false
    @State private var original: UIImage?
    @State private var recorder = VoiceRecorder()
    @State private var picks: [PhotosPickerItem] = []
    @State private var bytes = Data()
    @State private var mime = ""
    @State private var problem = ""
    @FocusState private var typing: Bool
    private var contacts: [ChatEntry] {
        model.chats.filter(\.storyEligible)
    }
    private var ready: Bool {
        !busy && !recorder.recording && text.utf8.count <= 1024 &&
        (!layers.isEmpty || !bytes.isEmpty || !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
    }

    var body: some View {
        VStack(spacing: 12) {
            HStack {
                Button { if typing { typing = false } else if !layers.isEmpty || ready || !text.isEmpty || recorder.recording { discard = true } else { dismiss() } } label: {
                    Image(systemName: typing ? "checkmark" : "xmark")
                }.accessibilityLabel(typing ? "Done typing" : "Close")
                Spacer()
                if still && ready && (!layers.isEmpty || background != nil) {
                    Button { if let data = renderedStill() { preview = UIImage(data: data) } } label: {
                        Label("Preview", systemImage: "eye")
                    }.accessibilityLabel("Preview story")
                } else { Text("New story").font(.headline) }
                Spacer()
                Button("Aa") { font = (font + 1) % storyStyles.count }.accessibilityLabel("Change typeface")
            }.buttonStyle(.bordered).buttonBorderShape(.capsule)
            if recorder.recording { recordingControls } else if still && (!layers.isEmpty || background != nil) {
                design.aspectRatio(9.0/16.0,contentMode:.fit)
                    .clipShape(RoundedRectangle(cornerRadius: 16))
                    .overlay(RoundedRectangle(cornerRadius: 16).stroke(.white.opacity(0.24)))
                    .overlay(alignment: .topTrailing) {
                        if background != nil {
                            Button("Remove photo") { bytes = Data(); background = nil; original = nil; mime = "" }
                                .buttonStyle(.borderedProminent).tint(.black.opacity(0.55)).padding(6)
                        }
                    }
            } else if !bytes.isEmpty {
                StoryDisplay(mime: mime, bytes: bytes)
                    .overlay(alignment: .topTrailing) {
                        Button("Remove") { bytes = Data(); mime = "" }.buttonStyle(.borderedProminent).tint(.black.opacity(0.55))
                    }
            } else { Spacer() }
            TextField("", text: $text, prompt: Text(bytes.isEmpty && layers.isEmpty ? "Write something…" : "Add a caption").foregroundColor(.white.opacity(0.75)), axis: .vertical)
                .focused($typing).lineLimit(1...7).multilineTextAlignment(.center)
                .font(.system(size: bytes.isEmpty && layers.isEmpty && text.count < 90 ? 34 : 21, weight: .bold, design: storyStyles[font]))
                .textInputAutocapitalization(.sentences).shadow(radius: 3).tint(.white).padding(.horizontal)
            if still && !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                Button("Place text") {
                    guard layers.count < 12 && text.count <= 160 else { problem = "Use up to 160 characters per layer and 12 layers."; return }
                    let layer = StoryLayer(text:text,font:font)
                    layers.append(layer); selected = layer.id; text = ""; typing = false; problem = ""
                }.buttonStyle(.bordered)
            }
            if bytes.isEmpty && layers.isEmpty { Spacer() }
            if text.utf8.count > 1024 { Text("Shorten your text to 1,024 bytes.").font(.footnote) }
            if !problem.isEmpty { Text(problem).font(.footnote).padding(8).background(.black.opacity(0.4), in: Capsule()) }
            if selected != nil && !typing {
                layerActions.frame(height: 46)
            } else {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 10) {
                    ForEach(colors.indices,id: \.self) { i in
                        Button { withAnimation(reduced ? nil : .easeInOut(duration: 0.22)) { palette = i } } label: {
                            Circle().fill(colors[i]).frame(width: 40,height: 40)
                                .overlay(Circle().stroke(.white.opacity(i == palette ? 1 : 0.35),lineWidth: i == palette ? 3 : 1))
                                .overlay { if i == palette { Image(systemName: "checkmark").bold().shadow(radius: 1) } }
                        }.accessibilityLabel("Color \(i+1)").accessibilityAddTraits(i == palette ? .isSelected : [])
                    }
                }.padding(3)
            }
            }
            if !typing && !recorder.recording { tools }
            if !recorder.recording {
                HStack {
                    Button(recipients.isEmpty ? "Audience" : "\(recipients.count) selected") { pickAudience(recipients) }
                    Button("Close friends", systemImage: "heart") {
                        pickAudience(friends)
                    }
                    Spacer()
                    Button { if recipients.isEmpty || !recipients.isSubset(of: availableIDs) { pickAudience(recipients) } else { confirm = true } } label: {
                        Image(systemName: "arrow.up").bold().foregroundStyle(.black).frame(width: 46,height: 46).background(.white,in:Circle())
                    }.buttonStyle(.plain).disabled(!ready).opacity(ready ? 1 : 0.45).accessibilityLabel("Review story")
                }.font(.subheadline.bold()).buttonStyle(.bordered).buttonBorderShape(.capsule)
            }
        }.padding().foregroundStyle(.white).tint(.white).frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(storyCanvas(palette).ignoresSafeArea()).background(Color.black.ignoresSafeArea())
        .disabled(busy).overlay { if busy { ProgressView().padding().background(.ultraThinMaterial,in: Circle()) } }
        .sheet(isPresented: $stickerSheet) {
            StoryPackSheet { image in
                guard layers.count < 12 else { return }
                let layer = StoryLayer(sticker: image)
                layers.append(layer); selected = layer.id
            }
        }
        .fullScreenCover(isPresented: Binding(get: { preview != nil }, set: { if !$0 { preview = nil } })) {
            ZStack {
                storyCanvas(palette).ignoresSafeArea()
                VStack {
                    Button("Done") { preview = nil }.buttonStyle(.bordered).frame(maxWidth:.infinity,alignment:.trailing)
                    Spacer()
                    if let preview { Image(uiImage:preview).resizable().scaledToFit() }
                    if !text.isEmpty {
                        Text(text).font(.system(size:22, weight:.bold, design:storyStyles[font]))
                            .multilineTextAlignment(.center).minimumScaleFactor(0.35)
                    }
                    Spacer()
                }.padding().foregroundStyle(.white)
            }
        }
        .sheet(item: $audience) { initial in
            StoryAudience(recipients: initial.people, friends: $friends) { chosen in
                recipients = chosen
                problem = ""
            }
        }
        .fullScreenCover(isPresented: $camera) {
            CameraPicker { shot in
                camera = false
                switch shot {
                case .photo(let data): photo([data])
                case .movie(let url): Task { await movie(url) }
                case nil: break
                }
            }.ignoresSafeArea()
        }
        .fullScreenCover(isPresented: $cropping) {
            if let original {
                StoryPhotoEditor(source: original, crop: crop) { edit, image in
                    guard let jpeg = image.jpegData(compressionQuality: 0.92) else { problem = "Can’t apply crop."; return }
                    crop = edit
                    background = image
                    bytes = jpeg
                }
            }
        }
        .fileImporter(isPresented: $music, allowedContentTypes: [.mp3, .mpeg4Audio]) { result in
            if case .success(let url) = result { Task { await song(url) } }
        }
        .task {
            friends = Set((try? await model.core?.closeFriends()) ?? [])
            policy = try? await model.core?.storyPolicy()
        }
        .task(id: picks) { await importPicks() }
        .task(id: recorder.recording) {
            if recorder.recording {
                do { try await Task.sleep(for: .seconds(59)); stopVoice() } catch {}
            }
        }
        .onChange(of: phase) { _, value in if value == .background && recorder.recording { stopVoice() } }
        .privacySensitive()
        .onAppear { visible = true }
        .onDisappear { visible = false; _ = recorder.stop(send: false) }
        .alert("Edit text", isPresented: Binding(get: { editing != nil },set: { _ in })) {
            TextField("Text", text: $draft)
            Button("Done") {
                if let i = layers.firstIndex(where: { $0.id == editing }) { layers[i].text = draft }
                editing = nil
            }.disabled(draft.count > 160 || draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            Button("Cancel", role: .cancel) { editing = nil }
        }
        .alert("Discard this story?",isPresented: $discard) {
            Button("Discard",role: .destructive) { dismiss() }
            Button("Keep editing", role: .cancel) {}
        }
        .alert("Share for 24 hours?", isPresented: $confirm) {
            Button("Cancel", role: .cancel) {}
            Button("Share") { share() }
        } message: {
            Text(verbatim: shareConfirmation)
        }
    }

    @ViewBuilder private var recordingControls: some View {
                Spacer()
                TimelineView(.periodic(from: .now, by: 0.1)) { _ in
                    VStack {
                        Image(systemName: "waveform").font(.largeTitle).scaleEffect(1 + CGFloat(recorder.level))
                        Text(recorder.started, style: .timer).monospacedDigit()
                        Button("Stop recording") { stopVoice() }.buttonStyle(.bordered)
                    }.padding(24)
                }
    }

    private var design: some View {
        StoryCanvas(palette: palette, image: background, layers: layers) { item in
            selected = item.id
        } change: { item in
            if let i = layers.firstIndex(where: { $0.id == item.id }) { layers[i] = item; selected = item.id }
        }
    }

    @ViewBuilder private var layerActions: some View {
        if let i = layers.firstIndex(where: { $0.id == selected }) {
            ScrollView(.horizontal,showsIndicators:false) {
                HStack {
                    Button("Palette") { selected = nil }
                    if layers[i].sticker == nil {
                        Button("Highlight") { layers[i].highlight.toggle() }
                        Button("Font") { layers[i].font = (layers[i].font + 1) % storyStyles.count }
                        Button("Edit") { draft = layers[i].text; editing = layers[i].id }
                        Button("Ink") { layers[i].ink = (layers[i].ink + 1) % inks.count }
                        Button("Align") { layers[i].alignment = (layers[i].alignment + 1) % storyAlignments.count }
                    }
                    Button("Center") { layers[i].x = 0.5; layers[i].y = 0.5; layers[i].angle = .zero; layers[i].zoom = 1 }
                    if i < layers.count - 1 {
                        Button("To front") { let top = layers.remove(at:i); layers.append(top) }
                    }
                    if layers.count < 12 { Button("Duplicate") { duplicate(layers[i]) } }
                    Button("Remove") { removed = layers.remove(at:i); selected = layers.last?.id }
                }
            }.buttonStyle(.bordered).font(.subheadline.bold())
        }
    }

    private func duplicate(_ item: StoryLayer) {
        var copy = item
        copy.id = UUID()
        copy.y += item.y < 0.7 ? 0.12 : -0.12
        layers.append(copy); selected = copy.id
    }

    private var tools: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 18) {
                if let restore = removed, still, layers.count < 12 {
                    Button { layers.append(restore); selected = restore.id; removed = nil } label: { tool("Restore","arrow.uturn.backward") }
                }
                if original != nil { Button { cropping = true } label: { tool("Crop","crop.rotate") } }
                Button { typing = true } label: { tool("Text","textformat") }
                if still && layers.count < 12 { Button { stickerSheet = true } label: { tool("Stickers","face.smiling") } }
                PhotosPicker(selection: $picks, maxSelectionCount: 1, matching: .images) { tool("Photo","photo") }
                PhotosPicker(selection: $picks, maxSelectionCount: 4, selectionBehavior: .ordered, matching: .images) { tool("Layout","rectangle.split.2x2") }
                if layers.isEmpty {
                PhotosPicker(selection: $picks, maxSelectionCount: 1, matching: .videos) { tool("Video","video") }
                Button {
                    Task {
                        await recorder.start()
                        if !visible || phase == .background { _ = recorder.stop(send:false) }
                    }
                } label: { tool("Voice","mic") }
                if bytes.isEmpty { Button { music = true } label: { tool("My music","music.note") } }
                }
                if UIImagePickerController.isSourceTypeAvailable(.camera) { Button { camera = true } label: { tool("Camera","camera") } }
            }.padding(.vertical, 4)
        }.buttonStyle(.plain)
    }

    nonisolated private func tool(_ word:String,_ symbol:String) -> some View {
        VStack {
            Image(systemName: symbol).font(.title3).frame(width: 46,height: 46).background(.white.opacity(0.12),in:Circle()).overlay(Circle().stroke(.white.opacity(0.18)))
            Text(word).font(.caption)
        }
    }

    private var availableIDs: Set<Data> { Set(contacts.map(\.id)) }

    private func renderedStill() -> Data? {
        if layers.isEmpty { return bytes }
        let renderer = ImageRenderer(content: design.frame(width: 360,height: 640))
        renderer.scale = 3
        guard let jpeg = renderer.uiImage?.jpegData(compressionQuality: 0.92) else {
            problem = "Couldn’t render the canvas."; return nil
        }
        return jpeg
    }

    private func share() {
        let ids = Array(recipients)
        guard ready, let core = model.core, (1...64).contains(ids.count), recipients.isSubset(of: Set(contacts.map(\.id))) else {
            problem = "Your audience changed. Review it again."; return
        }
        busy = true
        Task {
            defer { busy = false }
            do {
                guard let payload = renderedStill() else { return }
                let sent = try await core.postStory(peers: ids, text: text, palette: UInt32(palette),font: UInt32(font),mime: layers.isEmpty ? mime : "image/jpeg",bytes: payload)
                if sent > 0 { NotificationCenter.default.post(name: StoryPlaylist.changed, object: nil) }
                if Int(sent) == ids.count { toast("Shared with \(sent) for 24 hours"); dismiss() }
                else if sent > 0 {
                    problem = "Shared with \(sent) of \(ids.count). Sending again may create duplicates."
                    recipients.removeAll()
                }
                else { problem = "Couldn’t share. Check your connection." }
            } catch { problem = "Check your audience and try again." }
        }
    }

    private func stopVoice() {
        guard let (url,_) = recorder.stop(send:true) else {return}
        defer { try? FileManager.default.removeItem(at:url) }
        read(url,"audio/mp4")
    }

    private func read(_ url: URL,_ type:String) {
        guard layers.isEmpty else { problem = "Remove layers before switching to a clip."; return }
        guard let size = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= 16_777_216,
              let data = try? Data(contentsOf:url), !data.isEmpty else {problem = "Choose a clip under 16 MB."; return}
        problem = ""; original = nil; background = nil; bytes = data; mime = type
    }

    private func song(_ url: URL) async {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        busy = true
        defer { busy = false }
        let asset = AVURLAsset(url: url)
        guard let seconds = try? await asset.load(.duration).seconds, seconds > 0, seconds <= 60,
              let session = AVAssetExportSession(asset:asset,presetName:AVAssetExportPresetAppleM4A) else {
            problem = "Choose up to 60 seconds of your own audio."; return
        }
        let out = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString+".m4a")
        defer { try? FileManager.default.removeItem(at:out) }
        session.metadata = []; session.metadataItemFilter = .forSharing()
        session.outputURL = out; session.outputFileType = .m4a
        await withCheckedContinuation { (c:CheckedContinuation<Void,Never>) in session.exportAsynchronously { c.resume() } }
        read(out,"audio/mp4")
    }

    private func movie(_ url: URL) async {
        busy = true
        defer { busy = false; try? FileManager.default.removeItem(at:url) }
        guard let seconds = try? await AVURLAsset(url:url).load(.duration).seconds, seconds > 0, seconds <= 60,
              let clean = await CameraPicker.stripped(url,hd:false) else {problem = "Choose a video up to 60 seconds.";return}
        defer { try? FileManager.default.removeItem(at:clean) }
        guard clean.pathExtension == "mp4" else {problem = "Choose an MP4 video.";return}
        read(clean,"video/mp4")
    }

    private func importPicks() async {
        guard let first = picks.first else {return}
        busy = true
        defer { busy = false; picks = [] }
        if first.supportedContentTypes.contains(where: { $0.conforms(to: .movie) }) {
            if let movie = try? await first.loadTransferable(type:PickedMovie.self) { await self.movie(movie.url) }
            else { problem = "Video unavailable" }
        } else {
            var images = [Data]()
            for pick in picks {
                guard let data = try? await pick.loadTransferable(type:Data.self) else {problem = "Photo unavailable";return}
                images.append(data)
            }
            photo(images)
        }
    }

    private func photo(_ data: [Data]) {
        let images = data.compactMap(storyImage)
        guard !images.isEmpty, images.count == data.count else {problem = "Photo unavailable";return}
        let single = images[0]
        let format = UIGraphicsImageRendererFormat()
        format.scale = 3
        let image = images.count == 1 ? single : UIGraphicsImageRenderer(size:CGSize(width:360,height:640), format: format).image { context in
            for (i,picture) in images.enumerated() {
                let columns = images.count == 2 || (images.count == 3 && i == 2) ? 1 : 2
                let rect = CGRect(x: i % columns * 180,y: (i * 2 / images.count) * 320,width:360/columns,height:320).insetBy(dx:1,dy:1)
                let scale = max(rect.width/picture.size.width,rect.height/picture.size.height)
                let w = picture.size.width*scale, h = picture.size.height*scale
                context.cgContext.saveGState(); context.cgContext.clip(to:rect)
                picture.draw(in:CGRect(x:rect.midX-w/2,y:rect.midY-h/2,width:w,height:h))
                context.cgContext.restoreGState()
            }
        }
        guard let jpeg = image.jpegData(compressionQuality:0.85) else {problem = "Photo unavailable";return}
        guard jpeg.count <= 16_777_216, let display = storyImage(jpeg) else {
            problem = "Choose a photo under 16 MB."
            return
        }
        original = display; crop = StoryCrop(); bytes = jpeg; background = display; mime = "image/jpeg"; problem = ""
    }
}

// Tentative edits live inside the sheet. Cancel and swipe-down discard them.
private struct StoryAudience: View {
    @State var recipients: Set<Data>
    @Binding var friends: Set<Data>
    let commit: (Set<Data>) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var filter = ""
    @State private var selectedOnly = false
    @State private var saved = false
    private var model: AppModel { .shared }
    private var contacts: [ChatEntry] { model.chats.filter(\.storyEligible) }
    private var availableIDs: Set<Data> { Set(contacts.map(\.id)) }

    private func listShortcut(_ title: String, _ symbol: String, _ ids: Set<Data>) -> some View {
        let eligible = ids.intersection(availableIDs)
        let extra = eligible.subtracting(recipients).count
        let fits = recipients.count + extra <= 64
        return Button {
            recipients.formUnion(eligible)
        } label: {
            HStack {
                Label(title, systemImage: symbol)
                Spacer()
                if extra == 0 { Image(systemName: "checkmark") }
                else { Text(fits ? "Add \(extra)" : "\(extra) more · over limit").font(.subheadline) }
            }
        }.disabled(extra == 0 || !fits)
    }

    private var shortcuts: some View {
        Section {
            if !friends.isDisjoint(with: availableIDs) {
                listShortcut("Close friends", "heart.fill", friends)
            }
            let favourites = Set(contacts.filter(\.favourite).map(\.id))
            if !favourites.isEmpty { listShortcut("Favourites", "star.fill", favourites) }
            ForEach(model.settings?.lists ?? [], id: \.self) { name in
                let members = Set(contacts.filter { $0.lists.contains(name) }.map(\.id))
                if !members.isEmpty { listShortcut(name, "folder", members) }
            }
        } header: { Text("Add from chat lists") }
          footer: { Text("Only people in eligible direct chats are included. Overlaps count once. Up to 64 per story.") }
    }

    var body: some View {
        NavigationStack {
            List {
                HStack {
                    Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                    TextField("Search people", text: $filter)
                        .autocorrectionDisabled().textInputAutocapitalization(.never).submitLabel(.search)
                    if !filter.isEmpty {
                        Button { filter = "" } label: { Image(systemName: "xmark.circle.fill") }
                            .buttonStyle(.borderless).accessibilityLabel("Clear search")
                    }
                }
                if !recipients.isSubset(of: availableIDs) {
                    Section {
                        Button("Remove unavailable people") { recipients.formIntersection(availableIDs) }
                    } footer: {
                        Text("Some people are unavailable. Wait for them to return or remove them to continue.")
                    }
                }
                if !recipients.isEmpty || selectedOnly {
                    Section {
                        Toggle("Selected only", isOn: $selectedOnly)
                        Button("Clear selection") { recipients.removeAll(); selectedOnly = false }
                    }
                }
                if !selectedOnly && filter.isEmpty &&
                    (!friends.isDisjoint(with: availableIDs) || contacts.contains(where: { $0.favourite || !$0.lists.isEmpty })) {
                    shortcuts
                }
                Section("Only people you select can see this story") {
                    if contacts.isEmpty { Text("Start a private chat first.") }
                    ForEach(contacts.filter {
                        (!selectedOnly || recipients.contains($0.id)) &&
                        (filter.isEmpty || $0.displayTitle.localizedCaseInsensitiveContains(filter))
                    },id:\.id) { c in
                        Button {
                            if recipients.contains(c.id) { recipients.remove(c.id) }
                            else if recipients.count < 64 { recipients.insert(c.id) }
                        } label: {
                            HStack {
                                PresenceAvatar(name:c.displayTitle,id:c.id,size:40,photo:c.avatarPhoto,online:false,group:false)
                                Text(c.displayTitle)
                                Spacer()
                                Image(systemName: recipients.contains(c.id) ? "checkmark.circle.fill" : "circle")
                            }
                        }
                    }
                }
                if !friends.isEmpty || !recipients.isEmpty {
                    Section {
                        Button(saved ? "Close friends updated" : recipients.isEmpty ? "Clear close friends" : "Save selection as close friends") {
                            let ids = recipients
                            Task {
                                if await model.run({ try await $0.setCloseFriends(peers: Array(ids)) }) {
                                    friends = ids
                                    saved = recipients == ids
                                }
                            }
                        }.disabled(!recipients.isSubset(of: availableIDs))
                    } footer: {
                        Text("Close friends saves these names on this device. People aren’t notified. Changing a chat list won’t change your saved names.")
                    }
                }
            }
                .scrollDismissesKeyboard(.interactively)
                .navigationTitle("Audience · \(recipients.count)")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Done") { commit(recipients); dismiss() }
                            .disabled(!recipients.isSubset(of: availableIDs))
                    }
                }
                .onChange(of: recipients) { _, _ in saved = false }
        }
        .tint(.white)
        .preferredColorScheme(.dark)
    }
}

extension ChatEntry {
    var storyEligible: Bool { !isGroup && !locked && !request && !blocked && kind == .direct }
}
