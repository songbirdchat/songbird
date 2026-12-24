import AVFoundation
import SongbirdCore
import SwiftUI
import UIKit

/// The sticker panel: Stickers and GIFs, as WhatsApp's. Emoji come from the
/// system keyboard. Stickers are the tray (search, Recent, Favorites, added packs, making);
/// GIFs are found through Songbird's privacy proxy and sent as an end-to-end encrypted photo.
struct StickerPicker: View {
    let chatId: Data
    let done: () -> Void
    /// Shown in its own sheet (the composer's): no navigation bar over the segments.
    var standalone = false
    /// Opens the sticker maker outside this panel (see `StickerTray.make`).
    var make: (() -> Void)?
    /// Puts a tapped emoticon in the message being written; without it, there's no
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
    private static let categories: [(symbol: String, label: String, term: String)] = [
        ("clock", "Recent", "recent"), ("star", "Favorites", "stars"),
        ("chart.line.uptrend.xyaxis", "Trending", ""), ("face.smiling", "Funny", "funny"),
        ("heart", "Love", "love"), ("cloud.rain", "Sad", "sad"),
        ("hand.thumbsup", "Yes", "thumbs up"), ("party.popper", "Celebrate", "celebrate"),
        ("hand.wave", "Hello", "hello"), ("hands.clap", "Bravo", "applause"),
        ("hands.sparkles", "Thanks", "thank you"), ("pawprint", "Cute", "cute animals"),
        ("birthday.cake", "Birthday", "happy birthday"), ("moon.stars", "Good night", "good night"),
        ("hand.thumbsdown", "No", "nope"), ("face.dashed", "Wow", "surprised"),
        ("flame", "Angry", "angry"), ("figure.2", "Hugs", "hug"), ("eyes", "Seriously?", "eye roll")
    ]
    @State private var category: String? = ""
    private var shelf: GifShelf { AppModel.shared.gifShelf }
    private var local: Bool { category == "recent" || category == "stars" }
    private var entries: [GifShelf.Entry] { local ? shelf.entries(category ?? "") : [] }
    private var term: String { category ?? query.trimmingCharacters(in: .whitespacesAndNewlines) }
    @State private var preview: GifInfo?
    @State private var generation = 0
    @State private var retry = 0
    @State private var moreFailed = false
    @State private var query = ""
    @State private var gifs: [GifInfo] = []
    @State private var next: UInt32?
    @State private var phase = Phase.loading
    @State private var more = false
    @Environment(\.sb) private var sb

