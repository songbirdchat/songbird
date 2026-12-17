import AVFoundation
import SongbirdCore
import SwiftUI
import UIKit

/// The sticker panel (MSG-57, D-0344): Stickers and GIFs, as WhatsApp's. Emoji come from the
/// system keyboard. Stickers are the tray (search, Recent, Favorites, added packs, making);
/// GIFs are found through Songbird's privacy proxy and sent as an end-to-end encrypted photo.
struct StickerPicker: View {
    let chatId: Data
    let done: () -> Void
    /// Shown in its own sheet (the composer's): no navigation bar over the segments.
    var standalone = false
    /// Opens the sticker maker outside this panel (see `StickerTray.make`).
    var make: (() -> Void)?
    /// Puts a tapped emoticon in the message being written (D-0347); without it, there's no
    /// Emoticons tab.
    var insertEmoticon: ((EmoticonPick) -> Void)?
    @State private var page = Page.stickers
    @Environment(\.sb) private var sb

    enum Page: String { case stickers = "Stickers", emoticons = "Emoticons", gifs = "GIFs" }

    var body: some View {
        VStack(spacing: 0) {
            Picker("Show", selection: $page) {
                Text("Stickers").tag(Page.stickers)
                if insertEmoticon != nil { Text("Emoticons").tag(Page.emoticons) }
                Text("GIFs").tag(Page.gifs)
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, 16)
            .padding(.top, standalone ? 16 : 8)
            .padding(.bottom, 8)
            .onChange(of: page) { _, _ in Haptic.selection() }
            switch page {
            case .gifs: GifGrid(chatId: chatId, done: done)
            case .emoticons: EmoticonGrid { insertEmoticon?($0) }
            case .stickers: StickerTray(chatId: chatId, done: done, make: make)
            }
        }
        .background(sb.bg.ignoresSafeArea())
        .navigationTitle(page.rawValue)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(standalone ? .hidden : .automatic, for: .navigationBar)
    }
}

/// GIFs: trending until something is typed, then a search after a 350 ms pause. A GIF picked
/// is fetched through the proxy and sent as an encrypted photo.
/// GIF search through the privacy proxy: a picked GIF is sent to the chat, or, in the sticker
/// maker, handed over as a file to make a sticker from.
struct GifGrid: View {
    var chatId: Data?
    var done: () -> Void = {}
    /// The maker's way: the GIF's file, fetched through the proxy.
    var picked: ((Data) -> Void)?
    @State private var fetching = false
    @State private var query = ""
    @State private var gifs: [GifInfo] = []
    @State private var next: UInt32?
    @State private var phase = Phase.loading
    @State private var more = false
    @State private var stills: [String: UIImage] = [:]
    @Environment(\.sb) private var sb

