import AVFoundation
import AVKit
import Photos
import SongbirdCore
import SwiftUI

// MARK: - Voice notes

/// The one voice note playing (a new one stops the last); when it ends, the next message, if
/// it's a voice note too, plays on.
@MainActor
@Observable
final class VoicePlayer: NSObject, AVAudioPlayerDelegate {
    static let shared = VoicePlayer()
    private(set) var playing: FileRef?
    private(set) var progress: Double = 0
    /// Seconds left of the one playing.
    private(set) var left: Double = 0
    var speed: Float = 1
    @ObservationIgnored private var player: AVAudioPlayer?
    @ObservationIgnored private var timer: Timer?

    func toggle(_ ref: FileRef) async {
        if playing == ref {
            stop()
            return
        }
        stop()
        if ref.removed { toast("This voice message was deleted from this device to free space."); return }
        guard let data = await MediaCache.shared.bytes(ref) else { toast("Couldn't play the voice message."); return }
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .spokenAudio)
        try? AVAudioSession.sharedInstance().setActive(true)
        guard let p = try? AVAudioPlayer(data: data) else { toast("Couldn't play the voice message."); return }
        p.enableRate = true
        p.rate = speed
        p.delegate = self
        p.play()
        player = p
        playing = ref
        progress = 0
        left = p.duration
        timer = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, let p = self.player, p.duration > 0 else { return }
                self.progress = p.currentTime / p.duration
                self.left = max(0, p.duration - p.currentTime)
            }
        }
        Task { try? await AppModel.shared.core?.markPlayed(author: ref.author, id: ref.id) }
    }

    func cycleSpeed() {
        speed = speed >= 2 ? 1 : (speed == 1 ? 1.5 : 2)
        player?.rate = speed
    }

    func stop() {
        player?.stop()
        player = nil
        timer?.invalidate()
        timer = nil
        playing = nil
        progress = 0
        left = 0
    }

    nonisolated func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully flag: Bool) {
        MainActor.assumeIsolated {
            let finished = playing
            stop()
            if flag, let finished, let next = next(after: finished) {
                Task { await toggle(next) }
            }
        }
    }

    /// The voice note right after `ref` in the open conversation, if the next message is one.
    private func next(after ref: FileRef) -> FileRef? {
        let list = AppModel.shared.conversation.messages
        guard let i = list.firstIndex(where: { $0.id == ref.id && $0.author == ref.author }), i + 1 < list.count else { return nil }
        let n = list[i + 1]
        guard case .voice = n.body, !n.removed else { return nil }
        return FileRef(n)
    }
}

/// A voice note: play and pause, the bars (filled as it plays), its length and speed.
struct VoiceNote: View {
    let ref: FileRef
    let secs: UInt32
    let played: Bool
    let waveform: Data
    let mine: Bool
    let ink: Color
    @Environment(\.sb) private var sb

