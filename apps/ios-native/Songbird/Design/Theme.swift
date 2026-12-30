import SongbirdCore
import SwiftUI
import UIKit

/// The look in use: today's palette (theme.json) for the appearance and contrast the
/// person chose, with Apple's radii. Every screen reads colours from here, never
/// raw values.
struct SBTheme: Sendable, Equatable {
    let p: Palette
    let r: Radii
    let dark: Bool
    let highContrast: Bool
    var tint = 0

    static func make(dark: Bool, highContrast: Bool) -> SBTheme {
        SBTheme(
            p: Tokens.palette(.apple, dark: dark, highContrast: highContrast),
            r: Tokens.radii(.apple),
            dark: dark,
            highContrast: highContrast
        )
    }

    // The roles screens use most, as SwiftUI colours.
    var bg: Color { p.background.color }
    var fg: Color { p.foreground.color }
    var card: Color { p.card.color }
    var muted: Color { p.muted.color }
    var mutedFg: Color { p.mutedForeground.color }
    var primary: Color {
        guard !highContrast, Tokens.tints.indices.contains(tint - 1) else { return p.primary.color }
        let choice = Tokens.tints[tint - 1]
        return (dark ? choice.night : choice.day).color
    }
    var onPrimary: Color {
        guard !highContrast, Tokens.tints.indices.contains(tint - 1) else { return p.primaryForeground.color }
        return dark ? .black : .white
    }
    var secondary: Color { p.secondary.color }
    var onSecondary: Color { p.secondaryForeground.color }
    var accent: Color { p.accent.color }
    var onAccent: Color { p.accentForeground.color }
    var destructive: Color { p.destructive.color }
    var onDestructive: Color { p.destructiveForeground.color }
    var border: Color { p.border.color }
    var input: Color { p.input.color }
    var ring: Color { p.ring.color }
    var link: Color { p.link.color }
    var success: Color { p.success.color }
    var warning: Color { p.warning.color }
    var online: Color { p.online.color }
    var chatBg: Color { p.chatBg.color }
    var raised: Color { p.raised.color }
    var control: Color { p.control.color }
    var canvas: Color { p.canvas.color }
    var capsule: Color { p.capsule.color }
    var capsuleBorder: Color { p.capsuleBorder.color }
    var overlay: Color { p.overlay.color }
    var highlight: Color { p.highlight.color }
    var mention: Color { p.mention.color }

    /// One of the eight avatar hues for an id (16 bytes): its first eight bytes as a big-endian
    /// number, modulo 8. The same id has the same hue on every native platform.
    func avatar(_ id: Data) -> Color { avatarHue(Self.seed(id)) }

    func avatarHue(_ seed: Int) -> Color {
        let hues = [p.avatar1, p.avatar2, p.avatar3, p.avatar4, p.avatar5, p.avatar6, p.avatar7, p.avatar8]
        return hues[((seed % 8) + 8) % 8].color
    }

    static func seed(_ id: Data) -> Int {
        var n: UInt64 = 0
        for byte in id.prefix(8) { n = (n << 8) | UInt64(byte) }
        return Int(n % 8)
    }

    /// A chat theme's colours in this appearance; 0 is the default (the palette's own).
    func chatTheme(_ index: Int) -> (canvas: Color, bubble: Color, onBubble: Color, soft: Color)? {
        guard index > 0, index < Tokens.chatThemes.count else { return nil }
        let t = Tokens.chatThemes[index]
        return dark
            ? (t.canvasDark.color, t.bubbleDark.color, t.onBubbleDark.color, t.softDark.color)
            : (t.canvasLight.color, t.bubbleLight.color, t.onBubbleLight.color, t.softLight.color)
    }
}

private struct SBThemeKey: EnvironmentKey {
    static let defaultValue = SBTheme.make(dark: false, highContrast: false)
}

extension EnvironmentValues {
    var sb: SBTheme {
        get { self[SBThemeKey.self] }
        set { self[SBThemeKey.self] = newValue }
    }
}