    enum Phase { case loading, shown, failed }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Glyph(.search, size: 16).foregroundStyle(sb.mutedFg)
                TextField("Search GIFs", text: $query)
                    .sbFont(.body)
                    .textInputAutocapitalization(.never)
                    .submitLabel(.search)
                    .onChange(of: query) { _, new in
                        if new.count > 64 { query = String(new.prefix(64)) }
                    }
                if !query.isEmpty {
                    IconButton(.close, "Clear search", size: 16) { query = "" }
                }
            }
            .padding(.horizontal, 12)
            .frame(height: 40)
            .background(sb.muted, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
            .padding(.horizontal, 16)
            .padding(.bottom, 8)

            Group {
                switch phase {
                case .loading:
                    ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
                case .failed:
                    EmptyState(icon: .wifiOff, title: "GIFs couldn't be loaded", message: "Try again in a moment.")
                case .shown where gifs.isEmpty:
                    EmptyState(icon: .search, title: "No GIFs found", message: "Try another word.")
                case .shown:
                    ScrollView {
                        LazyVGrid(columns: [GridItem(.flexible(), spacing: 4), GridItem(.flexible(), spacing: 4)], spacing: 4) {
                            ForEach(gifs, id: \.id) { g in
                                Button { pick(g) } label: { tile(g) }
                                    .buttonStyle(PressDim())
                                    .accessibilityLabel("GIF")
                                    .onAppear { if g.id == gifs.last?.id { loadMore() } }
                            }
                        }
                        .padding(.horizontal, 16)
                        if more { ProgressView().padding() }
                    }
                }
            }
            .frame(maxHeight: .infinity)
            .overlay { if fetching { ProgressView().controlSize(.large) } }

            Text("Searches go through Songbird's privacy proxy: the GIF provider never sees who you are.")
                .sbFont(.caption)
                .foregroundStyle(sb.mutedFg)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 24)
                .padding(.vertical, 10)
        }
        .task(id: query) {
            // A short pause after typing, so each key doesn't search.
            if !query.isEmpty { try? await Task.sleep(for: .milliseconds(350)) }
            guard !Task.isCancelled, let core = AppModel.shared.core else { return }
            phase = .loading
            do {
                let page = try await core.gifs(query: query, offset: 0)
                guard !Task.isCancelled else { return }
                gifs = page.gifs
                next = page.next
                phase = .shown
            } catch {
                if !Task.isCancelled { phase = .failed }
            }
        }
    }

    private func tile(_ g: GifInfo) -> some View {
        let ratio = CGFloat(max(g.width, 1)) / CGFloat(max(g.height, 1))
        return Rectangle()
            .fill(sb.secondary)
            .aspectRatio(max(0.6, min(ratio, 1.8)), contentMode: .fit)
            .overlay {
                if let still = stills[g.still] {
                    Image(uiImage: still).resizable().scaledToFill()
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: sb.r.small, style: .continuous))
            .task(id: g.still) {
                guard stills[g.still] == nil, let core = AppModel.shared.core,
                      let data = try? await core.gifFile(path: g.still), let image = UIImage(data: data) else { return }
                stills[g.still] = image
            }
    }

    private func loadMore() {
        guard let offset = next, !more, let core = AppModel.shared.core else { return }
        more = true
        let q = query
        Task {
            defer { more = false }
            guard let page = try? await core.gifs(query: q, offset: offset), q == query else { return }
            let seen = Set(gifs.map(\.id))
            gifs += page.gifs.filter { !seen.contains($0.id) }
            next = page.next
        }
    }

    private func pick(_ g: GifInfo) {
        if let picked {
            guard !fetching else { return }
            fetching = true
            Task {
                defer { fetching = false }
                guard let core = AppModel.shared.core, let data = try? await core.gifFile(path: g.gif) else {
                    toast("The GIF couldn't be fetched.")
                    return
                }
                picked(data)
            }
            return
        }
        guard let chat = chatId else { return }
        done()
        toast("Sending GIF…")
        Task {
            guard let core = AppModel.shared.core else { return }
            guard let data = try? await core.gifFile(path: g.gif), let file = Outgoing.photo(data, hd: true) else {
                toast("The GIF couldn't be fetched.")
                return
            }
            await AppModel.shared.run { _ = try await $0.sendFiles(chat: chat, files: [file], caption: "") }
        }
    }
}

/// Stickers and packs (You → Chats → Stickers and packs): installed packs of each kind, to
/// reorder and remove, adding one from a link, and how GIF search stays private.
struct PacksPage: View {
    @State private var kind = PackKind.stickers
    @State private var packs: [PackInfo] = []
    @State private var link = ""
    @State private var problem: String?
    @State private var adding = false
    @State private var progress = PackProgress(done: 0, total: 0)
    @State private var cancelled = false
    @State private var removing: PackInfo?
    @Environment(\.sb) private var sb

    private static let kinds: [(PackKind, String)] = [(.stickers, "Stickers"), (.scene, "Chat scenes"), (.emoticons, "Emoticons")]
    private var label: String { Self.kinds.first { $0.0 == kind }?.1 ?? "Stickers" }
    /// Packs of the chosen kind. Sound packs added before sound stickers moved into the maker
    /// (D-0345) still work, and are listed with the sticker packs.
    private var ofKind: [PackInfo] { packs.filter { $0.kind == kind || (kind == .stickers && $0.kind == .sounds) } }

    var body: some View {
        SBPage {
            SectionTitle("Your stickers")
            SBGroup {
                NavigationLink { MyStickersPage() } label: {
                    SBRow(title: "My stickers", subtitle: "Packs you're making and packs you added", end: .chevron, danger: false, action: nil, leading: { IconTile(icon: .sticker) }) { EmptyView() }
                }
                .buttonStyle(RowPress())
            }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(Self.kinds, id: \.1) { k, title in
                        Chip(title: title, selected: kind == k) { kind = k }
                    }
                }
                .padding(.horizontal, 16)
            }
            .padding(.top, 12)

            SectionTitle("Preview")
            preview.padding(.horizontal, 16)

            SectionTitle("Installed \(label.lowercased())")
            if ofKind.isEmpty {
                Text("None installed. Add one from a link below.")
                    .sbFont(.small)
                    .foregroundStyle(sb.mutedFg)
                    .padding(.horizontal, 16)
            } else {
                SBGroup {
                    ForEach(Array(ofKind.enumerated()), id: \.element.id) { i, p in
                        row(p, first: i == 0, last: i == ofKind.count - 1)
                    }
                }
            }