    var body: some View {
        let player = VoicePlayer.shared
        let isPlaying = player.playing == ref
        HStack(spacing: 10) {
            Button { Task { await player.toggle(ref) } } label: {
                Image(systemName: isPlaying ? "pause.fill" : "play.fill")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(mine ? sb.onPrimary : sb.onPrimary)
                    .frame(width: 38, height: 38)
                    .background(sb.primary, in: Circle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isPlaying ? "Pause voice message" : "Play voice message")
            VStack(alignment: .leading, spacing: 4) {
                Bars(samples: waveform, progress: isPlaying ? player.progress : 0, ink: ink)
                    .frame(height: 24)
                HStack(spacing: 6) {
                    // While it plays, the time left; else its length.
                    Text(Times.duration(isPlaying ? UInt64(player.left.rounded(.up)) : UInt64(secs)))
                        .font(.caption.monospacedDigit()).foregroundStyle(ink.opacity(0.7))
                        .accessibilityLabel(isPlaying ? "\(Times.duration(UInt64(player.left.rounded(.up)))) left" : Times.duration(UInt64(secs)))
                    if let upload = UploadProgress.of(ref.id) {
                        Text(upload.paused ? "Paused" : "Sending, \(upload.percent)%")
                            .font(.caption.monospacedDigit()).foregroundStyle(ink.opacity(0.7))
                    }
                    if !played && !mine {
                        Circle().fill(sb.primary).frame(width: 6, height: 6).accessibilityLabel("Not played yet")
                    }
                }
            }
            if isPlaying {
                Button { player.cycleSpeed() } label: {
                    Text(player.speed == 1 ? "1×" : player.speed == 1.5 ? "1.5×" : "2×")
                        .font(.caption.weight(.semibold)).foregroundStyle(ink)
                        .padding(.horizontal, 6).frame(height: 22)
                        .background(ink.opacity(0.1), in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Playback speed")
            }
        }
        .frame(minWidth: 200)
    }
}

/// A voice note's bars: its loudness over time as the sender measured it. A note sent without
/// one shows even, low bars rather than invented shapes.
struct Bars: View {
    let samples: Data
    let progress: Double
    let ink: Color

    var body: some View {
        Canvas { ctx, size in
            let n = 28
            let gap: CGFloat = 2
            let w = (size.width - gap * CGFloat(n - 1)) / CGFloat(n)
            var x: CGFloat = 0
            let bytes = Array(samples)
            for i in 0..<n {
                let level: CGFloat = bytes.isEmpty ? 0.15 : max(0.08, CGFloat(bytes[i * bytes.count / n]) / 255)
                let h = max(3, size.height * level)
                let rect = CGRect(x: x, y: (size.height - h) / 2, width: w, height: h)
                let done = Double(i) / Double(n) < progress
                ctx.fill(Path(roundedRect: rect, cornerRadius: w / 2), with: .color(ink.opacity(done ? 0.95 : 0.35)))
                x += w + gap
            }
        }
        .accessibilityHidden(true)
    }
}

// MARK: - Polls

struct PollCard: View {
    let m: MessageEntry
    let question: String
    let options: [PollChoice]
    let mineVotes: [UInt32]
    let multiple: Bool
    let correctOption: UInt32?
    let closed: Bool
    let ink: Color
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduced
    @State private var confirmClose = false

    private var leftGroup: Bool { AppModel.shared.chat(m.chat)?.leftGroup == true }
    private var quiz: Bool { correctOption != nil }
    private var reveal: Bool { closed || !mineVotes.isEmpty }
    private var status: String {
        if closed { return "Final results" }
        if leftGroup { return "Read-only" }
        if let key = correctOption, reveal { return mineVotes.contains(key) ? "Correct!" : "Try again" }
        return multiple ? "Choose one or more" : "Choose one"
    }

    var body: some View {
        let total = options.reduce(UInt64(0)) { $0 + UInt64($1.votes) }
        let title = quiz ? "Quiz" : "Poll"
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 6) {
                Image(systemName: quiz ? "questionmark.circle.fill" : "chart.bar.fill")
                Text(title).sbFont(.small, .semibold)
                Spacer(minLength: 4)
                Text(status).sbFont(.caption).multilineTextAlignment(.trailing)
            }.foregroundStyle(ink.opacity(0.82))
            Text(question).sbFont(.body, .semibold).foregroundStyle(ink).fixedSize(horizontal: false, vertical: true)
            ForEach(Array(options.enumerated()), id: \.offset) { i, option in
                choice(option, UInt32(i), total)
            }
            HStack {
                Text(total == 0 ? "No votes yet" : "\(total) \(total == 1 ? "vote" : "votes")")
                    .sbFont(.caption).foregroundStyle(ink.opacity(0.75))
                Spacer(minLength: 4)
                if m.mine && !closed && !leftGroup {
                    Button(quiz ? "Close quiz" : "Close poll") { confirmClose = true }
                        .sbFont(.small, .semibold).foregroundStyle(ink)
                        .confirmationDialog("End voting?", isPresented: $confirmClose, titleVisibility: .visible) {
                            Button(quiz ? "Close quiz" : "Close poll", role: .destructive) {
                                Task { await AppModel.shared.run { [m] in try await $0.closePoll(chat: m.chat, id: m.id) } }
                            }
                        } message: { Text("Results will be final.") }
                }
            }
        }
        .animation(reduced || !Playful.on ? nil : .easeInOut(duration: 0.26), value: options.map(\.votes))
    }

    private func choice(_ option: PollChoice, _ idx: UInt32, _ total: UInt64) -> some View {
        let mine = mineVotes.contains(idx)
        let correct = reveal && correctOption == idx
        let wrong = quiz && mine && !correct
        let mark = wrong ? "xmark.circle.fill" : (mine || correct ? (multiple ? "checkmark.square.fill" : "checkmark.circle.fill") : (multiple ? "square" : "circle"))
        let share = Double(option.votes) / Double(max(1, total))
        return Button { vote(idx) } label: {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 8) {
                    Image(systemName: mark).foregroundStyle(ink.opacity(mine || correct ? 1 : 0.5))
                    Text(option.text).sbFont(.small, mine || correct ? .semibold : .regular)
                        .multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 0)
                    if reveal {
                        Text(multiple ? "\(option.votes)" : "\(Int((share * 100).rounded()))%")
                            .sbFont(.caption, .semibold).monospacedDigit().fixedSize()
                    }
                }
                if reveal && !option.voters.isEmpty {
                    HStack(spacing: 6) {
                        HStack(spacing: -4) {
                            ForEach(option.voters, id: \.self) { who in
                                let model = AppModel.shared
                                Avatar(name: model.name(of: who), id: who, size: 18, photo: model.photo(of: who))
                            }
                        }
                        if Int(option.votes) > option.voters.count {
                            Text("+\(Int(option.votes) - option.voters.count)").sbFont(.caption)
                        }
                    }
                }
                if reveal {
                    GeometryReader { g in
                        Capsule().fill(ink.opacity(0.1))
                            .overlay(alignment: .leading) {
                                Capsule().fill(ink.opacity(mine || correct ? 0.86 : 0.42)).frame(width: g.size.width * share)
                            }
                    }.frame(height: 4)
                }
            }
            .foregroundStyle(ink)
            .padding(.horizontal, 10).padding(.vertical, 9).frame(minHeight: 44)
            .background(ink.opacity(correct || (mine && !quiz) ? 0.13 : 0.055), in: RoundedRectangle(cornerRadius: 12))
            .overlay { RoundedRectangle(cornerRadius: 12).stroke(ink.opacity(correct || (mine && !quiz) ? 0.4 : 0), lineWidth: 1) }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(closed || leftGroup)
        .accessibilityLabel(option.text + (reveal ? ", \(option.votes) votes" : "") + (mine ? ", your vote" : "") + (correct ? ", correct answer" : (wrong ? ", incorrect" : "")))
    }

    private func vote(_ idx: UInt32) {
        var chosen = Set(mineVotes)
        if multiple {
            if chosen.contains(idx) { chosen.remove(idx) } else { chosen.insert(idx) }
        } else {
            chosen = chosen == [idx] ? [] : [idx]
        }
        let list = chosen.sorted()
        Task { await AppModel.shared.run { [m] in try await $0.vote(chat: m.chat, author: m.author, id: m.id, options: list) } }
    }
}

