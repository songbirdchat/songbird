import PhotosUI
import SongbirdCore
import SwiftUI
import UniformTypeIdentifiers

/// My stickers (D-0344): packs being made, packs added (drag to reorder, remove, share, delete
/// one's own from Songbird), and opening a pack from its link.
struct MyStickersPage: View {
    /// The chat the tray was opened in, for sending from a pack being made.
    var chatId: Data?
    @State private var model = AppModel.shared
    @State private var creating = false
    @State private var openDraft: Data?
    @State private var packSheet: PackSource?
    @State private var link = ""
    @State private var linkProblem: String?
    @State private var deletingDraft: DraftPack?
    @State private var deletingFromServer: PackInfo?
    @State private var sharing: String?
    @State private var importingPack = false
    @State private var importProgress: (done: Int, total: Int)?
    @Environment(\.sb) private var sb

    private var added: [PackInfo] { model.shelf.packs.filter { $0.kind == .stickers } }

    var body: some View {
        List {
            draftsSection
            packsSection
            linkSection
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .background(sb.bg.ignoresSafeArea())
        .navigationTitle("My stickers")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { if added.count > 1 { EditButton() } }
        .navigationDestination(isPresented: $creating) {
            NewPackForm(kinds: [.stickers, .scene, .emoticons]) { kind, title, author in
                guard let id = await model.ask({ try await $0.createDraftOf(kind: kind, title: title, author: author) }) else { return false }
                Task {
                    // Over the form once it's gone: the new pack, ready for stickers.
                    try? await Task.sleep(for: .milliseconds(450))
                    openDraft = id
                }
                return true
            }
        }
        .navigationDestination(item: $openDraft.sheeted) { DraftScreen(draftId: $0.value, chatId: chatId) }
        .sheet(item: $packSheet.sheeted) { PackSheet(source: $0.value, chatId: chatId) }
        .sheet(item: $sharing.sheeted) { ActivitySheet(items: [$0.value]).presentationDetents([.medium, .large]) }
        .confirmationDialog("Delete “\(deletingDraft?.title ?? "")”?", isPresented: Binding(get: { deletingDraft != nil }, set: { if !$0 { deletingDraft = nil } }), titleVisibility: .visible) {
            Button("Delete pack", role: .destructive) {
                if let d = deletingDraft { Task { await model.run { try await $0.deleteDraft(draft: d.id) } } }
            }
        } message: {
            Text(deletingDraft?.shared == true ? "The stickers you're making go from this device. The shared pack stays added, and its link keeps working." : "Its stickers go from this device. This can't be undone.")
        }
        .confirmationDialog("Delete “\(deletingFromServer?.title ?? "")” from Songbird?", isPresented: Binding(get: { deletingFromServer != nil }, set: { if !$0 { deletingFromServer = nil } }), titleVisibility: .visible) {
            Button("Delete from Songbird", role: .destructive) {
                if let p = deletingFromServer {
                    Task { if await model.run({ try await $0.deletePackFromServer(pack: p.id) }) { toast("\(p.title) was deleted from Songbird") } }
                }
            }
        } message: {
            Text("Nobody can open or add it from its link any more. Stickers already sent stay in their chats.")
        }
    }

    private var draftsSection: some View {
        Section {
            ForEach(model.shelf.drafts, id: \.id) { d in
                // The app's stacks keep a typed path, so the page opens through `openDraft`.
                Button { openDraft = d.id } label: {
                    HStack(spacing: 12) {
                        DraftCover(draft: d).frame(width: 44, height: 44)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(d.title.isEmpty ? "Untitled pack" : d.title).sbFont(.body).foregroundStyle(sb.fg).lineLimit(1)
                            Text(DraftPack.line(d)).sbFont(.small).foregroundStyle(sb.mutedFg)
                        }
                        Spacer(minLength: 0)
                        Glyph(.chevronRight, size: 14).foregroundStyle(sb.mutedFg)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .swipeActions {
                    Button(role: .destructive) { deletingDraft = d } label: { Label("Delete", image: Icon.trash.rawValue) }
                }
                .listRowBackground(sb.card)
            }
            Button { creating = true } label: {
                HStack(spacing: 12) {
                    IconTile(icon: .plus)
                    Text("New pack").sbFont(.body).foregroundStyle(sb.primary)
                }
            }
            .listRowBackground(sb.card)
            Button { importingPack = true } label: {
                HStack(spacing: 12) {
                    IconTile(icon: .file)
                    Text("Import a pack file").sbFont(.body).foregroundStyle(sb.primary)
                    Spacer(minLength: 0)
                    if let p = importProgress {
                        Text("\(p.done) of \(p.total)").sbFont(.small).foregroundStyle(sb.mutedFg).monospacedDigit()
                        ProgressView()
                    }
                }
            }
            .disabled(importProgress != nil)
            .listRowBackground(sb.card)
        } header: {
            Text("Packs you're making")
        } footer: {
            Text("Make stickers, a chat scene or emoticons from your photos, then share the pack with a link. Until then it stays on this device. A pack file (.wastickers or a zip of PNG and WebP stickers) becomes a pack you're making.")
        }
        .fileImporter(isPresented: $importingPack, allowedContentTypes: [.wastickers, .zip]) { result in
            guard case .success(let url) = result else { return }
            Task { await importPack(url) }
        }
    }

    /// A pack file someone brought, read on this phone, as a new pack being made.
    private func importPack(_ url: URL) async {
        let ok = url.startAccessingSecurityScopedResource()
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        let data = size <= PackFile.maxTotal ? try? Data(contentsOf: url) : nil
        if ok { url.stopAccessingSecurityScopedResource() }
        guard let data else { toast("That file couldn't be read, or is too big."); return }
        guard let pack = await Task.detached(priority: .userInitiated, operation: { PackFile.read(data) }).value, !pack.stickers.isEmpty else {
            toast("No stickers were found in that file.")
            return
        }
        let name = (url.deletingPathExtension().lastPathComponent)
        let title = String((pack.title.isEmpty ? name : pack.title).prefix(64))
        guard let id = await model.ask({ try await $0.createDraft(title: title, author: String(pack.author.prefix(64))) }) else { return }
        let files = Array(pack.stickers.prefix(StickerLimits.perPack))
        importProgress = (0, files.count)
        let result = await StickerImport.add(files, to: id) { n in importProgress = (n, files.count) }
        importProgress = nil
        StickerImport.report(result, skipped: pack.stickers.count - files.count)
        openDraft = id
    }

    private var packsSection: some View {
        Section {
            if added.isEmpty {
                Text("Packs you add show here. Open a pack link, or tap a sticker someone sent from a pack.")
                    .sbFont(.small).foregroundStyle(sb.mutedFg)
                    .listRowBackground(sb.card)
            }
            ForEach(added, id: \.id) { p in
                Button { packSheet = .added(p.id) } label: {
                    HStack(spacing: 12) {
                        StickerArtView(key: p.coverItem.map { .pack(p.id, $0.object) }, emoji: p.coverItem?.emoji ?? "")
                            .frame(width: 44, height: 44)
                        VStack(alignment: .leading, spacing: 2) {
                            HStack(spacing: 6) {
                                Text(p.title).sbFont(.body).foregroundStyle(sb.fg).lineLimit(1)
                                if p.own { Tag(text: "Yours", tone: sb.primary) }
                            }
                            Text(subtitle(p)).sbFont(.small).foregroundStyle(sb.mutedFg).lineLimit(1)
                        }
                        Spacer(minLength: 0)
                    }
                }
                .swipeActions {
                    Button(role: .destructive) { PackCommands.remove(p) } label: { Label("Remove", image: Icon.trash.rawValue) }
                    Button { share(p) } label: { Label("Share", image: Icon.share.rawValue) }.tint(sb.primary)
                }
                .contextMenu {
                    Button { share(p) } label: { Label("Share link", image: Icon.share.rawValue) }
                    Button { copy(p) } label: { Label("Copy link", image: Icon.copy.rawValue) }
                    Divider()
                    Button(role: .destructive) { PackCommands.remove(p) } label: { Label("Remove", image: Icon.trash.rawValue) }
                    if p.own {
                        Button(role: .destructive) { Haptic.warning(); deletingFromServer = p } label: { Label("Delete from Songbird", image: Icon.trash.rawValue) }
                    }
                }
                .accessibilityHint("Opens the pack")
                .listRowBackground(sb.card)
            }
            .onMove(perform: move)
        } header: {
            Text("Added packs")
        } footer: {
            if added.count > 1 { Text("Hold and drag a pack to change its place in the tray. Your other devices follow.") }
        }
    }

    private var linkSection: some View {
        Section {
            HStack(spacing: 8) {
                TextField("Paste a pack link", text: $link)
                    .keyboardType(.URL)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .onSubmit(open)
                Button("Open", action: open)
                    .disabled(link.trimmingCharacters(in: .whitespaces).isEmpty)
            }
            .listRowBackground(sb.card)
        } header: {
            Text("Open a pack")
        } footer: {
            Text(linkProblem ?? "Someone shared a pack? Paste its link to see it before you add it.")
                .foregroundStyle(linkProblem == nil ? sb.mutedFg : sb.destructive)
        }
    }

    private func subtitle(_ p: PackInfo) -> String {
        let n = p.items.count == 1 ? "1 sticker" : "\(p.items.count) stickers"
        return p.author.isEmpty ? n : "\(p.author) · \(n)"
    }

    private func move(_ from: IndexSet, _ to: Int) {
        var order = added.map(\.id)
        order.move(fromOffsets: from, toOffset: to)
        // The other kinds keep their places after the sticker packs.
        let rest = model.shelf.packs.map(\.id).filter { !order.contains($0) }
        let all = order + rest
        Haptic.selection()
        Task { await model.run { try await $0.orderPacks(order: all) } }
    }

    private func share(_ p: PackInfo) {
        Task { if let l = await model.ask({ try await $0.packLink(pack: p.id) }) { sharing = l } }
    }

    private func copy(_ p: PackInfo) {
        Task { if let l = await model.ask({ try await $0.packLink(pack: p.id) }) { copySecret(l, done: "Link copied") } }
    }

    private func open() {
        let l = link.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !l.isEmpty else { return }
        guard PackLink.matches(l) else { linkProblem = "That isn't a sticker pack link."; return }
        linkProblem = nil
        link = ""
        packSheet = .link(l)
    }
}

// MARK: - A pack being made

/// A pack being made: its name, its stickers (drag to reorder, tap to edit), adding more, and
/// sharing it (or sharing its changes).
struct DraftPage: View {
    let draftId: Data
    var chatId: Data?
    @State private var model = AppModel.shared
    @State private var title = ""
    @State private var author = ""
    @State private var order: [Data] = []
    @State private var dragging: Data?
    @State private var editing: Data?
    @State private var pickingPhotos = false
    @State private var photos: [PhotosPickerItem] = []
    @State private var pickingFiles = false
    @State private var pickingFavorites = false
    @State private var maker: MakerStart?
    @State private var batch: (done: Int, total: Int)?
    @State private var publishing = false
    @State private var deleting = false
    @State private var loaded = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    private var draft: DraftPack? { model.shelf.drafts.first { $0.id == draftId } }
    private var room: Int { StickerLimits.perPack - (draft?.stickers.count ?? 0) }
    private let columns = Array(repeating: GridItem(.flexible(), spacing: 8), count: 4)

    var body: some View {
        Group {
            if let d = draft { content(d) } else { gone }
        }
        .background(sb.bg.ignoresSafeArea())
        .navigationTitle(draft.map { $0.title.isEmpty ? "Untitled pack" : $0.title } ?? "Pack")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if let d = draft {
                ToolbarItem(placement: .primaryAction) {
                    Menu {
                        if let link = d.publishedLink {
                            ShareLink(item: link) { Label("Share link", image: Icon.share.rawValue) }
                            Button { copySecret(link, done: "Link copied") } label: { Label("Copy link", image: Icon.copy.rawValue) }
                        }
                        Button(role: .destructive) { Haptic.warning(); deleting = true } label: { Label("Delete pack", image: Icon.trash.rawValue) }
                    } label: { Glyph(.more, size: 22) }
                    .accessibilityLabel("More")
                }
            }
        }
        .onChange(of: draft?.stickers.map(\.id), initial: true) { _, ids in
            guard dragging == nil, let ids else { return }
            withAnimation(SBMotion.settle(reduce: reduce)) { order = ids }
        }
        .onAppear {
            guard !loaded, let d = draft else { return }
            loaded = true
            title = d.title
            author = d.author
        }
        .onDisappear(perform: saveDetails)
        .sheet(item: $editing.sheeted) { s in
            if let d = draft, let sticker = d.stickers.first(where: { $0.id == s.value }) {
                DraftStickerSheet(draft: d, sticker: sticker, chatId: chatId)
            }
        }
        .sheet(isPresented: $pickingFavorites) { FavoritesPicker(draftId: draftId, room: room) }
        .sheet(isPresented: $publishing) { if let d = draft { PublishSheet(draft: d, chatId: chatId) } }
        .fullScreenCover(item: $maker.sheeted) { s in
            StickerMaker(target: MakerTarget(chat: nil, draft: draftId), start: s.value) { _ in maker = nil }
        }
        .photosPicker(isPresented: $pickingPhotos, selection: $photos, maxSelectionCount: max(1, room), matching: .any(of: [.images, .videos, .livePhotos]), preferredItemEncoding: .current)
        .onChange(of: photos) { _, items in
            guard !items.isEmpty else { return }
            photos = []
            if items.count == 1 {
                Task {
                    if PickedClip.moves(items[0]) {
                        if let url = await PickedClip.video(from: items[0]) { maker = .clip(url) } else { toast("That clip couldn't be read.") }
                    } else if let data = try? await items[0].loadTransferable(type: Data.self) { open(data) } else { toast("That photo couldn't be read.") }
                }
            } else {
                let pictures = items.filter { !PickedClip.moves($0) }
                if pictures.count < items.count { toast("Clips are made into stickers one at a time.") }
                guard !pictures.isEmpty else { return }
                Task { await addMany(pictures.prefix(room).map { item in { try? await item.loadTransferable(type: Data.self) } }) }
            }
        }
        .fileImporter(isPresented: $pickingFiles, allowedContentTypes: [.image, .gif, .movie, .wastickers, .zip], allowsMultipleSelection: true) { result in
            guard case .success(let urls) = result, !urls.isEmpty else { return }
            // A clip opens the maker; a pack file adds its stickers here.
            if urls.count == 1, let type = try? urls[0].resourceValues(forKeys: [.contentTypeKey]).contentType {
                let url = urls[0]
                if type.conforms(to: .movie) {
                    let ok = url.startAccessingSecurityScopedResource()
                    defer { if ok { url.stopAccessingSecurityScopedResource() } }
                    let mine = MakerFiles.fresh(url.pathExtension.isEmpty ? "mov" : url.pathExtension)
                    if (try? FileManager.default.copyItem(at: url, to: mine)) != nil { maker = .clip(mine) } else { toast("That video couldn't be read.") }
                    return
                }
                if type.conforms(to: .zip) {
                    Task { await importPackFile(url) }
                    return
                }
            }
            let readers: [() async -> Data?] = urls.prefix(room).map { url in
                {
                    let ok = url.startAccessingSecurityScopedResource()
                    defer { if ok { url.stopAccessingSecurityScopedResource() } }
                    // Its size first: nothing past 20 MiB is read.
                    let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
                    guard size <= StickerLimits.pictureBytes else { return nil }
                    return try? Data(contentsOf: url)
                }
            }
            if readers.count == 1 {
                Task {
                    guard let data = await readers[0]() else { toast("That file couldn't be read, or is over 20 MB."); return }
                    // An animated file opens the maker as a clip; a still one too.
                    open(data)
                }
            } else {
                Task { await addMany(readers) }
            }
        }
        .confirmationDialog("Delete this pack?", isPresented: $deleting, titleVisibility: .visible) {
            Button("Delete pack", role: .destructive) {
                Task { if await model.run({ try await $0.deleteDraft(draft: draftId) }) { dismiss() } }
            }
        } message: {
            Text(draft?.shared == true ? "The stickers you're making go from this device. The shared pack stays added, and its link keeps working." : "Its stickers go from this device. This can't be undone.")
        }
    }

    private var gone: some View {
        EmptyState(icon: .sticker, title: "Pack not found", message: "This pack was deleted.")
            .frame(maxHeight: .infinity)
    }

    private func content(_ d: DraftPack) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                SectionTitle("Name", inset: 16)
                VStack(spacing: 8) {
                    SBField(placeholder: "Pack name", text: $title, autocap: .words, submit: saveDetails)
                        .onChange(of: title) { _, t in if t.bytes > StickerLimits.titleBytes { title = t.clipped(bytes: StickerLimits.titleBytes) } }
                    SBField(placeholder: "Made by (optional)", text: $author, autocap: .words, submit: saveDetails)
                        .onChange(of: author) { _, t in if t.bytes > StickerLimits.titleBytes { author = t.clipped(bytes: StickerLimits.titleBytes) } }
                }
                .padding(.horizontal, 16)

                HStack {
                    SectionTitle("Stickers · \(d.stickers.count) of \(StickerLimits.perPack)", inset: 16)
                    Spacer()
                }
                if d.stickers.isEmpty {
                    EmptyState(icon: .sticker, title: "No stickers yet", message: "Add photos and Songbird cuts out their subject, or make one in the editor.")
                } else {
                    LazyVGrid(columns: columns, spacing: 8) {
                        ForEach(order, id: \.self) { id in
                            if let s = d.stickers.first(where: { $0.id == id }) {
                                cell(d, s)
                            }
                        }
                    }
                    .padding(.horizontal, 16)
                    Text("Tap a sticker to change its emoji or description. Hold and drag to change its place.")
                        .sbFont(.caption).foregroundStyle(sb.mutedFg)
                        .padding(.horizontal, 16).padding(.top, 8)
                }

                addMenu(d)
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
            }
            .padding(.bottom, 24)
        }
        .scrollDismissesKeyboard(.interactively)
        .safeAreaInset(edge: .bottom, spacing: 0) { shareBar(d) }
        .overlay {
            if let b = batch {
                VStack(spacing: 10) {
                    ProgressRing(fraction: Double(b.done) / Double(max(b.total, 1)), size: 36)
                    Text("Adding \(min(b.done + 1, b.total)) of \(b.total)…").sbFont(.small, .medium).monospacedDigit()
                }
                .padding(24)
                .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
                .accessibilityElement(children: .combine)
            }
        }
    }

    private func cell(_ d: DraftPack, _ s: DraftSticker) -> some View {
        let cover = (d.cover ?? d.stickers.first?.id) == s.id
        return Button { editing = s.id } label: {
            StickerArtView(key: .draft(d.id, s.id), emoji: s.emoji.first ?? "", sound: s.hasSound)
                .aspectRatio(1, contentMode: .fit)
                .padding(6)
                .background(sb.card, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                .overlay(alignment: .topLeading) {
                    if cover {
                        Text("Cover").font(.system(size: 10, weight: .semibold)).foregroundStyle(sb.onPrimary)
                            .padding(.horizontal, 6).padding(.vertical, 2)
                            .background(sb.primary, in: Capsule())
                            .padding(4)
                    }
                }
                .overlay(alignment: .bottomTrailing) {
                    Text(s.emoji.joined()).font(.system(size: 13)).padding(4)
                }
                .opacity(dragging == s.id ? 0.4 : 1)
        }
        .buttonStyle(StickerPress())
        .onDrag {
            dragging = s.id
            Haptic.light()
            return NSItemProvider(object: s.id.hex as NSString)
        }
        .onDrop(of: [.text], delegate: Reorder(item: s.id, order: $order, dragging: $dragging, commit: commitOrder))
        .contextMenu {
            Button { editing = s.id } label: { Label(s.hasSound ? "Edit sticker and sound" : "Edit emoji and description", image: Icon.edit.rawValue) }
            if s.hasSound {
                Button { Task { await StickerSoundPlayer.shared.play(.draft(d.id, s.id)) } } label: { Label("Play sound", image: Icon.volume.rawValue) }
            }
            if !cover {
                Button { setCover(s.id) } label: { Label("Use as cover", image: Icon.image.rawValue) }
            }
            if let chat = chatId {
                Button {
                    Haptic.light()
                    Task { await model.run { _ = try await $0.sendDraftSticker(chat: chat, draft: d.id, sticker: s.id) } }
                    toast("Sticker sent")
                } label: { Label("Send to chat", image: Icon.send.rawValue) }
            }
            Divider()
            Button(role: .destructive) { DraftCommands.remove(d, s) } label: { Label("Remove", image: Icon.trash.rawValue) }
        }
        .accessibilityLabel((s.description.isEmpty ? "Sticker \(s.emoji.joined(separator: " "))" : s.description) + (s.hasSound ? ", with sound" : ""))
        .accessibilityHint("Edits its emoji and description")
        .accessibilityActions {
            if s.hasSound { Button("Play sound") { Task { await StickerSoundPlayer.shared.play(.draft(d.id, s.id)) } } }
            if !cover { Button("Use as cover") { setCover(s.id) } }
            if let i = order.firstIndex(of: s.id), i > 0 { Button("Move earlier") { nudge(s.id, by: -1) } }
            if let i = order.firstIndex(of: s.id), i < order.count - 1 { Button("Move later") { nudge(s.id, by: 1) } }
            Button("Remove") { DraftCommands.remove(d, s) }
        }
    }

    private func addMenu(_ d: DraftPack) -> some View {
        Menu {
            Button { pickingPhotos = true } label: { Label("Photos", image: Icon.image.rawValue) }
            Button { maker = .camera } label: { Label("Camera", image: Icon.camera.rawValue) }
            Button { pickingFiles = true } label: { Label("Files", image: Icon.file.rawValue) }
            if !model.shelf.favorites.filter({ $0.origin != .builtin }).isEmpty {
                Button { pickingFavorites = true } label: { Label("Favorites", image: Icon.star.rawValue) }
            }
            Button { maker = .choose } label: { Label("Make a sticker", image: Icon.sparkles.rawValue) }
        } label: {
            Label("Add stickers", image: Icon.plus.rawValue)
        }
        .buttonStyle(.sb(.outline, .medium))
        .disabled(d.full || batch != nil)
    }

    private func shareBar(_ d: DraftPack) -> some View {
        VStack(spacing: 6) {
            if d.shared && d.unpublishedChanges {
                Text("Updating makes a new link. The old one keeps working for stickers already sent.")
                    .sbFont(.caption).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
            } else if d.shared {
                Text("Shared. Change something and you can update it.").sbFont(.caption).foregroundStyle(sb.mutedFg)
            }
            Button {
                saveDetails()
                publishing = true
            } label: {
                Text(d.shared ? "Update pack" : "Share pack")
            }
            .buttonStyle(.sb(.primary))
            .disabled(d.stickers.isEmpty || title.trimmingCharacters(in: .whitespaces).isEmpty || (d.shared && !d.unpublishedChanges && title == d.title && author == d.author))
        }
        .padding(.horizontal, 16)
        .padding(.top, 10)
        .padding(.bottom, 8)
        .background(.bar)
    }

    // MARK: Changes

    private func saveDetails() {
        guard let d = draft else { return }
        let t = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let a = author.trimmingCharacters(in: .whitespacesAndNewlines)
        guard t != d.title || a != d.author, !t.isEmpty else { return }
        let id = d.id
        let cover = d.cover
        Task { await model.run { try await $0.describeDraft(draft: id, title: t, author: a, cover: cover) } }
    }

    private func setCover(_ sticker: Data) {
        guard let d = draft else { return }
        Haptic.selection()
        let id = d.id, t = d.title, a = d.author
        Task { await model.run { try await $0.describeDraft(draft: id, title: t, author: a, cover: sticker) } }
    }

    private func commitOrder() {
        let o = order
        let id = draftId
        Task { await model.run { try await $0.orderDraftStickers(draft: id, order: o) } }
    }

    private func nudge(_ sticker: Data, by delta: Int) {
        guard let i = order.firstIndex(of: sticker) else { return }
        let j = max(0, min(order.count - 1, i + delta))
        order.move(fromOffsets: [i], toOffset: j > i ? j + 1 : j)
        commitOrder()
    }

    private func open(_ data: Data) {
        if let why = StickerPicture.problem(data) { toast(why); return }
        maker = .picture(data)
    }

    /// Several pictures at once, in the order picked, each with 🙂: a PNG, WebP or GIF made a
    /// sticker as it is (animated when it moves), any other photo cut out of its background
    /// when a subject is found (else whole).
    private func addMany(_ readers: [() async -> Data?]) async {
        batch = (0, readers.count)
        var files: [Data] = []
        var unread = 0
        for read in readers {
            if let data = await read() { files.append(data) } else { unread += 1 }
        }
        var result = await StickerImport.add(files, to: draftId) { n in batch = (n, readers.count) }
        result.failed += unread
        batch = nil
        StickerImport.report(result, skipped: 0)
    }

    private func importPackFile(_ url: URL) async {
        let ok = url.startAccessingSecurityScopedResource()
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        let data = size <= PackFile.maxTotal ? try? Data(contentsOf: url) : nil
        if ok { url.stopAccessingSecurityScopedResource() }
        guard let data, let pack = await Task.detached(priority: .userInitiated, operation: { PackFile.read(data) }).value, !pack.stickers.isEmpty else {
            toast("No stickers were found in that file.")
            return
        }
        let files = Array(pack.stickers.prefix(room))
        batch = (0, files.count)
        let result = await StickerImport.add(files, to: draftId) { n in batch = (n, files.count) }
        batch = nil
        StickerImport.report(result, skipped: pack.stickers.count - files.count)
    }
}

