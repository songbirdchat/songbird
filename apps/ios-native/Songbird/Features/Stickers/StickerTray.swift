import SongbirdCore
import SwiftUI

/// One sticker the tray shows: a favorite or recent one, or an added pack's.
struct TrayItem: Identifiable {
    let ref: StickerRef
    let origin: StickerOrigin
    let emoji: String
    let description: String
    let contentType: String
    /// The added pack it's from, when the tray shows it under that pack.
    let pack: PackInfo?
    /// Kept in favorites or recents (sent from there).
    let saved: Bool
    let allEmoji: [String]
    /// A sticker with a sound beside its artwork (D-0345).
    let hasSound: Bool

    var id: String { ref.key }
    /// A sticker of an older sound pack: a sound and an emoji, no artwork.
    var sound: Bool { contentType.lowercased().hasPrefix("audio/") }
    /// Where its sound plays from.
    var soundSource: StickerSoundSource? {
        guard hasSound else { return nil }
        if saved { return .saved(ref) }
        return ref.packId.map { .pack($0, ref.object) }
    }
    var art: ArtKey? {
        if origin == .builtin || sound { return nil }
        if saved { return .saved(ref) }
        return ref.packId.map { .pack($0, ref.object) }
    }

    var spoken: String {
        if sound { return "Sound sticker \(emoji)" }
        let what = description.isEmpty ? "Sticker \(emoji)" : description
        return hasSound ? "\(what), with sound" : what
    }

    init(saved s: SavedSticker) {
        ref = s.sticker
        origin = s.origin
        emoji = s.emoji
        description = s.description
        contentType = s.contentType
        pack = nil
        saved = true
        allEmoji = [s.emoji]
        hasSound = s.hasSound
    }

    init(pack p: PackInfo, item i: PackItem) {
        ref = .inPack(p.id, i.object)
        origin = .pack
        emoji = i.emoji
        description = i.description
        contentType = i.contentType
        pack = p
        saved = false
        allEmoji = i.allEmoji.isEmpty ? [i.emoji] : i.allEmoji
        hasSound = i.sound != 0
    }

    /// Where "Add to a pack" takes it from.
    var source: StickerSource? {
        if origin == .builtin || sound { return nil }
        if saved { return .saved(ref) }
        guard let p = ref.packId else { return nil }
        let e = allEmoji.filter { !$0.isEmpty }
        return .packItem(pack: p, object: ref.object, emoji: e.isEmpty ? ["🙂"] : Array(e.prefix(StickerLimits.emoji)), description: description)
    }
}

/// The tray's pages.
enum TrayTab: Hashable {
    case search, recent, favorites
    case pack(Data)
}

/// The sticker tray (D-0344): search, Recent, Favorites, each added pack, then + (make a
/// sticker) and My stickers. Swipe between pages; tap a sticker to send it, hold it for its
/// peek and what can be done with it.
struct StickerTray: View {
    let chatId: Data
    let done: () -> Void
    /// Opens the maker over the whole chat; the panel closes first, since pickers can't be
    /// presented from a cover inside its sheet. Without it, the tray covers itself.
    var make: (() -> Void)?
    @State private var tab: TrayTab?
    @State private var query = ""
    @State private var making = false
    @State private var packSheet: PackSource?
    @State private var adding: StickerSource?
    @State private var clearing = false
    @State private var model = AppModel.shared
    @FocusState private var searching: Bool
    @Namespace private var marker
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    private var shelf: StickerShelf { model.shelf }
    private var packs: [PackInfo] { shelf.packs.filter { ($0.kind == .stickers || $0.kind == .sounds) && !$0.items.isEmpty } }
    private var tabs: [TrayTab] { [.search, .recent, .favorites] + packs.map { .pack($0.id) } }

    /// Where the tray opens: Recent when something was sent lately, else Favorites, else the
    /// first pack.
    private var opening: TrayTab {
        if !shelf.recent.isEmpty { return .recent }
        if !shelf.favorites.isEmpty || packs.isEmpty { return .favorites }
        return .pack(packs[0].id)
    }

