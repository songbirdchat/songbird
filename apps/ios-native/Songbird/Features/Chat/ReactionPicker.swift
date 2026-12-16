import CoreText
import SongbirdCore
import SwiftUI
import UIKit

// Reacting with any emoji (D-0333): our own panel, the same on iPhone, Android and desktop.
// A half-height sheet: search, the skin tone, then Frequently used and the nine groups under a
// group bar. The catalogue, its names in the phone's language, search, tones and what's used
// most all come from the core, built in: nothing is fetched.

/// What the core keeps about emoji on this device, held for views that can't wait for it.
@MainActor @Observable final class EmojiStore {
    static let shared = EmojiStore()

    /// The reaction bar's six when no default reactions are set.
    static let quick = ["👍", "❤️", "😂", "😮", "😢", "🙏"]
    static let tones: [EmojiTone] = [.default, .light, .mediumLight, .medium, .mediumDark, .dark]
    /// The phone's first language, for the emoji's names and search.
    static var language: String { Locale.preferredLanguages.first ?? "en" }

    /// Used most on this device, most first.
    private(set) var frequent: [String] = []
    /// This device's skin tone.
    private(set) var tone: EmojiTone = .default

    @ObservationIgnored private var catalogues: [String: [EmojiEntry]] = [:]
    @ObservationIgnored private var names: [String: String] = [:]
    @ObservationIgnored private var drawable: Set<String> = []
    @ObservationIgnored private var toneable: Set<String> = []
    @ObservationIgnored private var tonedCache: [String: String] = [:]

    /// Reads what's used most and the tone again: after a reaction, and when a panel opens.
    func refresh() async {
        guard let core = AppModel.shared.core else { return }
        if let f = try? await core.frequentEmoji(most: 24) { frequent = f.filter(EmojiFont.canDraw) }
        if let t = try? await core.emojiTone() { tone = t }
    }

    /// Every emoji this phone can draw, in order, named in its language; built once.
    func catalogue() async -> [EmojiEntry] {
        let language = Self.language
        if let c = catalogues[language] { return c }
        guard let core = AppModel.shared.core else { return [] }
        let c = await Task.detached(priority: .userInitiated) {
            core.emojiCatalogue(language: language).filter { EmojiFont.canDraw($0.emoji) }
        }.value
        catalogues[language] = c
        names = Dictionary(c.map { ($0.emoji, $0.name) }, uniquingKeysWith: { a, _ in a })
        drawable = Set(c.map(\.emoji))
        toneable = Set(c.filter(\.tones).map(\.emoji))
        return c
    }

    /// Emoji named like `query`, in the phone's language or English.
    func search(_ query: String) async -> [EmojiEntry] {
        guard let core = AppModel.shared.core else { return [] }
        let language = Self.language
        let found = await Task.detached(priority: .userInitiated) {
            core.searchEmoji(query: query, language: language, most: 60)
        }.value
        return found.filter { drawable.isEmpty || drawable.contains($0.emoji) }
    }

    /// Each installed emoticon's picture id (what `Reactions.picture` carries), by pack and item.
    @ObservationIgnored private var pictureIds: [String: Data] = [:]
    /// The installed emoticons by picture id, to match a reaction (D-0334).
    private(set) var emoticonsByPicture: [Data: EmoticonPick] = [:]

    private static func key(_ pick: EmoticonPick) -> String { "\(pick.pack.base64EncodedString()):\(pick.object)" }

    /// Reads the picture id of every installed emoticon not seen yet.
    func indexEmoticons() async {
        guard let core = AppModel.shared.core else { return }
        var found: [Data: EmoticonPick] = [:]
        for p in AppModel.shared.shelf.packs where p.kind == .emoticons {
            for i in p.items {
                guard let code = i.shortcodes.first else { continue }
                let pick = EmoticonPick(pack: p.id, object: i.object, shortcode: code)
                let k = Self.key(pick)
                if pictureIds[k] == nil, let art = try? await core.packItem(pack: p.id, object: i.object) {
                    pictureIds[k] = core.reactionPictureId(art: art)
                }
                if let id = pictureIds[k] { found[id] = pick }
            }
        }
        if Set(found.keys) != Set(emoticonsByPicture.keys) { emoticonsByPicture = found }
    }

    /// The picture id of an installed emoticon, once indexed.
    func pictureId(of pick: EmoticonPick) -> Data? { pictureIds[Self.key(pick)] }

    /// The installed emoticon with this picture, if any.
    func installed(picture: Data) async -> EmoticonPick? {
        if let hit = emoticonsByPicture[picture] { return hit }
        await indexEmoticons()
        return emoticonsByPicture[picture]
    }

    /// Whether `emoji`, in any tone, takes one.
    func takesTone(_ emoji: String) -> Bool { toneable.contains(EmojiFont.untoned(emoji)) }

