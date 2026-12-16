import SongbirdCore
import SwiftUI

/// A pack's sheet (D-0333): opened from a sticker, a pack link or a pack card. It fetches the
/// pack without keeping anything until Add, and shows its cover, title, author and stickers,
/// with Add (or Remove), Share and Send to chat; Edit for a pack this account made.
struct PackSheet: View {
    let source: PackSource
    /// The chat it was opened over, if any.
    var chatId: Data?
    /// Called when a sticker was sent from here (the tray closes too).
    var sent: () -> Void = {}
    @State private var phase = Phase.loading
    @State private var progress = PackProgress(done: 0, total: 0)
    @State private var adding = false
    @State private var justAdded = false
    @State private var enlarged: PackItem?
    @State private var replay = 0
    @State private var sharing = false
    @State private var sendingLink = false
    @State private var model = AppModel.shared
    @Namespace private var zoom
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    enum Phase {
        case loading
        case failed(String)
        case shown(PackPreview)
    }

    private var preview: PackPreview? { if case .shown(let p) = phase { p } else { nil } }

    /// Added here: the core's answer, then the shelf as it changes.
    private var added: Bool {
        guard let p = preview else { return false }
        return model.shelf.packs.contains { $0.id == p.pack.id }
    }

    /// The pack being made that this pack is the shared version of.
    private var ownDraft: DraftPack? {
        guard let p = preview, p.pack.own else { return nil }
        return model.shelf.drafts.first { $0.publishedPack == p.pack.id }
    }

