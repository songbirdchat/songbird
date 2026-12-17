import ImageIO
import PhotosUI
import SongbirdCore
import SwiftUI
import UniformTypeIdentifiers
import Vision

// The makers for chat scenes and emoticons (D-0347). A pack being made has a kind; each kind
// has its own page. Pictures are read and prepared on this phone; the core checks, scales and
// encodes them, and nothing leaves the phone until the pack is shared.

extension DraftPack {
    /// How many items a pack of this kind holds.
    var limit: Int {
        switch kind {
        case .scene: 10
        case .emoticons: 150
        default: StickerLimits.perPack
        }
    }

    /// "3 scenes", "12 emoticons", "1 sticker".
    static func count(_ n: Int, _ kind: PackKind) -> String {
        let noun: String
        switch kind {
        case .scene: noun = n == 1 ? "scene" : "scenes"
        case .emoticons: noun = n == 1 ? "emoticon" : "emoticons"
        default: noun = n == 1 ? "sticker" : "stickers"
        }
        return "\(n) \(noun)"
    }
}

extension PackKind {
    /// The name of a pack of this kind, as the maker offers it.
    var makerTitle: String {
        switch self {
        case .scene: "Chat scene"
        case .emoticons: "Emoticons"
        default: "Stickers"
        }
    }

    var makerLine: String {
        switch self {
        case .scene: "1 to 10 photos, shown faintly behind a chat's messages"
        case .emoticons: "Small pictures you type by name, like :wave:"
        default: "Cut-outs, animated and sound stickers"
        }
    }

    var makerIcon: Icon {
        switch self {
        case .scene: .image
        case .emoticons: .smile
        default: .sticker
        }
    }
}

/// A pack being made, on the page its kind needs.
struct DraftScreen: View {
    let draftId: Data
    var chatId: Data?
    @State private var model = AppModel.shared

    var body: some View {
        switch model.shelf.drafts.first(where: { $0.id == draftId })?.kind {
        case .scene: SceneDraftPage(draftId: draftId, chatId: chatId)
        case .emoticons: EmoticonDraftPage(draftId: draftId)
        default: DraftPage(draftId: draftId, chatId: chatId)
        }
    }
}

/// What the scene and emoticon pages share: the name, the cover, the order, the share bar.
@MainActor
private enum DraftEdits {
    static func describe(_ d: DraftPack, title: String, author: String, cover: Data? = nil) {
        let t = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let a = author.trimmingCharacters(in: .whitespacesAndNewlines)
        let c = cover ?? d.cover
        guard !t.isEmpty, t != d.title || a != d.author || c != d.cover else { return }
        let id = d.id
        Task { await AppModel.shared.run { try await $0.describeDraft(draft: id, title: t, author: a, cover: c) } }
    }

    static func order(_ d: DraftPack, _ ids: [Data]) {
        let id = d.id
        Task { await AppModel.shared.run { try await $0.orderDraftStickers(draft: id, order: ids) } }
    }

    static func remove(_ d: DraftPack, _ item: Data, noun: String) {
        Haptic.warning()
        let id = d.id
        Task { if await AppModel.shared.run({ try await $0.removeDraftSticker(draft: id, sticker: item) }) { toast("\(noun) removed") } }
    }
}

/// The name and maker fields at the top of a pack being made.
private struct DraftNameFields: View {
    @Binding var title: String
    @Binding var author: String
    let save: () -> Void

    var body: some View {
        SectionTitle("Name", inset: 16)
        VStack(spacing: 8) {
            SBField(placeholder: "Pack name", text: $title, autocap: .words, submit: save)
                .onChange(of: title) { _, t in if t.bytes > StickerLimits.titleBytes { title = t.clipped(bytes: StickerLimits.titleBytes) } }
            SBField(placeholder: "Made by (optional)", text: $author, autocap: .words, submit: save)
                .onChange(of: author) { _, t in if t.bytes > StickerLimits.titleBytes { author = t.clipped(bytes: StickerLimits.titleBytes) } }
        }
        .padding(.horizontal, 16)
    }
}

/// Share (or update) at the bottom of a pack being made.
private struct DraftShareBar: View {
    let draft: DraftPack
    let title: String
    let author: String
    let share: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 6) {
            if draft.shared && draft.unpublishedChanges {
                Text("Updating makes a new link. The old one keeps working.")
                    .sbFont(.caption).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
            } else if draft.shared {
                Text("Shared. Change something and you can update it.").sbFont(.caption).foregroundStyle(sb.mutedFg)
            }
            Button(draft.shared ? "Update pack" : "Share pack", action: share)
                .buttonStyle(.sb(.primary))
                .disabled(draft.stickers.isEmpty || title.trimmingCharacters(in: .whitespaces).isEmpty || (draft.shared && !draft.unpublishedChanges && title == draft.title && author == draft.author))
        }
        .padding(.horizontal, 16)
        .padding(.top, 10)
        .padding(.bottom, 8)
        .background(.bar)
    }
}