    var body: some View {
        let current = tab ?? opening
        VStack(spacing: 0) {
            tabRow(current)
            Rectangle().fill(sb.border).frame(height: 1 / UIScreen.main.scale)
            TabView(selection: Binding(get: { current }, set: { tab = $0 })) {
                ForEach(tabs, id: \.self) { t in
                    page(t).tag(t)
                }
            }
            .tabViewStyle(.page(indexDisplayMode: .never))
        }
        .onChange(of: current) { _, now in
            Haptic.selection()
            if now != .search { searching = false }
        }
        .onChange(of: tabs) { _, all in
            // A pack removed elsewhere: back to where the tray opens.
            if let t = tab, !all.contains(t) { tab = nil }
        }
        .sheet(item: $packSheet.sheeted) { s in
            PackSheet(source: s.value, chatId: chatId, sent: done)
        }
        .sheet(item: $adding.sheeted) { s in
            AddToPackSheet(source: s.value)
        }
        .fullScreenCover(isPresented: $making) {
            StickerMaker(target: MakerTarget(chat: chatId, draft: nil)) { sent in
                making = false
                if sent { done() }
            }
        }
        .confirmationDialog("Clear recent stickers?", isPresented: $clearing, titleVisibility: .visible) {
            Button("Clear", role: .destructive) {
                Task { await model.run { try await $0.clearRecentStickers() } }
            }
        } message: {
            Text("Only this device's list is cleared. Your favorites and packs stay.")
        }
    }

    // MARK: Tabs