// MARK: - Events

struct EventCard: View {
    let m: MessageEntry
    let title: String
    let description: String
    let startMs: UInt64
    let endMs: UInt64
    let place: String
    let going: UInt32
    let maybe: UInt32
    let declined: UInt32
    let answer: Rsvp?
    let ink: Color
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Glyph(.calendar, size: 14)
                Text("Event").sbFont(.caption)
            }
            .foregroundStyle(ink.opacity(0.7))
            Text(title).sbFont(.body, .semibold).foregroundStyle(ink)
            Text(when).sbFont(.small).foregroundStyle(ink)
            if !place.isEmpty {
                HStack(spacing: 4) { Glyph(.mapPin, size: 13); Text(place) }.sbFont(.small).foregroundStyle(ink.opacity(0.8))
            }
            if !description.isEmpty { Text(description).sbFont(.small).foregroundStyle(ink.opacity(0.8)) }
            Text("\(going) going · \(maybe) maybe · \(declined) not going").sbFont(.caption).foregroundStyle(ink.opacity(0.7))
            if AppModel.shared.chat(m.chat)?.leftGroup != true {
                HStack(spacing: 6) {
                    rsvp(.going, "Going")
                    rsvp(.maybe, "Maybe")
                    rsvp(.declined, "Not going")
                }
            }
        }
        .frame(minWidth: 230)
    }

    private var when: String {
        let start = Times.date(startMs)
        let f = Date.FormatStyle(date: .abbreviated, time: .shortened)
        if endMs > startMs {
            return "\(start.formatted(f)) – \(Times.date(endMs).formatted(date: .omitted, time: .shortened))"
        }
        return start.formatted(f)
    }

    private func rsvp(_ value: Rsvp, _ label: String) -> some View {
        let chosen = answer == value
        return Button {
            Task { await AppModel.shared.run { [m] in try await $0.rsvp(chat: m.chat, author: m.author, id: m.id, answer: value) } }
        } label: {
            Text(label).sbFont(.caption, .semibold)
                .foregroundStyle(chosen ? sb.onPrimary : ink)
                .padding(.horizontal, 10).frame(height: 28)
                .background(chosen ? sb.primary : ink.opacity(0.1), in: Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

// MARK: - Contacts and places

struct ContactCard: View {
    let name: String
    let account: Data?
    let username: String
    let ink: Color
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                Avatar(name: name, id: account ?? Data(username.utf8), size: 40)
                VStack(alignment: .leading, spacing: 2) {
                    Text(name).sbFont(.body, .semibold).foregroundStyle(ink)
                    if !username.isEmpty { Text(handle(username)).sbFont(.small).foregroundStyle(ink.opacity(0.7)) }
                }
            }
            HStack(spacing: 8) {
                Button("Message") {
                    if let account { Nav.shared.push(.chat(account)) } else { toast("They're not on Songbird yet") }
                }
                .buttonStyle(.sb(.secondary, .small))
                if !username.isEmpty && !AppModel.shared.contacts.contains(where: { $0.username == username }) {
                    Button("Save to contacts") {
                        AppModel.shared.now { _ = try $0.saveContact(contact: Contact(id: "", name: name, username: username, notes: "", groups: [])) }
                        toast("Saved")
                    }
                    .buttonStyle(.sb(.ghost, .small))
                }
            }
        }
        .frame(minWidth: 220)
    }
}