/// A picture as the core wants it: a JPEG or PNG as it came (the core turns it upright and
/// drops its metadata); anything else, HEIC included, as a JPEG with its orientation kept.
enum ScenePicture {
    static func prepared(_ data: Data) -> Data? {
        guard data.count <= StickerLimits.pictureBytes, let source = CGImageSourceCreateWithData(data as CFData, nil),
              let type = CGImageSourceGetType(source) as String? else { return nil }
        if type == UTType.jpeg.identifier || type == UTType.png.identifier { return data }
        let out = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(out, UTType.jpeg.identifier as CFString, 1, nil) else { return nil }
        // The orientation goes with the pixels; the core applies it, then drops it.
        let orientation = (CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any])?[kCGImagePropertyOrientation]
        var props: [CFString: Any] = [kCGImageDestinationLossyCompressionQuality: 0.92]
        if let orientation { props[kCGImagePropertyOrientation] = orientation }
        guard let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else { return nil }
        CGImageDestinationAddImage(dest, image, props as CFDictionary)
        guard CGImageDestinationFinalize(dest) else { return nil }
        return out as Data
    }
}

// MARK: - Chat scenes

/// Making a chat scene: photos, each previewed full height behind sample messages as a chat
/// shows it; a cover, an order and a description for each; then share, and use it in a chat.
struct SceneDraftPage: View {
    let draftId: Data
    var chatId: Data?
    @State private var model = AppModel.shared
    @State private var title = ""
    @State private var author = ""
    @State private var loaded = false
    @State private var shown: Data?
    @State private var art: [Data: UIImage] = [:]
    @State private var picking = false
    @State private var items: [PhotosPickerItem] = []
    @State private var adding: (done: Int, total: Int)?
    @State private var describing: DraftSticker?
    @State private var publishing = false
    @State private var deleting = false
    @State private var choosingChat = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    private var draft: DraftPack? { model.shelf.drafts.first { $0.id == draftId } }