    private func tabRow(_ current: TrayTab) -> some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    tabButton(.search, current, label: "Search stickers") { Glyph(.search, size: 20) }
                    tabButton(.recent, current, label: "Recent") { Glyph(.clock, size: 20) }
                    tabButton(.favorites, current, label: "Favorites") { Glyph(.star, size: 20) }
                    ForEach(packs, id: \.id) { p in
                        tabButton(.pack(p.id), current, label: p.title) {
                            if p.kind == .sounds {
                                Text(p.coverItem?.emoji ?? "🔊").font(.system(size: 22))
                            } else {
                                StickerArtView(key: p.coverItem.map { .pack(p.id, $0.object) }, emoji: p.coverItem?.emoji ?? "")
                                    .frame(width: 28, height: 28)
                            }
                        }
                    }
                    Rectangle().fill(sb.border).frame(width: 1, height: 22).padding(.horizontal, 4).accessibilityHidden(true)
                    Button { startMaking() } label: {
                        Glyph(.plus, size: 20).foregroundStyle(sb.primary).frame(width: 44, height: 44)
                    }
                    .buttonStyle(PressDim())
                    .accessibilityLabel("Make a sticker")
                    NavigationLink {
                        MyStickersPage(chatId: chatId)
                    } label: {
                        Glyph(.sliders, size: 20).foregroundStyle(sb.mutedFg).frame(width: 44, height: 44)
                    }
                    .buttonStyle(PressDim())
                    .accessibilityLabel("My stickers")
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 4)
            }
            .onChange(of: current) { _, now in
                withAnimation(SBMotion.settle(reduce: reduce)) { proxy.scrollTo(now, anchor: .center) }
            }
        }
    }

    private func tabButton(_ t: TrayTab, _ current: TrayTab, label: String, @ViewBuilder content: () -> some View) -> some View {
        let on = t == current
        return Button {
            withAnimation(reduce ? nil : .spring(response: 0.32, dampingFraction: 0.82)) { tab = t }
            if t == .search { searching = true }
        } label: {
            content()
                .foregroundStyle(on ? sb.primary : sb.mutedFg)
                .frame(width: 44, height: 44)
                .background {
                    if on {
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .fill(sb.accent)
                            .matchedGeometryEffect(id: "tab", in: marker)
                    }
                }
        }
        .buttonStyle(PressDim())
        .id(t)
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func startMaking() {
        if let make { make() } else { making = true }
    }

    // MARK: Pages

    @ViewBuilder private func page(_ t: TrayTab) -> some View {
        switch t {
        case .search: searchPage
        case .recent:
            if shelf.recent.isEmpty {
                teaching(icon: .clock, title: "No recent stickers", message: "Stickers you send show here, newest first.")
            } else {
                grid(shelf.recent.map(TrayItem.init(saved:)), recent: true) {
                    HStack {
                        Text("Recent").sbFont(.small, .semibold).foregroundStyle(sb.mutedFg)
                        Spacer()
                        Button("Clear") { clearing = true }.sbFont(.small, .semibold).foregroundStyle(sb.primary)
                    }
                }
            }
        case .favorites:
            if shelf.favorites.isEmpty {
                teaching(icon: .star, title: "No favorites yet", message: "Hold a sticker to add it to Favorites. They're on all your devices.")
            } else {
                grid(shelf.favorites.map(TrayItem.init(saved:)), recent: false) {
                    Text("Favorites").sbFont(.small, .semibold).foregroundStyle(sb.mutedFg)
                }
            }
        case .pack(let id):
            if let p = packs.first(where: { $0.id == id }) {
                grid(p.items.map { TrayItem(pack: p, item: $0) }, recent: false) {
                    Button { packSheet = .added(p.id) } label: {
                        HStack(spacing: 4) {
                            Text(p.title).sbFont(.small, .semibold).foregroundStyle(sb.fg).lineLimit(1)
                            if !p.author.isEmpty { Text("· \(p.author)").sbFont(.small).foregroundStyle(sb.mutedFg).lineLimit(1) }
                            Glyph(.chevronRight, size: 14).foregroundStyle(sb.mutedFg)
                            Spacer(minLength: 0)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(PressDim())
                    .accessibilityLabel("\(p.title), view pack")
                }
            }
        }
    }

    private func grid(_ items: [TrayItem], recent: Bool, @ViewBuilder header: () -> some View) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                header().padding(.horizontal, 16).padding(.top, 12)
                StickerGrid(items: items, actions: actions(recent: recent))
                    .padding(.horizontal, 12)
            }
            .padding(.bottom, 24)
        }
        .scrollDismissesKeyboard(.immediately)
    }

    private func teaching(icon: Icon, title: String, message: String) -> some View {
        ScrollView {
            EmptyState(icon: icon, title: title, message: message) {
                if packs.isEmpty && shelf.favorites.isEmpty {
                    VStack(spacing: 8) {
                        Button("Make a sticker") { startMaking() }.buttonStyle(.sb(.primary, .medium, fill: false))
                        Text("Or open a pack link someone sent you.").sbFont(.small).foregroundStyle(sb.mutedFg)
                    }
                }
            }
        }
    }

    // MARK: Search

    private var results: [TrayItem] {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !q.isEmpty else { return [] }
        func hit(_ emoji: [String], _ words: [String]) -> Bool {
            emoji.contains { !$0.isEmpty && q.contains($0) } || words.contains { $0.lowercased().contains(q) }
        }
        var seen = Set<String>()
        var out: [TrayItem] = []
        for s in shelf.favorites + shelf.recent where hit([s.emoji], [s.description]) {
            let i = TrayItem(saved: s)
            if seen.insert(i.id).inserted { out.append(i) }
        }
        for p in packs {
            for item in p.items where hit(item.allEmoji + [item.emoji], [item.description, p.title]) {
                let i = TrayItem(pack: p, item: item)
                if seen.insert(i.id).inserted { out.append(i) }
            }
        }
        return out
    }

    private var searchPage: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Glyph(.search, size: 16).foregroundStyle(sb.mutedFg)
                TextField("Search by emoji or words", text: $query)
                    .sbFont(.body)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.search)
                    .focused($searching)
                    .onChange(of: query) { _, new in if new.count > 64 { query = String(new.prefix(64)) } }
                if !query.isEmpty {
                    IconButton(.close, "Clear search", size: 16) { query = "" }
                }
            }
            .padding(.horizontal, 12)
            .frame(height: 40)
            .background(sb.muted, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
            .padding(.horizontal, 16)
            .padding(.vertical, 8)

            ScrollView {
                if query.trimmingCharacters(in: .whitespaces).isEmpty {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Try an emoji").sbFont(.small, .semibold).foregroundStyle(sb.mutedFg)
                        FlowLayout(spacing: 6) {
                            ForEach(StickerEmojiHistory.suggestions(), id: \.self) { e in
                                Button { query = e } label: {
                                    Text(e).font(.system(size: 24)).frame(width: 44, height: 44)
                                        .background(sb.muted, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                                }
                                .buttonStyle(PressDim())
                                .accessibilityLabel("Search for \(e)")
                            }
                        }
                    }
                    .padding(16)
                } else if results.isEmpty {
                    EmptyState(icon: .search, title: "No stickers found", message: "Search looks through your favorites, recent stickers and packs, on this device.")
                } else {
                    StickerGrid(items: results, actions: actions(recent: false))
                        .padding(.horizontal, 12)
                        .padding(.bottom, 24)
                }
            }
            .scrollDismissesKeyboard(.immediately)
        }
    }

    // MARK: Actions

    private func actions(recent: Bool) -> StickerActions {
        StickerActions(
            send: { send($0) },
            favorite: { item, on in StickerCommands.favorite(item, on) },
            viewPack: { packSheet = .added($0) },
            removeRecent: recent ? { item in
                Task { await model.run { try await $0.removeRecentSticker(sticker: item.ref) } }
            } : nil,
            addToPack: { adding = $0 }
        )
    }

    private func send(_ item: TrayItem) {
        let chat = chatId
        Haptic.light()
        // The pop plays first; the sheet closes as the sticker goes.
        Task {
            try? await Task.sleep(for: .milliseconds(reduce ? 0 : 160))
            done()
            if item.saved {
                let ref = item.ref
                await model.run { _ = try await $0.sendSavedSticker(chat: chat, sticker: ref) }
            } else {
                let pack = item.ref.packId
                let object = item.ref.object
                await model.run { _ = try await $0.sendSticker(chat: chat, pack: pack, object: object) }
            }
        }
    }
}

