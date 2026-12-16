import ImageIO
import SongbirdCore
import SwiftUI
import UIKit
import UniformTypeIdentifiers

// What every sticker screen shares (D-0328): the core's limits, sticker identities, the
// artwork cache, pack links, haptics and the small views drawn everywhere a sticker shows.

/// The core's limits, checked before it is asked (it checks them again).
enum StickerLimits {
    static let perPack = 60
    static let emoji = 3
    static let titleBytes = 128
    static let descriptionBytes = 256
    static let favorites = 200
    static let drafts = 50
    /// A picture the maker or a pack takes: 20 MiB, 8192 px a side.
    static let pictureBytes = 20 * 1024 * 1024
    static let pictureSide = 8192
}

/// Sixteen zero bytes: "no pack", "no picture".
let noId = Data(count: 16)

extension StickerRef {
    /// A pack's sticker (or a built-in one, `pack` nil).
    static func inPack(_ pack: Data?, _ object: UInt32) -> StickerRef {
        StickerRef(pack: pack ?? noId, object: object, art: noId)
    }

    /// Its pack, if it has one.
    var packId: Data? { pack == noId ? nil : pack }

    /// A key for caches and identity in lists.
    var key: String { "\(pack.hex).\(object).\(art.hex)" }
}

extension SavedSticker {
    var builtin: Bool { origin == .builtin }
    /// What VoiceOver reads: its description, else its emoji.
    var spoken: String { description.isEmpty ? "Sticker \(emoji)" : description }
}

extension PackInfo {
    /// The item its cover is, else its first.
    var coverItem: PackItem? { items.first { $0.object == cover } ?? items.first }
    var stickers: Bool { kind == .stickers }
}

extension PackItem {
    var spoken: String { description.isEmpty ? "Sticker \(emoji)" : description }
    /// Its emoji for a pack being made: one to three, else the default.
    var draftEmoji: [String] {
        let all = (allEmoji.isEmpty ? [emoji] : allEmoji).filter { !$0.isEmpty }
        return all.isEmpty ? ["🙂"] : Array(all.prefix(StickerLimits.emoji))
    }
}

extension DraftPack {
    var shared: Bool { publishedLink != nil }
    var full: Bool { stickers.count >= limit }
}

/// What a pack sheet opens.
enum PackSource: Hashable {
    /// A pack link (`https://songbird.chat/pack#…` or `songbird://pack#…`).
    case link(String)
    /// The pack a message's sticker comes from.
    case message(author: Data, id: Data)
    /// A pack added on this device.
    case added(Data)
}

/// Sticker pack links (D-0328).
enum PackLink {
    static let prefixes = ["https://songbird.chat/pack#", "songbird://pack#"]

    static func matches(_ text: String) -> Bool {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return prefixes.contains { t.lowercased().hasPrefix($0) } && t.count > 30
    }
}

/// Where a sticker goes into a pack being made from.
enum StickerSource: Hashable {
    /// A message's sticker (art or no pack).
    case message(author: Data, id: Data)
    /// A favorite or a recent one.
    case saved(StickerRef)
    /// An added pack's sticker.
    case packItem(pack: Data, object: UInt32, emoji: [String], description: String)
    /// A picture made in the maker, with what it stands for.
    case picture(Data, emoji: [String], description: String)
    /// A sticker the maker made (D-0329): its WebP, still or animated, and its checked sound.
    case made(Data, sound: Data?, emoji: [String], description: String)
}

// MARK: - Haptics

/// The few haptics the sticker screens play (selection on a tab, light on send, success on add
/// or share, warning before a destructive step).
@MainActor
enum Haptic {
    static func selection() { UISelectionFeedbackGenerator().selectionChanged() }
    static func light() { UIImpactFeedbackGenerator(style: .light).impactOccurred() }
    static func success() { UINotificationFeedbackGenerator().notificationOccurred(.success) }
    static func warning() { UINotificationFeedbackGenerator().notificationOccurred(.warning) }
}

// MARK: - Artwork