    enum Phase { case loading, shown, failed }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Glyph(.search, size: 16).foregroundStyle(sb.mutedFg)
                TextField("Search GIFs", text: Binding(get: { query }, set: {
                    query = $0
                    category = $0.isEmpty ? "" : nil
                }))
                    .sbFont(.body)
                    .textInputAutocapitalization(.never)
                    .submitLabel(.search)
                    .onChange(of: query) { _, new in
                        if new.unicodeScalars.count > 64 { query = String(new.unicodeScalars.prefix(64)) }
                    }
                if !query.isEmpty {
                    IconButton(.close, "Clear search", size: 16) { query = ""; category = "" }
                }
            }
            .padding(.horizontal, 12)
            .frame(height: 40)
            .background(sb.muted, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
            .padding(.horizontal, 16)
            .padding(.bottom, 8)

            if local {
                HStack {
                    Text(category == "recent" ? "Recent · On this device" : "Favorites · On this device")
                        .sbFont(.small, .semibold)
                    Spacer()
                    if category == "recent" && !entries.isEmpty {
                        Button("Clear") { shelf.clearRecent() }
                    }
                }.padding(.horizontal, 16).padding(.bottom, 8)
            }
            Group {
                if local {
                    if entries.isEmpty {
                        EmptyState(icon: category == "recent" ? .clock : .star,
                                   title: category == "recent" ? "No recent GIFs" : "No favorites yet",
                                   message: category == "recent" ? "GIFs you send appear here." : "Open a GIF and tap the star.")
                    } else { results(entries.map(\.gif)) }
                } else {
                    switch phase {
                    case .loading: ProgressView()
                    case .failed: Button("Couldn’t load GIFs · Try again") { retry += 1 }
                    case .shown where gifs.isEmpty:
                        EmptyState(icon: .search, title: "No GIFs found", message: "Try another word.")
                    case .shown: results(gifs)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    ForEach(Self.categories, id: \.term) { item in
                        let selected = item.term == category
                        Button {
                            category = item.term
                            query = ""
                            UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
                        } label: {
                            Image(systemName: item.symbol).font(.system(size: 20, weight: .medium))
                                .frame(width: 44, height: 44)
                                .foregroundStyle(selected ? sb.fg : sb.mutedFg)
                                .background(selected ? sb.muted : Color.clear, in: Circle())
                        }
                        .buttonStyle(PressDim())
                        .accessibilityLabel(item.label)
                        .accessibilityAddTraits(selected ? .isSelected : [])
                    }
                }.padding(.horizontal, 8)
            }.fixedSize(horizontal: false, vertical: true).padding(.top, 4)
            Text("Powered by GIPHY  ·  Private search via Songbird")
                .sbFont(.caption).foregroundStyle(sb.mutedFg).padding(.vertical, 4)
        }
        .sheet(isPresented: Binding(get: { preview != nil }, set: { if !$0 { preview = nil } })) {
            if let gif = preview {
                GifPreview(gif: gif, cached: entries.first { $0.gif.id == gif.id }?.data, makingSticker: picked != nil) { bytes, original, caption in
                    await pick(bytes, gif: gif, original: original, caption: caption)
                }.presentationDetents([.medium, .large])
            }
        }
        .task(id: ObjectIdentifier(shelf)) { shelf.load() }
        .task(id: "\(retry)/\(local)/\(term)") {
            generation += 1
            let current = generation
            let term = self.term
            phase = .loading
            more = false
            moreFailed = false
            next = nil
            gifs.removeAll()
            guard !local else { return }
            if !Self.categories.contains(where: { $0.term == term }) { try? await Task.sleep(for: .milliseconds(350)) }
            guard !Task.isCancelled else { return }
            guard let core = AppModel.shared.core else { phase = .failed; return }
            do {
                let page = try await core.gifs(query: term, offset: 0)
                guard !Task.isCancelled, generation == current else { return }
                var seen = Set<String>()
                gifs = page.gifs.filter { seen.insert($0.id).inserted }
                next = page.next
                phase = .shown
            } catch {
                if !Task.isCancelled && generation == current { phase = .failed }
            }
        }
    }

    private func results(_ items: [GifInfo]) -> some View {
        let ratios = items.map { max(0.55, min(2, CGFloat($0.width) / CGFloat(max(1, $0.height)))) }
        let columns = GifLayout.columns(ratios)
        return ScrollView {
            HStack(alignment: .top, spacing: 4) {
                ForEach(0..<3, id: \.self) { column in
                    LazyVStack(spacing: 4) {
                        ForEach(columns[column].map { items[$0] }, id: \.id) { gif in
                            Button { preview = gif } label: {
                                GifThumbnail(gif: gif, cached: entries.first { $0.gif.id == gif.id }?.data,
                                             active: preview == nil)
                            }
                            .buttonStyle(PressDim())
                            .accessibilityLabel("Preview GIF")
                            .onAppear { if !local && gif.id == items.last?.id { loadMore() } }
                        }
                    }.frame(maxWidth: .infinity)
                }
            }.padding(.horizontal, 8)
            if more { ProgressView().padding() }
            if moreFailed { Button("Try loading more", action: loadMore).padding() }
        }
        .scrollDismissesKeyboard(.immediately)
        .id(generation)
    }

    private func loadMore() {
        guard let offset = next, !more, let core = AppModel.shared.core else { return }
        more = true
        let q = term
        let current = generation
        moreFailed = false
        Task {
            let page = try? await core.gifs(query: q, offset: offset)
            guard generation == current, q == term, !local else { return }
            more = false
            guard let page else { moreFailed = true; return }
            var seen = Set(gifs.map(\.id))
            let fresh = page.gifs.filter { seen.insert($0.id).inserted }
            gifs += fresh
            next = page.next.flatMap { $0 > offset && $0 < 5000 ? $0 : nil }
            moreFailed = fresh.isEmpty && next != nil
        }
    }

    private func pick(_ data: Data, gif: GifInfo, original: Data, caption: String) async {
        if let picked { preview = nil; picked(data); return }
        guard let chat = chatId, let file = Outgoing.photo(data, hd: true) else {
            toast("The GIF couldn’t be prepared.")
            return
        }
        let history = shelf
        let sent = await AppModel.shared.run { _ = try await $0.sendFiles(chat: chat, files: [file], caption: caption) }
        guard sent else { return }
        if let target = AppModel.shared.chat(chat.composerRecipient), !target.locked, target.timerSecs == 0 {
            history.used(.init(gif: gif, data: original))
        }
        preview = nil
        done()
    }
}

private struct GifThumbnail: View {
    let gif: GifInfo
    let cached: Data?
    let active: Bool
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduced
    @State private var bytes: Data?
    @State private var failed = false