/// What a sticker in a grid can do.
struct StickerActions {
    var send: (TrayItem) -> Void
    var favorite: (TrayItem, Bool) -> Void
    var viewPack: (Data) -> Void
    var removeRecent: ((TrayItem) -> Void)?
    var addToPack: (StickerSource) -> Void
}

/// Favorites, from anywhere a sticker shows.
@MainActor
enum StickerCommands {
    static func isFavorite(_ ref: StickerRef) -> Bool {
        AppModel.shared.shelf.favorites.contains { $0.sticker.key == ref.key }
    }

    /// Adds (or takes out) a tray sticker. Taking one out can be undone where the core can
    /// add it back (a built-in or an added pack's sticker).
    static func favorite(_ item: TrayItem, _ on: Bool) {
        let model = AppModel.shared
        let ref = item.ref
        if on {
            guard model.shelf.favorites.count < StickerLimits.favorites else {
                toast("Favorites hold up to \(StickerLimits.favorites) stickers. Remove one first.")
                return
            }
            // A recent one is kept with its artwork and sound; a pack's or a built-in one by
            // where it's from.
            let fromRecent = item.saved && item.origin != .builtin
            Task {
                if await model.run({ fromRecent ? try await $0.favoriteSavedSticker(sticker: ref) : try await $0.favoritePackSticker(pack: ref.packId, object: ref.object) }) {
                    Haptic.success()
                    toast("Added to Favorites")
                }
            }
        } else {
            let again = item.origin == .builtin || (ref.packId.map { p in model.shelf.packs.contains { $0.id == p } } ?? false)
            Task {
                guard await model.run({ try await $0.unfavoriteSticker(sticker: ref) }) else { return }
                if again {
                    toast("Removed from Favorites", action: "Undo") {
                        Task { await model.run { try await $0.favoritePackSticker(pack: ref.packId, object: ref.object) } }
                    }
                } else {
                    toast("Removed from Favorites")
                }
            }
        }
    }

    /// Whether the tray can add this one to favorites itself: a recent one, a built-in one, or
    /// an added pack's.
    static func canFavorite(_ item: TrayItem) -> Bool {
        item.saved || item.origin == .builtin || (item.ref.packId.map { p in AppModel.shared.shelf.packs.contains { $0.id == p } } ?? false)
    }
}

/// Stickers four to a row: artwork aspect-fit, no bubble.
struct StickerGrid: View {
    let items: [TrayItem]
    let actions: StickerActions
    private let columns = Array(repeating: GridItem(.flexible(), spacing: 4), count: 4)

    var body: some View {
        LazyVGrid(columns: columns, spacing: 4) {
            ForEach(items) { item in
                StickerCell(item: item, actions: actions)
            }
        }
    }
}

