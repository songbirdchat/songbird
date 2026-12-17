import Lottie
import SongbirdCore
import SwiftUI

// A message of only emoji, drawn large without a bubble (D-0347), and a single emoji that
// Google's Animated Noto Emoji has, played with Lottie (D-0348). The animations are in the
// core: nothing is fetched, so no server learns which emoji arrived.

@MainActor
enum BigEmoji {
    private static var counts: [String: Int] = [:]

    /// How many emoji `text` is when it's nothing else, else 0: the core counts, so every app
    /// agrees.
    static func count(_ text: String) -> Int {
        if let n = counts[text] { return n }
        let n = Int(AppModel.shared.core?.onlyEmoji(text: text) ?? 0)
        if counts.count > 500 { counts.removeAll() }
        counts[text] = n
        return n
    }

    /// Large: 1 largest, 2 and 3 a step smaller each; 4 or more stay at text size.
    static func size(_ count: Int) -> CGFloat? {
        let body = Tokens.FontSize.bodyMobile
        switch count {
        case 1: return body * 3
        case 2: return body * 2.4
        case 3: return body * 1.9
        default: return nil
        }
    }
}

/// Parsed animations, kept while memory allows, by emoji.
@MainActor
enum EmojiMotion {
    private final class Box { let animation: LottieAnimation; init(_ a: LottieAnimation) { animation = a } }
    private static let cache: NSCache<NSString, Box> = {
        let c = NSCache<NSString, Box>()
        c.countLimit = 40
        return c
    }()
    /// Messages already played (or seen old), so scrolling back doesn't play them again.
    static var played: Set<Data> = []

    static func has(_ emoji: String) -> Bool { AppModel.shared.core?.hasAnimatedEmoji(text: emoji) ?? false }

    static func animation(_ emoji: String) async -> LottieAnimation? {
        if let box = cache.object(forKey: emoji as NSString) { return box.animation }
        guard let json = AppModel.shared.core?.animatedEmoji(text: emoji) else { return nil }
        let input = Carried(value: json)
        let parsed = await Task.detached(priority: .userInitiated) { () -> Carried<LottieAnimation?> in
            Carried(value: try? LottieAnimation.from(data: input.value))
        }.value.value
        if let parsed { cache.setObject(Box(parsed), forKey: emoji as NSString) }
        return parsed
    }
}

/// An emoji-only message, large and without a bubble.
struct BigEmojiView: View {
    let m: MessageEntry
    let text: String
    let count: Int

    var body: some View {
        if count == 1, EmojiMotion.has(text) {
            AnimatedEmoji(m: m, emoji: text.trimmingCharacters(in: .whitespacesAndNewlines))
        } else {
            Text(text.trimmingCharacters(in: .whitespacesAndNewlines))
                .font(.system(size: BigEmoji.size(count) ?? Tokens.FontSize.bodyMobile))
                .fixedSize()
                .padding(.vertical, 2)
        }
    }
}

/// One emoji that moves: once when it's new on screen (just sent or arrived), again on a tap,
/// resting on its first frame. Still under Reduce Motion or Low Power Mode.
struct AnimatedEmoji: View {
    let m: MessageEntry
    let emoji: String
    @State private var animation: LottieAnimation?
    @State private var playing = false
    @Environment(\.accessibilityReduceMotion) private var reduce

    private static let side: CGFloat = 112
    private var still: Bool { reduce || ProcessInfo.processInfo.isLowPowerModeEnabled }

    var body: some View {
        Group {
            if let animation {
                LottieView(animation: animation)
                    .playbackMode(playing && !still ? .playing(.fromProgress(0, toProgress: 1, loopMode: .playOnce)) : .paused(at: .progress(0)))
                    .animationDidFinish { _ in playing = false }
                    .resizable()
            } else {
                // Until it's ready: the emoji itself, the same size.
                Text(emoji).font(.system(size: BigEmoji.size(1) ?? 48))
            }
        }
        .frame(width: Self.side, height: Self.side)
        .contentShape(Rectangle())
        .onTapGesture {
            guard animation != nil, !still else { return }
            Haptic.light()
            playing = false
            Task { @MainActor in playing = true }
        }
        .accessibilityElement()
        .accessibilityLabel(emoji)
        .accessibilityAddTraits(.isImage)
        .accessibilityAction(named: "Play") { if !still { playing = true } }
        .task(id: emoji) {
            animation = await EmojiMotion.animation(emoji)
            // New on screen (sent or arrived in the last half-minute, not seen before): once.
            let fresh = m.sentMs + 30_000 > Times.nowMs
            if !EmojiMotion.played.contains(m.id) {
                EmojiMotion.played.insert(m.id)
                if fresh, !still { playing = true }
            }
        }
    }
}