            SectionTitle("Add a pack")
            VStack(alignment: .leading, spacing: 6) {
                HStack(alignment: .top, spacing: 8) {
                    SBField(placeholder: "Paste a pack link", text: $link, keyboard: .URL, autocap: .never, autocorrect: false, limit: 2048, submit: add)
                    Button(adding ? "Adding…" : "Add", action: add)
                        .buttonStyle(.sb(.primary, .medium, fill: false))
                        .fixedSize()
                        .disabled(link.trimmingCharacters(in: .whitespaces).isEmpty || adding)
                }
                if adding { installing }
                FieldNote(text: problem ?? "Someone shared a pack with you? Paste its link.", problem: problem != nil)
            }
            .padding(.horizontal, 16)
            Footnote("Packs are encrypted. Their link carries the key, so only people with the link can open them, and Songbird's servers can't see what's inside.")

            SectionTitle("GIFs")
            Banner(tone: .secure, icon: .shieldCheck, text: "GIF searches go through Songbird's privacy proxy, so GIF providers never see who you are. A GIF you send is encrypted like any photo.")
                .padding(.horizontal, 16)
        }
        .navigationTitle("Stickers and packs")
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
        .task(id: adding) {
            // The core counts the pack's objects as they arrive and are checked.
            while adding, !Task.isCancelled {
                if let p = AppModel.shared.core?.packInstallProgress() { progress = p }
                try? await Task.sleep(for: .milliseconds(150))
            }
        }
        .confirmationDialog("Remove “\(removing?.title ?? "")”?", isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }), titleVisibility: .visible) {
            Button("Remove", role: .destructive) { if let p = removing { remove(p) } }
        } message: {
            Text("It leaves your picker. You can add it again from its link.")
        }
    }

    private func row(_ p: PackInfo, first: Bool, last: Bool) -> some View {
        SBRow(title: p.title, subtitle: "\(p.author.isEmpty ? "Unknown author" : p.author) · \(p.items.count) \(p.kind == .scene ? (p.items.count == 1 ? "scene" : "scenes") : "items")", end: .none, danger: false, action: nil, leading: {
            if p.kind == .scene, let first = p.items.first {
                SceneThumb(pack: p.id, object: first.object, corner: sb.r.small).frame(width: 40, height: 40)
            } else {
                Text(p.items.first?.emoji ?? "🧩")
                    .font(.system(size: 22))
                    .frame(width: 40, height: 40)
                    .background(sb.secondary, in: RoundedRectangle(cornerRadius: sb.r.small, style: .continuous))
                    .accessibilityHidden(true)
            }
        }) {
            HStack(spacing: 2) {
                IconButton(.chevronUp, "Move \(p.title) up", size: 18) { move(p, up: true) }.disabled(first)
                IconButton(.chevronDown, "Move \(p.title) down", size: 18) { move(p, up: false) }.disabled(last)
                IconButton(.trash, "Remove \(p.title)", size: 18) { removing = p }
            }
        }
    }

    private var percent: Int {
        progress.total == 0 ? 0 : Int((Double(progress.done) / Double(progress.total) * 100).rounded())
    }

    /// The pack on its way (MSG-94): a ring with its percentage, and Cancel, which keeps nothing.
    private var installing: some View {
        HStack(spacing: 12) {
            ZStack {
                Circle().stroke(sb.border, lineWidth: 3)
                Circle()
                    .trim(from: 0, to: CGFloat(percent) / 100)
                    .stroke(sb.primary, style: StrokeStyle(lineWidth: 3, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                    .animation(.easeOut(duration: 0.2), value: percent)
            }
            .frame(width: 28, height: 28)
            .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 1) {
                Text("Adding pack").sbFont(.body, .medium).foregroundStyle(sb.fg)
                Text("\(percent)%").sbFont(.small).foregroundStyle(sb.mutedFg).monospacedDigit()
            }
            Spacer()
            Button("Cancel") {
                cancelled = true
                AppModel.shared.core?.cancelPackInstall()
            }
                .buttonStyle(.sb(.ghost, .small))
        }
        .padding(.vertical, 6)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Adding pack, \(percent)%")
    }

    /// The picker as the composer shows it (MSG-94): this kind's packs as tabs, and the first
    /// pack's items in a grid.
    @ViewBuilder private var preview: some View {
        SBCard(padding: 12) {
            if let first = ofKind.first {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        ForEach(ofKind, id: \.id) { p in
                            item(p, p.items.first, size: 32, font: 18)
                                .background(p.id == first.id ? sb.accent : .clear, in: RoundedRectangle(cornerRadius: sb.r.small, style: .continuous))
                                .accessibilityLabel(p.title)
                        }
                    }
                    Divider()
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 52), spacing: 4)], alignment: .leading, spacing: 4) {
                        ForEach(first.items, id: \.object) { i in
                            item(first, i, size: 52, font: 28)
                                .background(sb.secondary, in: RoundedRectangle(cornerRadius: sb.r.small, style: .continuous))
                                .accessibilityLabel(first.kind == .scene ? "Scene" : "Sticker \(i.emoji)")
                        }
                    }
                }
            } else {
                Text("Nothing to preview yet.").sbFont(.small).foregroundStyle(sb.mutedFg)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    /// One pack item: its artwork once fetched, else its emoji.
    private func item(_ p: PackInfo, _ i: PackItem?, size: CGFloat, font: CGFloat) -> some View {
        Group {
            if let i, p.kind == .scene {
                SceneThumb(pack: p.id, object: i.object, corner: 6).padding(2)
            } else if let i, p.kind != .sounds {
                StickerArtView(key: .pack(p.id, i.object), emoji: i.emoji).padding(4)
            } else {
                Text(i?.emoji ?? "🧩").font(.system(size: font))
            }
        }
        .frame(width: size, height: size)
    }

    private func load() async {
        packs = (try? await AppModel.shared.core?.packs()) ?? []
    }

    private func add() {
        let l = link.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !l.isEmpty, !adding, let core = AppModel.shared.core else { return }
        adding = true
        progress = PackProgress(done: 0, total: 0)
        cancelled = false
        problem = nil
        Task {
            defer { adding = false }
            do {
                let p = try await core.installPack(link: l)
                link = ""
                kind = p.kind
                await load()
                toast("Added \(p.title)")
            } catch {
                // Cancelled: nothing was kept, and nothing went wrong.
                if !cancelled { problem = explain(error) }
            }
        }
    }

    private func move(_ p: PackInfo, up: Bool) {
        Task {
            await AppModel.shared.run { try await $0.movePack(pack: p.id, up: up) }
            await load()
        }
    }

    private func remove(_ p: PackInfo) {
        Task {
            await AppModel.shared.run { try await $0.removePack(pack: p.id) }
            await load()
            toast("Removed \(p.title)")
        }
    }
}