/// Which artwork a view asks for.
enum ArtKey: Hashable, Sendable {
    /// A pack's sticker, opened in a sheet or added.
    case pack(Data, UInt32)
    /// A favorite or recent one.
    case saved(StickerRef)
    /// A sticker in a pack being made.
    case draft(Data, Data)
    /// A sticker in a message (its file 0).
    case message(author: Data, id: Data)

    var cacheKey: String {
        switch self {
        case .pack(let p, let o): "p\(p.hex).\(o)"
        case .saved(let r): "s\(r.key)"
        case .draft(let d, let s): "d\(d.hex).\(s.hex)"
        case .message(let a, let i): "m\(a.hex).\(i.hex)"
        }
    }
}

/// A sticker's artwork as it's shown: its first frame, and for an animated one (D-0329) the
/// checked file it plays from. Kept in memory only.
final class Artwork: @unchecked Sendable {
    let still: UIImage
    /// The animated WebP, when the core found it animated; nil for a still sticker.
    let animated: Data?
    let durationMs: UInt32

    init(still: UIImage, animated: Data? = nil, durationMs: UInt32 = 0) {
        self.still = still
        self.animated = animated
        self.durationMs = durationMs
    }

    /// Reads artwork bytes: the core checks it first (D-0329: a file it refuses is never handed
    /// to a decoder, its emoji shows instead), then its first frame is decoded on the device.
    nonisolated static func read(_ data: Data, core: SongbirdCore) -> Artwork? {
        let animation: StickerAnimation?
        do {
            animation = try core.stickerAnimation(webp: data)
        } catch {
            // A PNG or JPEG (a keyboard picture sent as a sticker) is still and safe to show;
            // anything else the core refused stays unopened.
            guard StickerPicture.isPlainStill(data) else { return nil }
            animation = nil
        }
        guard let first = StickerPicture.firstFrame(data) else { return nil }
        let still = UIImage(cgImage: first).preparingForDisplay() ?? UIImage(cgImage: first)
        if let animation, animation.frames > 1 {
            return Artwork(still: still, animated: data, durationMs: animation.durationMs)
        }
        return Artwork(still: still)
    }
}

/// Sticker artwork, fetched from the core once and kept while the app runs (checked and
/// decoded off the main thread). Nothing is written anywhere: the core keeps the files,
/// encrypted.
@MainActor
@Observable
final class StickerArt {
    static let shared = StickerArt()
    @ObservationIgnored private let cache = NSCache<NSString, Artwork>()
    @ObservationIgnored private var loading: [String: Task<Artwork?, Never>] = [:]
    /// Bumped as artwork arrives, so views asking again redraw.
    private(set) var version = 0

    init() {
        cache.countLimit = 600
        // About 96 MB of decoded first frames and animated files.
        cache.totalCostLimit = 96 * 1024 * 1024
    }

    func cached(_ key: ArtKey) -> Artwork? { cache.object(forKey: key.cacheKey as NSString) }

    func artwork(_ key: ArtKey) async -> Artwork? {
        let k = key.cacheKey
        if let a = cache.object(forKey: k as NSString) { return a }
        if let t = loading[k] { return await t.value }
        guard let core = AppModel.shared.core else { return nil }
        let t = Task<Artwork?, Never> {
            let data: Data? = switch key {
            case .pack(let p, let o): try? await core.previewItem(pack: p, object: o)
            case .saved(let r): try? await core.savedStickerArt(sticker: r)
            case .draft(let d, let s): try? await core.draftStickerArt(draft: d, sticker: s)
            case .message(let a, let i): try? await core.file(author: a, id: i, idx: 0)
            }
            guard let data else { return nil }
            return await Task.detached(priority: .userInitiated) { Artwork.read(data, core: core) }.value
        }
        loading[k] = t
        let art = await t.value
        loading[k] = nil
        if let art { keep(art, for: key) }
        return art
    }