    /// What VoiceOver says for `emoji`.
    func name(of emoji: String) -> String {
        names[emoji] ?? names[EmojiFont.untoned(emoji)] ?? emoji
    }

    /// `emoji` in `tone` (this device's when nil), when it takes one.
    func toned(_ emoji: String, takesTone: Bool = true, in tone: EmojiTone? = nil) -> String {
        guard takesTone else { return emoji }
        let t = tone ?? self.tone
        if t == .default { return emoji }
        let key = "\(Self.tones.firstIndex(of: t) ?? 0)\u{0}\(emoji)"
        if let hit = tonedCache[key] { return hit }
        let made = AppModel.shared.core?.emojiWithTone(emoji: emoji, tone: t) ?? emoji
        tonedCache[key] = made
        return made
    }

    func setTone(_ t: EmojiTone) {
        guard t != tone else { return }
        tone = t
        Task { await AppModel.shared.run { try await $0.setEmojiTone(tone: t) } }
    }
}

/// Whether the system's emoji font draws an emoji, as one picture.
enum EmojiFont {
    nonisolated(unsafe) private static let font = CTFontCreateWithName("AppleColorEmoji" as CFString, 32, nil)

    /// One real glyph, from Apple Color Emoji: a sequence the font doesn't know comes apart into
    /// several, and a code point it lacks falls back to another font.
    nonisolated static func canDraw(_ emoji: String) -> Bool {
        let text = NSAttributedString(string: emoji, attributes: [.font: font])
        let line = CTLineCreateWithAttributedString(text)
        var glyphs = 0
        for run in CTLineGetGlyphRuns(line) as? [CTRun] ?? [] {
            let attributes = CTRunGetAttributes(run) as NSDictionary
            guard let runFont = attributes[kCTFontAttributeName as String],
                  CFGetTypeID(runFont as CFTypeRef) == CTFontGetTypeID(),
                  CTFontCopyPostScriptName(runFont as! CTFont) as String == "AppleColorEmoji"
            else { return false }
            let n = CTRunGetGlyphCount(run)
            var g = [CGGlyph](repeating: 0, count: n)
            CTRunGetGlyphs(run, CFRange(location: 0, length: n), &g)
            for glyph in g where glyph != 0xFFFF {
                if glyph == 0 { return false }
                glyphs += 1
            }
        }
        return glyphs == 1
    }

    /// `emoji` without its skin tones, to find its name.
    nonisolated static func untoned(_ emoji: String) -> String {
        var scalars = String.UnicodeScalarView()
        scalars.append(contentsOf: emoji.unicodeScalars.filter { !(0x1F3FB...0x1F3FF).contains($0.value) })
        return String(scalars)
    }
}

/// The + sheet for one message. `pick` gets the emoji chosen; the caller toggles a repeat off.
struct ReactionPicker: View {
    /// The emoji reaction already given, if any.
    let current: String?
    /// The emoticon reaction already given: its picture id.
    var currentPicture: Data?
    let pick: (String) -> Void
    let emoticon: (EmoticonPick) -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        EmojiPanel(current: current, currentPicture: currentPicture) { e in
            pick(e)
            dismiss()
        } emoticon: { p in
            emoticon(p)
            dismiss()
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(sb.bg)
    }
}

/// Our emoji panel: search and tone on top, the groups below, a group bar at the bottom.
struct EmojiPanel: View {
    let current: String?
    var currentPicture: Data?
    let pick: (String) -> Void
    let emoticon: (EmoticonPick) -> Void

    private struct Item: Identifiable {
        /// What it shows, in the tone it shows (an emoticon's shortcode).
        let shown: String
        /// Its default tone.
        let base: String
        let name: String
        let tones: Bool
        /// An installed emoticon, and every shortcode it answers to.
        var emoticon: EmoticonPick?
        var shortcodes: [String] = []
        var id: String {
            guard let emoticon else { return shown }
            return "\(emoticon.pack.base64EncodedString()):\(emoticon.object)"
        }
    }

    private struct Part: Identifiable {
        let index: Int
        let title: String
        let group: EmojiGroup?
        let items: [Item]
        var id: Int { index }
    }

    /// Where the grid is: a section's header, or one of its emoji.
    private struct Spot: Hashable {
        let section: Int
        let emoji: String
    }

    @State private var all: [EmojiEntry] = []
    @State private var sections: [Part] = []
    @State private var query = ""
    @State private var results: [Item]?
    @State private var position: Spot?
    /// Where the group bar asked to go.
    @State private var jump: Spot?
    /// The emoji whose tones are showing.
    @State private var toning: String?
    @State private var choosingTone = false
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    private var store: EmojiStore { .shared }