/// A place: a still map of it at zoom 15 from Songbird's own map server, its
/// pin at the centre, then its name. A tap opens the map full screen; "Open in Maps" hands the
/// place to the maps app only when the person chooses it.
struct LocationCard: View {
    let label: String
    /// A found place's street and town (empty: none).
    var address = ""
    let lat: Double
    let lon: Double
    let ink: Color
    /// The message, whose author's photo marks the place; nil: a plain pin.
    var by: MessageEntry?
    @State private var open = false
    @Environment(\.sb) private var sb

    private var name: String { label.isEmpty ? "Location" : label }

    private var person: MapMark.Kind? {
        guard let by else { return nil }
        let model = AppModel.shared
        let shown = by.mine ? (model.profile.name.isEmpty ? "You" : model.profile.name) : model.name(of: by.author)
        return .person(name: shown, account: by.author, photo: model.photo(of: by.author), ended: false)
    }
    private var coordinates: String { String(format: "%.5f, %.5f", lat, lon) }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button { open = true } label: {
                StillMap(place: GeoPoint(lat: lat, lon: lon), person: person)
                    .frame(width: 240, height: 140)
                    .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
            }
            .buttonStyle(PressDim())
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Map of \(name)")
            .accessibilityAddTraits(.isImage)
            .accessibilityHint("Opens the map")
            VStack(alignment: .leading, spacing: 2) {
                Text(name).sbFont(.small, .medium).foregroundStyle(ink)
                if !address.isEmpty {
                    Text(address).sbFont(.caption).foregroundStyle(ink.opacity(0.7))
                } else if label != coordinates {
                    Text(coordinates).font(.caption.monospacedDigit()).foregroundStyle(ink.opacity(0.7)).textSelection(.enabled)
                }
            }
            OpenInMapsButton(place: GeoPoint(lat: lat, lon: lon), label: label, size: .small)
        }
        .frame(width: 240, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Location: \(name)")
        .fullScreenCover(isPresented: $open) {
            PlaceMap(label: label, place: GeoPoint(lat: lat, lon: lon), person: person)
        }
    }
}

