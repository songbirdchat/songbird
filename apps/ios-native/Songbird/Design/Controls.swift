import SwiftUI

// MARK: - Glyphs

/// One of today's glyphs at `size` points, in the surrounding foreground colour.
/// Decorative: the control around it carries the label.
struct Glyph: View {
    let icon: Icon
    var size: CGFloat = 20

    init(_ icon: Icon, size: CGFloat = 20) {
        self.icon = icon
        self.size = size
    }

    var body: some View {
        Image(icon.rawValue)
            .renderingMode(.template)
            .resizable()
            .interpolation(.high)
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

// MARK: - Buttons

/// `outline`: NSH's quiet bordered button, primary ink on the page with a 1pt hairline.
enum SBButtonKind { case primary, secondary, destructive, ghost, plainDestructive, outline }
enum SBButtonSize { case small, medium, large }

/// Today's capsule buttons (Apple skin): a press dims and settles to 0.97.
struct SBButtonStyle: ButtonStyle {
    var kind: SBButtonKind = .primary
    var size: SBButtonSize = .large
    var fill = true
    @Environment(\.sb) private var sb
    @Environment(\.isEnabled) private var enabled
    @Environment(\.accessibilityReduceMotion) private var reduce

    func makeBody(configuration: Configuration) -> some View {
        let height: CGFloat = switch size {
        case .small: 36
        case .medium: 44
        case .large: 52
        }
        configuration.label
            .sbFont(size == .small ? .small : .body, .semibold)
            .lineLimit(1)
            .padding(.horizontal, size == .small ? 14 : 20)
            .frame(minHeight: height)
            .frame(maxWidth: fill ? .infinity : nil)
            .foregroundStyle(foreground)
            .background(background, in: Capsule())
            .overlay { if kind == .outline { Capsule().strokeBorder(sb.border, lineWidth: 1) } }
            .opacity(enabled ? (configuration.isPressed ? 0.75 : 1) : 0.45)
            .scaleEffect(configuration.isPressed && !reduce ? Tokens.Motion.pressScale : 1)
            .animation(SBMotion.settle(Tokens.Motion.instant, reduce: reduce), value: configuration.isPressed)
            .contentShape(Capsule())
    }

    private var foreground: Color {
        switch kind {
        case .primary: sb.onPrimary
        case .secondary: sb.onSecondary
        case .destructive: sb.onDestructive
        case .ghost, .outline: sb.primary
        case .plainDestructive: sb.destructive
        }
    }

    private var background: Color {
        switch kind {
        case .primary: sb.primary
        case .secondary: sb.secondary
        case .destructive: sb.destructive
        case .ghost, .plainDestructive, .outline: .clear
        }
    }
}

extension ButtonStyle where Self == SBButtonStyle {
    static var sbPrimary: SBButtonStyle { SBButtonStyle(kind: .primary) }
    static var sbSecondary: SBButtonStyle { SBButtonStyle(kind: .secondary) }
    static var sbDestructive: SBButtonStyle { SBButtonStyle(kind: .destructive) }
    static var sbGhost: SBButtonStyle { SBButtonStyle(kind: .ghost) }
    static func sb(_ kind: SBButtonKind, _ size: SBButtonSize = .large, fill: Bool = true) -> SBButtonStyle {
        SBButtonStyle(kind: kind, size: size, fill: fill)
    }
}

/// A round icon button at least 44pt (the touch target), with a label for screen readers.
struct IconButton: View {
    let icon: Icon
    let label: String
    var size: CGFloat = 22
    var filled = false
    var tint: Color?
    let action: () -> Void
    @Environment(\.sb) private var sb

    init(_ icon: Icon, _ label: String, size: CGFloat = 22, filled: Bool = false, tint: Color? = nil, action: @escaping () -> Void) {
        self.icon = icon
        self.label = label
        self.size = size
        self.filled = filled
        self.tint = tint
        self.action = action
    }

    var body: some View {
        Button(action: action) {
            Glyph(icon, size: size)
                .foregroundStyle(tint ?? sb.fg)
                .frame(width: 44, height: 44)
                .background(filled ? sb.secondary : .clear, in: Circle())
                .contentShape(Circle())
        }
        .buttonStyle(PressDim())
        .accessibilityLabel(label)
    }
}

/// A press that dims, for icon buttons and tiles (Apple's highlight).
struct PressDim: ButtonStyle {
    @Environment(\.accessibilityReduceMotion) private var reduce
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .opacity(configuration.isPressed ? 0.55 : 1)
            .scaleEffect(configuration.isPressed && !reduce ? Tokens.Motion.iconPressScale : 1)
            .animation(SBMotion.settle(Tokens.Motion.instant, reduce: reduce), value: configuration.isPressed)
    }
}

/// A row press: the row washes, never scales (Apple's list highlight).
struct RowPress: ButtonStyle {
    @Environment(\.sb) private var sb
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(configuration.isPressed ? sb.muted : .clear)
            .contentShape(Rectangle())
    }
}