    var body: some View {
        let autoplay = !reduced && Playful.on
        let path = autoplay ? gif.gif : gif.still
        return sb.secondary
            .aspectRatio(max(0.55, min(2, CGFloat(gif.width) / CGFloat(max(1, gif.height)))), contentMode: .fit)
            .overlay {
                if let data = cached ?? bytes {
                    if data.starts(with: "GIF8".utf8) {
                        GifPlayer(data: data, fill: true, maxSide: 320, active: active).id(path)
                    } else if let still = UIImage(data: data) {
                        Image(uiImage: still).resizable().scaledToFill()
                    }
                } else if failed { Image(systemName: "arrow.clockwise") }
            }
            .clipShape(RoundedRectangle(cornerRadius: 5, style: .continuous))
            .contentShape(Rectangle())
            .task(id: path) {
                guard cached == nil else { return }
                failed = false
                try? await Task.sleep(for: .milliseconds(130))
                guard !Task.isCancelled, let core = AppModel.shared.core else { return }
                var result = try? await core.gifFile(path: path)
                if result == nil && autoplay && !Task.isCancelled { result = try? await core.gifFile(path: gif.still) }
                guard !Task.isCancelled else { return }
                bytes = result
                failed = result == nil
            }
            .onDisappear { bytes = nil }
    }
}

private struct GifPreview: View {
    let gif: GifInfo
    let cached: Data?
    let makingSticker: Bool
    let send: (Data, Data, String) async -> Void
    @State private var caption = ""
    @State private var discard = false
    private var changed: Bool { edited != nil || !caption.isEmpty }
    private var words: String { caption.trimmingCharacters(in: .whitespacesAndNewlines) }
    @State private var editing = false
    @State private var recipe = PhotoRecipe()
    @State private var edited: Data?
    @State private var revision = 0
    @Environment(\.dismiss) private var dismiss
    @State private var file: Data?
    @State private var ready = false
    @State private var failed = false
    @State private var attempt = 0
    @State private var sent = false
    private var shelf: GifShelf { AppModel.shared.gifShelf }

    var body: some View {
        NavigationStack {
            Group {
                if failed { Button("Retry preview") { attempt += 1 } }
                else if let file {
                    GifPlayer(data: edited ?? file, controls: true, onReady: { ready = true })
                        .id(revision)
                        .clipShape(RoundedRectangle(cornerRadius: 16))
                } else { ProgressView() }
            }
            .padding()
            .safeAreaInset(edge: .bottom) {
                VStack(spacing: 8) {
                    HStack {
                        Text("Powered by GIPHY").font(.caption).foregroundStyle(.secondary)
                        if edited != nil {
                            Button("Revert") {
                                ready = false
                                edited = nil
                                recipe = PhotoRecipe()
                                revision += 1
                            }
                        }
                    }
                    if !makingSticker && file != nil {
                        TextField("Add a caption", text: $caption, axis: .vertical)
                            .textFieldStyle(.roundedBorder).lineLimit(1...3)
                        if words.utf8.count > 4096 { Text("Caption too long").font(.caption).foregroundStyle(.red) }
                    }
                }.padding(.horizontal).disabled(sent)
            }
            .navigationTitle("GIF preview")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Back") { if changed { discard = true } else { dismiss() } }.disabled(sent)
                }
                if !makingSticker {
                    ToolbarItem(placement: .primaryAction) {
                        Button("Edit") { editing = true }.disabled(!ready || sent)
                    }
                }
                ToolbarItem(placement: .primaryAction) {
                    Button {
                        if let file { shelf.toggle(.init(gif: gif, data: file)) }
                    } label: { Image(systemName: shelf.saved(gif.id) ? "star.fill" : "star") }
                    .accessibilityLabel(shelf.saved(gif.id) ? "Remove from favorites" : "Add to favorites")
                    .disabled(!ready || !shelf.ready)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(makingSticker ? "Use GIF" : "Send") {
                        guard !sent, let file else { return }
                        sent = true
                        Task {
                            await send(edited ?? file, file, words)
                            sent = false
                        }
                    }.disabled(!ready || sent || words.utf8.count > 4096)
                }
            }
        }
        .interactiveDismissDisabled(changed || sent)
        .confirmationDialog("Discard changes?", isPresented: $discard) {
            Button("Discard changes", role: .destructive) { dismiss() }
        }
        .fullScreenCover(isPresented: $editing) {
            if let file {
                ChatPhotoEditor(data: file, hd: AppModel.shared.settings?.hdUploads ?? false,
                                initial: recipe, tool: .trim) { changes, result in
                    recipe = changes
                    edited = result.bytes
                    ready = false
                    revision += 1
                }
            }
        }
        .task(id: attempt) {
            failed = false
            if let cached { file = cached; return }
            guard let bytes = try? await AppModel.shared.core?.gifFile(path: gif.gif), !Task.isCancelled,
                  bytes.starts(with: "GIF8".utf8) else { failed = true; return }
            file = bytes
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
    /// still work, and are listed with the sticker packs.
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

    /// The pack on its way: a ring with its percentage, and Cancel, which keeps nothing.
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

    /// The picker as the composer shows it: this kind's packs as tabs, and the first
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

/// Where a sticker's sound comes from.
enum StickerSoundSource: Hashable {
    case message(author: Data, id: Data)
    case saved(StickerRef)
    case pack(Data, UInt32)
    case draft(Data, Data)
    /// Bytes already checked (the maker's).
    case checked(Data)
}

/// Stickers' sounds: never on their own, only on a tap; once; one at a time; in the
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