// MARK: - View once

struct ViewOnceCard: View {
    let m: MessageEntry
    let photo: Bool
    let opened: Bool
    let ink: Color
    private var state: ViewOnceState { ViewOnceState(mine: m.mine, opened: opened) }
    private var kind: String { photo ? "View once photo" : "View once video" }
    private var title: String {
        switch state {
        case .available: kind
        case .sent: "Sent"
        case .opened: "Opened"
        }
    }

    @State private var item: ViewOnceItem<UIImage>?
    @State private var opening: Task<Void, Never>?
    @Environment(\.scenePhase) private var phase

    private var label: some View {
        HStack(spacing: 8) {
            ZStack {
                Circle().strokeBorder(ink.opacity(0.7), lineWidth: 1.5)
                Text("1").font(.caption2.weight(.bold)).foregroundStyle(ink)
            }
            .frame(width: 22, height: 22)
            Text(title).sbFont(.small, .medium).foregroundStyle(ink)
        }
    }

    var body: some View {
        // Keep the presentation host alive when consumption changes the label.
        ZStack {
            if state == .available {
                Button {
                    guard opening == nil, state == .available else { return }
                    opening = Task {
                        defer { opening = nil }
                        await open()
                    }
                } label: { label }
                .buttonStyle(.plain)
                .disabled(opening != nil)
                .accessibilityLabel("\(kind), tap to view")
            } else {
                label.accessibilityElement(children: .ignore)
                    .accessibilityLabel("\(kind) \(title.lowercased())")
            }
        }
        .onDisappear { opening?.cancel() }
        .onChange(of: phase) { _, phase in
            if phase != .active { opening?.cancel(); item = nil }
        }
        .fullScreenCover(item: $item) { media in
            ViewOnceViewer(item: media)
        }
    }

    private func open() async {
        guard let core = AppModel.shared.core else { toast("Songbird is still starting."); return }
        let ref = FileRef(m)
        let media: ViewOnceItem<UIImage>.Media
        if photo, let data = await MediaCache.shared.bytes(ref),
           let image = await Task.detached(operation: { UIImage(data: data)?.preparingForDisplay() }).value {
            media = .photo(image)
        } else if !photo, let file = await MediaCache.shared.temporaryFile(ref, name: "once-\(UUID().uuidString).mp4") {
            media = .video(file)
        } else {
            if !Task.isCancelled { toast("Can't load this media. Try again.") }
            return
        }
        item = await ViewOnceItem.open(media, active: {
            AppModel.shared.core === core && UIApplication.shared.applicationState == .active
        }) {
            try await core.consumeViewOnce(author: ref.author, id: ref.id)
        }
        if item == nil, !Task.isCancelled { toast("Can't open this view-once message.") }
    }
}

struct IdentifiedImage: Identifiable { let image: UIImage; var id: ObjectIdentifier { ObjectIdentifier(image) } }
struct IdentifiedURL: Identifiable { let url: URL; var id: URL { url } }

private struct ViewOnceViewer: View {
    let item: ViewOnceItem<UIImage>
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            if phase == .active {
                switch item.media {
                case .photo(let image):
                    Image(uiImage: image).resizable().scaledToFit()
                case .video(let file):
                    VideoPlayer(player: AVPlayer(url: file)).ignoresSafeArea()
                }
            }
        }
        .overlay(alignment: .topLeading) {
            Button { dismiss() } label: { Glyph(.close, size: 22).foregroundStyle(.white).padding(16) }
                .accessibilityLabel("Close")
        }
        .privacySensitive()
    }
}

// MARK: - The viewer

/// One photo or video in the viewer, with its message when known.
struct ViewerItem: Identifiable {
    let ref: FileRef
    let video: Bool
    var m: MessageEntry?
    var id: FileRef { ref }
}