    var body: some View {
        Group {
            if let d = draft { content(d) } else {
                EmptyState(icon: .image, title: "Pack not found", message: "This pack was deleted.").frame(maxHeight: .infinity)
            }
        }
        .background(sb.bg.ignoresSafeArea())
        .navigationTitle(draft.map { $0.title.isEmpty ? "Untitled scene" : $0.title } ?? "Chat scene")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { toolbar }
        .onAppear {
            guard !loaded, let d = draft else { return }
            loaded = true
            title = d.title
            author = d.author
        }
        .onDisappear { if let d = draft { DraftEdits.describe(d, title: title, author: author) } }
        .photosPicker(isPresented: $picking, selection: $items, maxSelectionCount: max(1, (draft?.limit ?? 10) - (draft?.stickers.count ?? 0)), matching: .images, preferredItemEncoding: .current)
        .onChange(of: items) { _, picked in
            guard !picked.isEmpty else { return }
            items = []
            Task { await add(picked) }
        }
        .sheet(item: $describing.sheeted) { box in
            let s = box.value
            DescribeSheet(title: "Describe this scene", text: s.description, hint: "Read aloud to people who use VoiceOver.") { text in
                let d = draftId
                Task { await model.run { try await $0.updateDraftScene(draft: d, scene: s.id, description: text) } }
            }
        }
        .sheet(isPresented: $publishing) { if let d = draft { PublishSheet(draft: d, chatId: chatId) } }
        .sheet(isPresented: $choosingChat) { if let pack = draft?.publishedPack { UseSceneSheet(pack: pack) } }
        .confirmationDialog("Delete this pack?", isPresented: $deleting, titleVisibility: .visible) {
            Button("Delete pack", role: .destructive) {
                Task { if await model.run({ try await $0.deleteDraft(draft: draftId) }) { dismiss() } }
            }
        } message: {
            Text(draft?.shared == true ? "The scenes you're making go from this device. The shared pack stays added, and its link keeps working." : "Its photos go from this device. This can't be undone.")
        }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        if let d = draft {
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    if let link = d.publishedLink {
                        if let pack = d.publishedPack {
                            Button {
                                if let chatId { Task { await useScene(pack, in: chatId) } } else { choosingChat = true }
                            } label: { Label(chatId == nil ? "Use in a chat…" : "Use in this chat", image: Icon.image.rawValue) }
                        }
                        ShareLink(item: link) { Label("Share link", image: Icon.share.rawValue) }
                        Button { copySecret(link, done: "Link copied") } label: { Label("Copy link", image: Icon.copy.rawValue) }
                    }
                    Button(role: .destructive) { Haptic.warning(); deleting = true } label: { Label("Delete pack", image: Icon.trash.rawValue) }
                } label: { Glyph(.more, size: 22) }
                .accessibilityLabel("More")
            }
        }
    }

    private func content(_ d: DraftPack) -> some View {
        let current = d.stickers.first { $0.id == shown } ?? d.stickers.first
        let cover = d.cover ?? d.stickers.first?.id
        return ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                DraftNameFields(title: $title, author: $author) { DraftEdits.describe(d, title: title, author: author) }
                SectionTitle("Scenes · \(d.stickers.count) of \(d.limit)", inset: 16)
                if let current {
                    ScenePreview(image: art[current.id])
                        .padding(.horizontal, 48)
                        .accessibilityElement()
                        .accessibilityLabel(current.description.isEmpty ? "Scene \((d.stickers.firstIndex { $0.id == current.id } ?? 0) + 1), behind sample messages" : current.description)
                        .gesture(DragGesture(minimumDistance: 30).onEnded { v in step(d, current, v.translation.width < 0 ? 1 : -1) })
                    strip(d, current: current.id, cover: cover)
                        .padding(.top, 12)
                    actions(d, current, cover: cover == current.id)
                        .padding(.top, 12)
                } else {
                    EmptyState(icon: .image, title: "No scenes yet", message: "Pick 1 to 10 photos. Each is shown faintly behind the messages, as you'll see it here.")
                }
                Button { picking = true } label: { Label("Add photos", image: Icon.plus.rawValue) }
                    .buttonStyle(.sb(.outline, .medium))
                    .disabled(d.stickers.count >= d.limit || adding != nil)
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
            }
            .padding(.bottom, 24)
        }
        .scrollDismissesKeyboard(.interactively)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            DraftShareBar(draft: d, title: title, author: author) {
                DraftEdits.describe(d, title: title, author: author)
                publishing = true
            }
        }
        .overlay {
            if let a = adding {
                VStack(spacing: 10) {
                    ProgressRing(fraction: Double(a.done) / Double(max(a.total, 1)), size: 36)
                    Text("Adding \(min(a.done + 1, a.total)) of \(a.total)…").sbFont(.small, .medium).monospacedDigit()
                }
                .padding(24)
                .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
                .accessibilityElement(children: .combine)
            }
        }
        .task(id: d.stickers.map(\.id)) { await loadArt(d) }
    }

    /// Every scene small, in order: tap to see it, hold to move it.
    private func strip(_ d: DraftPack, current: Data, cover: Data?) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(d.stickers, id: \.id) { s in
                    Button {
                        Haptic.selection()
                        withAnimation(SBMotion.settle(reduce: reduce)) { shown = s.id }
                    } label: {
                        ZStack(alignment: .topLeading) {
                            Group {
                                if let image = art[s.id] { Image(uiImage: image).resizable().scaledToFill() } else { sb.muted }
                            }
                            .frame(width: 44, height: 78)
                            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                            .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(current == s.id ? sb.primary : sb.border, lineWidth: current == s.id ? 2 : 1))
                            if cover == s.id {
                                Glyph(.star, size: 10).foregroundStyle(sb.onPrimary).padding(3).background(sb.primary, in: Circle()).padding(3)
                            }
                        }
                    }
                    .buttonStyle(PressDim())
                    .accessibilityLabel("Scene \((d.stickers.firstIndex { $0.id == s.id } ?? 0) + 1)\(cover == s.id ? ", cover" : "")")
                    .accessibilityAddTraits(current == s.id ? .isSelected : [])
                }
            }
            .padding(.horizontal, 16)
        }
    }

    private func actions(_ d: DraftPack, _ s: DraftSticker, cover: Bool) -> some View {
        let i = d.stickers.firstIndex { $0.id == s.id } ?? 0
        return VStack(spacing: 0) {
            SBGroup {
                SBRow(cover ? "The pack's cover" : "Use as cover", icon: .star, end: cover ? .check(true) : .none) {
                    guard !cover else { return }
                    Haptic.selection()
                    DraftEdits.describe(d, title: d.title.isEmpty ? title : d.title, author: d.author, cover: s.id)
                }
                SBRow("Describe", icon: .edit, subtitle: s.description.isEmpty ? "For VoiceOver" : s.description, end: .chevron) { describing = s }
                if d.stickers.count > 1 {
                    SBRow("Move earlier", icon: .chevronUp, end: .none) { move(d, s, by: -1) }.disabled(i == 0).opacity(i == 0 ? 0.4 : 1)
                    SBRow("Move later", icon: .chevronDown, end: .none) { move(d, s, by: 1) }.disabled(i == d.stickers.count - 1).opacity(i == d.stickers.count - 1 ? 0.4 : 1)
                }
                SBRow("Remove", icon: .trash, end: .none, danger: true) { DraftEdits.remove(d, s.id, noun: "Scene") }
            }
        }
    }

    private func step(_ d: DraftPack, _ s: DraftSticker, _ delta: Int) {
        guard let i = d.stickers.firstIndex(where: { $0.id == s.id }) else { return }
        let j = i + delta
        guard d.stickers.indices.contains(j) else { return }
        Haptic.selection()
        withAnimation(SBMotion.settle(reduce: reduce)) { shown = d.stickers[j].id }
    }

    private func move(_ d: DraftPack, _ s: DraftSticker, by delta: Int) {
        var ids = d.stickers.map(\.id)
        guard let i = ids.firstIndex(of: s.id), ids.indices.contains(i + delta) else { return }
        ids.swapAt(i, i + delta)
        Haptic.selection()
        DraftEdits.order(d, ids)
    }

    private func loadArt(_ d: DraftPack) async {
        guard let core = model.core else { return }
        for s in d.stickers where art[s.id] == nil {
            guard let data = try? await core.draftStickerArt(draft: d.id, sticker: s.id) else { continue }
            let image = await Task.detached(priority: .userInitiated) { StickerPicture.decode(data, maxSide: 1200) }.value
            if let image { art[s.id] = image }
        }
    }

    private func add(_ picked: [PhotosPickerItem]) async {
        adding = (0, picked.count)
        var failed = 0
        var first: Data?
        for (i, item) in picked.enumerated() {
            adding = (i, picked.count)
            guard let data = try? await item.loadTransferable(type: Data.self),
                  let ready = await Task.detached(priority: .userInitiated, operation: { ScenePicture.prepared(data) }).value else { failed += 1; continue }
            let id = draftId
            do {
                guard let core = model.core else { break }
                let added = try await core.addSceneToDraft(draft: id, picture: ready, description: "")
                if first == nil { first = added }
            } catch {
                toast(explain(error))
                failed += 1
                if case CoreFailure.rejected(let why) = error, why.contains("full") || why.contains("10") { break }
            }
        }
        adding = nil
        if let first { shown = first; Haptic.success() }
        if failed > 0 { toast(failed == 1 ? "A photo couldn't be added." : "\(failed) photos couldn't be added.") }
    }
}

