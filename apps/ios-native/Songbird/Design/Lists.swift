import SwiftUI

// MARK: - Pages

/// A scrolling page on the background, with grouped content (settings, info pages).
struct SBPage<Content: View>: View {
    @ViewBuilder let content: Content
    @Environment(\.sb) private var sb

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) { content }
                .padding(.bottom, 32)
                .frame(maxWidth: 720)
                .frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(sb.bg.ignoresSafeArea())
    }
}

/// A section's title over a group: small uppercase in the secondary colour, in line with the
/// rows' text, as iOS insets it (NSH puts it on the card's edge; iOS's own is kept here).
struct SectionTitle: View {
    let text: String
    /// 32 over a card (the platform's grouped inset); 16 over plain rows on the page.
    var inset: CGFloat = 32
    init(_ text: String, inset: CGFloat = 32) { self.text = text; self.inset = inset }
    @Environment(\.sb) private var sb

    var body: some View {
        Text(text.uppercased())
            .sbFont(.small)
            .tracking(0.3)
            .foregroundStyle(sb.mutedFg)
            .padding(.horizontal, inset)
            .padding(.top, 20)
            .padding(.bottom, 8)
            .accessibilityAddTraits(.isHeader)
    }
}

/// Muted help text under a group: 13pt on an 18pt line, in line with the rows' text.
struct Footnote: View {
    let text: String
    init(_ text: String) { self.text = text }
    @Environment(\.sb) private var sb

    var body: some View {
        Text(text)
            .sbFont(.small)
            .lineSpacing(2)
            .foregroundStyle(sb.mutedFg)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 32)
            .padding(.top, 8)
    }
}

/// Rows on one card, split by hairlines starting under the titles (Apple's inset separators):
/// 58pt, past a 30pt icon tile (16 + 30 + 12, NSH's INSET_ICON).
struct SBGroup<Content: View>: View {
    var inset: CGFloat = 58
    @ViewBuilder let content: Content
    @Environment(\.sb) private var sb

    var body: some View {
        _VariadicView.Tree(Separated(inset: inset, line: sb.border)) { content }
            .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
            .clipShape(RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
            .padding(.horizontal, 16)
    }
}

/// Lays children out in a column with a hairline between each two (iOS 17 has no
/// `Group(subviews:)`).
private struct Separated: _VariadicView_MultiViewRoot {
    let inset: CGFloat
    let line: Color

    func body(children: _VariadicView.Children) -> some View {
        VStack(spacing: 0) {
            ForEach(children) { child in
                child
                if child.id != children.last?.id {
                    Rectangle()
                        .fill(line)
                        .frame(height: 1 / UIScreen.main.scale)
                        .padding(.leading, inset)
                }
            }
        }
    }
}

/// A plain card for grouped content that isn't rows.
struct SBCard<Content: View>: View {
    var padding: CGFloat = 16
    @ViewBuilder let content: Content
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(alignment: .leading, spacing: 10) { content }
            .padding(padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
            .padding(.horizontal, 16)
    }
}

// MARK: - Rows

/// What holds a row's icon: Songbird's lavender squircle with the glyph in the tint (Apple).
struct IconTile: View {
    let icon: Icon
    var danger = false
    @Environment(\.sb) private var sb

    var body: some View {
        Glyph(icon, size: 17)
            .foregroundStyle(danger ? sb.destructive : sb.primary)
            .frame(width: 30, height: 30)
            .background(danger ? sb.p.dangerBg.color : sb.accent, in: RoundedRectangle(cornerRadius: sb.r.small, style: .continuous))
    }
}

/// What a row shows at its end.
enum RowEnd {
    case none
    case chevron
    case value(String)
    case check(Bool)
}

/// A settings-style row: optional icon tile or leading view, a title with an optional line
/// under it, and its end. Pressable when it has an action.
struct SBRow<Leading: View, Trailing: View>: View {
    let title: String
    var subtitle: String?
    var end: RowEnd = .none
    var danger = false
    var action: (() -> Void)?
    @ViewBuilder var leading: Leading
    @ViewBuilder var trailing: Trailing
    @Environment(\.sb) private var sb

    var body: some View {
        if let action {
            Button(action: action) { content }
                .buttonStyle(RowPress())
                .accessibilityLabel(accessibility)
        } else {
            content.accessibilityElement(children: .combine)
        }
    }

    private var accessibility: String {
        var s = title
        if case .value(let v) = end { s += ", \(v)" }
        if let subtitle { s += ", \(subtitle)" }
        return s
    }