/// Photos and videos full screen on a dark surface: swipe through the chat's photos and
/// videos, pinch to zoom 1–4×; who sent it, when, "N of M" and the caption; Reply, Forward,
/// Star, Save to Photos (off in locked and disappearing chats, saying why) and Delete for me.
struct MediaViewer: View {
    @State private var items: [ViewerItem]
    @State private var index: Int
    /// Opened from a message: it then moves through all its chat's photos and videos.
    private let browse: Bool
    @State private var shareURL: URL?
    @State private var forwarding: MessageEntry?
    @State private var revision: MediaRevision?
    @State private var deleting: ViewerItem?
    /// A photo being made into a sticker, with its chat.
    @State private var making: MakerSeed?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.messageActions) private var actions

    init(refs: [FileRef], start: Int, video: Bool) {
        _items = State(initialValue: refs.map { ViewerItem(ref: $0, video: video, m: nil) })
        _index = State(initialValue: start)
        browse = false
    }

    /// Opened at `messages[start]` (one photo, or an album's), then through the whole chat.
    init(messages: [MessageEntry], start: Int) {
        _items = State(initialValue: messages.map { ViewerItem(ref: FileRef($0), video: $0.isVideo, m: $0) })
        _index = State(initialValue: start)
        browse = true
    }

    private var current: ViewerItem? { items.indices.contains(index) ? items[index] : nil }

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            TabView(selection: $index) {
                ForEach(Array(items.enumerated()), id: \.element.id) { i, item in
                    Group {
                        if item.video { VideoPage(ref: item.ref) } else { ZoomableImage(ref: item.ref, active: index == i) }
                    }
                    .tag(i)
                }
            }
            .tabViewStyle(.page(indexDisplayMode: .never))
        }
        .overlay(alignment: .top) { header }
        .overlay(alignment: .bottom) {
            if let item = current, let m = item.m { actionBar(item, m) }
        }
        .environment(\.colorScheme, .dark)
        .task { await loadChat() }
        .sheet(item: Binding(get: { shareURL.map { IdentifiedURL(url: $0) } }, set: { shareURL = $0?.url })) { item in
            ActivitySheet(items: [item.url])
        }
        .sheet(item: Binding(get: { forwarding.map { IdentifiedMessage(m: $0) } }, set: { forwarding = $0?.m })) { item in
            ForwardPicker(messages: [item.m]) { forwarding = nil }
        }
        .sheet(item: $revision) { request in
            MediaRevisionSheet(request: request) { updated in
                if let i = items.firstIndex(where: { $0.ref == FileRef(updated) }) { items[i].m = updated }
            }
        }
        .fullScreenCover(item: $making) { seed in
            StickerMaker(target: MakerTarget(chat: seed.chat, draft: nil), start: .picture(seed.data)) { _ in making = nil }
        }
        .confirmationDialog(deleting?.video == true ? "Delete this video?" : "Delete this photo?", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible) {
            Button("Delete for me", role: .destructive) { if let d = deleting { delete(d) } }
        } message: {
            Text("It's removed from this device. Others in the chat still have it.")
        }
    }

    private var header: some View {
        HStack(spacing: 4) {
            Button { dismiss() } label: { Glyph(.close, size: 22).foregroundStyle(.white).frame(width: 44, height: 44) }
                .accessibilityLabel("Close")
            VStack(alignment: .leading, spacing: 1) {
                if let m = current?.m {
                    Text(m.mine ? "You" : AppModel.shared.name(of: m.author)).sbFont(.body, .semibold).lineLimit(1)
                    Text("\(Times.day(m.sentMs)), \(Times.clock(m.sentMs))\(items.count > 1 ? " · \(index + 1) of \(items.count)" : "")")
                        .sbFont(.caption).opacity(0.8).monospacedDigit()
                } else if items.count > 1 {
                    Text("\(index + 1) of \(items.count)").sbFont(.body, .semibold).monospacedDigit()
                }
            }
            .foregroundStyle(.white)
            .accessibilityElement(children: .combine)
            Spacer()
            if let m = current?.m, m.mayRevise(.caption) || m.mayRevise(.copy) {
                Menu {
                    MediaEditActions(m: m) { revision = MediaRevision(message: m, mode: $0) }
                } label: { Glyph(.edit, size: 22).foregroundStyle(.white).frame(width: 44, height: 44) }
                .accessibilityLabel("Edit media")
            }
            if let item = current {
                Button {
                    Task { shareURL = await MediaCache.shared.temporaryFile(item.ref, name: item.video ? "video.mp4" : item.ref.gif ? "animation.gif" : "photo.jpg") }
                } label: { Glyph(.share, size: 22).foregroundStyle(.white).frame(width: 44, height: 44) }
                    .accessibilityLabel("Share")
                    .disabled(Self.saveBlocked(item.m) != nil)
            }
        }
        .padding(.horizontal, 8)
        .padding(.bottom, 12)
        .background(LinearGradient(colors: [.black.opacity(0.6), .clear], startPoint: .top, endPoint: .bottom).ignoresSafeArea())
    }

    private func actionBar(_ item: ViewerItem, _ m: MessageEntry) -> some View {
        let blocked = Self.saveBlocked(m)
        return VStack(spacing: 10) {
            if !m.copyText.isEmpty {
                Text(m.copyText).sbFont(.small).foregroundStyle(.white).lineLimit(4)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack(spacing: 0) {
                if let actions {
                    barAction(.reply, "Reply") {
                        dismiss()
                        actions(.reply, [m])
                    }
                }
                barAction(.forward, "Forward") { forwarding = m }
                barAction(.star, m.starred ? "Unstar" : "Star") { star(m) }
                barAction(.download, "Save") { Self.save(item) }
                    .disabled(blocked != nil)
                    .opacity(blocked != nil ? 0.4 : 1)
                if !item.video {
                    barAction(.sticker, "Sticker") { makeSticker(item, m) }
                }
                barAction(.trash, "Delete") { deleting = item }
            }
            if let blocked {
                Text(blocked).sbFont(.caption).foregroundStyle(.white.opacity(0.75)).multilineTextAlignment(.center)
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 24)
        .padding(.bottom, 8)
        .background(LinearGradient(colors: [.clear, .black.opacity(0.7)], startPoint: .top, endPoint: .bottom).ignoresSafeArea())
    }

    private func barAction(_ icon: Icon, _ title: String, run: @escaping () -> Void) -> some View {
        Button(action: run) {
            VStack(spacing: 4) {
                Glyph(icon, size: 22)
                Text(title).sbFont(.caption)
            }
            .foregroundStyle(.white)
            .frame(maxWidth: .infinity, minHeight: 48)
            .contentShape(Rectangle())
        }
        .buttonStyle(PressDim())
    }

    /// Why this chat's media can't leave Songbird, if it can't (the NSH app's words).
    /// The chat's photos and videos, oldest first, so a swipe goes on past the one opened.
    private func loadChat() async {
        guard browse, let m = current?.m, let core = AppModel.shared.core else { return }
        var all: [MessageEntry] = []
        var before: UInt64?
        for _ in 0 ..< 10 {
            let page = (try? await core.messages(chat: m.chat, beforeMs: before, limit: 200)) ?? []
            all = page + all
            guard page.count == 200, let first = page.first else { break }
            before = first.sentMs
        }
        let media = all.filter { $0.isVisual && !$0.removed }
        guard let at = media.firstIndex(where: { $0.id == m.id && $0.author == m.author }) else { return }
        var t = Transaction()
        t.disablesAnimations = true
        withTransaction(t) {
            items = media.map { ViewerItem(ref: FileRef($0), video: $0.isVideo, m: $0) }
            index = at
        }
    }

    /// Opens the sticker maker on this photo; the sticker can go back to its chat.
    private func makeSticker(_ item: ViewerItem, _ m: MessageEntry) {
        Task {
            guard let data = await MediaCache.shared.bytes(item.ref) else { toast("Couldn't download the photo. Try again."); return }
            making = MakerSeed(chat: m.chat, data: data)
        }
    }

    private func star(_ m: MessageEntry) {
        AppModel.shared.now { try $0.setStarred(chat: m.chat, author: m.author, id: m.id, starred: !m.starred) }
        if let i = items.firstIndex(where: { $0.ref.id == m.id }) { items[i].m?.starred.toggle() }
        toast(m.starred ? "Unstarred" : "Starred")
    }

    private func delete(_ item: ViewerItem) {
        deleting = nil
        guard let m = item.m else { return }
        Task {
            guard await AppModel.shared.run({ try await $0.deleteForMe(author: m.author, id: m.id) }) else { return }
            items.removeAll { $0.ref == item.ref }
            if items.isEmpty { dismiss() } else { index = min(index, items.count - 1) }
        }
    }
}

/// A photo handed to the sticker maker.
struct MakerSeed: Identifiable {
    let id = UUID()
    let chat: Data
    let data: Data
}

private struct ZoomableImage: View {
    let ref: FileRef
    let active: Bool
    @State private var gifData: Data?
    @State private var failed = false
    @State private var image: UIImage?
    @State private var scale: CGFloat = 1
    @GestureState private var pinch: CGFloat = 1

    var body: some View {
        Group {
            if failed {
                Text("Couldn’t open this image").foregroundStyle(.white)
            } else if image != nil || gifData != nil {
                Group {
                    if let gifData {
                        GifPlayer(data: gifData, active: active, controls: true)
                    } else if let image {
                        Image(uiImage: image).resizable().scaledToFit()
                    }
                }
                    .scaleEffect(scale * pinch)
                    .gesture(MagnifyGesture().updating($pinch) { v, s, _ in s = v.magnification }.onEnded { v in scale = min(4, max(1, scale * v.magnification)) })
                    .onTapGesture(count: 2) { withAnimation { scale = scale > 1 ? 1 : 2.5 } }
                    .accessibilityLabel("Photo")
            } else {
                ProgressView().tint(.white)
            }
        }
        .task(id: ref) {
            guard !ref.removed else { failed = true; return }
            if ref.gif { gifData = await MediaCache.shared.bytes(ref) }
            else { image = await MediaCache.shared.image(ref) }
            failed = image == nil && gifData == nil
        }
    }
}

private struct VideoPage: View {
    let ref: FileRef
    @State private var player: AVPlayer?

    var body: some View {
        Group {
            if let player { VideoPlayer(player: player) } else { ProgressView().tint(.white) }
        }
        .task {
            if let url = await MediaCache.shared.temporaryFile(ref, name: "video.mp4") {
                try? AVAudioSession.sharedInstance().setCategory(.playback)
                player = AVPlayer(url: url)
                player?.play()
            }
        }
        .onDisappear { player?.pause() }
    }
}

/// The system share sheet.
struct ActivitySheet: UIViewControllerRepresentable {
    let items: [Any]
    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: items, applicationActivities: nil)
    }
    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}