/// One sticker in the tray: tap sends it with a small pop; hold for its peek (the system's
/// context menu, enlarged, with the actions).
struct StickerCell: View {
    let item: TrayItem
    let actions: StickerActions
    @State private var popped = false
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    private var favorite: Bool { StickerCommands.isFavorite(item.ref) }

    var body: some View {
        Button {
            if !reduce {
                withAnimation(.spring(response: 0.18, dampingFraction: 0.5)) { popped = true }
                Task {
                    try? await Task.sleep(for: .milliseconds(140))
                    withAnimation(.spring(response: 0.3, dampingFraction: 0.6)) { popped = false }
                }
            }
            actions.send(item)
        } label: {
            art
                .aspectRatio(1, contentMode: .fit)
                .padding(6)
                .scaleEffect(popped ? 1.18 : 1)
                .contentShape(Rectangle())
        }
        .buttonStyle(StickerPress())
        .contextMenu {
            menu
        } preview: {
            peek
        }
        .accessibilityLabel(item.spoken)
        .accessibilityHint("Sends it")
        .accessibilityActions { accessibilityMenu }
    }

    @ViewBuilder private var art: some View {
        if item.sound {
            Text(item.emoji.isEmpty ? "🔊" : item.emoji)
                .font(.system(size: 40))
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .overlay(alignment: .bottomTrailing) {
                    Glyph(.volume, size: 12).foregroundStyle(sb.mutedFg).padding(4).background(sb.card, in: Circle())
                }
        } else {
            StickerArtView(key: item.art, emoji: item.emoji, sound: item.hasSound)
        }
    }

    /// The enlarged sticker with its emoji and what it shows.
    private var peek: some View {
        VStack(spacing: 10) {
            art.frame(width: 220, height: 220)
            VStack(spacing: 2) {
                Text(item.allEmoji.filter { !$0.isEmpty }.joined(separator: " ")).font(.system(size: 22))
                if !item.description.isEmpty {
                    Text(item.description).sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center).lineLimit(3)
                }
            }
        }
        .padding(20)
        .frame(width: 280)
        .background(sb.card)
    }

    @ViewBuilder private var menu: some View {
        Button { actions.send(item) } label: { Label("Send", image: Icon.send.rawValue) }
        if let source = item.soundSource {
            Button { Task { await StickerSoundPlayer.shared.play(source) } } label: { Label("Play sound", image: Icon.volume.rawValue) }
        }
        if favorite {
            Button { actions.favorite(item, false) } label: { Label("Remove from Favorites", image: Icon.star.rawValue) }
        } else if StickerCommands.canFavorite(item) {
            Button { actions.favorite(item, true) } label: { Label("Add to Favorites", image: Icon.star.rawValue) }
        }
        if let p = item.ref.packId, model.shelf.packs.contains(where: { $0.id == p }) {
            Button { actions.viewPack(p) } label: { Label("View pack", image: Icon.layers.rawValue) }
        }
        if let source = item.source {
            Button { actions.addToPack(source) } label: { Label("Add to a pack…", image: Icon.plus.rawValue) }
        }
        if let remove = actions.removeRecent {
            Divider()
            Button(role: .destructive) { remove(item) } label: { Label("Remove from Recent", image: Icon.trash.rawValue) }
        }
    }

    @ViewBuilder private var accessibilityMenu: some View {
        if let source = item.soundSource {
            Button("Play sound") { Task { await StickerSoundPlayer.shared.play(source) } }
        }
        if favorite {
            Button("Remove from Favorites") { actions.favorite(item, false) }
        } else if StickerCommands.canFavorite(item) {
            Button("Add to Favorites") { actions.favorite(item, true) }
        }
        if let p = item.ref.packId, model.shelf.packs.contains(where: { $0.id == p }) {
            Button("View pack") { actions.viewPack(p) }
        }
        if let source = item.source {
            Button("Add to a pack") { actions.addToPack(source) }
        }
        if let remove = actions.removeRecent {
            Button("Remove from Recent") { remove(item) }
        }
    }
}

/// A sticker's press: it sinks a little, springing back.
struct StickerPress: ButtonStyle {
    @Environment(\.accessibilityReduceMotion) private var reduce
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed && !reduce ? 0.9 : 1)
            .animation(reduce ? nil : .spring(response: 0.22, dampingFraction: 0.7), value: configuration.isPressed)
    }
}