// MARK: - In the chat

/// Where a sticker's sound comes from (D-0345).
enum StickerSoundSource: Hashable {
    case message(author: Data, id: Data)
    case saved(StickerRef)
    case pack(Data, UInt32)
    case draft(Data, Data)
    /// Bytes already checked (the maker's).
    case checked(Data)
}

/// Stickers' sounds (D-0345): never on their own, only on a tap; once; one at a time; in the
/// ambient session, so the silent switch mutes them and other audio carries on; and never
/// during a call or over a voice message.
@MainActor
final class StickerSoundPlayer {
    static let shared = StickerSoundPlayer()
    private var player: AVAudioPlayer?
    /// Sounds fetched lately, by their source, so a second tap doesn't ask the core again.
    private var fetched: [StickerSoundSource: Data] = [:]

    /// Plays a sticker's sound, fetched (and checked by the core) first.
    func play(_ source: StickerSoundSource) async {
        guard AppModel.shared.call == nil, VoicePlayer.shared.playing == nil else { return }
        if let data = fetched[source] { play(data); return }
        guard let core = AppModel.shared.core else { return }
        let data: Data?
        switch source {
        case .message(let a, let i): data = try? await core.messageStickerSound(author: a, id: i)
        case .saved(let r): data = try? await core.savedStickerSound(sticker: r)
        case .pack(let p, let o): data = try? await core.packStickerSound(pack: p, object: o)
        case .draft(let d, let s): data = try? await core.draftStickerSound(draft: d, sticker: s)
        case .checked(let d): data = d
        }
        guard let data else { toast("Couldn't play the sound."); return }
        if fetched.count > 24 { fetched.removeAll() }
        fetched[source] = data
        play(data)
    }

    /// Drops a fetched sound that has changed (a pack being made).
    func forget(_ source: StickerSoundSource) { fetched[source] = nil }

    func play(_ data: Data) {
        // A call or a voice message keeps the audio session as it is.
        guard AppModel.shared.call == nil, VoicePlayer.shared.playing == nil else { return }
        player?.stop()
        // Mixes with what's playing and follows the silent switch, as a sticker should.
        try? AVAudioSession.sharedInstance().setCategory(.ambient)
        guard let p = try? AVAudioPlayer(data: data) else { toast("Couldn't play the sound."); return }
        p.numberOfLoops = 0
        p.play()
        player = p
    }

    func stop() {
        player?.stop()
        player = nil
    }
}
