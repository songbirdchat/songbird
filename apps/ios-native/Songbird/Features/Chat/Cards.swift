import AVFoundation
import AVKit
import MapKit
import SongbirdCore
import SwiftUI

// MARK: - Voice notes

/// The one voice note playing (a new one stops the last).
@MainActor
@Observable
final class VoicePlayer: NSObject, AVAudioPlayerDelegate {
    static let shared = VoicePlayer()
    private(set) var playing: FileRef?
    private(set) var progress: Double = 0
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
        timer = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, let p = self.player, p.duration > 0 else { return }
                self.progress = p.currentTime / p.duration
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
    }

    nonisolated func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully flag: Bool) {
        MainActor.assumeIsolated { stop() }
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
                    Text(Times.duration(UInt64(secs))).font(.caption.monospacedDigit()).foregroundStyle(ink.opacity(0.7))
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
    let closed: Bool
    let ink: Color
    @State private var picked: Set<UInt32> = []
    @Environment(\.sb) private var sb

    var body: some View {
        let total = max(1, options.reduce(0) { $0 + $1.votes })
        let voted = !mineVotes.isEmpty
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 6) {
                Glyph(.poll, size: 14)
                Text(closed ? "Poll closed" : (multiple ? "Select one or more" : "Select one")).sbFont(.caption)
            }
            .foregroundStyle(ink.opacity(0.7))
            Text(question).sbFont(.body, .semibold).foregroundStyle(ink)
            ForEach(Array(options.enumerated()), id: \.offset) { i, option in
                let idx = UInt32(i)
                let mine = mineVotes.contains(idx) || picked.contains(idx)
                Button { vote(idx) } label: {
                    VStack(alignment: .leading, spacing: 4) {
                        HStack {
                            Image(systemName: mine ? (multiple ? "checkmark.square.fill" : "checkmark.circle.fill") : (multiple ? "square" : "circle"))
                                .foregroundStyle(mine ? sb.primary : ink.opacity(0.5))
                            Text(option.text).sbFont(.small).foregroundStyle(ink)
                            Spacer()
                            if voted || closed { Text("\(option.votes)").sbFont(.caption, .semibold).foregroundStyle(ink.opacity(0.8)) }
                        }
                        if voted || closed {
                            GeometryReader { g in
                                Capsule().fill(ink.opacity(0.1))
                                    .overlay(alignment: .leading) {
                                        Capsule().fill(sb.primary).frame(width: g.size.width * CGFloat(option.votes) / CGFloat(total))
                                    }
                            }
                            .frame(height: 5)
                        }
                    }
                }
                .buttonStyle(.plain)
                .disabled(closed)
                .accessibilityLabel("\(option.text), \(option.votes) votes\(mine ? ", your vote" : "")")
            }
            if m.mine && !closed {
                Button("Close poll") {
                    Task { await AppModel.shared.run { [m] in try await $0.closePoll(chat: m.chat, id: m.id) } }
                }
                .sbFont(.small, .semibold)
                .foregroundStyle(sb.primary)
            }
        }
        .frame(minWidth: 220)
    }

    private func vote(_ idx: UInt32) {
        var chosen = Set(mineVotes)
        if multiple {
            if chosen.contains(idx) { chosen.remove(idx) } else { chosen.insert(idx) }
        } else {
            chosen = chosen == [idx] ? [] : [idx]
        }
        picked = chosen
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
            HStack(spacing: 6) {
                rsvp(.going, "Going")
                rsvp(.maybe, "Maybe")
                rsvp(.declined, "Not going")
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

/// A place: its name and coordinates. No map is fetched here, so no map service learns where
/// anyone is (D-0228); "Open in Maps" hands it to the maps app on a tap.
struct LocationCard: View {
    let label: String
    let lat: Double
    let lon: Double
    let ink: Color
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                Glyph(.mapPin, size: 22).foregroundStyle(sb.primary)
                    .frame(width: 44, height: 44)
                    .background(sb.accent, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                VStack(alignment: .leading, spacing: 2) {
                    Text(label.isEmpty ? "Location" : label).sbFont(.body, .semibold).foregroundStyle(ink)
                    Text(String(format: "%.5f, %.5f", lat, lon)).font(.caption.monospacedDigit()).foregroundStyle(ink.opacity(0.7)).textSelection(.enabled)
                }
            }
            Button("Open in Maps") {
                let item = MKMapItem(placemark: MKPlacemark(coordinate: CLLocationCoordinate2D(latitude: lat, longitude: lon)))
                item.name = label.isEmpty ? nil : label
                item.openInMaps()
            }
            .buttonStyle(.sb(.secondary, .small))
        }
        .frame(minWidth: 220)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Location: \(label)")
    }
}

// MARK: - View once

