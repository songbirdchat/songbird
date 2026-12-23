import SongbirdCore
import SwiftUI

// Who reacted (the best of WhatsApp and Signal): a tap on a reaction chip opens this, on that
// chip's tab. Tabs "All" and one per reaction, swiped as pages; your row first, "You" with
// "Tap to remove"; anyone else's row opens their profile. It follows the message live.

/// Which message's reactions to show, and on which tab.
struct ReactionsOpen: Identifiable {
    let id: Data
    let tab: String
}

struct ReactionsSheet: View {
    /// The message as it is now (nil once it's gone): the sheet follows it.
    let m: MessageEntry?
    let remove: () -> Void
    let openPerson: (Data) -> Void
    @State private var tab: String
    @Namespace private var underline
    @State private var art = ReactionArt.shared
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    static let all = "all"

    init(m: MessageEntry?, start: String, remove: @escaping () -> Void, openPerson: @escaping (Data) -> Void) {
        self.m = m
        self.remove = remove
        self.openPerson = openPerson
        _tab = State(initialValue: start)
    }

    /// A reaction's tab: its emoticon picture, or its emoji.
    nonisolated static func key(_ r: Reactions) -> String { r.emoji + "/" + (r.picture?.base64EncodedString() ?? "") }

    /// What a reaction is called: the emoji's name, or the emoticon's shortcode.
    @MainActor static func name(_ r: Reactions) -> String {
        r.picture == nil ? EmojiStore.shared.name(of: r.emoji) : Shortcode.bare(r.emoji)
    }

    private struct Entry: Identifiable {
        let account: Data
        let r: Reactions
        var id: Data { account }
    }

    /// Most first; ties keep the message's order.
    private var reactions: [Reactions] {
        (m?.reactions ?? []).enumerated()
            .sorted { $0.element.by.count != $1.element.by.count ? $0.element.by.count > $1.element.by.count : $0.offset < $1.offset }
            .map(\.element)
    }

    private var total: Int { reactions.reduce(0) { $0 + $1.by.count } }

    /// Changes whenever a count or a person does, to animate and to fix the tab.
    private var signature: String {
        reactions.map { "\(Self.key($0))\($0.by.map { $0.base64EncodedString() })" }.joined(separator: "|")
    }

    /// Yours first, then everyone else newest first: across every reaction on "All" (the
    /// core's `reacted`), and by each reaction's own order on its tab.
    private func entries(_ tab: String) -> [Entry] {
        let me = AppModel.shared.me
        let list = tab == Self.all ? reactions : reactions.filter { Self.key($0) == tab }
        var mine: [Entry] = []
        var others: [Entry] = []
        for r in list {
            for a in r.by.reversed() {
                if a == me { mine.append(Entry(account: a, r: r)) } else { others.append(Entry(account: a, r: r)) }
            }
        }
        guard tab == Self.all, let reacted = m?.reacted else { return mine + others }
        let rank = Dictionary(reacted.enumerated().map { ($1, $0) }, uniquingKeysWith: { first, _ in first })
        // Stable: anyone `reacted` doesn't name yet keeps their place after those it does.
        let ordered = others.enumerated()
            .sorted { (rank[$0.element.account] ?? Int.max, $0.offset) < (rank[$1.element.account] ?? Int.max, $1.offset) }
            .map(\.element)
        return mine + ordered
    }

    var body: some View {
        VStack(spacing: 0) {
            tabRow.padding(.top, 14)
            TabView(selection: $tab) {
                page(Self.all).tag(Self.all)
                ForEach(reactions.map(Self.key), id: \.self) { key in
                    page(key).tag(key)
                }
            }
            .tabViewStyle(.page(indexDisplayMode: .never))
        }
        .animation(reduce ? nil : .snappy, value: signature)
        .onChange(of: signature) {
            if total == 0 { dismiss(); return }
            if tab != Self.all, !reactions.contains(where: { Self.key($0) == tab }) { tab = Self.all }
        }
        .onAppear {
            if tab != Self.all, !reactions.contains(where: { Self.key($0) == tab }) { tab = Self.all }
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(sb.bg)
    }

    // MARK: Tabs

    private var tabRow: some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 2) {
                    tabButton(Self.all, count: total, a11y: "All") {
                        Text("All").sbFont(.body, .medium)
                    }
                    ForEach(reactions, id: \.emoji) { r in
                        tabButton(Self.key(r), count: r.by.count, a11y: Self.name(r)) {
                            ReactionGlyph(emoji: r.emoji, picture: r.picture, size: 18)
                        }
                    }
                }
                .padding(.horizontal, 12)
            }
            .onChange(of: tab) {
                withAnimation(reduce ? nil : .snappy) { proxy.scrollTo(tab, anchor: .center) }
            }
            .onAppear { proxy.scrollTo(tab, anchor: .center) }
        }
    }

    private func tabButton(_ key: String, count: Int, a11y: String, @ViewBuilder label: () -> some View) -> some View {
        let on = tab == key
        return Button {
            withAnimation(reduce ? nil : .snappy) { tab = key }
        } label: {
            HStack(spacing: 5) {
                label()
                // Tabular figures, so a changing count doesn't shift the row.
                Text("\(count)").sbFont(.body, .medium).monospacedDigit()
                    .contentTransition(.numericText(value: Double(count)))
            }
            .foregroundStyle(on ? sb.fg : sb.mutedFg)
            .padding(.horizontal, 12)
            .frame(height: 40)
            .overlay(alignment: .bottom) {
                if on {
                    Capsule().fill(sb.primary).frame(height: 2.5)
                        .matchedGeometryEffect(id: "underline", in: underline)
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .id(key)
        .accessibilityLabel("\(a11y), \(count) \(count == 1 ? "reaction" : "reactions")")
        .accessibilityAddTraits(on ? [.isSelected, .isButton] : .isButton)
    }

    // MARK: Rows

    private func page(_ key: String) -> some View {
        ScrollView {
            LazyVStack(spacing: 0) {
                ForEach(entries(key)) { row($0) }
            }
            .padding(.vertical, 6)
        }
    }

    private func row(_ e: Entry) -> some View {
        let model = AppModel.shared
        let mine = e.account == model.me
        let name = model.name(of: e.account)
        return Button {
            if mine { remove() } else { openPerson(e.account) }
        } label: {
            HStack(spacing: 12) {
                Avatar(name: mine ? model.profile.name : name, id: e.account, size: 40, photo: model.photo(of: e.account))
                VStack(alignment: .leading, spacing: 2) {
                    Text(name).sbFont(.body, .medium).foregroundStyle(sb.fg).lineLimit(1)
                    if mine {
                        Text("Tap to remove").sbFont(.small).foregroundStyle(sb.mutedFg)
                    }
                }
                Spacer(minLength: 8)
                ReactionGlyph(emoji: e.r.emoji, picture: e.r.picture, size: 24)
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 8)
            .contentShape(Rectangle())
        }
        .buttonStyle(PressDim())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(name), \(Self.name(e.r))")
        .accessibilityHint(mine ? "Removes your reaction" : "Opens their profile")
        .accessibilityAddTraits(.isButton)
        .transition(.asymmetric(insertion: .opacity, removal: .opacity.combined(with: .move(edge: .leading))))
    }
}