/// Reordering a grid by dragging: the item under the finger trades places as it passes.
struct Reorder: DropDelegate {
    let item: Data
    @Binding var order: [Data]
    @Binding var dragging: Data?
    let commit: () -> Void

    func dropEntered(info: DropInfo) {
        guard let d = dragging, d != item, let from = order.firstIndex(of: d), let to = order.firstIndex(of: item) else { return }
        withAnimation(.spring(response: 0.3, dampingFraction: 0.8)) {
            order.move(fromOffsets: [from], toOffset: to > from ? to + 1 : to)
        }
        Haptic.selection()
    }

    func dropUpdated(info: DropInfo) -> DropProposal? { DropProposal(operation: .move) }

    func performDrop(info: DropInfo) -> Bool {
        dragging = nil
        commit()
        return true
    }
}

/// Changes to a pack being made that more than one screen offers.
@MainActor
enum DraftCommands {
    /// Takes a sticker out, with Undo: it goes back in, in its place.
    static func remove(_ d: DraftPack, _ s: DraftSticker) {
        let model = AppModel.shared
        let draft = d.id
        let index = d.stickers.firstIndex { $0.id == s.id } ?? d.stickers.count
        Haptic.warning()
        Task {
            guard let core = model.core else { return }
            // Its picture first, so Undo can put it back.
            let art = try? await core.draftStickerArt(draft: draft, sticker: s.id)
            let sound = s.hasSound ? try? await core.draftStickerSound(draft: draft, sticker: s.id) : nil
            guard await model.run({ try await $0.removeDraftSticker(draft: draft, sticker: s.id) }) else { return }
            guard let art else { toast("Sticker removed"); return }
            toast("Sticker removed", action: "Undo") {
                Task {
                    guard let back = await model.ask({ try await $0.addMadeToDraft(draft: draft, webp: art, sound: sound, emoji: s.emoji, description: s.description) }),
                          let now = try? await core.draft(draft: draft) else { return }
                    var ids = now.stickers.map(\.id).filter { $0 != back }
                    ids.insert(back, at: min(index, ids.count))
                    let order = ids
                    await model.run { try await $0.orderDraftStickers(draft: draft, order: order) }
                }
            }
        }
    }
}