struct ViewOnceCard: View {
    let m: MessageEntry
    let photo: Bool
    let opened: Bool
    let ink: Color
    @State private var showing: UIImage?
    @State private var playing: URL?

    var body: some View {
        Button { Task { await open() } } label: {
            HStack(spacing: 8) {
                ZStack {
                    Circle().strokeBorder(ink.opacity(0.7), lineWidth: 1.5)
                    Text("1").font(.caption2.weight(.bold)).foregroundStyle(ink)
                }
                .frame(width: 22, height: 22)
                Text(opened ? "Opened" : (m.mine ? "Sent" : (photo ? "View once photo" : "View once video")))
                    .sbFont(.small, .medium).foregroundStyle(ink.opacity(opened ? 0.6 : 1))
            }
        }
        .buttonStyle(.plain)
        .disabled(opened || m.mine)
        .accessibilityLabel(opened ? (photo ? "View once photo opened" : "View once video opened") : (photo ? "View once photo, tap to view" : "View once video, tap to view"))
        .fullScreenCover(item: Binding(get: { showing.map { IdentifiedImage(image: $0) } }, set: { showing = $0?.image })) { shown in
            ViewOnceViewer(image: shown.image)
        }
        .fullScreenCover(item: Binding(get: { playing.map { IdentifiedURL(url: $0) } }, set: { playing = $0?.url })) { item in
            VideoPlayer(player: AVPlayer(url: item.url)).ignoresSafeArea()
                .onDisappear { try? FileManager.default.removeItem(at: item.url) }
        }
    }

    private func open() async {
        let ref = FileRef(m)
        if photo {
            guard let image = await MediaCache.shared.image(ref) else { return }
            showing = image
        } else {
            playing = await MediaCache.shared.temporaryFile(ref, name: "once.mp4")
        }
        try? await AppModel.shared.core?.consumeViewOnce(author: m.author, id: m.id)
    }
}

struct IdentifiedImage: Identifiable { let image: UIImage; var id: ObjectIdentifier { ObjectIdentifier(image) } }
struct IdentifiedURL: Identifiable { let url: URL; var id: URL { url } }

/// A view-once photo: shown once, screenshots discouraged by covering it while recording.
struct ViewOnceViewer: View {
    let image: UIImage
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            Image(uiImage: image).resizable().scaledToFit()
        }
        .overlay(alignment: .topLeading) {
            Button { dismiss() } label: { Glyph(.close, size: 22).foregroundStyle(.white).padding(16) }
                .accessibilityLabel("Close")
        }
    }
}

// MARK: - The viewer

/// Photos and videos full screen: swipe between them, pinch to zoom, share or save.
struct MediaViewer: View {
    let refs: [FileRef]
    let start: Int
    let video: Bool
    @State private var index = 0
    @State private var shareURL: URL?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            TabView(selection: $index) {
                ForEach(Array(refs.enumerated()), id: \.offset) { i, ref in
                    Group {
                        if video { VideoPage(ref: ref) } else { ZoomableImage(ref: ref) }
                    }
                    .tag(i)
                }
            }
            .tabViewStyle(.page(indexDisplayMode: refs.count > 1 ? .automatic : .never))
        }
        .overlay(alignment: .top) {
            HStack {
                Button { dismiss() } label: { Glyph(.close, size: 22).foregroundStyle(.white).frame(width: 44, height: 44) }
                    .accessibilityLabel("Close")
                Spacer()
                Button {
                    Task { shareURL = await MediaCache.shared.temporaryFile(refs[index], name: video ? "video.mp4" : "photo.jpg") }
                } label: { Glyph(.share, size: 22).foregroundStyle(.white).frame(width: 44, height: 44) }
                    .accessibilityLabel("Share")
            }
            .padding(.horizontal, 8)
        }
        .onAppear { index = start }
        .sheet(item: Binding(get: { shareURL.map { IdentifiedURL(url: $0) } }, set: { shareURL = $0?.url })) { item in
            ActivitySheet(items: [item.url])
        }
    }
}

private struct ZoomableImage: View {
    let ref: FileRef
    @State private var image: UIImage?
    @State private var scale: CGFloat = 1
    @GestureState private var pinch: CGFloat = 1

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().scaledToFit()
                    .scaleEffect(scale * pinch)
                    .gesture(MagnifyGesture().updating($pinch) { v, s, _ in s = v.magnification }.onEnded { v in scale = min(4, max(1, scale * v.magnification)) })
                    .onTapGesture(count: 2) { withAnimation { scale = scale > 1 ? 1 : 2.5 } }
                    .accessibilityLabel("Photo")
            } else {
                ProgressView().tint(.white)
            }
        }
        .task { image = await MediaCache.shared.image(ref) }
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
