import SwiftUI
import SongbirdCore

struct GifPlayer: View {
    let data: Data
    var fill = false
    var maxSide = 1024
    var active = true
    var controls = false
    var inline = false
    private struct Source: Equatable {
        let data: Data
        let side: Int
    }
    private struct Playback: Equatable {
        let source: Source
        let running: Bool
        let background: Bool
    }
    @State private var loaded: Source?
    @State private var frames: GifFrames?
    var onReady: () -> Void = {}
    @Environment(\.accessibilityReduceMotion) private var reduced
    @Environment(\.isFocusPreview) private var isFocusPreview
    @Environment(\.scenePhase) private var phase
    @State private var manual: Bool?
    @State private var image: UIImage?
    @State private var animated = false
    @State private var failed = false

    var body: some View {
        let source = Source(data: data, side: maxSide)
        let current = loaded == source
        let playing = (current ? manual : nil) ?? (!reduced && Playful.on)
        let running = active && !isFocusPreview && phase == .active && playing
        Group {
            if current, let image {
                Image(uiImage: image).resizable().aspectRatio(contentMode: fill ? .fill : .fit)
            } else if current && failed {
                Image(systemName: "photo.badge.exclamationmark").accessibilityLabel("GIF unavailable")
            } else {
                ProgressView()
            }
        }
        .overlay {
            if current && inline && animated && !isFocusPreview {
                Color.clear
                    .contentShape(Rectangle())
                    .overlay(alignment: .topLeading) {
                        if !playing {
                            Label("GIF", systemImage: "play.fill").font(.caption.bold())
                                .foregroundStyle(.white).padding(.horizontal, 9).padding(.vertical, 5)
                                .background(.black.opacity(0.7), in: Capsule()).padding(8)
                        }
                    }
                    // The enclosing bubble handles holds. A Button also fires on
                    // release after that simultaneous gesture has opened the menu.
                    .onTapGesture { manual = !playing }
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(playing ? "Pause GIF" : "Play GIF")
                    .accessibilityAddTraits(.isButton)
                    .accessibilityAction { manual = !playing }
            }
        }
        .overlay(alignment: .trailing) {
            if current && controls && animated {
                Button { manual = !playing } label: {
                    Image(systemName: playing ? "pause.fill" : "play.fill")
                        .foregroundStyle(.white).frame(width: 44, height: 44)
                        .background(.black.opacity(0.55), in: Circle())
                }.accessibilityLabel(playing ? "Pause GIF" : "Play GIF").padding(8)
            }
        }
        .task(id: Playback(source: source, running: running, background: phase == .background)) {
            guard !Task.isCancelled else { return }
            if loaded != source {
                loaded = source
                frames = nil
                image = nil
                manual = nil
                failed = false
                animated = false
            }
            guard phase != .background else {
                frames = nil
                return
            }
            if !running && image != nil { return }
            if frames == nil {
                let job = Task.detached { GifFrames(source.data, maxSide: source.side) }
                let result = await withTaskCancellationHandler { await job.value } onCancel: { job.cancel() }
                guard !Task.isCancelled else { return }
                frames = result
            }
            guard let decoder = frames else { failed = true; return }
            var deadline: ContinuousClock.Instant?
            while !Task.isCancelled {
                guard let frame = await decoder.next() else {
                    if !Task.isCancelled { failed = true }
                    return
                }
                // Decode at most one frame ahead. Count decode time towards
                // the displayed frame delay, especially on slower devices.
                if let deadline { try? await Task.sleep(until: deadline, clock: .continuous) }
                guard !Task.isCancelled else { return }
                if image == nil { onReady() }
                image = UIImage(cgImage: frame.image)
                animated = frame.animated
                guard running && frame.animated else { return }
                deadline = .now.advanced(by: .seconds(frame.delay))
            }
        }
        .onDisappear {
            frames = nil
            image = nil
        }
    }
}

// A view cache only. The account's SQLCipher store owns ordering and eviction.
@MainActor @Observable final class GifShelf {
    struct Entry {
        let gif: GifInfo
        let data: Data
    }
    private var recent: [Entry] = []
    private var stars: [Entry] = []
    @ObservationIgnored private var tail: Task<Void, Never>?
    private var recentLoaded = false
    private(set) var ready = false

    func entries(_ tab: String) -> [Entry] { tab == "recent" ? recent : stars }
    func saved(_ id: String) -> Bool { stars.contains { $0.gif.id == id } }
    func load() {
        if !recentLoaded { update(favorites: false) }
        if !ready { update(favorites: true) }
    }
    func clearRecent() { update(favorites: false, id: "") }
    func used(_ entry: Entry) { update(favorites: false, id: entry.gif.id, bytes: entry.data) }
    func toggle(_ entry: Entry) { update(favorites: true, id: entry.gif.id, bytes: entry.data) }

    private func update(favorites: Bool, id: String? = nil, bytes: Data = Data()) {
        let model = AppModel.shared
        guard let owner = model.account?.id, model.gifShelf === self else { return }
        let previous = tail
        tail = Task {
            await previous?.value
            guard model.gifShelf === self, let core = model.core else { return }
            do {
                let remove = favorites && id.map(saved) == true
                let result = try await core.gifShelf(account: owner, favorites: favorites, id: id,
                                                     bytes: remove ? Data() : bytes)
                guard model.gifShelf === self else { return }
                let items = result.compactMap { item -> Entry? in
                    guard let size = GifFrames.dimensions(item.bytes) else { return nil }
                    return Entry(gif: GifInfo(id: item.id, width: UInt32(size.width), height: UInt32(size.height),
                                              still: "", gif: ""), data: item.bytes)
                }
                if favorites { stars = items; ready = true } else { recent = items; recentLoaded = true }
            } catch {
                guard model.gifShelf === self else { return }
                if favorites { ready = false } else { recentLoaded = false }
                toast("Couldn’t update saved GIFs. Reopen GIFs to retry.")
            }
        }
    }
}