    /// Puts artwork the screen already has (a sticker just made) in the cache.
    func keep(_ art: Artwork, for key: ArtKey) {
        let cost = Int(art.still.size.width * art.still.size.height * art.still.scale * art.still.scale * 4) + (art.animated?.count ?? 0)
        cache.setObject(art, forKey: key.cacheKey as NSString, cost: cost)
        version &+= 1
    }

    func forget(_ key: ArtKey) { cache.removeObject(forKey: key.cacheKey as NSString) }
}

/// A sticker as it's drawn everywhere (D-0328, D-0329): tray, bubbles, pack sheet, peek, cards,
/// drafts and the maker. Aspect-fit with no bubble: a quiet shimmer while it comes, its emoji if
/// it can't. An animated one plays about three loops, then rests on its first frame; `replay`
/// changing plays it again. Reduce Motion and Low Power Mode keep it on its first frame, and it
/// stops when it leaves the screen. A small speaker marks a sticker with a sound.
struct StickerArtView: View {
    let key: ArtKey?
    let emoji: String
    var emojiScale: CGFloat = 0.62
    /// Artwork the screen already has (the maker's result).
    var ready: Artwork?
    /// Marks it as having a sound (the badge; playing is the caller's, on a tap).
    var sound = false
    /// Changed by the caller to play an animated sticker again (a tap).
    var replay = 0
    @State private var art: Artwork?
    @State private var failed = false
    @Environment(\.accessibilityReduceMotion) private var reduce

    var body: some View {
        GeometryReader { g in
            let side = min(g.size.width, g.size.height)
            ZStack {
                if let a = ready ?? art {
                    if let file = a.animated, !reduce {
                        AnimatedArt(still: a.still, file: file, replay: replay)
                            .frame(width: g.size.width, height: g.size.height)
                            .transition(.opacity)
                    } else {
                        Image(uiImage: a.still).resizable().interpolation(.high).scaledToFit()
                            .transition(.opacity)
                    }
                } else if key == nil || failed {
                    Text(emoji.isEmpty ? "🙂" : emoji)
                        .font(.system(size: max(12, side * emojiScale)))
                        .minimumScaleFactor(0.5)
                } else {
                    Shimmer(corner: side * 0.22)
                }
            }
            .frame(width: g.size.width, height: g.size.height)
            .overlay(alignment: .bottomTrailing) {
                if sound { SoundBadge(side: side) }
            }
        }
        .animation(.easeOut(duration: 0.18), value: art != nil)
        .task(id: key) {
            guard let key, ready == nil else { return }
            if let c = StickerArt.shared.cached(key) { art = c; return }
            art = nil
            failed = false
            // A sticker can arrive before its sender's upload ends, so a failed fetch is
            // tried again a few times (1, 2, 4, 8 s) while it's on screen; the emoji shows
            // meanwhile.
            for attempt in 0..<5 {
                let got = await StickerArt.shared.artwork(key)
                if Task.isCancelled { return }
                if let got { art = got; failed = false; return }
                failed = true
                guard attempt < 4 else { return }
                try? await Task.sleep(for: .seconds(1 << attempt))
                if Task.isCancelled { return }
            }
        }
    }
}

/// The small speaker on a sticker that has a sound (D-0329).
struct SoundBadge: View {
    let side: CGFloat
    @Environment(\.sb) private var sb

    var body: some View {
        let d = min(28, max(16, side * 0.2))
        Glyph(.volume, size: d * 0.56)
            .foregroundStyle(sb.fg)
            .frame(width: d, height: d)
            .background(.regularMaterial, in: Circle())
            .overlay(Circle().strokeBorder(sb.border, lineWidth: 0.5))
            .accessibilityLabel("Has sound")
    }
}

/// An animated sticker playing: ImageIO decodes its frames as they're due (never all at
/// once), about three loops, then it rests on the first frame. It stops when it leaves the
/// screen, and under Low Power Mode it doesn't start.
private struct AnimatedArt: UIViewRepresentable {
    let still: UIImage
    let file: Data
    let replay: Int

    static let loops = 3