/// One scene as a chat shows it: the photo faint over the chat's background, sample messages
/// over it, in a phone's proportions.
struct ScenePreview: View {
    let image: UIImage?
    @Environment(\.sb) private var sb

    var body: some View {
        // A phone-shaped frame first, the photo filling it as an overlay: a filled image's own
        // size never widens the page.
        Color.clear
            .aspectRatio(9 / 16, contentMode: .fit)
            .frame(maxWidth: .infinity)
            .background(sb.bg)
            .overlay {
                if let image {
                    Image(uiImage: image).resizable().scaledToFill().opacity(SceneFrame.whole.opacity)
                }
            }
            .overlay(alignment: .bottom) {
                VStack(spacing: 8) {
                    bubble("Look what I made", mine: false)
                    bubble("It's lovely!", mine: true)
                    bubble("It's our chat scene now", mine: false)
                }
                .padding(12)
            }
        .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 24, style: .continuous).strokeBorder(sb.border, lineWidth: 1))
        .overlay { if image == nil { ProgressView() } }
    }

    private func bubble(_ text: String, mine: Bool) -> some View {
        HStack {
            if mine { Spacer(minLength: 40) }
            Text(text).sbFont(.small)
                .foregroundStyle(mine ? sb.onPrimary : sb.fg)
                .padding(.horizontal, 12).padding(.vertical, 8)
                .background(mine ? sb.primary : sb.card, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
            if !mine { Spacer(minLength: 40) }
        }
        .accessibilityHidden(true)
    }
}

/// A scene photo small (a pack's cover, a row): filled into its frame, rounded. Scenes are plain
/// photos the core made (bounded, re-encoded), not sticker art, so they're decoded here, on
/// device and off the main thread.
struct SceneThumb: View {
    enum Source: Hashable {
        /// A scene in a pack being made.
        case draft(Data, Data)
        /// A scene in an installed pack.
        case pack(Data, UInt32)
    }

    let source: Source
    var corner: CGFloat = 10
    @State private var image: UIImage?
    @Environment(\.sb) private var sb

    init(draft: Data, scene: Data) { source = .draft(draft, scene) }
    init(pack: Data, object: UInt32, corner: CGFloat = 10) {
        source = .pack(pack, object)
        self.corner = corner
    }

    var body: some View {
        sb.muted
            .overlay { if let image { Image(uiImage: image).resizable().scaledToFill() } }
            .clipShape(RoundedRectangle(cornerRadius: corner, style: .continuous))
            .task(id: source) {
                guard let core = AppModel.shared.core else { return }
                let data: Data? = switch source {
                case .draft(let d, let s): try? await core.draftStickerArt(draft: d, sticker: s)
                case .pack(let p, let o): try? await core.packItem(pack: p, object: o)
                }
                guard let data else { return }
                image = await Task.detached(priority: .userInitiated) { StickerPicture.decode(data, maxSide: 400) }.value
            }
            .accessibilityHidden(true)
    }
}

