import SongbirdCore
import SwiftUI

extension EnvironmentValues {
    @Entry var isFocusPreview = false
}

/// A message held (long press), as WhatsApp lifts it: the bubble over a blurred chat, our
/// reaction bar on its one side and its actions on the other. The system's context menu can't
/// hold a bar of our own, so this draws all three (it matches Android's).
struct MessageFocus: Identifiable {
    let item: MessageItem
    /// What the actions act on: the message, or every photo and video of its album.
    let members: [MessageEntry]
    /// Where the bubble was on screen when held.
    let frame: CGRect
    let latestMine: Bool

    var id: Data { item.id }
}

/// Where the bar, the bubble and the actions go: the bar above the bubble and the actions
/// below it where they fit; the bar below the bubble near the top, the actions above it near
/// the bottom; else all three moved together, the bubble drawn smaller if it's tall.
struct FocusLayout {
    var barY: CGFloat
    var bubbleY: CGFloat
    var menuY: CGFloat
    var scale: CGFloat = 1

    static let gap: CGFloat = 8

    static func make(bubble: CGRect, bar: CGFloat, menu: CGFloat, top: CGFloat, bottom: CGFloat) -> FocusLayout {
        let g = gap
        let h = bubble.height
        let above = bubble.minY - top
        let below = bottom - bubble.maxY
        if above >= bar + g, below >= menu + g {
            return FocusLayout(barY: bubble.minY - g - bar, bubbleY: bubble.minY, menuY: bubble.maxY + g)
        }
        if above < bar + g, below >= bar + menu + 2 * g {
            return FocusLayout(barY: bubble.maxY + g, bubbleY: bubble.minY, menuY: bubble.maxY + 2 * g + bar)
        }
        if below < menu + g, above >= bar + menu + 2 * g {
            return FocusLayout(barY: bubble.minY - g - bar, bubbleY: bubble.minY, menuY: bubble.minY - 2 * g - bar - menu)
        }
        // Moved as one: bar, bubble, actions, kept on screen.
        let room = bottom - top - bar - menu - 2 * g
        let scale = h > 0 ? min(1, max(0.3, room / h)) : 1
        let total = bar + menu + 2 * g + h * scale
        let start = min(max(bubble.minY - g - bar, top), bottom - total)
        return FocusLayout(barY: start, bubbleY: start + bar + g, menuY: start + bar + 2 * g + h * scale, scale: scale)
    }
}

/// The held message over the chat: tapping outside, or any choice, puts it back.
struct MessageFocusView: View {
    let focus: MessageFocus
    let group: Bool
    let ink: BubbleInk
    let mayModerate: Bool
    /// Runs an action once the view is gone.
    let act: (MessageAction) -> Void
    let close: () -> Void
    @State private var shown = false
    @State private var leaving = false
    @State private var menuHeight: CGFloat = 0
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    private static let menuWidth: CGFloat = 250
    private static let margin: CGFloat = 12