    var body: some View {
        NavigationStack {
            Group {
                switch phase {
                case .loading: skeleton
                case .failed(let why): failed(why)
                case .shown(let p): shown(p)
                }
            }
            .background(sb.bg.ignoresSafeArea())
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button { dismiss() } label: { Glyph(.close, size: 20) }.accessibilityLabel("Close")
                }
                if let p = preview {
                    ToolbarItem(placement: .primaryAction) {
                        Button { sharing = true } label: { Glyph(.share, size: 20) }.accessibilityLabel("Share \(p.pack.title)")
                    }
                }
            }
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .task { await load() }
        .task(id: isLoading) {
            // The core counts the pack's files as they arrive and are checked.
            while isLoading, !Task.isCancelled {
                if let p = model.core?.packInstallProgress() { progress = p }
                try? await Task.sleep(for: .milliseconds(150))
            }
        }
        .sheet(isPresented: $sharing) {
            if let p = preview { ActivitySheet(items: [p.link]).presentationDetents([.medium, .large]) }
        }
        .sheet(isPresented: $sendingLink) {
            if let p = preview { SendLinkSheet(link: p.link, title: p.pack.title) }
        }
        .onDisappear {
            if isLoading { model.core?.cancelPackInstall() }
        }
    }

    private var isLoading: Bool { if case .loading = phase { true } else { false } }

    private func load() async {
        guard let core = model.core else { phase = .failed("Songbird is still starting."); return }
        phase = .loading
        do {
            let p: PackPreview
            switch source {
            case .link(let link): p = try await core.previewPack(link: link)
            case .message(let author, let id): p = try await core.previewPackOfMessage(author: author, id: id)
            case .added(let id): p = try await core.previewPack(link: core.packLink(pack: id))
            }
            withAnimation(SBMotion.settle(reduce: reduce)) { phase = .shown(p) }
        } catch {
            phase = .failed(explain(error))
        }
    }

    // MARK: Phases

    private var skeleton: some View {
        ScrollView {
            VStack(spacing: 16) {
                HStack(spacing: 14) {
                    Shimmer(corner: 16).frame(width: 72, height: 72)
                    VStack(alignment: .leading, spacing: 8) {
                        Shimmer(corner: 6).frame(width: 160, height: 18)
                        Shimmer(corner: 6).frame(width: 110, height: 14)
                    }
                    Spacer()
                }
                LazyVGrid(columns: columns, spacing: 8) {
                    ForEach(0 ..< 12, id: \.self) { _ in Shimmer(corner: 16).aspectRatio(1, contentMode: .fit) }
                }
                if progress.total > 0 {
                    Text("Opening pack… \(Int(Double(progress.done) / Double(max(progress.total, 1)) * 100))%")
                        .sbFont(.small).foregroundStyle(sb.mutedFg).monospacedDigit()
                }
            }
            .padding(16)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Opening sticker pack")
    }

    private func failed(_ why: String) -> some View {
        EmptyState(icon: .sticker, title: "This pack can't be opened", message: why) {
            Button("Try again") { Task { await load() } }.buttonStyle(.sb(.secondary, .medium, fill: false))
        }
        .frame(maxHeight: .infinity)
    }

    private let columns = Array(repeating: GridItem(.flexible(), spacing: 8), count: 4)

    private func shown(_ p: PackPreview) -> some View {
        let pack = p.pack
        return ZStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    HStack(spacing: 14) {
                        StickerArtView(key: pack.coverItem.map { .pack(pack.id, $0.object) }, emoji: pack.coverItem?.emoji ?? "")
                            .frame(width: 72, height: 72)
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(pack.title.isEmpty ? "Sticker pack" : pack.title).sbFont(.heading, .semibold).foregroundStyle(sb.fg).lineLimit(2)
                            Text(subtitle(pack)).sbFont(.small).foregroundStyle(sb.mutedFg)
                        }
                        .accessibilityElement(children: .combine)
                        .accessibilityAddTraits(.isHeader)
                        Spacer(minLength: 0)
                    }
                    LazyVGrid(columns: columns, spacing: 8) {
                        ForEach(pack.items, id: \.object) { item in
                            Button {
                                withAnimation(reduce ? nil : .spring(response: 0.38, dampingFraction: 0.82)) { enlarged = item }
                                if item.sound != 0 { playSound(pack, item) }
                            } label: {
                                StickerArtView(key: pack.kind == .sounds ? nil : .pack(pack.id, item.object), emoji: item.emoji, sound: item.sound != 0)
                                    .aspectRatio(1, contentMode: .fit)
                                    .matchedGeometryEffect(id: item.object, in: zoom, isSource: enlarged?.object != item.object)
                                    .opacity(enlarged?.object == item.object ? 0 : 1)
                            }
                            .buttonStyle(StickerPress())
                            .accessibilityLabel(item.spoken)
                            .accessibilityHint("Shows it larger")
                        }
                    }
                    Text("Anyone with this pack's link, or one of its stickers, can add the whole pack. Songbird's servers can't see what's in it.")
                        .sbFont(.caption).foregroundStyle(sb.mutedFg)
                        .padding(.top, 4)
                }
                .padding(16)
                .padding(.bottom, 8)
            }
            .safeAreaInset(edge: .bottom, spacing: 0) { actions(p) }

            if let item = enlarged { large(pack, item) }
        }
    }

    private func subtitle(_ pack: PackInfo) -> String {
        let count = pack.items.count == 1 ? "1 sticker" : "\(pack.items.count) stickers"
        return pack.author.isEmpty ? count : "\(pack.author) · \(count)"
    }

    /// Plays a pack sticker's sound: the core hands it over (checked) for a pack on this
    /// device; a pack only previewed from its link plays once it's added.
    private func playSound(_ pack: PackInfo, _ item: PackItem) {
        let id = pack.id, object = item.object
        Task {
            guard let core = AppModel.shared.core, let data = try? await core.packStickerSound(pack: id, object: object) else {
                toast("Add the pack to hear its sounds.")
                return
            }
            StickerSoundPlayer.shared.play(data)
        }
    }

    /// A sticker shown large over the sheet; a tap on it plays it again, around it puts it
    /// back.
    private func large(_ pack: PackInfo, _ item: PackItem) -> some View {
        ZStack {
            Rectangle().fill(.ultraThinMaterial).ignoresSafeArea()
                .onTapGesture { close() }
            VStack(spacing: 12) {
                StickerArtView(key: pack.kind == .sounds ? nil : .pack(pack.id, item.object), emoji: item.emoji, sound: item.sound != 0, replay: replay)
                    .matchedGeometryEffect(id: item.object, in: zoom)
                    .frame(width: 240, height: 240)
                    .contentShape(Rectangle())
                    .onTapGesture {
                        // A tap on the sticker plays it again (and its sound); around it, closes.
                        replay &+= 1
                        if item.sound != 0 { playSound(pack, item) }
                    }
                Text(item.allEmoji.joined(separator: " ")).font(.system(size: 24))
                if !item.description.isEmpty {
                    Text(item.description).sbFont(.body).foregroundStyle(sb.fg).multilineTextAlignment(.center).padding(.horizontal, 32)
                }
            }
            .onTapGesture { close() }
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(item.spoken)
        .accessibilityAddTraits(.isModal)
        .accessibilityAction(.escape) { close() }
        .accessibilityAction(named: "Close") { close() }
    }

    private func close() {
        withAnimation(reduce ? nil : .spring(response: 0.34, dampingFraction: 0.86)) { enlarged = nil }
    }

    private func actions(_ p: PackPreview) -> some View {
        VStack(spacing: 8) {
            if added || justAdded {
                if let draft = ownDraft {
                    NavigationLink {
                        DraftScreen(draftId: draft.id, chatId: chatId)
                    } label: {
                        Text("Edit pack")
                    }
                    .buttonStyle(.sb(.primary))
                } else {
                    HStack(spacing: 8) {
                        Glyph(.check, size: 18)
                        Text("Added to your stickers")
                    }
                    .sbFont(.body, .semibold)
                    .foregroundStyle(sb.success)
                    .frame(maxWidth: .infinity, minHeight: 52)
                    .transition(.scale(scale: 0.9).combined(with: .opacity))
                    .accessibilityElement(children: .combine)
                }
            } else {
                Button { add(p) } label: {
                    HStack(spacing: 8) {
                        if adding { ProgressView().tint(sb.onPrimary) }
                        Text(adding ? "Adding…" : p.pack.items.count == 1 ? "Add sticker" : "Add \(p.pack.items.count) stickers")
                    }
                }
                .buttonStyle(.sb(.primary))
                .disabled(adding)
            }
            HStack(spacing: 8) {
                Button { sendingLink = true } label: { Label("Send to chat", image: Icon.send.rawValue) }
                    .buttonStyle(.sb(.secondary, .medium))
                Button { sharing = true } label: { Label("Share", image: Icon.share.rawValue) }
                    .buttonStyle(.sb(.secondary, .medium))
            }
            if added, ownDraft == nil || !p.pack.own {
                Button("Remove from my stickers") { remove(p) }
                    .buttonStyle(.sb(.plainDestructive, .small))
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 8)
        .background(.bar)
        .animation(SBMotion.settle(reduce: reduce), value: added || justAdded)
    }

    private func add(_ p: PackPreview) {
        guard !adding else { return }
        adding = true
        let id = p.pack.id
        Task {
            defer { adding = false }
            guard let core = model.core else { return }
            do {
                _ = try await core.addPreviewedPack(pack: id)
                Haptic.success()
                justAdded = true
                UIAccessibility.post(notification: .announcement, argument: "Added \(p.pack.title)")
            } catch {
                // The fetched copy went (the sheet stayed open long): fetch it again once.
                if let again = try? await core.previewPack(link: p.link), (try? await core.addPreviewedPack(pack: again.pack.id)) != nil {
                    Haptic.success()
                    justAdded = true
                } else {
                    toast(explain(error))
                }
            }
        }
    }

    private func remove(_ p: PackPreview) {
        let link = p.link
        let id = p.pack.id
        let title = p.pack.title
        Haptic.warning()
        Task {
            guard await model.run({ try await $0.removePack(pack: id) }) else { return }
            justAdded = false
            toast("Removed \(title)", action: "Undo") { PackCommands.addAgain(link) }
        }
    }
}

/// Packs, from anywhere.
@MainActor
enum PackCommands {
    /// Adds a removed pack back from its link (Undo).
    static func addAgain(_ link: String) {
        Task {
            await AppModel.shared.run { core in
                let p = try await core.previewPack(link: link)
                _ = try await core.addPreviewedPack(pack: p.pack.id)
            }
        }
    }

    /// Removes an added pack, with Undo.
    static func remove(_ pack: PackInfo) {
        let model = AppModel.shared
        let id = pack.id
        Haptic.warning()
        Task {
            let link = try? await model.core?.packLink(pack: id)
            guard await model.run({ try await $0.removePack(pack: id) }) else { return }
            if let link {
                toast("Removed \(pack.title)", action: "Undo") { addAgain(link) }
            } else {
                toast("Removed \(pack.title)")
            }
        }
    }
}

/// Sends a pack's link to chats as a text, which they see as a pack card.
struct SendLinkSheet: View {
    let link: String
    let title: String
    @State private var chosen: [Data] = []
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        let chats = AppModel.shared.chats.filter { !$0.blocked && !$0.request && !$0.archived && (query.isEmpty || $0.displayTitle.localizedCaseInsensitiveContains(query)) }
        NavigationStack {
            List(chats, id: \.id) { chat in
                let on = chosen.contains(chat.id)
                Button {
                    if on { chosen.removeAll { $0 == chat.id } } else if chosen.count < 5 { chosen.append(chat.id); Haptic.selection() } else { toast("You can send to up to 5 chats") }
                } label: {
                    HStack(spacing: 12) {
                        Avatar(name: chat.displayTitle, id: chat.id, size: 40, photo: chat.isGroup ? nil : AppModel.shared.photo(of: chat.id), group: chat.isGroup)
                        Text(chat.displayTitle).foregroundStyle(sb.fg)
                        Spacer()
                        RadioMark(selected: on)
                    }
                }
                .accessibilityAddTraits(on ? .isSelected : [])
            }
            .listStyle(.plain)
            .searchable(text: $query, prompt: "Search chats")
            .navigationTitle("Send \(title.isEmpty ? "pack" : title)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(chosen.count > 1 ? "Send to \(chosen.count)" : "Send") {
                        let to = chosen
                        let text = link
                        dismiss()
                        Haptic.light()
                        Task {
                            var ok = 0
                            for chat in to where await AppModel.shared.run({ _ = try await $0.sendText(chat: chat, text: text, replyAuthor: nil, replyId: nil) }) {
                                ok += 1
                            }
                            if ok > 0 { toast(ok == 1 ? "Pack sent" : "Pack sent to \(ok) chats") }
                        }
                    }
                    .bold()
                    .disabled(chosen.isEmpty)
                }
            }
        }
    }
}