/// A short description, typed in a sheet.
struct DescribeSheet: View {
    let title: String
    @State var text: String
    let hint: String
    let done: (String) -> Void
    @FocusState private var focused: Bool
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            SBPage {
                SBField(placeholder: "What it shows", text: $text, autocap: .sentences, submit: save)
                    .focused($focused)
                    .onChange(of: text) { _, t in if t.bytes > StickerLimits.descriptionBytes { text = t.clipped(bytes: StickerLimits.descriptionBytes) } }
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
                Footnote(hint)
            }
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Save", action: save) }
            }
            .onAppear { focused = true }
        }
        .presentationDetents([.medium])
    }

    private func save() {
        done(text.trimmingCharacters(in: .whitespacesAndNewlines))
        dismiss()
    }
}

/// "Use in this chat…" once a scene pack is shared: the chat it was made from, or one to choose.
struct UseSceneSheet: View {
    let pack: Data
    @State private var model = AppModel.shared
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            List(model.chats.filter { !$0.locked && !$0.request }, id: \.id) { chat in
                Button {
                    Task {
                        if await model.run({ try await $0.setChatScene(chat: chat.id, pack: pack, object: 0, frame: .whole, forBoth: false) }) {
                            Haptic.success()
                            toast("Scene set for \(chat.displayTitle)")
                            dismiss()
                        }
                    }
                } label: {
                    HStack(spacing: 12) {
                        Avatar(name: chat.displayTitle, id: chat.id, size: 36)
                        Text(chat.displayTitle).sbFont(.body).foregroundStyle(sb.fg)
                        Spacer()
                        if chat.scene == pack { Glyph(.check, size: 16).foregroundStyle(sb.primary) }
                    }
                }
            }
            .navigationTitle("Use in a chat")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
    }
}

/// Uses a shared scene pack in `chat` (this account's devices only).
@MainActor func useScene(_ pack: Data, in chat: Data) async {
    if await AppModel.shared.run({ try await $0.setChatScene(chat: chat, pack: pack, object: 0, frame: .whole, forBoth: false) }) {
        Haptic.success()
        toast("Scene set for this chat")
    }
}

// MARK: - Emoticons

/// The rules for an emoticon's names: `:name:`, 2 to 30 of a–z, 0–9, `_ - +`, 1 to 8 a picture.
enum Shortcode {
    static let most = 8

    /// `name` as a shortcode's inside, lowercased, with what isn't allowed dropped.
    static func clean(_ name: String) -> String {
        let allowed = Set("abcdefghijklmnopqrstuvwxyz0123456789_-+")
        let low = name.lowercased().replacingOccurrences(of: " ", with: "_")
        return String(low.filter { allowed.contains($0) }.prefix(30))
    }

    /// A name from a description: "Waving hand" → "waving_hand".
    static func from(_ description: String) -> String {
        clean(description.trimmingCharacters(in: .whitespacesAndNewlines).split(separator: " ").prefix(3).joined(separator: "_"))
    }

    static func valid(_ inner: String) -> Bool { (2 ... 30).contains(inner.count) && clean(inner) == inner }
}

/// What a picture shows, in a few words, from the phone's own classifier: an emoticon's
/// default description and name. Nil when nothing is clear.
enum PictureWords {
    nonisolated static func guess(_ image: CGImage) async -> String? {
        let input = Carried(value: image)
        return await Task.detached(priority: .utility) { () -> String? in
            let request = VNClassifyImageRequest()
            let handler = VNImageRequestHandler(cgImage: input.value, options: [:])
            guard (try? handler.perform([request])) != nil, let results = request.results else { return nil }
            let best = results.filter { $0.confidence > 0.35 }.max { $0.confidence < $1.confidence }
            return best.map { $0.identifier.replacingOccurrences(of: "_", with: " ") }
        }.value
    }
}

/// Making emoticons: a grid of them with their names; add one picture (cut out if you like)
/// or a batch; tap one to rename it. Then share.
struct EmoticonDraftPage: View {
    let draftId: Data
    @State private var model = AppModel.shared
    @State private var title = ""
    @State private var author = ""
    @State private var loaded = false
    @State private var picking = false
    @State private var items: [PhotosPickerItem] = []
    @State private var pickingFiles = false
    @State private var adding: (done: Int, total: Int)?
    @State private var editing: EmoticonEdit?
    @State private var publishing = false
    @State private var deleting = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    private var draft: DraftPack? { model.shelf.drafts.first { $0.id == draftId } }
    private var room: Int { (draft?.limit ?? 150) - (draft?.stickers.count ?? 0) }
    private let columns = Array(repeating: GridItem(.flexible(), spacing: 8), count: 4)