    var body: some View {
        GeometryReader { g in
            let origin = g.frame(in: .global).origin
            let m = focus.item.m
            let inset = Self.margin + (group && !m.mine ? 36 : 0)
            let left = AppModel.shared.chat(m.chat)?.leftGroup == true
            let cells = ReactionBar.cells(for: m, width: g.size.width - 2 * Self.margin)
            let barWidth = ReactionBar.width(cells.count)
            let source = focus.frame.offsetBy(dx: -origin.x, dy: -origin.y)
            let layout = FocusLayout.make(bubble: source, bar: left ? 0 : ReactionBar.height, menu: menuHeight, top: 8, bottom: g.size.height - 8)
            let barAbove = layout.barY < layout.bubbleY
            let menuBelow = layout.menuY > layout.bubbleY
            ZStack(alignment: .topLeading) {
                Rectangle()
                    .fill(.ultraThinMaterial)
                    .overlay(Color.black.opacity(0.2))
                    .ignoresSafeArea()
                    .opacity(shown ? 1 : 0)
                    .onTapGesture { finish(nil) }
                    .accessibilityLabel("Close")
                    .accessibilityAddTraits(.isButton)
                    .accessibilitySortPriority(0)

                MessageBubble(item: focus.item, group: group, ink: ink, latestMine: focus.latestMine, onReply: { _ in }, onJump: { _ in })
                    .frame(width: source.width, height: source.height, alignment: .top)
                    .scaleEffect(shown ? layout.scale : 1, anchor: m.mine ? .topTrailing : .topLeading)
                    .offset(x: source.minX, y: shown || reduce ? layout.bubbleY : source.minY)
                    .environment(\.isFocusPreview, true)
                    .accessibilityHidden(true)
                    .allowsHitTesting(false)
                    .accessibilitySortPriority(2)

                if !left {
                    ReactionBar(m: m, cells: cells, shown: shown) { action in finish(action) }
                        .scaleEffect(shown || reduce ? 1 : 0.6, anchor: UnitPoint(x: m.mine ? 1 : 0, y: barAbove ? 1 : 0))
                        .opacity(shown ? 1 : 0)
                        .offset(x: m.mine ? g.size.width - Self.margin - barWidth : min(inset, g.size.width - Self.margin - barWidth), y: layout.barY)
                        .accessibilitySortPriority(3)
                }

                FocusMenu(m: m, album: focus.members.count > 1, group: group, mayModerate: mayModerate, act: { a in finish(a) }, perform: { f in finish(nil, then: f) })
                    .frame(width: Self.menuWidth)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { menuHeight = $0 }
                    .scaleEffect(shown || reduce ? 1 : 0.85, anchor: UnitPoint(x: m.mine ? 1 : 0, y: menuBelow ? 0 : 1))
                    .opacity(shown ? 1 : 0)
                    .offset(x: m.mine ? g.size.width - Self.margin - Self.menuWidth : inset, y: layout.menuY)
                    .accessibilitySortPriority(1)
            }
            .frame(width: g.size.width, height: g.size.height, alignment: .topLeading)
        }
        .accessibilityAddTraits(.isModal)
        .accessibilityAction(.escape) { finish(nil) }
        .onChange(of: menuHeight) { old, new in
            // Shown once the actions are measured, so everything lands where it stays.
            guard old == 0, new > 0, !shown else { return }
            withAnimation(reduce ? .easeOut(duration: 0.2) : .spring(response: 0.32, dampingFraction: 0.82)) { shown = true }
        }
    }

    /// Puts the message back, then acts.
    private func finish(_ action: MessageAction?, then run: (() -> Void)? = nil) {
        guard !leaving else { return }
        leaving = true
        withAnimation(.easeOut(duration: 0.18)) { shown = false }
        let act = self.act
        let close = self.close
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(180))
            close()
            try? await Task.sleep(for: .milliseconds(60))
            if let action { act(action) }
            run?()
        }
    }
}

// MARK: - The reaction bar

/// The quick six, yours if it isn't among them, up to two this device uses most, then + for
/// every emoji: all of it in sight on the narrowest iPhone (the recents go first). Slide a
/// finger along it and the emoji under it grows; lifting picks it.
struct ReactionBar: View {
    enum Cell: Hashable {
        case emoji(String, mine: Bool)
        /// Your emoticon reaction: its picture.
        case emoticon(shortcode: String, picture: Data)
        case more
    }

    let m: MessageEntry
    let cells: [Cell]
    let shown: Bool
    let pick: (MessageAction) -> Void
    @State private var hovered: Int?
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    static let cell = CGSize(width: 40, height: 44)
    static let pad: CGFloat = 4
    static var height: CGFloat { cell.height + 2 * pad }

    static func width(_ count: Int) -> CGFloat { CGFloat(count) * cell.width + 2 * pad }