@MainActor extension MediaViewer {
    static func saveBlocked(_ m: MessageEntry?) -> String? {
        guard let m, let chat = AppModel.shared.chat(m.chat) else { return nil }
        if chat.locked { return "Saving is off in locked chats, so their media stays inside Songbird." }
        if chat.timerSecs > 0 { return "Saving is off while disappearing messages are on in this chat." }
        return nil
    }

    static func save(_ item: ViewerItem) {
        Task {
            if let reason = saveBlocked(item.m) { toast(reason); return }
            guard await PhotoLibrary.allowAdding() else {
                toast("Songbird isn't allowed to add to Photos.", action: "Settings") {
                    if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                }
                return
            }
            guard let data = await MediaCache.shared.bytes(item.ref) else { toast(item.video ? "Couldn't download the video. Try again." : "Couldn't download the photo. Try again."); return }
            if let reason = saveBlocked(item.m) { toast(reason); return }
            do {
                if item.video {
                    let quickTime = Data(data.dropFirst(8).prefix(4)) == Data("qt  ".utf8)
                    guard let url = await MediaCache.shared.temporaryFile(item.ref, name: quickTime ? "video.mov" : "video.mp4") else { throw CocoaError(.fileWriteUnknown) }
                    defer { try? FileManager.default.removeItem(at: url) }
                    try await PHPhotoLibrary.shared().performChanges {
                        PHAssetCreationRequest.forAsset().addResource(with: .video, fileURL: url, options: nil)
                    }
                } else {
                    try await PHPhotoLibrary.shared().performChanges {
                        PHAssetCreationRequest.forAsset().addResource(with: .photo, data: data, options: nil)
                    }
                }
                toast("Saved to Photos")
            } catch {
                toast("Couldn't save to Photos.")
            }
        }
    }
}
