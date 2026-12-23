import SongbirdCore
import SwiftUI

enum RevisionMode { case caption, copy }

struct MediaRevision: Identifiable {
    let message: MessageEntry
    let mode: RevisionMode
    var id: Data { message.id }
}

extension MessageEntry {
    func allowsRevision(_ mode: RevisionMode, owner: Data?, at now: UInt64) -> Bool {
        guard mine, owner == author, files == 1, isVisual, !removed,
              status == .sent || status == .delivered || status == .read else { return false }
        switch mode {
        case .caption: return album == nil && now >= sentMs && now - sentMs < 900_000
        case .copy: return !isVideo
        }
    }

    @MainActor func mayRevise(_ mode: RevisionMode) -> Bool {
        let model = AppModel.shared
        guard let source = model.chat(chat), !source.request, !source.blocked, !source.leftGroup,
              source.kind == .direct || source.kind == .group,
              allowsRevision(mode, owner: model.me, at: Times.nowMs) else { return false }
        return mode == .caption || (!source.locked && source.timerSecs == 0)
    }
}

struct MediaEditActions: View {
    let m: MessageEntry
    let choose: (RevisionMode) -> Void
    var body: some View {
        if m.mayRevise(.caption) {
            Button { choose(.caption) } label: {
                Label(m.copyText.isEmpty ? "Add caption" : "Edit caption", systemImage: "text.bubble")
            }
        }
        if m.mayRevise(.copy) {
            Button { choose(.copy) } label: { Label("Edit a copy", image: Icon.edit.rawValue) }
        }
    }
}

/// A separate draft keeps the chat composer (including pending replies) intact.
struct MediaRevisionSheet: View {
    let request: MediaRevision
    let refresh: (MessageEntry) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var draft: String
    @State private var original: Data?
    @State private var result: FileToSend?
    @State private var previewGeneration = 0
    @State private var recipe = PhotoRecipe()
    @State private var editing = false
    @State private var sending = false
    @State private var retry = 0
    @State private var issue: String?
    @State private var discarding = false
    @FocusState private var focused: Bool
    private var m: MessageEntry { request.message }
    private var copying: Bool { request.mode == .copy }
    private var model: AppModel { AppModel.shared }
    private var words: String { draft.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var changed: Bool { copying ? result != nil : words != m.copyText }
    private var title: String { copying ? "Edited copy" : (m.copyText.isEmpty ? "Add caption" : "Edit caption") }
    private var action: String { copying ? "Send copy" : (words.isEmpty && !m.copyText.isEmpty ? "Remove caption" : "Save") }

    init(request: MediaRevision, refresh: @escaping (MessageEntry) -> Void) {
        self.request = request
        self.refresh = refresh
        _draft = State(initialValue: request.mode == .copy ? "" : request.message.copyText)
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 16) {
                    if copying && result == nil {
                        if issue == nil { ProgressView("Opening editor…") }
                        else { Button("Try again") { retry += 1 } }
                    } else {
                        if let result {
                            if result.gif {
                                GifPlayer(data: result.bytes, controls: true).id(previewGeneration).frame(maxHeight: 280)
                            } else if let image = UIImage(data: result.bytes) {
                                Image(uiImage: image).resizable().scaledToFit().frame(maxHeight: 280)
                                    .clipShape(RoundedRectangle(cornerRadius: 16))
                            }
                            Button("Keep editing") { editing = true }
                            Text("A new message will go to \(model.chat(m.chat)?.displayTitle ?? "this chat"). The original stays in the chat.")
                                .font(.subheadline).foregroundStyle(.secondary)
                        } else {
                            Label(FileRef(m).gif ? "GIF" : (m.isVideo ? "Video" : "Photo"),
                                  systemImage: m.isVideo ? "video" : "photo").foregroundStyle(.secondary)
                        }
                        TextField("Add a caption", text: $draft, axis: .vertical)
                            .lineLimit(2...6).focused($focused)
                            .padding(14).background(.quaternary, in: RoundedRectangle(cornerRadius: 16))
                        if words.utf8.count > 4096 {
                            Text("Caption is too long. Remove \(words.utf8.count - 4096) bytes.").foregroundStyle(.red)
                        } else if !copying {
                            Text("Everyone in the chat will see this change.").font(.footnote).foregroundStyle(.secondary)
                        }
                    }
                    if let issue { Text(issue).font(.callout).foregroundStyle(.red) }
                }.frame(maxWidth: .infinity).padding()
            }
            .navigationTitle(title).navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { if changed { discarding = true } else { dismiss() } }
                }
                ToolbarItem(placement: .confirmationAction) {
                    if sending { ProgressView() }
                    else { Button(action) { submit() }.disabled(!changed || words.utf8.count > 4096) }
                }
            }
            .disabled(sending)
            .confirmationDialog("Discard changes?", isPresented: $discarding, titleVisibility: .visible) {
                Button("Discard changes", role: .destructive) { dismiss() }
            }
        }
        .accessibilityHidden(editing)
        .interactiveDismissDisabled(changed || sending)
        .privacySensitive()
        .task(id: retry) {
            if !copying { focused = true; return }
            guard original == nil, !editing else { return }
            issue = nil
            guard let core = model.core, m.mayRevise(.copy),
                  let data = try? await core.file(author: m.author, id: m.id, idx: 0),
                  !Task.isCancelled, core === model.core, m.mayRevise(.copy) else {
                issue = "Couldn’t open this image."
                return
            }
            original = data
            editing = true
        }
        .fullScreenCover(isPresented: $editing, onDismiss: { if result == nil { dismiss() } }) {
            if let original {
                ChatPhotoEditor(data: original, hd: model.settings?.hdUploads == true, initial: recipe,
                                close: { editing = false }) { next, file in
                    previewGeneration += 1
                    recipe = next
                    result = file
                }
            }
        }
    }

    private func submit() {
        guard !sending, changed, words.utf8.count <= 4096 else { return }
        let text = words
        sending = true
        issue = nil
        Task {
            defer { sending = false }
            do {
                guard let core = model.core, m.mayRevise(request.mode),
                      let live = try await core.message(author: m.author, id: m.id),
                      core === model.core, live.chat == m.chat, live.mayRevise(request.mode),
                      copying || live.copyText == m.copyText else {
                    issue = "This message changed or can no longer be edited. Reopen it to try again."
                    return
                }
                if let result, copying {
                    _ = try await core.sendFiles(chat: m.chat, files: [result], caption: text)
                } else if !copying {
                    try await core.edit(chat: m.chat, id: m.id, text: text)
                    if let updated = try? await core.message(author: m.author, id: m.id), core === model.core {
                        refresh(updated)
                    }
                } else { return }
                dismiss()
            } catch { issue = explain(error) }
        }
    }
}