    var body: some View {
        Group {
            if let d = draft { content(d) } else {
                EmptyState(icon: .smile, title: "Pack not found", message: "This pack was deleted.").frame(maxHeight: .infinity)
            }
        }
        .background(sb.bg.ignoresSafeArea())
        .navigationTitle(draft.map { $0.title.isEmpty ? "Untitled emoticons" : $0.title } ?? "Emoticons")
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
        .onAppear {
            guard !loaded, let d = draft else { return }
            loaded = true
            title = d.title
            author = d.author
        }
        .onDisappear { if let d = draft { DraftEdits.describe(d, title: title, author: author) } }
        .photosPicker(isPresented: $picking, selection: $items, maxSelectionCount: max(1, min(room, 30)), matching: .images, preferredItemEncoding: .current)
        .onChange(of: items) { _, picked in
            guard !picked.isEmpty else { return }
            items = []
            Task { await take(picked.map { item in { try? await item.loadTransferable(type: Data.self) } }) }
        }
        .fileImporter(isPresented: $pickingFiles, allowedContentTypes: [.image], allowsMultipleSelection: true) { result in
            guard case .success(let urls) = result, !urls.isEmpty else { return }
            Task {
                await take(urls.prefix(min(room, 30)).map { url in
                    {
                        let ok = url.startAccessingSecurityScopedResource()
                        defer { if ok { url.stopAccessingSecurityScopedResource() } }
                        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
                        guard size <= StickerLimits.pictureBytes else { return nil }
                        return try? Data(contentsOf: url)
                    }
                })
            }
        }
        .sheet(item: $editing) { e in EmoticonSheet(draftId: draftId, edit: e) }
        .sheet(isPresented: $publishing) { if let d = draft { PublishSheet(draft: d) } }
        .confirmationDialog("Delete this pack?", isPresented: $deleting, titleVisibility: .visible) {
            Button("Delete pack", role: .destructive) {
                Task { if await model.run({ try await $0.deleteDraft(draft: draftId) }) { dismiss() } }
            }
        } message: {
            Text(draft?.shared == true ? "The emoticons you're making go from this device. The shared pack stays added, and its link keeps working." : "Its emoticons go from this device. This can't be undone.")
        }
    }

    private func content(_ d: DraftPack) -> some View {
        let cover = d.cover ?? d.stickers.first?.id
        return ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                DraftNameFields(title: $title, author: $author) { DraftEdits.describe(d, title: title, author: author) }
                SectionTitle("Emoticons · \(d.stickers.count) of \(d.limit)", inset: 16)
                if d.stickers.isEmpty {
                    EmptyState(icon: .smile, title: "No emoticons yet", message: "Add a picture and give it a name. Then type :name: in a message to send it.")
                } else {
                    LazyVGrid(columns: columns, spacing: 8) {
                        ForEach(d.stickers, id: \.id) { s in cell(d, s, cover: cover == s.id) }
                    }
                    .padding(.horizontal, 16)
                    Text("Tap one to rename it. Hold it for more.")
                        .sbFont(.caption).foregroundStyle(sb.mutedFg)
                        .padding(.horizontal, 16).padding(.top, 8)
                }
                Menu {
                    Button { picking = true } label: { Label("Photos", image: Icon.image.rawValue) }
                    Button { pickingFiles = true } label: { Label("Files", image: Icon.file.rawValue) }
                } label: {
                    Label("Add emoticons", image: Icon.plus.rawValue)
                }
                .buttonStyle(.sb(.outline, .medium))
                .disabled(room <= 0 || adding != nil)
                .padding(.horizontal, 16)
                .padding(.top, 16)
            }
            .padding(.bottom, 24)
        }
        .scrollDismissesKeyboard(.interactively)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            DraftShareBar(draft: d, title: title, author: author) {
                DraftEdits.describe(d, title: title, author: author)
                publishing = true
            }
        }
        .overlay {
            if let a = adding {
                VStack(spacing: 10) {
                    ProgressRing(fraction: Double(a.done) / Double(max(a.total, 1)), size: 36)
                    Text("Adding \(min(a.done + 1, a.total)) of \(a.total)…").sbFont(.small, .medium).monospacedDigit()
                }
                .padding(24)
                .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
                .accessibilityElement(children: .combine)
            }
        }
    }

    private func cell(_ d: DraftPack, _ s: DraftSticker, cover: Bool) -> some View {
        Button { editing = .existing(s) } label: {
            VStack(spacing: 4) {
                StickerArtView(key: .draft(d.id, s.id), emoji: "")
                    .aspectRatio(1, contentMode: .fit)
                    .padding(10)
                Text(s.shortcodes.first ?? "").sbFont(.caption).foregroundStyle(sb.mutedFg).lineLimit(1).truncationMode(.middle)
            }
            .padding(.bottom, 6)
            .background(sb.card, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay(alignment: .topLeading) {
                if cover { Glyph(.star, size: 10).foregroundStyle(sb.onPrimary).padding(3).background(sb.primary, in: Circle()).padding(4) }
            }
        }
        .buttonStyle(StickerPress())
        .contextMenu {
            Button { editing = .existing(s) } label: { Label("Rename", image: Icon.edit.rawValue) }
            if !cover {
                Button { DraftEdits.describe(d, title: d.title.isEmpty ? title : d.title, author: d.author, cover: s.id) } label: { Label("Use as cover", image: Icon.star.rawValue) }
            }
            Divider()
            Button(role: .destructive) { DraftEdits.remove(d, s.id, noun: "Emoticon") } label: { Label("Remove", image: Icon.trash.rawValue) }
        }
        .accessibilityLabel("\(s.description.isEmpty ? "Emoticon" : s.description), \(s.shortcodes.joined(separator: ", "))")
        .accessibilityHint("Renames it")
        .accessibilityActions {
            if !cover { Button("Use as cover") { DraftEdits.describe(d, title: d.title.isEmpty ? title : d.title, author: d.author, cover: s.id) } }
            Button("Remove") { DraftEdits.remove(d, s.id, noun: "Emoticon") }
        }
    }

    /// One picture opens its sheet (name it, cut it out); several are added at once, each named
    /// from what the phone sees in it, to rename after.
    private func take(_ readers: [() async -> Data?]) async {
        if readers.count == 1 {
            guard let data = await readers[0]() else { toast("That picture couldn't be read, or is over 20 MB."); return }
            editing = .new(data)
            return
        }
        adding = (0, readers.count)
        var taken = Set((draft?.stickers ?? []).flatMap(\.shortcodes))
        var failed = 0
        for (i, read) in readers.enumerated() {
            adding = (i, readers.count)
            guard let data = await read(), let image = StickerPicture.decode(data, maxSide: 512), let cg = image.cgImage else { failed += 1; continue }
            let words = await PictureWords.guess(cg) ?? "emoticon"
            var name = Shortcode.from(words)
            if name.count < 2 { name = "emoticon" }
            var n = 2
            let base = name
            while taken.contains(":\(name):") { name = String(base.prefix(27)) + "_\(n)"; n += 1 }
            taken.insert(":\(name):")
            let id = draftId
            do {
                guard let core = model.core else { break }
                _ = try await core.addEmoticonToDraft(draft: id, picture: data, shortcodes: [name], description: words.prefix(1).uppercased() + words.dropFirst())
            } catch {
                failed += 1
                toast(explain(error))
            }
        }
        adding = nil
        let added = readers.count - failed
        if added > 0 { Haptic.success() }
        toast(failed == 0 ? "\(DraftPack.count(added, .emoticons).capitalized) added. Tap one to rename it." : "\(added) added, \(failed) couldn't be.")
    }
}