    private var content: some View {
        HStack(spacing: 12) {
            leading
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .sbFont(.body)
                    .foregroundStyle(danger ? sb.destructive : sb.fg)
                    .lineLimit(2)
                if let subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .sbFont(.small)
                        .foregroundStyle(sb.mutedFg)
                        .lineLimit(3)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            trailing
            switch end {
            case .none: EmptyView()
            case .chevron:
                Glyph(.chevronRight, size: 18).foregroundStyle(sb.mutedFg).padding(.trailing, -4)
            case .value(let v):
                HStack(spacing: 4) {
                    Text(v).sbFont(.preview).foregroundStyle(sb.mutedFg).lineLimit(1)
                    if action != nil {
                        Glyph(.chevronRight, size: 16).foregroundStyle(sb.mutedFg).padding(.trailing, -4)
                    }
                }
            case .check(let on):
                Glyph(.check, size: 18)
                    .foregroundStyle(sb.primary)
                    .opacity(on ? 1 : 0)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .frame(minHeight: 52)
        .contentShape(Rectangle())
    }
}

extension SBRow where Leading == EmptyView, Trailing == EmptyView {
    init(_ title: String, subtitle: String? = nil, end: RowEnd = .none, danger: Bool = false, action: (() -> Void)? = nil) {
        self.init(title: title, subtitle: subtitle, end: end, danger: danger, action: action, leading: { EmptyView() }, trailing: { EmptyView() })
    }
}

extension SBRow where Leading == IconTile, Trailing == EmptyView {
    init(_ title: String, icon: Icon, subtitle: String? = nil, end: RowEnd = .none, danger: Bool = false, action: (() -> Void)? = nil) {
        self.init(title: title, subtitle: subtitle, end: end, danger: danger, action: action, leading: { IconTile(icon: icon, danger: danger) }, trailing: { EmptyView() })
    }
}

/// A row with a switch.
struct ToggleRow: View {
    let title: String
    var subtitle: String?
    var icon: Icon?
    @Binding var isOn: Bool
    @Environment(\.sb) private var sb

    init(_ title: String, subtitle: String? = nil, icon: Icon? = nil, isOn: Binding<Bool>) {
        self.title = title
        self.subtitle = subtitle
        self.icon = icon
        _isOn = isOn
    }

    var body: some View {
        Toggle(isOn: $isOn) {
            HStack(spacing: 12) {
                if let icon { IconTile(icon: icon) }
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).sbFont(.body).foregroundStyle(sb.fg)
                    if let subtitle {
                        Text(subtitle).sbFont(.small).lineSpacing(2).foregroundStyle(sb.mutedFg)
                    }
                }
            }
        }
        .tint(sb.p.switchOn.color)
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .frame(minHeight: 52)
    }
}

/// One option of a one-of-many choice: a title, an optional line, and a filled check circle
/// when chosen (shape, not colour alone).
struct RadioRow: View {
    let title: String
    var subtitle: String?
    let selected: Bool
    let action: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).sbFont(.body).foregroundStyle(sb.fg)
                    if let subtitle {
                        Text(subtitle).sbFont(.small).lineSpacing(2).foregroundStyle(sb.mutedFg)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                ZStack {
                    Circle().strokeBorder(selected ? sb.primary : sb.input, lineWidth: 2)
                    if selected {
                        Circle().fill(sb.primary)
                        Glyph(.check, size: 13).foregroundStyle(sb.onPrimary)
                    }
                }
                .frame(width: 22, height: 22)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .frame(minHeight: 52)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityAddTraits(selected ? [.isSelected] : [])
    }
}

// MARK: - Notices

enum Tone { case info, secure, warning, danger, success }

/// A calm full-width notice with an icon.
struct Banner: View {
    let tone: Tone
    var icon: Icon = .info
    let text: String
    var action: (title: String, run: () -> Void)?
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Glyph(icon, size: 16).foregroundStyle(ink).padding(.top, 1)
            VStack(alignment: .leading, spacing: 6) {
                Text(text).sbFont(.small).lineSpacing(2).foregroundStyle(sb.fg).fixedSize(horizontal: false, vertical: true)
                if let action {
                    Button(action.title, action: action.run)
                        .sbFont(.small, .semibold)
                        .foregroundStyle(ink)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(fill, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
        .accessibilityElement(children: .combine)
    }

    private var ink: Color {
        switch tone {
        case .info: sb.link
        case .secure: sb.primary
        case .warning: sb.warning
        case .danger: sb.destructive
        case .success: sb.success
        }
    }

    private var fill: Color {
        switch tone {
        case .info, .secure, .success: sb.p.infoBg.color
        case .warning: sb.p.warningBg.color
        case .danger: sb.p.dangerBg.color
        }
    }
}

/// An empty state: a mark, a title, one sentence and an optional action.
struct EmptyState<Action: View>: View {
    let icon: Icon
    let title: String
    let message: String
    var compact = false
    @ViewBuilder var action: Action
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 0) {
            Glyph(icon, size: compact ? 21 : 28)
                .foregroundStyle(sb.primary)
                .frame(width: compact ? 40 : 64, height: compact ? 40 : 64)
                .background(sb.accent, in: Circle())
            VStack(spacing: 6) {
                Text(title).sbFont(.title, .semibold).multilineTextAlignment(.center).accessibilityAddTraits(.isHeader)
                Text(message).sbFont(.preview).lineSpacing(3).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
            }
            .frame(maxWidth: 320)
            .padding(.top, compact ? 8 : 16)
            action.padding(.top, compact ? 12 : 24)
        }
        .padding(.horizontal, compact ? 16 : 32)
        .padding(.vertical, compact ? 12 : 40)
        .frame(maxWidth: .infinity)
    }
}

extension EmptyState where Action == EmptyView {
    init(icon: Icon, title: String, message: String) {
        self.init(icon: icon, title: title, message: message, action: { EmptyView() })
    }
}

/// A "Learn more" disclosure: a quiet trigger whose chevron turns, the text under it.
struct Expander: View {
    let trigger: String
    let text: String
    @State private var open = false
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button { open.toggle() } label: {
                HStack(spacing: 4) {
                    Text(trigger).sbFont(.small, .semibold)
                    Glyph(.chevronDown, size: 14).rotationEffect(.degrees(open ? 180 : 0))
                }
                .foregroundStyle(sb.primary)
            }
            if open {
                Text(text).sbFont(.small).foregroundStyle(sb.mutedFg).transition(.opacity)
            }
        }
        .sbAnimation(open)
    }
}