    private static let columns = Array(repeating: GridItem(.flexible(), spacing: 0), count: 8)
    private static let groups: [(EmojiGroup, String, Icon)] = [
        (.smileys, "Smileys and emotion", .smile),
        (.people, "People and body", .user),
        (.animals, "Animals and nature", .feather),
        (.food, "Food and drink", .placeUtensils),
        (.travel, "Travel and places", .placeBus),
        (.activities, "Activities", .sparkles),
        (.objects, "Objects", .gift),
        (.symbols, "Symbols", .heart),
        (.flags, "Flags", .flag),
    ]

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                SBSearchField(placeholder: "Search emoji", text: $query)
                toneButton
            }
            .padding(.horizontal, 16)
            .padding(.top, 20)
            .padding(.bottom, 8)
            if let results {
                found(results)
            } else {
                grid
                Divider()
                groupBar
            }
        }
        .task {
            all = await store.catalogue()
            await store.refresh()
            rebuild()
            await store.indexEmoticons()
        }
        .task(id: query) {
            let q = query.trimmingCharacters(in: .whitespaces)
            guard !q.isEmpty else { results = nil; return }
            let found = await store.search(q)
            guard !Task.isCancelled else { return }
            // Your emoticons whose shortcodes hold it come first.
            let key = Shortcode.bare(q).lowercased()
            let mine = key.isEmpty ? [] : emoticonItems().filter { $0.shortcodes.contains { $0.lowercased().contains(key) } }
            results = mine + found.map(item)
        }
        .onChange(of: store.tone) { rebuild() }
        .onChange(of: store.frequent) { rebuild() }
        .onChange(of: AppModel.shared.shelf.packs.map(\.id)) {
            rebuild()
            Task { await store.indexEmoticons() }
        }
        .onChange(of: store.emoticonsByPicture.count) { rebuild() }
    }

    // MARK: Top

    /// ✋ in this device's tone; the six tones on a tap.
    private var toneButton: some View {
        Button { choosingTone = true } label: {
            Text(store.toned("✋")).font(.system(size: 24))
                .frame(width: 38, height: 38)
                .background(sb.secondary, in: Circle())
        }
        .buttonStyle(PressDim())
        .accessibilityLabel("Skin tone")
        .popover(isPresented: $choosingTone) {
            TonePicker(base: "✋") { tone, _ in
                store.setTone(tone)
                choosingTone = false
            }
            .presentationCompactAdaptation(.popover)
        }
    }

    // MARK: Grid

    private var grid: some View {
        ScrollViewReader { proxy in
        ScrollView {
            LazyVGrid(columns: Self.columns, spacing: 0, pinnedViews: [.sectionHeaders]) {
                ForEach(sections) { section in
                    Section {
                        ForEach(section.items) { item in
                            cell(item).id(Spot(section: section.index, emoji: item.id))
                        }
                    } header: {
                        header(section.title).id(Spot(section: section.index, emoji: ""))
                    }
                }
            }
            .scrollTargetLayout()
            .padding(.horizontal, 8)
        }
        .scrollPosition(id: $position, anchor: .top)
        .scrollDismissesKeyboard(.immediately)
        .onChange(of: jump) {
            // The reader finds a lazy row that isn't laid out yet; a set position only guesses.
            guard let jump else { return }
            withAnimation(reduceMotion ? nil : .snappy) { proxy.scrollTo(jump, anchor: .top) }
            // A scroll the code asks for doesn't report a position: the bar follows by hand.
            position = jump
            self.jump = nil
        }
        }
    }

    private func found(_ items: [Item]) -> some View {
        ScrollView {
            if items.isEmpty {
                Text("No emoji found").sbFont(.body).foregroundStyle(sb.mutedFg)
                    .frame(maxWidth: .infinity).padding(.top, 40)
            } else {
                LazyVGrid(columns: Self.columns, spacing: 0) {
                    ForEach(items) { cell($0) }
                }
                .padding(.horizontal, 8)
            }
        }
        .scrollDismissesKeyboard(.immediately)
    }

    private func header(_ title: String) -> some View {
        Text(title).sbFont(.small, .semibold).foregroundStyle(sb.mutedFg)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 8).padding(.vertical, 6)
            .background(sb.bg)
            .accessibilityAddTraits(.isHeader)
    }

    private func cell(_ item: Item) -> some View {
        let mine = item.emoticon.map { currentPicture != nil && store.pictureId(of: $0) == currentPicture } ?? (item.shown == current)
        return Button {
            // A long press that showed the tones isn't also a tap.
            if toning == item.shown { return }
            if let e = item.emoticon { emoticon(e) } else { pick(item.shown) }
        } label: {
            Group {
                if let e = item.emoticon {
                    StickerArtView(key: .pack(e.pack, e.object), emoji: "").frame(width: 32, height: 32)
                } else {
                    Text(item.shown).font(.system(size: 32)).minimumScaleFactor(0.5)
                }
            }
                .frame(maxWidth: .infinity)
                .aspectRatio(1, contentMode: .fit)
                .background(mine ? sb.accent : .clear, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
        .buttonStyle(PressDim())
        .simultaneousGesture(LongPressGesture(minimumDuration: 0.35).onEnded { _ in
            guard item.tones else { return }
            Haptic.light()
            toning = item.shown
        })
        .popover(isPresented: Binding(get: { toning == item.shown }, set: { if !$0 { toning = nil } })) {
            TonePicker(base: item.base) { tone, emoji in
                store.setTone(tone)
                toning = nil
                pick(emoji)
            }
            .presentationCompactAdaptation(.popover)
        }
        .accessibilityLabel(mine ? "Remove \(item.name)" : item.name)
        .accessibilityActions {
            if item.tones { Button("Skin tones") { toning = item.shown } }
        }
    }

    // MARK: Group bar

    /// The group at the top of the grid: Frequently used counts as the first.
    private var shownGroup: EmojiGroup? {
        guard let position, position.section < sections.count else { return .smileys }
        return sections[position.section].group ?? .smileys
    }

    private var groupBar: some View {
        HStack(spacing: 0) {
            ForEach(Self.groups, id: \.1) { entry in
                let (group, title, icon) = entry
                let on = shownGroup == group
                Button {
                    guard let i = sections.firstIndex(where: { $0.group == group }) else { return }
                    jump = Spot(section: i, emoji: "")
                } label: {
                    Image(icon.rawValue).resizable().scaledToFit().frame(width: 20, height: 20)
                        .foregroundStyle(on ? sb.onAccent : sb.mutedFg)
                        .frame(maxWidth: .infinity, minHeight: 36)
                        .background(on ? sb.accent : .clear, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                }
                .buttonStyle(PressDim())
                .accessibilityLabel(title)
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
    }

    // MARK: Building

    private func item(_ e: EmojiEntry) -> Item {
        Item(shown: store.toned(e.emoji, takesTone: e.tones), base: e.emoji, name: e.name, tones: e.tones)
    }

    /// Every emoticon of the installed Emoticons packs, pack by pack.
    private func emoticonItems() -> [Item] {
        AppModel.shared.shelf.packs.filter { $0.kind == .emoticons }.flatMap { p in
            p.items.compactMap { i -> Item? in
                guard let first = i.shortcodes.first else { return nil }
                let codes = i.shortcodes.map(Shortcode.bare)
                return Item(shown: Shortcode.bare(first), base: first, name: Shortcode.bare(first), tones: false,
                            emoticon: EmoticonPick(pack: p.id, object: i.object, shortcode: first), shortcodes: codes)
            }
        }
    }

    private func rebuild() {
        guard !all.isEmpty else { return }
        // What's used most, filled up with the quick six so a new phone's row isn't bare.
        var seen = Set<String>()
        let first = (store.frequent + EmojiStore.quick).filter { seen.insert($0).inserted }.prefix(24).map {
            Item(shown: $0, base: EmojiFont.untoned($0), name: store.name(of: $0), tones: store.takesTone($0))
        }
        var out = [Part(index: 0, title: "Frequently used", group: nil, items: first)]
        let emoticons = emoticonItems()
        if !emoticons.isEmpty {
            out.append(Part(index: out.count, title: "Your emoticons", group: nil, items: emoticons))
        }
        for (group, title, _) in Self.groups {
            var seenHere = Set<String>()
            let items = all.filter { $0.group == group }.map(item).filter { seenHere.insert($0.shown).inserted }
            guard !items.isEmpty else { continue }
            out.append(Part(index: out.count, title: title, group: group, items: items))
        }
        sections = out
    }
}

/// The six tones of one emoji, in a row.
struct TonePicker: View {
    let base: String
    let pick: (EmojiTone, String) -> Void
    @Environment(\.sb) private var sb
    private static let names = ["No skin tone", "Light skin tone", "Medium-light skin tone",
                                "Medium skin tone", "Medium-dark skin tone", "Dark skin tone"]

    var body: some View {
        HStack(spacing: 2) {
            ForEach(Array(EmojiStore.tones.enumerated()), id: \.offset) { pair in
                let (i, tone) = pair
                let e = EmojiStore.shared.toned(base, in: tone)
                Button { pick(tone, e) } label: {
                    Text(e).font(.system(size: 30))
                        .frame(width: 44, height: 44)
                        .background(EmojiStore.shared.tone == tone ? sb.accent : .clear,
                                    in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                }
                .buttonStyle(PressDim())
                .accessibilityLabel(Self.names[i])
            }
        }
        .padding(6)
    }
}

extension Shortcode {
    /// `:wave:` as `wave`.
    static func bare(_ code: String) -> String {
        code.trimmingCharacters(in: CharacterSet(charactersIn: ": "))
    }
}