// MARK: - Fields

/// A text field on the control surface, 48pt tall (Apple skin, phones).
struct SBField: View {
    let placeholder: String
    @Binding var text: String
    var secure = false
    var mono = false
    var keyboard: UIKeyboardType = .default
    var contentType: UITextContentType?
    var autocap: TextInputAutocapitalization = .sentences
    /// Off for usernames, codes and keys.
    var autocorrect = true
    var limit: Int?
    var submit: (() -> Void)?
    @Environment(\.sb) private var sb

    var body: some View {
        Group {
            if secure {
                SecureField(placeholder, text: $text)
            } else {
                TextField(placeholder, text: $text)
            }
        }
        .sbFont(.body, design: mono ? .monospaced : .default)
        .keyboardType(keyboard)
        .textContentType(contentType)
        .textInputAutocapitalization(autocap)
        .autocorrectionDisabled(mono || !autocorrect)
        .onSubmit { submit?() }
        .onChange(of: text) { _, new in
            if let limit, new.count > limit { text = String(new.prefix(limit)) }
        }
        .padding(.horizontal, 14)
        .frame(minHeight: 48)
        .background(sb.control, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: sb.r.control, style: .continuous)
                .strokeBorder(sb.border, lineWidth: 1)
        )
    }
}

/// A multi-line field growing with its text.
struct SBTextArea: View {
    let placeholder: String
    @Binding var text: String
    var lines: ClosedRange<Int> = 3...8
    var limit: Int?
    @Environment(\.sb) private var sb

    var body: some View {
        TextField(placeholder, text: $text, axis: .vertical)
            .lineLimit(lines)
            .sbFont(.body)
            .onChange(of: text) { _, new in
                if let limit, new.count > limit { text = String(new.prefix(limit)) }
            }
            .padding(14)
            .background(sb.control, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: sb.r.control, style: .continuous).strokeBorder(sb.border, lineWidth: 1))
    }
}

/// A search field: a capsule with the search glyph and a clear button.
struct SBSearchField: View {
    let placeholder: String
    @Binding var text: String
    var focused: FocusState<Bool>.Binding?
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(spacing: 8) {
            Glyph(.search, size: 16).foregroundStyle(sb.mutedFg)
            field
            if !text.isEmpty {
                Button { text = "" } label: {
                    Glyph(.close, size: 16).foregroundStyle(sb.mutedFg)
                }
                .accessibilityLabel("Clear search")
            }
        }
        .padding(.horizontal, 12)
        .frame(height: 38)
        .background(sb.secondary, in: Capsule())
    }

    @ViewBuilder private var field: some View {
        let f = TextField(placeholder, text: $text)
            .sbFont(.body)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .submitLabel(.search)
        if let focused { f.focused(focused) } else { f }
    }
}

// MARK: - Small marks

/// An unread count: "999+" past 999.
struct CountBadge: View {
    let count: Int
    var muted = false
    @Environment(\.sb) private var sb