    @MainActor static func cells(for m: MessageEntry, width: CGFloat) -> [Cell] {
        let quick = Array((AppModel.shared.settings?.defaultReactions ?? EmojiStore.quick).prefix(6))
        let own = m.reactions.first(where: \.mine)
        let mine = own?.picture == nil ? own?.emoji : nil
        var extra: Cell?
        if let own {
            if let picture = own.picture {
                extra = .emoticon(shortcode: own.emoji, picture: picture)
            } else if !quick.contains(own.emoji) {
                extra = .emoji(own.emoji, mine: true)
            }
        }
        let fits = Int((width - 2 * pad) / cell.width)
        let room = max(0, min(2, fits - quick.count - (extra == nil ? 0 : 1) - 1))
        let recent = EmojiStore.shared.frequent.filter { !quick.contains($0) && $0 != own?.emoji }.prefix(room)
        return quick.map { .emoji($0, mine: $0 == mine) } + (extra.map { [$0] } ?? []) + recent.map { .emoji($0, mine: false) } + [.more]
    }

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Array(cells.enumerated()), id: \.element) { i, cell in
                view(cell, at: i)
            }
        }
        .contentShape(Rectangle())
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { v in
                    let inside = v.location.y > -40 && v.location.y < Self.cell.height + 40
                    let i = inside ? min(max(Int(v.location.x / Self.cell.width), 0), cells.count - 1) : nil
                    guard i != hovered else { return }
                    if i != nil && hovered != nil { Haptic.selection() }
                    withAnimation(.spring(response: 0.22, dampingFraction: 0.62)) { hovered = i }
                }
                .onEnded { _ in
                    let i = hovered
                    hovered = nil
                    if let i { choose(cells[i]) }
                }
        )
        .padding(Self.pad)
        .glass(in: Capsule())
        .shadow(color: .black.opacity(0.18), radius: 14, y: 6)
    }

    @ViewBuilder private func view(_ cell: Cell, at i: Int) -> some View {
        let mine: Bool = switch cell {
        case .emoji(_, let mine): mine
        case .emoticon: true
        case .more: false
        }
        let up = hovered == i
        ZStack {
            if mine {
                Circle()
                    .fill(sb.primary.opacity(0.24))
                    .frame(width: 38, height: 38)
            }
            switch cell {
            case .emoji(let e, _):
                Text(e).font(.system(size: 28))
            case .emoticon(let code, let picture):
                // Drawn at 1.35× its size: about 27 points, inside the circle.
                ReactionGlyph(emoji: code, picture: picture, size: 20)
                    .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
            case .more:
                Image(systemName: "plus")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundStyle(sb.mutedFg)
                    .frame(width: 32, height: 32)
                    .background(sb.fg.opacity(0.08), in: Circle())
            }
        }
        .frame(width: Self.cell.width, height: Self.cell.height)
        .scaleEffect(up ? 1.45 : (mine && shown ? 1.1 : 1))
        .offset(y: up ? -12 : 0)
        .zIndex(up ? 1 : 0)
        // In one by one from the bubble's side (a plain fade with Reduce Motion).
        .scaleEffect(shown || reduce ? 1 : 0.4)
        .opacity(shown ? 1 : 0)
        .animation(reduce ? .easeOut(duration: 0.2) : .spring(response: 0.3, dampingFraction: 0.6).delay(shown ? Double(i) * 0.015 : 0), value: shown)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label(cell))
        .accessibilityHint(mine ? "Double-tap to remove." : "")
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { choose(cell) }
    }

    private func label(_ cell: Cell) -> String {
        switch cell {
        case .emoji(let e, let mine): mine ? "Your reaction, \(EmojiStore.shared.name(of: e))" : "React with \(EmojiStore.shared.name(of: e))"
        case .emoticon(let code, _): "Your reaction, \(Shortcode.bare(code))"
        case .more: "More reactions"
        }
    }

    /// Yours takes it back, another replaces it (the react action gives the light tap).
    private func choose(_ cell: Cell) {
        switch cell {
        case .emoji(let e, let mine): pick(.react(mine ? "" : e))
        case .emoticon: pick(.react(""))
        case .more: Haptic.light(); pick(.reactMore)
        }
    }
}

// MARK: - The actions

/// The held message's actions, as the system menu drew them: icon, then title, the
/// destructive one in red, on glass.
private struct FocusMenu: View {
    let m: MessageEntry
    let album: Bool
    let group: Bool
    let mayModerate: Bool
    let act: (MessageAction) -> Void
    let perform: (@escaping () -> Void) -> Void

    var body: some View {
        VStack(spacing: 0) {
            MessageMenu(m: m, album: album, group: group, mayModerate: mayModerate, perform: perform, onAction: act)
        }
        .padding(.vertical, 6)
        .buttonStyle(FocusRow())
        .menuStyle(.button)
        .labelStyle(FocusRowLabel())
        .glass(in: RoundedRectangle(cornerRadius: 22, style: .continuous))
        .shadow(color: .black.opacity(0.18), radius: 14, y: 6)
    }
}

private struct FocusRow: ButtonStyle {
    @Environment(\.sb) private var sb

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .foregroundStyle(configuration.role == .destructive ? sb.destructive : sb.fg)
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            .padding(.horizontal, 16)
            .contentShape(Rectangle())
            .background(configuration.isPressed ? sb.fg.opacity(0.08) : .clear)
    }
}

private struct FocusRowLabel: LabelStyle {
    @Environment(\.sb) private var sb

    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 14) {
            configuration.icon
                .foregroundStyle(sb.primary)
                .frame(width: 24, height: 24)
            configuration.title
                .font(.body)
        }
    }
}