/// One sticker of a pack being made: its emoji and description, cover, send, remove.
struct DraftStickerSheet: View {
    let draft: DraftPack
    let sticker: DraftSticker
    var chatId: Data?
    @State private var emoji: [String]
    @State private var description: String
    @State private var problem: String?
    @State private var saving = false
    @State private var replay = 0
    @State private var choosingSound = false
    @State private var hasSound: Bool
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    init(draft: DraftPack, sticker: DraftSticker, chatId: Data?) {
        self.draft = draft
        self.sticker = sticker
        self.chatId = chatId
        _emoji = State(initialValue: sticker.emoji)
        _description = State(initialValue: sticker.description)
        _hasSound = State(initialValue: sticker.hasSound)
    }

    private var key: ArtKey { .draft(draft.id, sticker.id) }

    var body: some View {
        NavigationStack {
            SBPage {
                StickerArtView(key: key, emoji: sticker.emoji.first ?? "", sound: hasSound, replay: replay)
                    .frame(width: 180, height: 180)
                    .frame(maxWidth: .infinity)
                    .padding(.top, 16)
                    .contentShape(Rectangle())
                    .onTapGesture { play() }
                    .accessibilityElement()
                    .accessibilityLabel(description.isEmpty ? "Sticker" : description)
                    .accessibilityHint(hasSound ? "Plays its sound" : "")
                    .accessibilityAddTraits(.isButton)
                StickerDetailsFields(emoji: $emoji, description: $description, descriptionTitle: hasSound ? "Sound caption" : nil)
                SectionTitle("Sound", inset: 16)
                SBGroup {
                    if hasSound {
                        SBRow(title: "Play", subtitle: "Once, as others hear it", end: .none, danger: false, action: play, leading: { IconTile(icon: .play) }) { EmptyView() }
                        SBRow(title: "Change sound", subtitle: nil, end: .chevron, danger: false, action: { choosingSound = true }, leading: { IconTile(icon: .mic) }) { EmptyView() }
                        SBRow(title: "Remove sound", subtitle: nil, end: .none, danger: true, action: { Task { await setSound(nil) } }, leading: { IconTile(icon: .trash, danger: true) }) { EmptyView() }
                    } else {
                        SBRow(title: "Add a sound", subtitle: "Record one, or pick one of Songbird's", end: .chevron, danger: false, action: { choosingSound = true }, leading: { IconTile(icon: .volume) }) { EmptyView() }
                    }
                }
                if let problem {
                    Banner(tone: .danger, icon: .alert, text: problem).padding(.horizontal, 16).padding(.top, 12)
                }
                if let chat = chatId {
                    Button {
                        let d = draft.id, s = sticker.id
                        dismiss()
                        Haptic.light()
                        Task { await AppModel.shared.run { _ = try await $0.sendDraftSticker(chat: chat, draft: d, sticker: s) } }
                    } label: { Label("Send to chat", image: Icon.send.rawValue) }
                    .buttonStyle(.sb(.secondary, .medium))
                    .padding(.horizontal, 16).padding(.top, 20)
                }
                Button("Remove from pack", role: .destructive) {
                    dismiss()
                    DraftCommands.remove(draft, sticker)
                }
                .buttonStyle(.sb(.plainDestructive, .small))
                .frame(maxWidth: .infinity)
                .padding(.top, 12)
            }
            .navigationTitle("Sticker")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save", action: save).bold().disabled(emoji.isEmpty || saving)
                }
            }
        }
        .presentationDetents([.large])
        .fullScreenCover(isPresented: $choosingSound) {
            MakerSoundStep(art: StickerArt.shared.cached(key), clipAudio: nil, done: { s in
                choosingSound = false
                if let s { Task { await setSound(s.m4a) } }
            }, back: { choosingSound = false }, doneTitle: "Use sound")
        }
    }

    private func play() {
        replay &+= 1
        if hasSound { Task { await StickerSoundPlayer.shared.play(.draft(draft.id, sticker.id)) } }
    }

    /// Gives the sticker a checked sound, or takes its sound away.
    private func setSound(_ m4a: Data?) async {
        let d = draft.id, s = sticker.id
        do {
            try await AppModel.shared.core?.setDraftStickerSound(draft: d, sticker: s, sound: m4a)
            StickerSoundPlayer.shared.forget(.draft(d, s))
            hasSound = m4a != nil
            Haptic.success()
            toast(m4a == nil ? "Sound removed" : "Sound added")
        } catch {
            problem = explain(error)
        }
    }

    private func save() {
        guard !emoji.isEmpty else { return }
        saving = true
        let d = draft.id, s = sticker.id, e = emoji, text = description.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            defer { saving = false }
            do {
                try await AppModel.shared.core?.updateDraftSticker(draft: d, sticker: s, emoji: e, description: text)
                StickerEmojiHistory.used(e)
                dismiss()
            } catch {
                problem = explain(error)
            }
        }
    }
}