    func makeUIView(context: Context) -> UIImageView {
        let v = UIImageView(image: still)
        v.contentMode = .scaleAspectFit
        v.setContentHuggingPriority(.defaultLow, for: .horizontal)
        v.setContentHuggingPriority(.defaultLow, for: .vertical)
        v.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        v.setContentCompressionResistancePriority(.defaultLow, for: .vertical)
        v.isAccessibilityElement = false
        context.coordinator.play(in: v, file: file, still: still)
        context.coordinator.played = replay
        return v
    }

    func updateUIView(_ v: UIImageView, context: Context) {
        let c = context.coordinator
        if c.file != file || c.played != replay {
            c.played = replay
            c.play(in: v, file: file, still: still)
        }
    }

    static func dismantleUIView(_ v: UIImageView, coordinator: Coordinator) { coordinator.stop() }

    func makeCoordinator() -> Coordinator { Coordinator() }

    @MainActor
    final class Coordinator {
        var played = 0
        private(set) var file: Data?
        /// The running animation's stop flag: ImageIO reads it after each frame.
        private var running: StopFlag?

        final class StopFlag: @unchecked Sendable { var stop = false }

        func play(in view: UIImageView, file: Data, still: UIImage) {
            stop()
            self.file = file
            view.image = still
            guard !ProcessInfo.processInfo.isLowPowerModeEnabled else { return }
            let flag = StopFlag()
            running = flag
            var loops = 0
            var last = -1
            let status = CGAnimateImageDataWithBlock(file as CFData, nil) { [weak view] index, image, stop in
                if flag.stop { stop.pointee = true; return }
                if index < last { loops += 1 }
                last = index
                if loops >= AnimatedArt.loops {
                    stop.pointee = true
                    flag.stop = true
                    view?.image = still
                    return
                }
                view?.image = UIImage(cgImage: image)
            }
            if status != noErr { running = nil }
        }

        func stop() {
            running?.stop = true
            running = nil
        }
    }
}

/// The skeleton that stands where content is coming (never a spinner): a soft fill whose
/// sheen passes once a second, still under Reduce Motion.
struct Shimmer: View {
    var corner: CGFloat = 12
    @State private var phase: CGFloat = -1
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    var body: some View {
        RoundedRectangle(cornerRadius: corner, style: .continuous)
            .fill(sb.muted)
            .overlay {
                if !reduce {
                    GeometryReader { g in
                        LinearGradient(colors: [.clear, sb.card.opacity(0.55), .clear], startPoint: .leading, endPoint: .trailing)
                            .frame(width: g.size.width * 0.6)
                            .offset(x: phase * g.size.width * 1.3)
                    }
                    .clipShape(RoundedRectangle(cornerRadius: corner, style: .continuous))
                }
            }
            .onAppear {
                guard !reduce else { return }
                withAnimation(.linear(duration: 1.1).repeatForever(autoreverses: false)) { phase = 1.2 }
            }
            .accessibilityHidden(true)
    }
}

/// A transparent picture's backdrop in editors: a soft checkerboard.
struct Checkerboard: View {
    var cell: CGFloat = 10
    @Environment(\.sb) private var sb

    var body: some View {
        Canvas { ctx, size in
            let cols = Int(size.width / cell) + 1
            let rows = Int(size.height / cell) + 1
            for r in 0 ..< rows {
                for c in 0 ..< cols where (r + c) % 2 == 0 {
                    ctx.fill(Path(CGRect(x: CGFloat(c) * cell, y: CGFloat(r) * cell, width: cell, height: cell)), with: .color(sb.fg.opacity(0.06)))
                }
            }
        }
        .accessibilityHidden(true)
    }
}

// MARK: - Pictures