    var body: some View {
        Text(count > 999 ? "999+" : "\(count)")
            .sbFont(.caption, .semibold)
            .monospacedDigit()
            .foregroundStyle(muted ? sb.onSecondary : sb.onPrimary)
            .padding(.horizontal, 6)
            .frame(minWidth: 20, minHeight: 20)
            .background(muted ? sb.secondary : sb.primary, in: Capsule())
    }
}

/// A filter chip.
struct Chip: View {
    let title: String
    let selected: Bool
    let action: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        Button(action: action) {
            Text(title)
                .sbFont(.small, .medium)
                .padding(.horizontal, 14)
                .frame(height: 32)
                .foregroundStyle(selected ? sb.onPrimary : sb.fg)
                .background(selected ? sb.primary : sb.muted, in: Capsule())
        }
        .buttonStyle(PressDim())
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// A small tag ("Group", "Admin", "Plus").
struct Tag: View {
    let text: String
    var tone: Color?
    @Environment(\.sb) private var sb

    /// Neutral, NSH's: 11pt semibold on the secondary fill. A tone (the current device or plan)
    /// tints it, so the one that's yours stands out.
    var body: some View {
        Text(text)
            .font(.system(size: 11, weight: .semibold))
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .foregroundStyle(tone ?? sb.onSecondary)
            .background(tone.map { $0.opacity(0.14) } ?? sb.secondary, in: RoundedRectangle(cornerRadius: sb.r.small, style: .continuous))
    }
}

/// The onboarding progress: `count` segments, the first `done` filled.
struct ProgressSegments: View {
    let count: Int
    let done: Int
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(spacing: 6) {
            ForEach(0..<count, id: \.self) { i in
                Capsule()
                    .fill(i < done ? sb.primary : sb.muted)
                    .frame(height: 4)
            }
        }
        .sbAnimation(done)
        .accessibilityElement()
        .accessibilityLabel("Step \(min(done, count)) of \(count)")
    }
}

/// A round progress ring (uploads, backups).
struct ProgressRing: View {
    let fraction: Double
    var size: CGFloat = 28
    var line: CGFloat = 3
    var color: Color?
    @Environment(\.sb) private var sb

    var body: some View {
        ZStack {
            Circle().stroke((color ?? sb.primary).opacity(0.2), lineWidth: line)
            Circle()
                .trim(from: 0, to: max(0.02, min(1, fraction)))
                .stroke(color ?? sb.primary, style: StrokeStyle(lineWidth: line, lineCap: .round))
                .rotationEffect(.degrees(-90))
        }
        .frame(width: size, height: size)
        .sbAnimation(fraction)
    }
}

/// Lays its children out in rows, wrapping to the next row when one is full (chips).
struct FlowLayout: Layout {
    var spacing: CGFloat = 8
    var trailing = false

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let rows = rows(subviews, width: proposal.width ?? .infinity)
        let height = rows.reduce(0) { $0 + $1.height } + spacing * CGFloat(max(rows.count - 1, 0))
        let width = rows.map(\.width).max() ?? 0
        return CGSize(width: proposal.width ?? width, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = bounds.minY
        for row in rows(subviews, width: bounds.width) {
            var x = trailing ? bounds.maxX - row.width : bounds.minX
            for i in row.items {
                let size = subviews[i].sizeThatFits(.unspecified)
                subviews[i].place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
            y += row.height + spacing
        }
    }

    private struct Row { var items: [Int] = []; var width: CGFloat = 0; var height: CGFloat = 0 }

    private func rows(_ subviews: Subviews, width: CGFloat) -> [Row] {
        var rows: [Row] = [Row()]
        for i in subviews.indices {
            let size = subviews[i].sizeThatFits(.unspecified)
            let needed = rows[rows.count - 1].items.isEmpty ? size.width : rows[rows.count - 1].width + spacing + size.width
            if needed > width, !rows[rows.count - 1].items.isEmpty {
                rows.append(Row())
            }
            var row = rows[rows.count - 1]
            row.width = row.items.isEmpty ? size.width : row.width + spacing + size.width
            row.height = max(row.height, size.height)
            row.items.append(i)
            rows[rows.count - 1] = row
        }
        return rows
    }
}