/// A sticker's emoji (required) and description (optional, read aloud by VoiceOver).
struct StickerDetailsFields: View {
    @Binding var emoji: [String]
    @Binding var description: String
    /// Another name for the description: "Sound caption" on a sticker with sound.
    var descriptionTitle: String?
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            SectionTitle("Emoji", inset: 16)
            StickerEmojiField(emoji: $emoji).padding(.horizontal, 16)
            Text("1 to 3 emoji. Search finds the sticker by them, and they're shown where it can't be drawn.")
                .sbFont(.small).foregroundStyle(sb.mutedFg).padding(.horizontal, 16).padding(.top, 8)
            SectionTitle(descriptionTitle ?? "Description", inset: 16)
            SBField(placeholder: descriptionTitle == nil ? "What it shows (optional)" : "What it says or sounds like (optional)", text: $description, autocap: .sentences)
                .onChange(of: description) { _, t in if t.bytes > StickerLimits.descriptionBytes { description = t.clipped(bytes: StickerLimits.descriptionBytes) } }
                .padding(.horizontal, 16)
            Text("Read aloud to people who use VoiceOver, and found by search.")
                .sbFont(.small).foregroundStyle(sb.mutedFg).padding(.horizontal, 16).padding(.top, 8)
        }
    }
}

/// Favorites into a pack being made, several at once.
struct FavoritesPicker: View {
    let draftId: Data
    let room: Int
    @State private var chosen: [StickerRef] = []
    @State private var adding = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb
    private let columns = Array(repeating: GridItem(.flexible(), spacing: 8), count: 4)