// MARK: - Pack card

/// Pack previews for the cards in chats, kept in memory for the session only.
@MainActor
@Observable
final class PackCards {
    static let shared = PackCards()
    /// A card's pack: its manifest and cover only (`pack_card`), never the whole pack, which
    /// is fetched when its sheet opens.
    struct Shown {
        let pack: PackInfo
        let cover: UIImage?
    }

    enum State { case loading, failed, shown(Shown) }
    private(set) var states: [String: State] = [:]

    func state(_ link: String) -> State? { states[link] }

    func load(_ link: String) async {
        // Once a session: a card that couldn't load stays quiet until the app starts again.
        guard states[link] == nil else { return }
        states[link] = .loading
        guard let core = AppModel.shared.core else { states[link] = .failed; return }
        do {
            let card = try await core.packCard(link: link)
            let cover = await Task.detached { card.cover.flatMap { UIImage(data: $0)?.preparingForDisplay() } }.value
            states[link] = .shown(Shown(pack: card.pack, cover: cover))
        } catch {
            states[link] = .failed
        }
    }
}

/// A message whose text is only a pack link (D-0333): the pack's cover, title and size, with
/// View, opening its sheet. A skeleton while the pack comes; "Sticker pack" if it can't.
struct PackLinkCard: View {
    let link: String
    let ink: Color
    @State private var cards = PackCards.shared
    @Environment(\.sb) private var sb