/// Reading a picture the person chose, on the device only, with every size bounded first.
enum StickerPicture {
    /// The picture at `data` decoded upright, at most `maxSide` pixels a side, with nothing of
    /// its file kept (no place, no date, no device). Nil past 20 MiB or 8192 px, or unreadable.
    static func decode(_ data: Data, maxSide: CGFloat = 2048) -> UIImage? {
        guard data.count <= StickerLimits.pictureBytes,
              let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary),
              let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] else { return nil }
        let w = (props[kCGImagePropertyPixelWidth] as? NSNumber)?.intValue ?? 0
        let h = (props[kCGImagePropertyPixelHeight] as? NSNumber)?.intValue ?? 0
        guard w > 0, h > 0, w <= StickerLimits.pictureSide, h <= StickerLimits.pictureSide else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: Int(min(maxSide, CGFloat(max(w, h)))),
        ]
        guard let cg = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
        return UIImage(cgImage: cg)
    }

    /// Why a picture can't be used, in the words a screen shows; nil when it can.
    static func problem(_ data: Data) -> String? {
        if data.count > StickerLimits.pictureBytes { return "That picture is too big. Choose one under 20 MB." }
        return decode(data, maxSide: 64) == nil ? "That picture couldn't be read, or is larger than 8192 pixels a side." : nil
    }

    /// A PNG or JPEG by its first bytes (formats that are never animated here).
    nonisolated static func isPlainStill(_ data: Data) -> Bool {
        let png: [UInt8] = [0x89, 0x50, 0x4E, 0x47]
        let jpeg: [UInt8] = [0xFF, 0xD8, 0xFF]
        return data.starts(with: png) || data.starts(with: jpeg)
    }

    /// The first frame of a sticker's file (an animated one's too), as stored.
    nonisolated static func firstFrame(_ data: Data) -> CGImage? {
        guard let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary) else { return nil }
        return CGImageSourceCreateImageAtIndex(source, 0, [kCGImageSourceShouldCacheImmediately: true] as CFDictionary)
    }

    /// A PNG of `image` (it keeps transparency), for the core.
    static func png(_ image: UIImage) -> Data? {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = false
        let size = CGSize(width: image.size.width * image.scale, height: image.size.height * image.scale)
        return UIGraphicsImageRenderer(size: size, format: format).pngData { _ in image.draw(in: CGRect(origin: .zero, size: size)) }
    }
}

// MARK: - Recently used emoji

/// The emoji the person gave their stickers lately (this device only), first in the maker's
/// and the editor's emoji row.
enum StickerEmojiHistory {
    private static let key = "stickers.recentEmoji"

    static var recent: [String] { UserDefaults.standard.stringArray(forKey: key) ?? [] }

    static func used(_ emoji: [String]) {
        var all = recent
        for e in emoji.reversed() {
            all.removeAll { $0 == e }
            all.insert(e, at: 0)
        }
        UserDefaults.standard.set(Array(all.prefix(24)), forKey: key)
    }

    /// The row's emoji: the ones used lately, then the shelf's, then a few to start with.
    @MainActor static func suggestions() -> [String] {
        let shelf = AppModel.shared.shelf
        var out: [String] = []
        for e in recent + (shelf.favorites + shelf.recent).map(\.emoji) + ["🙂", "😂", "❤️", "👍", "😍", "😢", "😮", "🎉", "🔥", "🙏", "😎", "🥳"] where !e.isEmpty && !out.contains(e) {
            out.append(e)
        }
        return Array(out.prefix(16))
    }
}

extension String {
    /// Bytes in UTF-8, as the core counts its limits.
    var bytes: Int { utf8.count }

    /// Cut to at most `limit` UTF-8 bytes, on a character's edge.
    func clipped(bytes limit: Int) -> String {
        guard utf8.count > limit else { return self }
        var out = ""
        for c in self {
            if out.utf8.count + String(c).utf8.count > limit { break }
            out.append(c)
        }
        return out
    }
}

/// A value shown in a `.sheet(item:)`.
struct Sheeted<T: Hashable>: Identifiable, Hashable {
    let value: T
    var id: T { value }
}

extension Optional where Wrapped: Hashable {
    /// For `.sheet(item: $value.sheeted)`: shown while set, cleared when dismissed.
    var sheeted: Sheeted<Wrapped>? {
        get { map { Sheeted(value: $0) } }
        set { self = newValue?.value }
    }
}