/// Puts the theme for the person's choice (System, Light, Dark, High contrast) into the
/// environment. High contrast follows the system's appearance and also turns on with the
/// system's own Increase Contrast.
struct ThemeRoot: ViewModifier {
    let choice: Theme
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        let dark = scheme == .dark
        let hc = choice == .highContrast || contrast == .increased
        var theme = SBTheme.make(dark: dark, highContrast: hc)
        theme.tint = Int(AppModel.shared.settings?.appTint ?? 0)
        return content.environment(\.sb, theme).tint(theme.primary)
    }
}

extension View {
    /// A screen that is always dark, like a story: its sheets and alerts are too. The
    /// accent is white, the one that reads on every story colour.
    func darkStage() -> some View {
        tint(.white).modifier(ThemeRoot(choice: AppModel.shared.settings?.theme ?? .system))
            .environment(\.colorScheme, .dark)
            .preferredColorScheme(.dark)
    }
}

extension Theme {
    /// The colour scheme the app asks of the system; `nil` follows it.
    var scheme: ColorScheme? {
        switch self {
        case .light: .light
        case .dark: .dark
        case .system, .highContrast: nil
        }
    }
}

// MARK: - Type

/// The type scale, on phones, scaled with the device's text size.
enum SBText {
    /// `preview`: the chat list's preview line, a step under body (NSH's 14pt on phones).
    case caption, small, preview, body, title, heading, display, largeTitle

    var size: CGFloat {
        switch self {
        case .caption: Tokens.FontSize.caption
        case .small: Tokens.FontSize.small
        case .preview: Tokens.FontSize.bodyDesktop
        case .body: Tokens.FontSize.bodyMobile
        case .title: Tokens.FontSize.title
        case .heading: Tokens.FontSize.heading
        case .display: Tokens.FontSize.display
        case .largeTitle: 34
        }
    }

    var style: Font.TextStyle {
        switch self {
        case .caption: .caption
        case .small: .footnote
        case .preview: .subheadline
        case .body: .body
        case .title: .headline
        case .heading: .title3
        case .display: .title
        case .largeTitle: .largeTitle
        }
    }
}

private struct SBFontModifier: ViewModifier {
    let text: SBText
    let weight: Font.Weight
    let design: Font.Design
    @ScaledMetric private var scaled: CGFloat

    init(text: SBText, weight: Font.Weight, design: Font.Design) {
        self.text = text
        self.weight = weight
        self.design = design
        _scaled = ScaledMetric(wrappedValue: text.size, relativeTo: text.style)
    }

    func body(content: Content) -> some View {
        content.font(.system(size: scaled, weight: weight, design: design))
    }
}

extension View {
    /// Songbird's type at `text`'s size, following the device's text size.
    func sbFont(_ text: SBText, _ weight: Font.Weight = .regular, design: Font.Design = .default) -> some View {
        modifier(SBFontModifier(text: text, weight: weight, design: design))
    }
}

// MARK: - Motion

enum SBMotion {
    /// Today's settle curve at `ms`; none with Reduce Motion.
    static func settle(_ ms: Double = Tokens.Motion.base, reduce: Bool) -> Animation? {
        guard !reduce else { return nil }
        let c = Tokens.Motion.settle
        return .timingCurve(c.0, c.1, c.2, c.3, duration: ms / 1000)
    }
}

extension View {
    /// Animates `value`'s changes with the settle curve, or not at all with Reduce Motion.
    func sbAnimation<V: Equatable>(_ value: V, _ ms: Double = Tokens.Motion.base) -> some View {
        modifier(SBAnimate(value: value, ms: ms))
    }
}

private struct SBAnimate<V: Equatable>: ViewModifier {
    let value: V
    let ms: Double
    @Environment(\.accessibilityReduceMotion) private var reduce

    func body(content: Content) -> some View {
        content.animation(SBMotion.settle(ms, reduce: reduce), value: value)
    }
}