    var body: some View {
        let favorites = AppModel.shared.shelf.favorites.filter { $0.origin != .builtin && !$0.contentType.lowercased().hasPrefix("audio/") }
        NavigationStack {
            ScrollView {
                LazyVGrid(columns: columns, spacing: 8) {
                    ForEach(favorites, id: \.sticker.key) { f in
                        let on = chosen.contains { $0.key == f.sticker.key }
                        Button {
                            if on { chosen.removeAll { $0.key == f.sticker.key } } else if chosen.count < room { chosen.append(f.sticker); Haptic.selection() } else { toast("There's room for \(room) more in this pack.") }
                        } label: {
                            StickerArtView(key: .saved(f.sticker), emoji: f.emoji)
                                .aspectRatio(1, contentMode: .fit)
                                .padding(6)
                                .background(on ? sb.accent : .clear, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                                .overlay(alignment: .topTrailing) { if on { RadioMark(selected: true).padding(4) } }
                        }
                        .buttonStyle(StickerPress())
                        .accessibilityLabel(f.spoken)
                        .accessibilityAddTraits(on ? .isSelected : [])
                    }
                }
                .padding(16)
            }
            .background(sb.bg.ignoresSafeArea())
            .navigationTitle("Favorites")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(chosen.count > 1 ? "Add \(chosen.count)" : "Add", action: add).bold().disabled(chosen.isEmpty || adding)
                }
            }
        }
    }

    private func add() {
        adding = true
        let refs = chosen
        let draft = draftId
        Task {
            var ok = 0
            for r in refs where await AppModel.shared.run({ _ = try await $0.addSavedToDraft(draft: draft, sticker: r) }) { ok += 1 }
            if ok > 0 { Haptic.success() }
            dismiss()
        }
    }
}