/// The emoticon being named: a new picture, or one in the pack.
enum EmoticonEdit: Identifiable {
    case new(Data)
    case existing(DraftSticker)

    var id: String {
        switch self {
        case .new(let d): "new-\(d.count)-\(d.hashValue)"
        case .existing(let s): s.id.hex
        }
    }
}

/// One emoticon: the picture (cut out of its background if you like), its names as chips, a
/// description, and how it looks in a line of text.
struct EmoticonSheet: View {
    let draftId: Data
    let edit: EmoticonEdit
    @State private var model = AppModel.shared
    @State private var original: UIImage?
    @State private var lifted: UIImage?
    @State private var cutOut = false
    @State private var finding = false
    @State private var names: [String] = []
    @State private var typing = ""
    @State private var description = ""
    @State private var problem: String?
    @State private var saving = false
    @State private var art: UIImage?
    @FocusState private var nameFocused: Bool
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    private var isNew: Bool { if case .new = edit { true } else { false } }
    private var shown: UIImage? { isNew ? (cutOut ? lifted : original) : art }

    var body: some View {
        NavigationStack {
            SBPage {
                ZStack {
                    Checkerboard(cell: 10).clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous)).opacity(0.5)
                    if let shown { Image(uiImage: shown).resizable().scaledToFit().padding(16) } else { ProgressView() }
                    if finding { ProgressView() }
                }
                .frame(width: 140, height: 140)
                .frame(maxWidth: .infinity)
                .padding(.top, 12)
                .accessibilityHidden(true)

                if isNew {
                    SBGroup {
                        ToggleRow("Cut out the subject", subtitle: lifted == nil && !finding ? "No subject was found in this picture" : "Keeps only what's in front", icon: .sparkles, isOn: Binding(get: { cutOut }, set: { on in Haptic.selection(); cutOut = on }))
                            .disabled(lifted == nil)
                    }
                    .padding(.top, 16)
                }

                SectionTitle("Names")
                chips.padding(.horizontal, 16)
                if let problem {
                    Text(problem).sbFont(.small).foregroundStyle(sb.destructive).padding(.horizontal, 16).padding(.top, 6)
                        .transition(.opacity)
                } else {
                    Footnote("Type :\(names.first.map { String($0.dropFirst().dropLast()) } ?? "name") in a message to send it. Up to \(Shortcode.most) names.")
                }

                SectionTitle("Description")
                SBField(placeholder: "What it shows (optional)", text: $description, autocap: .sentences, submit: {})
                    .onChange(of: description) { _, t in if t.bytes > StickerLimits.descriptionBytes { description = t.clipped(bytes: StickerLimits.descriptionBytes) } }
                    .padding(.horizontal, 16)

                SectionTitle("In a message")
                sample.padding(.horizontal, 16)
            }
            .navigationTitle(isNew ? "New emoticon" : "Emoticon")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(isNew ? "Add" : "Save", action: save).disabled(saving || (names.isEmpty && !Shortcode.valid(Shortcode.clean(typing))) || shown == nil)
                }
            }
            .animation(.easeOut(duration: 0.2), value: problem)
        }
        .task { await load() }
    }

    /// The names as `:name:` chips, then a field for one more.
    private var chips: some View {
        FlowLayout(spacing: 6) {
            ForEach(names, id: \.self) { n in
                HStack(spacing: 4) {
                    Text(n).sbFont(.small, .medium, design: .monospaced).foregroundStyle(sb.primary)
                    Button { Haptic.selection(); names.removeAll { $0 == n }; problem = nil } label: { Glyph(.close, size: 12).foregroundStyle(sb.mutedFg) }
                        .accessibilityLabel("Remove \(n)")
                }
                .padding(.leading, 10).padding(.trailing, 6).frame(height: 30)
                .background(sb.accent, in: Capsule())
            }
            if names.count < Shortcode.most {
                TextField(names.isEmpty ? "name, like wave" : "another name", text: $typing)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .font(.system(.subheadline, design: .monospaced))
                    .focused($nameFocused)
                    .frame(minWidth: 120)
                    .frame(height: 30)
                    .onSubmit(commitTyping)
                    .onChange(of: typing) { _, t in
                        problem = nil
                        // A space or comma ends a name; whatever came after it stays typed.
                        guard let cut = t.firstIndex(where: { $0 == " " || $0 == "," }) else { return }
                        let rest = String(t[t.index(after: cut)...])
                        if commit(String(t[..<cut])) { typing = rest }
                    }
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(sb.secondary, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
        // Anywhere in the box types a name, not only on the field's own width.
        .contentShape(RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
        .onTapGesture { nameFocused = true }
    }

    /// A line of text at body size, with the emoticon in it as it'll show.
    private var sample: some View {
        let size = Tokens.FontSize.bodyMobile
        var line = Text("See you soon ")
        if let shown {
            let side = size * 1.3
            let k = side / max(shown.size.width, shown.size.height, 1)
            let fit = CGSize(width: shown.size.width * k, height: shown.size.height * k)
            let small = UIGraphicsImageRenderer(size: fit).image { _ in shown.draw(in: CGRect(origin: .zero, size: fit)) }
            line = line + Text(Image(uiImage: small)).baselineOffset(-size * 0.2)
        }
        line = line + Text(" and thanks again")
        return line
            .font(.system(size: size))
            .foregroundStyle(sb.fg)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
            .background(sb.card, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
            .accessibilityHidden(true)
    }

    private func commitTyping() {
        if commit(typing) { typing = "" }
        nameFocused = true
    }

    /// Adds `text` as a name; false (and why, under the field) if it can't be one.
    @discardableResult private func commit(_ text: String) -> Bool {
        let n = Shortcode.clean(text.trimmingCharacters(in: CharacterSet(charactersIn: " ,:")))
        guard !n.isEmpty else { return true }
        guard Shortcode.valid(n) else { problem = "A name is 2 to 30 letters, digits, or _ - +."; return false }
        let full = ":\(n):"
        if !names.contains(full), names.count < Shortcode.most { names.append(full); Haptic.selection() }
        return true
    }

    private func load() async {
        switch edit {
        case .new(let data):
            guard data.count <= StickerLimits.pictureBytes, let image = StickerPicture.decode(data, maxSide: 1024) else { problem = "That picture couldn't be read."; return }
            original = image
            finding = true
            lifted = await SubjectLift.lifted(image)
            finding = false
            if let cg = image.cgImage, description.isEmpty, let words = await PictureWords.guess(cg) {
                description = words.prefix(1).uppercased() + words.dropFirst()
                let n = Shortcode.from(words)
                if names.isEmpty, Shortcode.valid(n) { names = [":\(n):"] }
            }
        case .existing(let s):
            names = s.shortcodes
            description = s.description
            if let data = try? await model.core?.draftStickerArt(draft: draftId, sticker: s.id) { art = UIImage(data: data) }
        }
    }

    private func save() {
        commitTyping()
        guard !names.isEmpty, let core = model.core else { return }
        saving = true
        let words = description.trimmingCharacters(in: .whitespacesAndNewlines)
        let codes = names
        let id = draftId
        let picture: Data? = isNew ? (cutOut ? lifted : original)?.pngData() : nil
        Task {
            defer { saving = false }
            do {
                switch edit {
                case .new:
                    guard let picture else { return }
                    _ = try await core.addEmoticonToDraft(draft: id, picture: picture, shortcodes: codes, description: words)
                    Haptic.success()
                case .existing(let s):
                    try await core.updateDraftEmoticon(draft: id, emoticon: s.id, shortcodes: codes, description: words)
                    Haptic.success()
                }
                dismiss()
            } catch {
                // In the core's words: "another emoticon in this pack has that name".
                Haptic.warning()
                let why = explain(error)
                problem = why
                UIAccessibility.post(notification: .announcement, argument: why)
            }
        }
    }
}
