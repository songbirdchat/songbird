import Foundation

/// The core marks the sender's own copy viewed as soon as it sends. That local
/// marker says nothing about whether a recipient opened the attachment.
enum ViewOnceState {
    case sent, opened, available

    init(mine: Bool, opened: Bool) {
        self = mine ? .sent : (opened ? .opened : .available)
    }
}

/// A prepared photo stays out of the thumbnail cache. A temporary movie belongs to
/// this one presentation, including the interval while the store confirms consumption.
final class ViewOnceItem<Image>: Identifiable {
    enum Media {
        case photo(Image)
        case video(URL)
    }

    let media: Media
    private init(_ media: Media) { self.media = media }

    deinit {
        if case .video(let file) = media { try? FileManager.default.removeItem(at: file) }
    }

    /// Check both sides of the suspension. A failed write, a dismissed chat or a
    /// changed account must never present the prepared bytes.
    @MainActor static func open(
        _ media: Media,
        active: () -> Bool,
        consume: () async throws -> Void
    ) async -> ViewOnceItem? {
        let item = ViewOnceItem(media)
        guard active(), !Task.isCancelled else { return nil }
        do {
            try await consume()
            return active() && !Task.isCancelled ? item : nil
        } catch {
            return nil
        }
    }
}
