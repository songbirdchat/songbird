import SwiftUI

/// Emoji, stickers and reactions in motion (SET-12 "Animations"): a sticker that just arrived
/// pops in, a reaction bounces as it's added or its count changes. Off with the setting, and
/// always off with Reduce Motion.
@MainActor
enum Playful {
    static var on: Bool { AppModel.shared.settings?.animations ?? true }
}

extension View {
    /// Pops in once, if `fresh` (it just arrived) and animations are on.
    func popIn(_ fresh: Bool) -> some View { modifier(PopIn(fresh: fresh)) }

    /// A short bounce each time `trigger` changes, if animations are on.
    func bounce<V: Equatable & Sendable>(on trigger: V) -> some View { modifier(Bounce(trigger: trigger)) }
}

private struct PopIn: ViewModifier {
    let fresh: Bool
    @State private var shown = false
    @Environment(\.accessibilityReduceMotion) private var reduce

    func body(content: Content) -> some View {
        let waiting = fresh && !shown && !reduce && Playful.on
        content
            .scaleEffect(waiting ? 0.3 : 1)
            .opacity(waiting ? 0 : 1)
            .onAppear {
                guard waiting else { return }
                withAnimation(.spring(response: 0.42, dampingFraction: 0.55)) { shown = true }
            }
    }
}

private struct Bounce<V: Equatable & Sendable>: ViewModifier {
    let trigger: V
    @Environment(\.accessibilityReduceMotion) private var reduce

    func body(content: Content) -> some View {
        let peak = !reduce && Playful.on ? 1.3 : 1
        content.keyframeAnimator(initialValue: 1.0, trigger: trigger) { view, scale in
            view.scaleEffect(scale)
        } keyframes: { _ in
            CubicKeyframe(peak, duration: 0.12)
            SpringKeyframe(1.0, duration: 0.35, spring: .bouncy)
        }
    }
}