    var body: some View {
        let state = cards.state(link)
        Button { Nav.shared.sheet = .pack(.link(link)) } label: {
            HStack(spacing: 12) {
                cover(state)
                    .frame(width: 56, height: 56)
                VStack(alignment: .leading, spacing: 3) {
                    switch state {
                    case .shown(let p)?:
                        Text(p.pack.title.isEmpty ? "Sticker pack" : p.pack.title).sbFont(.body, .semibold).foregroundStyle(ink).lineLimit(2)
                        Text(p.pack.items.count == 1 ? "Pack · 1 sticker" : "Pack · \(p.pack.items.count) stickers")
                            .sbFont(.small).foregroundStyle(ink.opacity(0.7))
                    case .failed?:
                        Text("Sticker pack").sbFont(.body, .semibold).foregroundStyle(ink)
                        Text("Tap to open").sbFont(.small).foregroundStyle(ink.opacity(0.7))
                    default:
                        Shimmer(corner: 5).frame(width: 130, height: 16)
                        Shimmer(corner: 5).frame(width: 90, height: 12)
                    }
                }
                Spacer(minLength: 4)
                Text("View")
                    .sbFont(.small, .semibold)
                    .foregroundStyle(sb.onPrimary)
                    .padding(.horizontal, 14)
                    .frame(height: 32)
                    .background(sb.primary, in: Capsule())
            }
            .padding(10)
            .frame(minWidth: 240)
            .background(ink.opacity(0.08), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
            .contentShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        }
        .buttonStyle(PressDim())
        .task(id: link) { await cards.load(link) }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label(state))
        .accessibilityHint("Opens the pack")
        .accessibilityAddTraits(.isButton)
    }

    @ViewBuilder private func cover(_ state: PackCards.State?) -> some View {
        switch state {
        case .shown(let p)?:
            if let cover = p.cover {
                Image(uiImage: cover).resizable().interpolation(.high).scaledToFit()
            } else {
                Text(p.pack.coverItem?.emoji ?? "🙂").font(.system(size: 34))
            }
        case .failed?:
            Glyph(.sticker, size: 26).foregroundStyle(sb.primary)
                .frame(width: 56, height: 56)
                .background(sb.accent, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        default:
            Shimmer(corner: 14)
        }
    }

    private func label(_ state: PackCards.State?) -> String {
        if case .shown(let p)? = state { return "Sticker pack \(p.pack.title), \(p.pack.items.count) stickers" }
        return "Sticker pack"
    }
}
