import SongbirdCore
import SwiftUI

/// "Add to a pack…": the packs being made (a full one says so), or a new one.
struct AddToPackSheet: View {
    let source: StickerSource
    /// Called once the sticker is in a pack (the maker closes then).
    var added: (DraftPack) -> Void = { _ in }
    @State private var model = AppModel.shared
    @State private var working: Data?
    @State private var creating = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    /// A sticker goes into sticker packs only (scenes and emoticons have their own makers).
    private var stickerDrafts: [DraftPack] { model.shelf.drafts.filter { $0.kind == .stickers } }

    var body: some View {
        NavigationStack {
            SBPage {
                if !stickerDrafts.isEmpty {
                    SectionTitle("Packs you're making")
                    SBGroup(inset: 68) {
                        ForEach(stickerDrafts, id: \.id) { d in
                            row(d)
                        }
                    }
                }
                SectionTitle(stickerDrafts.isEmpty ? "Start a pack" : "Or")
                SBGroup {
                    SBRow("New pack", icon: .plus, subtitle: "Name it, then add more stickers whenever you like", end: .chevron) { creating = true }
                }
                if let problem {
                    Banner(tone: .danger, icon: .alert, text: problem).padding(.horizontal, 16).padding(.top, 12)
                }
            }
            .navigationTitle("Add to a pack")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
            .navigationDestination(isPresented: $creating) {
                NewPackForm { _, title, author in
                    guard let id = await model.ask({ try await $0.createDraft(title: title, author: author) }) else { return false }
                    guard let core = model.core, let d = try? await core.draft(draft: id) else { return false }
                    await put(in: d)
                    return true
                }
            }
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
    }

    private func row(_ d: DraftPack) -> some View {
        SBRow(title: d.title.isEmpty ? "Untitled pack" : d.title, subtitle: d.full ? "Full: \(DraftPack.count(d.limit, d.kind))" : DraftPack.line(d), end: .none, danger: false, action: d.full || working != nil ? nil : { Task { await put(in: d) } }, leading: {
            DraftCover(draft: d).frame(width: 40, height: 40)
        }) {
            if working == d.id { ProgressView() }
        }
        .opacity(d.full ? 0.5 : 1)
    }

    private func put(in d: DraftPack) async {
        guard let core = model.core else { return }
        working = d.id
        problem = nil
        defer { working = nil }
        do {
            switch source {
            case .message(let author, let id):
                _ = try await core.addMessageStickerToDraft(draft: d.id, author: author, id: id)
            case .saved(let ref):
                _ = try await core.addSavedToDraft(draft: d.id, sticker: ref)
            case .packItem(let pack, let object, let emoji, let description):
                let art = try await core.previewItem(pack: pack, object: object)
                _ = try await core.addPictureToDraft(draft: d.id, picture: art, emoji: emoji, description: description)
            case .picture(let data, let emoji, let description):
                _ = try await core.addPictureToDraft(draft: d.id, picture: data, emoji: emoji, description: description)
                StickerEmojiHistory.used(emoji)
            case .made(let webp, let sound, let emoji, let description):
                _ = try await core.addMadeToDraft(draft: d.id, webp: webp, sound: sound, emoji: emoji, description: description)
                StickerEmojiHistory.used(emoji)
            }
            Haptic.success()
            toast("Added to \(d.title.isEmpty ? "your pack" : d.title)")
            added(d)
            dismiss()
        } catch {
            problem = explain(error)
        }
    }
}

extension DraftPack {
    /// "12 stickers · Shared", for its row.
    static func line(_ d: DraftPack) -> String {
        let n = DraftPack.count(d.stickers.count, d.kind)
        if d.shared { return d.unpublishedChanges ? "\(n) · Changes not shared yet" : "\(n) · Shared" }
        return "\(n) · Not shared yet"
    }
}

/// A pack being made's cover: its chosen sticker, else its first, else a quiet tile.
struct DraftCover: View {
    let draft: DraftPack
    @Environment(\.sb) private var sb

    var body: some View {
        let cover = draft.cover ?? draft.stickers.first?.id
        if let cover, draft.kind == .scene {
            SceneThumb(draft: draft.id, scene: cover)
        } else if let cover {
            StickerArtView(key: .draft(draft.id, cover), emoji: draft.stickers.first { $0.id == cover }?.emoji.first ?? "")
        } else {
            Glyph(.sticker, size: 20).foregroundStyle(sb.primary)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(sb.accent, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
    }
}

/// Naming a new pack: its title, and who made it (the profile's name to start with; cleared,
/// nobody is named).
struct NewPackForm: View {
    /// The kinds it offers; one kind shows no choice.
    var kinds: [PackKind] = [.stickers]
    let create: (PackKind, String, String) async -> Bool
    @State private var kind: PackKind?
    @State private var title = ""
    @State private var author = AppModel.shared.profile.name
    @State private var busy = false
    @FocusState private var focus: Bool
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    private var ok: Bool { !title.trimmingCharacters(in: .whitespaces).isEmpty && !busy && AppModel.shared.shelf.drafts.count < StickerLimits.drafts }

    var body: some View {
        SBPage {
            if kinds.count > 1 {
                SectionTitle("Kind")
                SBGroup(inset: 68) {
                    ForEach(kinds, id: \.self) { k in
                        SBRow(title: k.makerTitle, subtitle: k.makerLine, end: .check(chosen == k), danger: false, action: {
                            Haptic.selection()
                            kind = k
                        }, leading: { IconTile(icon: k.makerIcon) }, trailing: { EmptyView() })
                        .accessibilityAddTraits(chosen == k ? .isSelected : [])
                    }
                }
            }
            SectionTitle("Name")
            SBField(placeholder: "Pack name", text: $title, autocap: .words, submit: go)
                .focused($focus)
                .onChange(of: title) { _, t in if t.bytes > StickerLimits.titleBytes { title = t.clipped(bytes: StickerLimits.titleBytes) } }
                .padding(.horizontal, 16)
            SectionTitle("Made by")
            SBField(placeholder: "Your name (optional)", text: $author, autocap: .words, submit: go)
                .onChange(of: author) { _, t in if t.bytes > StickerLimits.titleBytes { author = t.clipped(bytes: StickerLimits.titleBytes) } }
                .padding(.horizontal, 16)
            Footnote("Shown to anyone who opens the pack. Leave it empty and no name is attached.")
            if AppModel.shared.shelf.drafts.count >= StickerLimits.drafts {
                Banner(tone: .warning, icon: .alert, text: "You're making \(StickerLimits.drafts) packs already. Share or delete one first.")
                    .padding(.horizontal, 16).padding(.top, 12)
            }
            Button(action: go) {
                HStack(spacing: 8) {
                    if busy { ProgressView().tint(sb.onPrimary) }
                    Text("Create pack")
                }
            }
            .buttonStyle(.sb(.primary))
            .disabled(!ok)
            .padding(16)
        }
        .navigationTitle("New pack")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { focus = true }
    }

    private var chosen: PackKind { kind ?? kinds.first ?? .stickers }

    private func go() {
        guard ok else { return }
        busy = true
        let t = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let a = author.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            let done = await create(chosen, t, a)
            busy = false
            if done { dismiss() }
        }
    }
}