/// Sharing a pack being made: it's encrypted and uploaded (a new link each time), then the
/// link to share, send or copy.
struct PublishSheet: View {
    let draft: DraftPack
    var chatId: Data?
    @State private var link: String?
    @State private var problem: String?
    @State private var sharing = false
    @State private var sending = false
    @State private var choosingChat = false
    /// Whether it had a link before this sheet opened (the shelf refreshes `draft` once
    /// it's published, so the title can't read it then).
    @State private var wasShared: Bool
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    init(draft: DraftPack, chatId: Data? = nil) {
        self.draft = draft
        self.chatId = chatId
        _wasShared = State(initialValue: draft.shared)
    }

    var body: some View {
        NavigationStack {
            VStack(spacing: 20) {
                DraftCover(draft: draft).frame(width: 96, height: 96)
                    .scaleEffect(link == nil && problem == nil && !reduce ? 0.94 : 1)
                    .animation(reduce ? nil : .easeInOut(duration: 0.8).repeatForever(), value: link == nil && problem == nil)
                if let link {
                    VStack(spacing: 6) {
                        HStack(spacing: 6) {
                            Glyph(.check, size: 18).foregroundStyle(sb.success)
                            Text(wasShared ? "Pack updated" : "Pack shared").sbFont(.title, .semibold)
                        }
                        Text(draft.kind == .stickers ? "Anyone with this link, or one of its stickers, can add the whole pack. Songbird can't see what's in it." : "Anyone with this link can add the whole pack. Songbird can't see what's in it.")
                            .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    Text(link.replacingOccurrences(of: "https://", with: ""))
                        .sbFont(.small, design: .monospaced).foregroundStyle(sb.fg)
                        .lineLimit(1).truncationMode(.middle)
                        .padding(12)
                        .frame(maxWidth: .infinity)
                        .background(sb.muted, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
                        .privacySensitive()
                    VStack(spacing: 8) {
                        Button { sharing = true } label: { Label("Share", image: Icon.share.rawValue) }.buttonStyle(.sb(.primary))
                        if draft.kind == .scene {
                            Button {
                                guard let pack = AppModel.shared.shelf.drafts.first(where: { $0.id == draft.id })?.publishedPack else { return }
                                if let chatId { Task { await useScene(pack, in: chatId); dismiss() } } else { choosingChat = true }
                            } label: { Label(chatId == nil ? "Use in a chat…" : "Use in this chat…", image: Icon.image.rawValue) }
                            .buttonStyle(.sb(.secondary))
                        }
                        ViewThatFits(in: .horizontal) {
                            HStack(spacing: 8) { linkActions(link) }
                            VStack(spacing: 8) { linkActions(link) }
                        }
                    }
                    .transition(.opacity.combined(with: .move(edge: .bottom)))
                } else if let problem {
                    VStack(spacing: 12) {
                        Text("The pack couldn't be shared").sbFont(.title, .semibold)
                        Text(problem).sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                        Button("Try again") { Task { await publish() } }.buttonStyle(.sb(.secondary, .medium, fill: false))
                    }
                } else {
                    VStack(spacing: 8) {
                        Text(wasShared ? "Updating your pack…" : "Sharing your pack…").sbFont(.title, .semibold)
                        Text("It's encrypted on this phone before it's uploaded.").sbFont(.small).foregroundStyle(sb.mutedFg)
                        ProgressView().padding(.top, 8)
                    }
                    .accessibilityElement(children: .combine)
                }
                Spacer(minLength: 0)
            }
            .padding(24)
            .frame(maxWidth: .infinity)
            .background(sb.bg.ignoresSafeArea())
            .animation(SBMotion.settle(reduce: reduce), value: link)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() }.disabled(link == nil && problem == nil) } }
        }
        .presentationDetents([.medium, .large])
        .interactiveDismissDisabled(link == nil && problem == nil)
        .task { await publish() }
        .sheet(isPresented: $sharing) { if let link { ActivitySheet(items: [link]).presentationDetents([.medium, .large]) } }
        .sheet(isPresented: $sending) { if let link { SendLinkSheet(link: link, title: draft.title) } }
        .sheet(isPresented: $choosingChat) {
            if let pack = AppModel.shared.shelf.drafts.first(where: { $0.id == draft.id })?.publishedPack { UseSceneSheet(pack: pack) }
        }
    }

    @ViewBuilder private func linkActions(_ link: String) -> some View {
        Button { sending = true } label: { Label("Send to chat", image: Icon.send.rawValue).fixedSize() }.buttonStyle(.sb(.secondary, .medium))
        Button { copySecret(link, done: "Link copied") } label: { Label("Copy", image: Icon.copy.rawValue).fixedSize() }.buttonStyle(.sb(.secondary, .medium))
    }

    private func publish() async {
        problem = nil
        guard let core = AppModel.shared.core else { problem = "Songbird is still starting."; return }
        do {
            link = try await core.publishDraft(draft: draft.id)
            Haptic.success()
            UIAccessibility.post(notification: .announcement, argument: wasShared ? "Pack updated" : "Pack shared")
        } catch {
            problem = explain(error)
        }
    }
}
