import AVFoundation
import PhotosUI
import SongbirdCore
import SwiftUI
import UniformTypeIdentifiers

// Only send operations receive the story reference. Lookups use the recipient.
extension Data {
    static func storyDestination(author: Data, frame: Data) -> Data {
        Data("story:".utf8) + author + frame
    }

    var composerRecipient: Data {
        count == 38 && starts(with: "story:".utf8) ? Data(dropFirst(6).prefix(16)) : self
    }
}

/// The composer (26): text with the reply or edit above it, attachments, and the
/// microphone that becomes Send when there's text. Hold the microphone to record; slide left
/// to cancel, up to lock.
struct Composer: View {
    let state: ConversationState
    let chat: ChatEntry?
    let chatId: Data
    /// Set in the story viewer: what is sent answers a story, and lands in the chat.
    var story: StoryReplying?
    @State private var text = ""
    @State private var attaching = false
    @State private var pendingReview: AttachmentReview?
    @State private var review: AttachmentReview?
    @State private var pasteWork: Task<Void, Never>?
    /// The Stickers and GIFs panel; emoji come from the keyboard.
    @State private var choosingSticker = false
    /// The sticker maker, full screen over the chat.
    @State private var makingSticker = false
    @State private var typingSent = false
    @State private var typingStop: Task<Void, Never>?
    @State private var draftSave: Task<Void, Never>?
    @State private var draftField = DraftField()
    /// A rejected send may only put its text back into the same, untouched field.
    @State private var pendingSubmission: UUID?
    @State private var preview: LinkPreview?
    @State private var recorder = VoiceRecorder()
    @State private var focused = false
    /// Where the caret stands in the text (UTF-16), for the mention being typed.
    @State private var caret = 0
    /// A caret the composer asks for after changing the text itself (a picked mention).
    @State private var cursor: Int?
    /// Group members' usernames, by account: the people who can be mentioned.
    @State private var handles: [Data: String] = [:]
    /// Messages sent from here still sending: "Sent" is said once each leaves that state.
    @State private var awaiting: Set<Data> = []
    /// Images pasted into the field, shown before they're sent.
    @State private var pastedPhotos: PastedPhotos?
    /// The keyboard's pictures in the text (Genmoji, stickers), in order: each stands
    /// where the text has U+FFFC.
    @State private var pictures: [KeyboardPicture] = []
    /// An emoticon to put in the field.
    @State private var insertion: EmoticonInsertion?
    /// Emoticons matching the `:name` being typed.
    @State private var emoticonMatches: [Emoticon] = []
    @State private var emoticonSearch: Task<Void, Never>?
    @Environment(\.sb) private var sb
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var model: AppModel { AppModel.shared }
    @State private var departing: String?

    var body: some View {
        VStack(spacing: 0) {
            if let edit = state.editing {
                contextCard(title: "Edit message", label: "Editing", text: edit.copyText, icon: .edit, hue: sb.primary, cancel: "Cancel edit") {
                    state.editing = nil
                    text = ""
                }
            } else if let reply = state.replyTo {
                let name = model.name(of: reply.author)
                contextCard(
                    title: name, label: "Replying to \(name)",
                    text: reply.copyText.isEmpty ? "Attachment" : reply.copyText, icon: .reply,
                    hue: Legible.sender(hue: reply.mine ? sb.primary : sb.avatar(reply.author), quiet: sb.mutedFg, canvas: sb.card, scheme: scheme),
                    cancel: "Cancel reply"
                ) {
                    state.replyTo = nil
                }
            }
            if let preview, state.editing == nil {
                HStack(spacing: 8) {
                    Glyph(.link, size: 14).foregroundStyle(sb.primary)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(preview.title.isEmpty ? preview.url : preview.title).sbFont(.small, .semibold).lineLimit(1)
                        if !preview.description.isEmpty { Text(preview.description).sbFont(.caption).foregroundStyle(sb.mutedFg).lineLimit(1) }
                    }
                    Spacer()
                    IconButton(.close, "Remove link preview", size: 16) { self.preview = nil }
                }
                .padding(.leading, 14).padding(.trailing, 4).padding(.vertical, 4)
                .glass(in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
                .padding(.horizontal, 12)
                .padding(.bottom, 8)
            }
            if !suggestions.isEmpty, !recorder.recording {
                MentionList(people: suggestions, pick: mention)
            } else if !emoticonMatches.isEmpty, !recorder.recording, state.editing == nil {
                EmoticonSuggestions(found: emoticonMatches) { e in
                    guard let token = EmoticonTyping.token(in: text, caret: caret) else { return }
                    emoticonMatches = []
                    insert(EmoticonPick(pack: e.pack, object: e.object, shortcode: e.shortcode), replacing: token.range)
                }
                .transition(reduceMotion ? .opacity : .opacity.combined(with: .offset(y: 6)))
            }
            ZStack(alignment: .bottom) {
                // One floating capsule: attach, the field, stickers, then the microphone
                // that becomes Send. The messages scroll on under it. It stays, unseen, while
                // recording: the finger on the microphone is what ends the recording.
                HStack(alignment: .bottom, spacing: 0) {
                    Button { attaching = true } label: {
                        Glyph(.plus, size: 22).foregroundStyle(sb.mutedFg).frame(width: 44, height: 44)
                    }
                    .accessibilityLabel("Attach")
                    .disabled(state.editing != nil)
                    ComposerField(
                        text: $text,
                        pictures: $pictures,
                        insertion: $insertion,
                        caret: $caret,
                        cursor: $cursor,
                        focused: $focused,
                        placeholder: story?.placeholder ?? "Message",
                        departing: departing,
                        returnSends: model.settings?.enterSends == true,
                        ink: UIColor(sb.fg),
                        muted: UIColor(sb.mutedFg),
                        tint: UIColor(sb.primary),
                        submit: send,
                        willFocus: { state.composerWillFocus.send() },
                        pasteImages: pasteHandler
                    )
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: {
                        state.composerFrame = $0
                    }
                    Button { choosingSticker = true } label: {
                        Glyph(.sticker, size: 22).foregroundStyle(sb.mutedFg).frame(width: 44, height: 44)
                    }
                    .accessibilityLabel("Stickers and GIFs")
                    .disabled(state.editing != nil)
                    ZStack {
                        if sendable {
                            Button(action: send) {
                                Glyph(.send, size: 18)
                                    .foregroundStyle(sb.onPrimary)
                                    .frame(width: 36, height: 36)
                                    .background(sb.primary, in: Circle())
                                    .frame(width: 44, height: 44)
                            }
                            .accessibilityLabel(state.editing == nil ? "Send" : "Save edit")
                            .transition(swap)
                        } else {
                            MicButton(recorder: recorder, send: sendVoice)
                                .transition(swap)
                        }
                    }
                    .animation(reduceMotion ? nil : .easeInOut(duration: 0.24), value: sendable)
                }
                .padding(.horizontal, 2)
                .glass(in: RoundedRectangle(cornerRadius: 22, style: .continuous))
                .padding(.horizontal, 12)
                .padding(.bottom, 8)
                .opacity(recorder.recording ? 0 : 1)
                .accessibilityHidden(recorder.recording)
                if recorder.recording {
                    RecordingBar(recorder: recorder, send: sendVoice)
                }
            }
        }
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.24), value: state.editing?.id)
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.24), value: state.replyTo?.id)
        // A draft keeps words only: a picture's place without its picture is dropped.
        .onAppear { takeDraft() }
        .onChange(of: chat?.draft) { _, _ in takeDraft() }
        .onChange(of: state.editing?.id) { _, _ in
            pendingSubmission = nil
            if let e = state.editing { pictures = []; text = e.copyText; focused = true }
        }
        .onChange(of: state.replyTo?.id) { _, id in if id != nil { focused = true } }
        .task(id: departing) {
            guard departing != nil else { return }
            try? await Task.sleep(for: .milliseconds(550))
            if !Task.isCancelled { departing = nil }
        }
        .onChange(of: model.conversation.messages.last?.id) { _, _ in departing = nil }
        .onChange(of: text) { _, new in
            draftField.changed(to: new)
            if !new.isEmpty { departing = nil; pendingSubmission = nil }
            changed(new)
            // UIKit can report the caret before the text it follows, so both look again.
            lookUpEmoticons()
        }
        .onChange(of: caret) { _, _ in lookUpEmoticons() }
        .onDisappear {
            pasteWork?.cancel()
            pendingSubmission = nil
            draftSave?.cancel()
            stopTyping()
            if story != nil {
                if recorder.recording { _ = recorder.stop(send: false) }
                return
            }
            // An in-progress edit is not the chat draft. Keep the saved words
            // when membership changes while the editor is visible.
            if state.editing != nil, model.chat(chatId)?.leftGroup == true {
                state.editing = nil
                return
            }
            guard draftField.touched else { return }
            let draft = state.editing == nil ? KeyboardPictures.words(text, pictures) : ""
            let id = chatId
            if let core = model.core, let account = model.me {
                Task {
                    guard model.core === core, model.me == account else { return }
                    try? await core.setDraft(chat: id, draft: draft)
                }
            }
        }
        .onChange(of: engagement, initial: true) { _, now in story?.engagement = now }
        .task(id: mentionable.map(\.account)) { await loadHandles() }
        .onChange(of: settled) { _, done in
            guard !done.isEmpty else { return }
            let sent = done.values.contains { $0 != .failed }
            awaiting.subtract(done.keys)
            if sent { UIAccessibility.post(notification: .announcement, argument: "Sent") }
        }
        .onChange(of: recorder.capped) { _, capped in
            if capped, let (url, ms) = recorder.stop(send: true) { sendVoice(url, ms) }
        }
        .sheet(isPresented: $choosingSticker) {
            NavigationStack {
                StickerPicker(chatId: chatId, done: { choosingSticker = false }, standalone: true, make: {
                    choosingSticker = false
                    Task {
                        // Once the panel is down, so the maker's pickers can present.
                        try? await Task.sleep(for: .milliseconds(400))
                        makingSticker = true
                    }
                }, insertEmoticon: state.editing == nil ? { pick in
                    choosingSticker = false
                    insert(pick, replacing: nil)
                } : nil)
            }
            .presentationDetents([.medium, .large])
            .presentationDragIndicator(.visible)
        }
        .fullScreenCover(isPresented: $makingSticker) {
            StickerMaker(target: MakerTarget(chat: chatId, draft: nil)) { _ in makingSticker = false }
        }
        .fullScreenCover(item: $pastedPhotos) { photos in
            PhotoSendPreview(files: photos.files, inputs: photos.inputs, fixedCaption: text.trimmingCharacters(in: .whitespacesAndNewlines)) {
                pastedPhotos = nil
            } send: { files, caption in
                await sendPasted(files, caption: caption)
            }
        }
        .fullScreenCover(item: $review) { draft in
            PhotoSendPreview(files: draft.files, inputs: draft.inputs, viewOnce: draft.once) {
                review = nil
            } send: { files, caption in
                guard !files.isEmpty, !draft.once || files.count == 1 else { return }
                let id = chatId
                let sent = await AppModel.shared.run { core in
                    if draft.once {
                        _ = try await core.sendViewOnce(chat: id, file: files[0])
                    } else {
                        _ = try await core.sendFiles(chat: id, files: files, caption: caption)
                    }
                }
                if sent { review = nil }
            }
        }
        // A cover presented by a medium detent can inherit zero safe-area
        // insets from Photos. Present it from the chat once dismissal completes.
        .sheet(isPresented: $attaching, onDismiss: {
            if let pendingReview {
                self.pendingReview = nil
                review = pendingReview
            }
        }) {
            AttachSheet(chatId: chatId, showReview: { draft in
                pendingReview = draft
                attaching = false
            }) { attaching = false }
        }
    }

    /// How far a reply to a story has come: the story waits meanwhile.
    private var engagement: StoryReplying.Engagement {
        if attaching || choosingSticker || makingSticker || recorder.recording
            || pendingReview != nil || review != nil || pastedPhotos != nil { return .elsewhere }
        if focused { return text.isEmpty ? .choosing : .writing }
        return text.isEmpty ? .none : .elsewhere
    }

    /// Where pasted images go: nowhere while a message is being edited, as Attach is off then.
    private var pasteHandler: (([Data]) -> Void)? {
        guard state.editing == nil else { return nil }
        return { pasted($0) }
    }

    private var sendable: Bool {
        !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || state.editing != nil
    }

    /// Send and the microphone trade places by fading and growing (240 ms).
    private var swap: AnyTransition {
        reduceMotion ? .opacity : .opacity.combined(with: .scale(scale: 0.6))
    }

    /// What a reply or an edit is about, on a card floating over the messages: a bar and the
    /// name in the author's hue (the primary while editing), the text quiet under it.
    private func contextCard(title: String, label: String, text: String, icon: Icon, hue: Color, cancel: String, run: @escaping () -> Void) -> some View {
        HStack(spacing: 0) {
            Rectangle().fill(hue).frame(width: 3)
            Glyph(icon, size: 16).foregroundStyle(hue).padding(.leading, 10)
            VStack(alignment: .leading, spacing: 1) {
                Text(title).font(.system(size: 13, weight: .semibold)).foregroundStyle(hue).lineLimit(1)
                Text(text).font(.system(size: 13)).foregroundStyle(sb.mutedFg).lineLimit(1)
            }
            .padding(.leading, 8)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(label): \(text)")
            Spacer(minLength: 8)
            IconButton(.close, cancel, size: 16, action: run)
        }
        .frame(minHeight: 48)
        .fixedSize(horizontal: false, vertical: true)
        .background(sb.card)
        .clipShape(RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: sb.r.card, style: .continuous).strokeBorder(sb.border, lineWidth: 1))
        .shadow(color: .black.opacity(0.08), radius: 8, y: 2)
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
        .transition(reduceMotion ? .opacity : .opacity.combined(with: .offset(y: 6)))
    }

    /// Puts an emoticon in the field, at the caret or over the `:name` typed.
    private func insert(_ pick: EmoticonPick, replacing: NSRange?) {
        Task {
            guard let a = await EmoticonTyping.attachment(pick, font: ComposerField.font) else {
                toast("That emoticon couldn't be read.")
                return
            }
            insertion = EmoticonInsertion(attachment: a, replacing: replacing)
            focused = true
        }
    }

    /// Looks up emoticons for the `:name` before the caret, a moment after typing.
    private func lookUpEmoticons() {
        emoticonSearch?.cancel()
        guard state.editing == nil, let token = EmoticonTyping.token(in: text, caret: caret) else {
            if !emoticonMatches.isEmpty { withAnimation(reduceMotion ? nil : .easeOut(duration: 0.15)) { emoticonMatches = [] } }
            return
        }
        emoticonSearch = Task {
            try? await Task.sleep(for: .milliseconds(90))
            guard !Task.isCancelled, let found = try? await model.core?.emoticons(query: token.query) else { return }
            guard !Task.isCancelled else { return }
            withAnimation(reduceMotion ? nil : .easeOut(duration: 0.15)) { emoticonMatches = Array(found.prefix(24)) }
        }
    }

    private func takeDraft() {
        let draft = (chat?.draft ?? "").replacingOccurrences(of: "\u{FFFC}", with: "")
        if let words = draftField.arrives(draft) { text = words }
    }

    private func changed(_ new: String) {
        // A draft put in the field is neither typing nor new words to save.
        // Typing: said once, stopped after five quiet seconds or when cleared.
        if story == nil && draftField.touched && (model.settings?.typingIndicators ?? true) {
            if !new.isEmpty && !typingSent {
                typingSent = true
                Task { try? await model.core?.typing(chat: chatId, started: true) }
            }
            typingStop?.cancel()
            typingStop = Task {
                try? await Task.sleep(for: .seconds(new.isEmpty ? 0 : 5))
                guard !Task.isCancelled else { return }
                stopTyping()
            }
        }
        // The draft, kept a moment after typing stops.
        draftSave?.cancel()
        if story == nil, draftField.touched, state.editing == nil, let core = model.core, let account = model.me {
            let id = chatId
            let draft = KeyboardPictures.words(new, pictures)
            draftSave = Task {
                try? await Task.sleep(for: .seconds(1.5))
                guard !Task.isCancelled, model.core === core, model.me == account else { return }
                try? await core.setDraft(chat: id, draft: draft)
            }
        }
        // A link's preview, through the content relay, when previews are on.
        if model.settings?.linkPreviews ?? true, state.editing == nil {
            let hasLink = new.contains("http://") || new.contains("https://")
            if !hasLink { preview = nil } else if preview == nil {
                Task {
                    try? await Task.sleep(for: .milliseconds(600))
                    guard text == new else { return }
                    preview = try? await model.core?.linkPreview(text: new)
                }
            }
        }
    }

    private func stopTyping() {
        typingStop?.cancel()
        guard typingSent else { return }
        typingSent = false
        let id = chatId
        Task { try? await AppModel.shared.core?.typing(chat: id, started: false) }
    }

    private func send() {
        let body = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !body.isEmpty else { return }
        let pics = pictures
        if let edit = state.editing {
            // Keep the edit and its context in place until the core accepts it.
            let words = KeyboardPictures.words(body, pics)
            submit(editing: true) { core in
                try await core.edit(chat: edit.chat, id: edit.id, text: words)
                return []
            }
            return
        }
        let reply = state.replyTo
        let id = chatId
        let places = body.filter { $0 == KeyboardPictures.placeholder }.count
        // Finish validating and encoding before clearing any part of the draft.
        if pics.isEmpty || places != pics.count {
            let words = KeyboardPictures.words(body, pics).replacingOccurrences(of: "\u{FFFC}", with: "")
            submit { core in
                [try await core.sendText(chat: id, text: words, replyAuthor: reply?.author, replyId: reply?.id)]
            }
        } else if body == String(KeyboardPictures.placeholder), let p = pics.first, p.bytes == nil {
            // One keyboard picture alone goes as a sticker.
            guard let png = KeyboardPictures.png(p.image, side: KeyboardPictures.stickerSide, limit: KeyboardPictures.stickerLimit) else {
                toast("That sticker couldn't be read.")
                return
            }
            let description = p.description
            submit { core in
                [try await core.sendOwnSticker(chat: id, bytes: png, description: description)]
            }
        } else {
            var out: [PictureToSend] = []
            for p in pics {
                // An emoticon goes as its pack has it.
                guard let bytes = p.bytes ?? KeyboardPictures.png(p.image, side: KeyboardPictures.inlineSide, limit: KeyboardPictures.inlineLimit) else {
                    toast("A picture in the message couldn't be read.")
                    return
                }
                out.append(PictureToSend(bytes: bytes, description: p.description))
            }
            submit { [out] core in
                [try await core.sendTextWithPictures(chat: id, text: body, pictures: out, replyAuthor: reply?.author, replyId: reply?.id)]
            }
        }
    }

    private func submit(editing: Bool = false, _ work: @escaping @Sendable (SongbirdCore) async throws -> [Data]) {
        guard let core = model.core, let account = model.me else { toast("Songbird is still starting."); return }
        guard !editing || pendingSubmission == nil else { return }
        let original = text
        let pics = pictures
        let reply = state.replyTo
        let edit = state.editing?.id
        let submission = UUID()
        pendingSubmission = submission
        draftSave?.cancel()
        stopTyping()
        if !editing {
            if !reduceMotion && Playful.on {
                state.textSubmittedMs = Times.nowMs
                if pics.isEmpty { departing = String(original.prefix(150)) }
            }
            text = ""
            pictures = []
            preview = nil
            state.replyTo = nil
        }
        Task {
            defer { if pendingSubmission == submission { pendingSubmission = nil } }
            guard model.core === core, model.me == account else { return }
            let sent = await model.ask(work)
            guard model.core === core, model.me == account else { return }
            if let sent, !sent.isEmpty { watch(sent) }
            guard pendingSubmission == submission else { return }
            if editing {
                guard sent != nil, state.editing?.id == edit, text == original, pictures == pics else { return }
                state.editing = nil
                text = ""
                pictures = []
                preview = nil
                return
            }
            guard text.isEmpty, pictures.isEmpty, state.editing == nil, state.replyTo == nil else { return }
            if sent == nil {
                // No outbox entry exists to retry. Restore only to the same untouched field.
                pictures = pics
                text = original
                state.replyTo = reply
            } else {
                if story == nil { try? await core.setDraft(chat: chatId, draft: "") }
            }
        }
    }

    /// Pasted images, made ready as picked photos are (scaled, re-encoded without metadata),
    /// then shown for a look before they go.
    private func pasted(_ images: [Data]) {
        let hd = model.settings?.hdUploads ?? false
        pasteWork?.cancel()
        pasteWork = Task {
            var files: [FileToSend] = []
            var inputs = PhotoInputs()
            for data in images {
                guard !Task.isCancelled else { return }
                guard let file = await Outgoing.preparePhoto(data, hd: hd) else { continue }
                if !hd && !file.gif { inputs.keep(data, at: files.count) }
                files.append(file)
            }
            guard !Task.isCancelled, state.editing == nil, !attaching, review == nil else { return }
            guard !files.isEmpty else { toast("That image couldn't be read."); return }
            if files.count < images.count { toast("Some images couldn't be read.") }
            pastedPhotos = PastedPhotos(inputs: inputs, files: files)
        }
    }

    /// Sends pasted images with what's typed as their caption, which then leaves the field.
    private func sendPasted(_ files: [FileToSend], caption: String) async {
        let id = chatId
        let draft = text
        guard let core = model.core,
              let sent = await model.ask({ try await $0.sendFiles(chat: id, files: files, caption: caption) }),
              model.core === core else { return }
        pastedPhotos = nil
        watch(sent)
        guard text == draft, text.trimmingCharacters(in: .whitespacesAndNewlines) == caption,
              state.editing == nil else { return }
        draftSave?.cancel()
        stopTyping()
        pictures = []
        text = ""
        preview = nil
        state.replyTo = nil
        try? await core.setDraft(chat: id, draft: "")
    }

    private func sendVoice(_ url: URL, _ ms: UInt32) {
        guard let file = Outgoing.voice(at: url, ms: ms, waveform: recorder.waveform) else { toast("Couldn't send the voice message."); return }
        try? FileManager.default.removeItem(at: url)
        let id = chatId
        Task {
            if let sent = await model.ask({ try await $0.sendFiles(chat: id, files: [file], caption: "") }) { watch(sent) }
        }
    }

    // MARK: Sent

    /// Messages the core has sent: "Sent" is said now for any already past sending, and later
    /// for the rest, once each.
    private func watch(_ ids: [Data]) {
        if let story {
            focused = false
            story.sent()
            return
        }
        let live = model.conversation.chat == chatId ? model.conversation.messages : []
        var pending: Set<Data> = []
        var sent = false
        for id in ids {
            switch live.first(where: { $0.id == id })?.status {
            case .sending?, nil: pending.insert(id)
            case .failed?: break
            default: sent = true
            }
        }
        if sent { UIAccessibility.post(notification: .announcement, argument: "Sent") }
        awaiting.formUnion(pending)
    }

    /// The awaited messages that have left sending, with where they went.
    private var settled: [Data: MessageStatus] {
        guard !awaiting.isEmpty, model.conversation.chat == chatId else { return [:] }
        var out: [Data: MessageStatus] = [:]
        for m in model.conversation.messages where awaiting.contains(m.id) && m.status != .sending { out[m.id] = m.status }
        return out
    }

    // MARK: Mentions

    /// The group's other members who have a username: only they can be mentioned by name.
    private var mentionable: [GroupMember] {
        guard let d = state.details, !d.channel, state.editing == nil else { return [] }
        return d.members.filter { !$0.me }
    }

    /// The "@name" being typed where the caret stands: its range and what follows the "@".
    private var typedMention: (NSRange, String)? {
        let ns = text as NSString
        let end = min(caret, ns.length)
        var start = end
        while start > 0 {
            let c = ns.character(at: start - 1)
            if let u = UnicodeScalar(c), CharacterSet.whitespacesAndNewlines.contains(u) { break }
            start -= 1
        }
        guard start < end, ns.character(at: start) == 0x40 else { return nil }
        let query = ns.substring(with: NSRange(location: start + 1, length: end - start - 1))
        guard query.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "_" || $0 == "." }) else { return nil }
        return (NSRange(location: start, length: end - start), query)
    }

    /// Who matches the "@name" being typed, by username or name, at most five.
    private var suggestions: [MentionPerson] {
        guard focused, let (_, query) = typedMention else { return [] }
        let people = mentionable.compactMap { m -> MentionPerson? in
            guard let handle = handles[m.account], !handle.isEmpty else { return nil }
            return MentionPerson(account: m.account, name: m.name.isEmpty ? handle : m.name, username: handle)
        }
        let q = query.lowercased()
        let hits = q.isEmpty ? people : people.filter {
            $0.username.lowercased().hasPrefix(q) || $0.name.lowercased().split(separator: " ").contains { $0.hasPrefix(q) }
        }
        // The exact handle already typed needs no suggestion.
        if hits.count == 1, hits[0].username.lowercased() == q { return [] }
        return Array(hits.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }.prefix(5))
    }

    /// Puts "@username " where the "@name" being typed stands.
    private func mention(_ person: MentionPerson) {
        guard let (range, _) = typedMention else { return }
        let insert = "@\(person.username) "
        let ns = text as NSString
        cursor = range.location + (insert as NSString).length
        text = ns.replacingCharacters(in: range, with: insert)
    }

    private func loadHandles() async {
        guard let core = model.core else { return }
        var found = handles
        for m in mentionable where found[m.account] == nil {
            found[m.account] = (try? await core.person(account: m.account))?.username ?? ""
        }
        handles = found
    }
}

/// Someone who can be mentioned: their name, and the username the mention is written with.
private struct MentionPerson: Identifiable, Equatable {
    let account: Data
    let name: String
    let username: String
    var id: Data { account }
}

/// The members matching the "@name" being typed, above the field: tap one to mention them.
private struct MentionList: View {
    let people: [MentionPerson]
    let pick: (MentionPerson) -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 0) {
            ForEach(people) { p in
                Button { pick(p) } label: {
                    HStack(spacing: 10) {
                        Avatar(name: p.name, id: p.account, size: 30)
                        VStack(alignment: .leading, spacing: 0) {
                            Text(p.name).sbFont(.small, .semibold).foregroundStyle(sb.fg).lineLimit(1)
                            Text(handle(p.username)).sbFont(.caption).foregroundStyle(sb.mutedFg).lineLimit(1)
                        }
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 6)
                    .contentShape(Rectangle())
                }
                .buttonStyle(PressDim())
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("Mention \(p.name), \(handle(p.username))")
            }
        }
        .padding(.vertical, 6)
        .glass(in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("People to mention")
    }
}

// MARK: - The field

/// The message field: a text view that grows to six lines, with Bold and Italic in its edit
/// menu while text is selected, which wrap the selection in `*` or `_` as the bubbles
/// read them. It reports where the caret stands, for mentions.
struct ComposerField: UIViewRepresentable {
    @Binding var text: String
    /// The keyboard's pictures in the text, in order.
    @Binding var pictures: [KeyboardPicture]
    /// An emoticon to put in the text, taken once it's in.
    @Binding var insertion: EmoticonInsertion?
    @Binding var caret: Int
    @Binding var cursor: Int?
    @Binding var focused: Bool
    let placeholder: String
    let departing: String?
    let returnSends: Bool
    let ink: UIColor
    let muted: UIColor
    let tint: UIColor
    let submit: () -> Void
    let willFocus: () -> Void
    /// Images pasted into the field (a screenshot, an image copied from an app), in the
    /// pasteboard's order, as their bytes. A text view holds text, so they come here instead.
    var pasteImages: (([Data]) -> Void)?

    static let maxLines: CGFloat = 6
    static let inset: CGFloat = 11.5

    static var font: UIFont {
        UIFontMetrics(forTextStyle: .body).scaledFont(for: .systemFont(ofSize: SBText.body.size))
    }

    func makeUIView(context: Context) -> UITextView {
        let v = PastingTextView()
        v.delegate = context.coordinator
        v.pasteImages = pasteImages
        v.font = Self.font
        v.adjustsFontForContentSizeCategory = true
        v.backgroundColor = .clear
        v.textContainerInset = UIEdgeInsets(top: Self.inset, left: 0, bottom: Self.inset, right: 0)
        v.textContainer.lineFragmentPadding = 0
        v.isScrollEnabled = false
        v.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        // Genmoji and the keyboard's stickers come into the text as pictures.
        if #available(iOS 18.0, *) { v.supportsAdaptiveImageGlyph = true }
        v.accessibilityLabel = placeholder
        let label = UILabel()
        label.text = placeholder
        label.font = Self.font
        label.adjustsFontForContentSizeCategory = true
        label.isAccessibilityElement = false
        label.translatesAutoresizingMaskIntoConstraints = false
        v.addSubview(label)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: v.frameLayoutGuide.leadingAnchor),
            label.trailingAnchor.constraint(lessThanOrEqualTo: v.frameLayoutGuide.trailingAnchor),
            label.topAnchor.constraint(equalTo: v.frameLayoutGuide.topAnchor, constant: Self.inset),
        ])
        context.coordinator.placeholder = label
        v.text = text
        return v
    }

    func updateUIView(_ v: UITextView, context: Context) {
        let c = context.coordinator
        c.parent = self
        (v as? PastingTextView)?.pasteImages = pasteImages
        if let ins = insertion {
            let attributes: [NSAttributedString.Key: Any] = [.font: v.font ?? Self.font, .foregroundColor: ink]
            let piece = NSMutableAttributedString(attachment: ins.attachment)
            piece.addAttributes(attributes, range: NSRange(location: 0, length: piece.length))
            let all = NSMutableAttributedString(attributedString: v.attributedText)
            let length = all.length
            var range = ins.replacing ?? v.selectedRange
            range.location = min(range.location, length)
            range.length = min(range.length, length - range.location)
            all.replaceCharacters(in: range, with: piece)
            v.attributedText = all
            v.typingAttributes = attributes
            v.selectedRange = NSRange(location: range.location + piece.length, length: 0)
            Task { @MainActor in
                insertion = nil
                c.textViewDidChange(v)
            }
            return
        }
        v.textColor = ink
        v.tintColor = tint
        c.placeholder?.text = departing ?? placeholder
        c.placeholder?.textColor = departing == nil ? muted : ink
        v.returnKeyType = returnSends ? .send : .default
        if v.text != text {
            c.updating = true
            if text.contains(KeyboardPictures.placeholder) {
                // The text changed here (a mention, an emoji): its pictures stay in their places.
                let attributes: [NSAttributedString.Key: Any] = [.font: v.font ?? Self.font, .foregroundColor: ink]
                v.attributedText = KeyboardPictures.attributed(text, pictures, attributes: attributes)
                v.typingAttributes = attributes
            } else {
                v.text = text
            }
            let length = (text as NSString).length
            v.selectedRange = NSRange(location: min(cursor ?? length, length), length: 0)
            c.updating = false
            let at = v.selectedRange.location
            Task { @MainActor in
                if caret != at { caret = at }
                if cursor != nil { cursor = nil }
            }
        }
        c.placeholder?.isHidden = !text.isEmpty
        if focused, !v.isFirstResponder {
            Task { @MainActor in v.becomeFirstResponder() }
        } else if !focused, v.isFirstResponder {
            Task { @MainActor in v.resignFirstResponder() }
        }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView v: UITextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width > 0 else { return nil }
        let fit = v.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude))
        let line = (v.font ?? Self.font).lineHeight
        let most = ceil(line * Self.maxLines + Self.inset * 2)
        let scroll = fit.height > most
        if v.isScrollEnabled != scroll { Task { @MainActor in v.isScrollEnabled = scroll } }
        return CGSize(width: width, height: min(ceil(fit.height), most))
    }

    func makeCoordinator() -> Coordinator { Coordinator(parent: self) }

    /// A text view whose Paste (the edit menu, or ⌘V on a keyboard) takes images too: with an
    /// image on the pasteboard it hands the images on and inserts nothing; with text only it
    /// pastes as any field does.
    final class PastingTextView: UITextView {
        var pasteImages: (([Data]) -> Void)?

        override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
            if action == #selector(paste(_:)), pasteImages != nil, UIPasteboard.general.hasImages { return true }
            return super.canPerformAction(action, withSender: sender)
        }

        override func paste(_ sender: Any?) {
            let board = UIPasteboard.general
            guard let pasteImages, board.hasImages else { return super.paste(sender) }
            let images = Self.images(on: board)
            guard !images.isEmpty else { return super.paste(sender) }
            pasteImages(images)
        }

        /// Each item's image as the app that copied it encoded it (a GIF stays animated), else
        /// as PNG; at most 30, as the photo picker allows.
        static func images(on board: UIPasteboard) -> [Data] {
            let types = [UTType.gif, .png, .jpeg, .heic, .webP, .tiff, .image].map(\.identifier)
            var out: [Data] = []
            for i in 0..<board.numberOfItems where out.count < 30 {
                let item = IndexSet(integer: i)
                if let data = types.lazy.compactMap({ board.data(forPasteboardType: $0, inItemSet: item)?.first }).first {
                    out.append(data)
                }
            }
            if out.isEmpty { out = (board.images ?? []).prefix(30).compactMap { $0.pngData() } }
            return out
        }
    }

    @MainActor
    final class Coordinator: NSObject, UITextViewDelegate {
        var parent: ComposerField
        weak var placeholder: UILabel?
        var updating = false

        init(parent: ComposerField) { self.parent = parent }

        func textViewDidChange(_ v: UITextView) {
            guard !updating else { return }
            placeholder?.isHidden = !v.text.isEmpty
            let found = KeyboardPictures.collect(from: v.attributedText)
            if parent.pictures != found { parent.pictures = found }
            if parent.text != v.text { parent.text = v.text }
            if parent.caret != v.selectedRange.location { parent.caret = v.selectedRange.location }
        }

        func textViewDidChangeSelection(_ v: UITextView) {
            guard !updating else { return }
            let at = v.selectedRange.location + v.selectedRange.length
            if parent.caret != at { parent.caret = at }
        }

        func textViewShouldBeginEditing(_ v: UITextView) -> Bool {
            parent.willFocus()
            return true
        }

        func textViewDidBeginEditing(_ v: UITextView) { if !parent.focused { parent.focused = true } }
        func textViewDidEndEditing(_ v: UITextView) { if parent.focused { parent.focused = false } }

        func textView(_ v: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool {
            guard parent.returnSends, text == "\n" else { return true }
            parent.submit()
            return false
        }

        func textView(_ v: UITextView, editMenuForTextIn range: NSRange, suggestedActions: [UIMenuElement]) -> UIMenu? {
            guard range.length > 0 else { return nil }
            let bold = UIAction(title: "Bold", image: UIImage(systemName: "bold")) { [weak self, weak v] _ in
                guard let self, let v else { return }
                self.wrap(v, range, in: "*")
            }
            let italic = UIAction(title: "Italic", image: UIImage(systemName: "italic")) { [weak self, weak v] _ in
                guard let self, let v else { return }
                self.wrap(v, range, in: "_")
            }
            let format = UIMenu(title: "", options: .displayInline, children: [bold, italic])
            return UIMenu(children: [format] + suggestedActions)
        }

        /// Wraps the selection, less any spaces at its ends, in `marker`; or unwraps it when
        /// it's already wrapped. The text stays selected.
        private func wrap(_ v: UITextView, _ range: NSRange, in marker: String) {
            let ns = v.text as NSString
            var r = range
            let space = CharacterSet.whitespacesAndNewlines
            func isSpace(_ i: Int) -> Bool { UnicodeScalar(ns.character(at: i)).map { space.contains($0) } ?? false }
            while r.length > 0, isSpace(r.location) { r.location += 1; r.length -= 1 }
            while r.length > 0, isSpace(r.location + r.length - 1) { r.length -= 1 }
            guard r.length > 0 else { return }
            let m = (marker as NSString).length
            let inner = ns.substring(with: r)
            let wrapped = r.location >= m && r.location + r.length + m <= ns.length
                && ns.substring(with: NSRange(location: r.location - m, length: m)) == marker
                && ns.substring(with: NSRange(location: r.location + r.length, length: m)) == marker
            let target = wrapped ? NSRange(location: r.location - m, length: r.length + 2 * m) : r
            guard let start = v.position(from: v.beginningOfDocument, offset: target.location),
                  let end = v.position(from: start, offset: target.length),
                  let span = v.textRange(from: start, to: end) else { return }
            v.replace(span, withText: wrapped ? inner : marker + inner + marker)
            v.selectedRange = NSRange(location: wrapped ? r.location - m : r.location + m, length: r.length)
            textViewDidChange(v)
            UIAccessibility.post(notification: .announcement, argument: wrapped ? "Formatting removed" : (marker == "*" ? "Bold" : "Italic"))
        }
    }
}

// MARK: - Voice

/// Records a voice message as AAC.
@MainActor
@Observable
final class VoiceRecorder: NSObject, AVAudioRecorderDelegate {
    private(set) var recording = false
    private(set) var locked = false
    private(set) var started = Date()
    private(set) var level: Float = 0
    /// The loudness measured while recording, 0 to 255 a sample, at most 100 samples: sent with
    /// the note so its bars show its real shape.
    @ObservationIgnored private(set) var waveform = Data()
    @ObservationIgnored private var levels: [Float] = []
    var cancelling = false
    /// The longest note: it sends itself when reached.
    static let maxSeconds: Double = 600
    /// Set when a note reaches [`maxSeconds`]; the composer sends it.
    private(set) var capped = false
    @ObservationIgnored private var recorder: AVAudioRecorder?
    @ObservationIgnored private var meter: Timer?
    @ObservationIgnored private var starting = false

    func start() async {
        guard !recording, !starting else { return }
        starting = true
        defer { starting = false }
        let session = AVAudioSession.sharedInstance()
        let allowed: Bool = await withCheckedContinuation { c in AVAudioApplication.requestRecordPermission { c.resume(returning: $0) } }
        guard allowed else { toast("Allow Songbird to use the microphone, then record again."); return }
        do {
            try session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker, .allowBluetoothHFP])
            try session.setActive(true)
            let url = FileManager.default.temporaryDirectory.appendingPathComponent("voice-\(UUID().uuidString).m4a")
            let r = try AVAudioRecorder(url: url, settings: [
                AVFormatIDKey: kAudioFormatMPEG4AAC,
                AVSampleRateKey: 24000,
                AVNumberOfChannelsKey: 1,
                AVEncoderBitRateKey: 32000,
            ])
            r.isMeteringEnabled = true
            r.record()
            recorder = r
            recording = true
            locked = false
            cancelling = false
            capped = false
            levels = []
            waveform = Data()
            started = Date()
            UIImpactFeedbackGenerator(style: .medium).impactOccurred()
            UIAccessibility.post(notification: .announcement, argument: "Recording voice message")
            meter = Timer.scheduledTimer(withTimeInterval: 0.08, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated {
                    guard let self, let r = self.recorder else { return }
                    r.updateMeters()
                    self.level = max(0, min(1, (r.averagePower(forChannel: 0) + 50) / 50))
                    self.levels.append(self.level)
                    if !self.capped, Date().timeIntervalSince(self.started) >= Self.maxSeconds { self.capped = true }
                }
            }
        } catch {
            toast("The microphone couldn't be opened.")
        }
    }

    func lock() { locked = true; UIImpactFeedbackGenerator(style: .light).impactOccurred() }

    /// Stops; answers the file and its length unless cancelled or too short.
    func stop(send: Bool) -> (URL, UInt32)? {
        guard let r = recorder else { return nil }
        let ms = UInt32(max(0, Date().timeIntervalSince(started)) * 1000)
        r.stop()
        meter?.invalidate()
        waveform = Self.squeeze(levels, to: 100)
        recorder = nil
        recording = false
        locked = false
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        guard send else {
            try? FileManager.default.removeItem(at: r.url)
            toast("Voice message cancelled")
            return nil
        }
        guard ms >= 700 else {
            try? FileManager.default.removeItem(at: r.url)
            toast("Too short to send. Hold to record.")
            return nil
        }
        return (r.url, ms)
    }

    /// Levels averaged down to `count` samples (fewer if fewer were measured), as bytes.
    static func squeeze(_ levels: [Float], to count: Int) -> Data {
        guard !levels.isEmpty else { return Data() }
        let n = min(count, levels.count)
        return Data((0..<n).map { i in
            let slice = levels[i * levels.count / n..<max(i * levels.count / n + 1, (i + 1) * levels.count / n)]
            let mean = slice.reduce(0, +) / Float(slice.count)
            return UInt8(max(0, min(255, mean * 255)))
        })
    }
}

/// What the finger on the microphone asked for. Recording starts late (the first time, after a
/// question from the system), so the finger may be gone before it does.
struct VoiceHold: Equatable {
    enum Outcome: Equatable { case none, lock, send, cancel }
    private(set) var down = false
    private var outcome = Outcome.none

    /// The finger is down. False when it already was.
    mutating func press() -> Bool {
        guard !down else { return false }
        down = true
        outcome = .none
        return true
    }

    /// The finger lifted, after `held` seconds and a move of `translation`.
    mutating func release(after held: TimeInterval, translation: CGSize) {
        guard down else { return }
        down = false
        if held < 0.3, abs(translation.width) < 10, abs(translation.height) < 10 {
            outcome = .lock
        } else {
            outcome = Self.cancels(translation) ? .cancel : .send
        }
    }

    /// The system took the touch: nothing was asked for, so the recording waits with its buttons.
    mutating func interrupt() {
        guard down else { return }
        down = false
        outcome = .lock
    }

    /// What to do now, once: nothing before there is a recording, or after it was locked.
    mutating func settle(recording: Bool, locked: Bool) -> Outcome {
        guard recording, !down else { return .none }
        defer { outcome = .none }
        return locked ? .none : outcome
    }

    static func cancels(_ translation: CGSize) -> Bool { translation.width < -110 }
    static func locks(_ translation: CGSize) -> Bool { translation.height < -70 }
}

/// The microphone: hold to record, release to send, slide left to cancel, up to lock.
private struct MicButton: View {
    let recorder: VoiceRecorder
    let send: (URL, UInt32) -> Void
    @State private var hold = VoiceHold()
    @State private var pressed = Date()
    @GestureState private var touching = false
    @Environment(\.sb) private var sb

    var body: some View {
        Glyph(.mic, size: 20)
            .foregroundStyle(hold.down ? sb.onPrimary : sb.mutedFg)
            .frame(width: 36, height: 36)
            .background(hold.down ? sb.primary : Color.clear, in: Circle())
            .frame(width: 44, height: 44)
            .contentShape(Rectangle())
            .scaleEffect(hold.down ? 1.25 : 1)
            .animation(.spring(duration: 0.2), value: hold.down)
            .gesture(
                DragGesture(minimumDistance: 0)
                    .updating($touching) { _, on, _ in on = true }
                    .onChanged { v in
                        if hold.press() {
                            pressed = Date()
                            record()
                        }
                        guard recorder.recording, !recorder.locked else { return }
                        recorder.cancelling = VoiceHold.cancels(v.translation)
                        if VoiceHold.locks(v.translation) { recorder.lock() }
                    }
                    .onEnded { v in
                        hold.release(after: Date().timeIntervalSince(pressed), translation: v.translation)
                        settle()
                    }
            )
            .onChange(of: touching) { _, on in
                // A touch the system takes away ends without a word. A real end speaks first.
                if !on { Task { hold.interrupt(); settle() } }
            }
            .accessibilityElement()
            .accessibilityAddTraits(.isButton)
            .accessibilityLabel("Record voice message")
            .accessibilityHint("Hold to record, release to send. Tap to record hands-free.")
            .accessibilityAction { Task { await recorder.start(); recorder.lock() } }
    }

    private func record() {
        Task { await recorder.start(); settle() }
    }

    private func settle() {
        switch hold.settle(recording: recorder.recording, locked: recorder.locked) {
        case .none: break
        case .lock: recorder.lock()
        case .send: if let (url, ms) = recorder.stop(send: true) { send(url, ms) }
        case .cancel: _ = recorder.stop(send: false)
        }
    }
}

/// While recording: the time and level, and the way to cancel (or send, once locked).
private struct RecordingBar: View {
    let recorder: VoiceRecorder
    let send: (URL, UInt32) -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.5)) { _ in
            HStack(spacing: 12) {
                Circle().fill(sb.destructive).frame(width: 10, height: 10)
                    .opacity(0.5 + Double(recorder.level) * 0.5)
                Text(Times.duration(UInt64(Date().timeIntervalSince(recorder.started))))
                    .font(.body.monospacedDigit())
                Spacer()
                if recorder.locked {
                    IconButton(.trash, "Delete recording", size: 20, tint: sb.destructive) { _ = recorder.stop(send: false) }
                    Button {
                        if let (url, ms) = recorder.stop(send: true) { send(url, ms) }
                    } label: {
                        Glyph(.send, size: 18).foregroundStyle(sb.onPrimary).frame(width: 36, height: 36).background(sb.primary, in: Circle())
                    }
                    .accessibilityLabel("Send voice message")
                } else {
                    Text(recorder.cancelling ? "Release to cancel" : "‹ Slide to cancel").sbFont(.small).foregroundStyle(recorder.cancelling ? sb.destructive : sb.mutedFg)
                    Text("Slide up to lock").sbFont(.caption).foregroundStyle(sb.mutedFg)
                }
            }
            .padding(.leading, 16)
            .padding(.trailing, recorder.locked ? 4 : 16)
            .frame(height: 44)
            .contentShape(Rectangle())
            .glass(in: RoundedRectangle(cornerRadius: 22, style: .continuous))
            .padding(.horizontal, 12)
            .padding(.bottom, 8)
        }
    }
}

// MARK: - Pasted images

/// Images pasted into the composer, waiting to be sent.
struct PastedPhotos: Identifiable {
    var inputs = PhotoInputs()
    let id = UUID()
    let files: [FileToSend]
}

// MARK: - Attach

struct AttachmentReview: Identifiable {
    let id = UUID()
    let files: [FileToSend]
    var once = false
    var inputs = PhotoInputs()
}

/// What can be attached: photos and videos, the camera, a file, a place, a contact,
/// a poll, an event.
struct AttachSheet: View {
    let chatId: Data
    let showReview: (AttachmentReview) -> Void
    let done: () -> Void
    @State private var photos: [PhotosPickerItem] = []
    @State private var pickingPhotos = false
    @State private var camera = false
    @State private var files = false
    @State private var viewOnce: PhotosPickerItem?
    @State private var pickingViewOnce = false
    @State private var page: Page?
    @State private var sending = false
    @State private var cameraPhoto: Data?
    @State private var cancelled = false
    @State private var cameraWork: Task<Void, Never>?
    @Environment(\.sb) private var sb

    enum Page: Hashable { case poll, event, contact, location, sticker }

    var body: some View {
        NavigationStack {
            Group {
                if sending {
                    VStack(spacing: 12) { ProgressView(); Text("Preparing…").sbFont(.small).foregroundStyle(sb.mutedFg) }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    // One view: a Group hands its modifiers to each child, and three children
                    // drew the toolbar's Cancel three times.
                    VStack(spacing: 0) {
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 4), spacing: 20) {
                        tile(.image, "Photos") { pickingPhotos = true }
                        tile(.camera, "Camera") { camera = true }
                        tile(.file, "File") { files = true }
                        tile(.mapPin, "Location") { page = .location }
                        tile(.contact, "Contact") { page = .contact }
                        tile(.poll, "Poll") { page = .poll }
                        tile(.calendar, "Event") { page = .event }
                        tile(.sticker, "Sticker") { page = .sticker }
                        tile(.eye, "View once") { pickingViewOnce = true }
                    }
                    .padding(20)
                    Spacer()
                    Text("Files and photos are end-to-end encrypted too.")
                        .sbFont(.caption)
                        .foregroundStyle(sb.mutedFg)
                        .padding(.bottom, 16)
                    }
                }
            }
            .navigationTitle("Attach")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        cancelled = true
                        cameraWork?.cancel()
                        done()
                    }
                }
            }
            .navigationDestination(item: $page) { p in
                switch p {
                case .poll: PollComposer(chatId: chatId, done: done)
                case .event: EventComposer(chatId: chatId, done: done)
                case .contact: ContactPicker(chatId: chatId, done: done)
                case .location: LocationPicker(chatId: chatId, done: done)
                case .sticker: StickerPicker(chatId: chatId, done: done)
                }
            }
        }
        // The medium sheet clips the map and hides the actions underneath.
        .presentationDetents(page == .location ? [.large] : [.medium, .large])
        .photosPicker(isPresented: $pickingPhotos, selection: $photos, maxSelectionCount: 30, matching: .any(of: [.images, .videos]))
        .photosPicker(isPresented: $pickingViewOnce, selection: $viewOnce, matching: .any(of: [.images, .videos]))
        .task(id: viewOnce) {
            if let viewOnce { await sendViewOnce(viewOnce) }
        }
        .task(id: photos) {
            if !photos.isEmpty { await sendPicked(photos) }
        }
        .interactiveDismissDisabled(sending)
        .fullScreenCover(isPresented: $camera, onDismiss: {
            guard let data = cameraPhoto else { return }
            cameraPhoto = nil
            sending = true
            cameraWork = Task {
                defer { sending = false; cameraWork = nil }
                let prepared = await Outgoing.preparePhoto(data, hd: AppModel.shared.settings?.hdUploads ?? false)
                guard !cancelled, !Task.isCancelled else { return }
                guard let file = prepared else {
                    toast("That couldn't be read.")
                    return
                }
                var inputs = PhotoInputs()
                inputs.keep(data, at: 0)
                showReview(AttachmentReview(files: [file], inputs: inputs))
            }
        }) {
            CameraPicker { shot in
                camera = false
                switch shot {
                case .photo(let data)?:
                    cameraPhoto = data
                case .movie(let url)?:
                    Task { await sendRecorded(url) }
                case nil:
                    break
                }
            }
            .ignoresSafeArea()
        }
        .fileImporter(isPresented: $files, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            guard case .success(let all) = result else { return }
            if all.count > 10 { toast("Send up to 10 files at once.") }
            let urls = Array(all.prefix(10))
            let picked = urls.compactMap { Outgoing.document(at: $0) }
            if picked.count < urls.count { toast("Some files couldn't be read.") }
            if !picked.isEmpty { send(picked) }
        }
    }

    private func tile(_ icon: Icon, _ title: String, run: @escaping () -> Void) -> some View {
        Button(action: run) {
            VStack(spacing: 8) {
                Glyph(icon, size: 24).foregroundStyle(sb.primary)
                    .frame(width: 56, height: 56)
                    .background(sb.accent, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                Text(title).sbFont(.caption).foregroundStyle(sb.fg)
            }
        }
        .buttonStyle(PressDim())
    }

    private func sendPicked(_ items: [PhotosPickerItem]) async {
        sending = true
        defer { sending = false; photos = [] }
        let hd = AppModel.shared.settings?.hdUploads ?? false
        var out: [FileToSend] = []
        var inputs = PhotoInputs()
        for item in items {
            guard !cancelled, !Task.isCancelled else { return }
            if item.supportedContentTypes.contains(where: { $0.conforms(to: .movie) }) {
                if let movie = try? await item.loadTransferable(type: PickedMovie.self), let f = await Self.cleanVideo(movie.url, hd: hd) {
                    out.append(f)
                }
            } else if let data = try? await item.loadTransferable(type: Data.self), let f = await Outgoing.preparePhoto(data, hd: hd) {
                if !hd && !f.gif { inputs.keep(data, at: out.count) }
                out.append(f)
            }
        }
        guard !cancelled, !Task.isCancelled else { return }
        if out.count < items.count { toast("Some items couldn't be read.") }
        if out.contains(where: { $0.mime.hasPrefix("image/") }) { showReview(AttachmentReview(files: out, inputs: inputs)) }
        else if !out.isEmpty { send(out) }
    }

    /// A video just recorded with the camera: re-exported without its metadata (where and
    /// when, the device), then sent like a picked one. Neither copy is kept.
    private func sendRecorded(_ url: URL) async {
        sending = true
        defer { sending = false }
        guard let file = await Self.cleanVideo(url, hd: AppModel.shared.settings?.hdUploads ?? false) else {
            toast("That video couldn't be prepared.")
            return
        }
        send([file])
    }

    /// A video to send, from the camera or the library: re-exported without its metadata
    /// (where and when it was taken, the device), so a picked video doesn't carry its place
    /// either. Neither the original copy nor the clean one is kept.
    private static func cleanVideo(_ url: URL, hd: Bool) async -> FileToSend? {
        defer { try? FileManager.default.removeItem(at: url) }
        guard let clean = await CameraPicker.stripped(url, hd: hd) else { return nil }
        defer { try? FileManager.default.removeItem(at: clean) }
        return await Outgoing.video(at: clean)
    }

    /// One photo or video to be viewed once.
    private func sendViewOnce(_ item: PhotosPickerItem) async {
        sending = true
        defer { sending = false; viewOnce = nil }
        var file: FileToSend?
        var inputs = PhotoInputs()
        if item.supportedContentTypes.contains(where: { $0.conforms(to: .movie) }) {
            if let movie = try? await item.loadTransferable(type: PickedMovie.self) {
                file = await Self.cleanVideo(movie.url, hd: AppModel.shared.settings?.hdUploads ?? false)
            }
        } else if let data = try? await item.loadTransferable(type: Data.self) {
            inputs.keep(data, at: 0)
            file = await Outgoing.preparePhoto(data, hd: AppModel.shared.settings?.hdUploads ?? false)
        }
        guard !cancelled, !Task.isCancelled else { return }
        guard let file else { toast("That couldn't be read."); return }
        guard !file.gif else {
            toast("View once supports photos and videos. Send GIFs from Photos instead.")
            return
        }
        showReview(AttachmentReview(files: [file], once: true, inputs: inputs))
    }

    private func send(_ files: [FileToSend]) {
        let id = chatId
        done()
        Task { await AppModel.shared.run { _ = try await $0.sendFiles(chat: id, files: files, caption: "") } }
    }
}

/// The camera, for one photo or one video. Nothing it takes is saved to the photo
/// library: a photo comes back as JPEG bytes without its metadata, a video as a file the
/// caller strips with [`stripped`] and deletes.
struct CameraPicker: UIViewControllerRepresentable {
    enum Shot { case photo(Data), movie(URL) }

    /// The longest video the camera records.
    static let maxVideoSeconds: TimeInterval = 300

    let done: (Shot?) -> Void

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let c = UIImagePickerController()
        let source: UIImagePickerController.SourceType = UIImagePickerController.isSourceTypeAvailable(.camera) ? .camera : .photoLibrary
        c.sourceType = source
        let offered = UIImagePickerController.availableMediaTypes(for: source) ?? []
        let wanted = [UTType.image.identifier, UTType.movie.identifier].filter { offered.contains($0) }
        if !wanted.isEmpty { c.mediaTypes = wanted }
        if wanted.contains(UTType.movie.identifier) {
            c.videoMaximumDuration = Self.maxVideoSeconds
            c.videoQuality = .typeHigh
        }
        c.delegate = context.coordinator
        return c
    }

    func updateUIViewController(_ controller: UIImagePickerController, context: Context) {}
    func makeCoordinator() -> Coordinator { Coordinator(done: done) }

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let done: (Shot?) -> Void
        init(done: @escaping (Shot?) -> Void) { self.done = done }

        func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            if let movie = info[.mediaURL] as? URL {
                // The picker's file can go once this returns: moved somewhere of our own first.
                let dir = FileManager.default.temporaryDirectory.appendingPathComponent("outgoing", isDirectory: true)
                try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                let kept = dir.appendingPathComponent(UUID().uuidString + "." + (movie.pathExtension.isEmpty ? "mov" : movie.pathExtension))
                do {
                    try FileManager.default.moveItem(at: movie, to: kept)
                    done(.movie(kept))
                } catch {
                    try? FileManager.default.removeItem(at: movie)
                    done(nil)
                    toast("That video couldn't be read.")
                }
                return
            }
            let image = info[.originalImage] as? UIImage
            done(image?.jpegData(compressionQuality: 0.9).map(Shot.photo))
        }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) { done(nil) }
    }

    /// A copy of the video at `url` with no metadata: no place, no date, no device (the
    /// container's items cleared and the sharing filter on). HD uploads keep the
    /// tracks as recorded; otherwise it's re-encoded at up to 720p, as photos are scaled down.
    /// Nil when it can't be exported.
    nonisolated static func stripped(_ url: URL, hd: Bool) async -> URL? {
        let asset = AVURLAsset(url: url)
        let preset = hd ? AVAssetExportPresetPassthrough : AVAssetExportPreset1280x720
        guard let session = AVAssetExportSession(asset: asset, presetName: preset) else { return nil }
        let type: AVFileType = session.supportedFileTypes.contains(.mp4) ? .mp4 : .mov
        let out = url.deletingLastPathComponent().appendingPathComponent(UUID().uuidString + (type == .mp4 ? ".mp4" : ".mov"))
        session.outputURL = out
        session.outputFileType = type
        session.metadata = []
        session.metadataItemFilter = .forSharing()
        session.shouldOptimizeForNetworkUse = true
        await withCheckedContinuation { (c: CheckedContinuation<Void, Never>) in
            session.exportAsynchronously { c.resume() }
        }
        guard session.status == .completed else {
            try? FileManager.default.removeItem(at: out)
            return nil
        }
        return out
    }
}

/// A new poll: a question, two to twelve options, one answer or several.
struct PollComposer: View {
    let chatId: Data
    let done: () -> Void
    @State private var question = ""
    @State private var options = ["", ""]
    @State private var multiple = false

    @State private var quiz = false
    @State private var answer: Int?

    private var trimmed: [String] { options.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) } }

    var body: some View {
        let q = question.trimmingCharacters(in: .whitespacesAndNewlines)
        let fields = trimmed
        let rows = fields.indices.filter { !fields[$0].isEmpty }
        let opts = rows.map { fields[$0] }
        let key = quiz ? answer.flatMap { rows.firstIndex(of: $0) }.map { UInt32($0) } : nil
        let duplicate = Set(opts.map { $0.lowercased() }).count != opts.count
        let long = q.unicodeScalars.count > 255 || q.utf8.count > 512 || opts.contains { $0.utf8.count > 256 }
        Form {
            Section {
                Toggle("Quiz", isOn: $quiz)
                if !quiz { Toggle("Allow multiple answers", isOn: $multiple) }
            }
            Section("Question") { TextField("Ask something", text: $question, axis: .vertical) }
            Section {
                ForEach(options.indices, id: \.self) { i in
                    HStack {
                        if quiz {
                            Button { answer = i } label: {
                                Image(systemName: answer == i ? "checkmark.circle.fill" : "circle")
                                    .font(.title2).frame(width: 38, height: 44)
                            }
                            .buttonStyle(.borderless)
                            .accessibilityLabel("Mark option \(i + 1) correct")
                            .accessibilityAddTraits(answer == i ? .isSelected : [])
                        }
                        TextField("Option \(i + 1)", text: $options[i], axis: .vertical)
                    }
                }
                .onDelete { removed in
                    if let i = answer { answer = removed.contains(i) ? nil : i - removed.count(in: 0..<i) }
                    options.remove(atOffsets: removed)
                    while options.count < 2 { options.append("") }
                }
                if options.count < 12 { Button("Add an option") { options.append("") } }
            } header: {
                Text(quiz ? "Mark the correct answer" : "Options")
            } footer: {
                if duplicate { Text("Use different answers.") }
                else if long { Text("Shorten the question or an answer.") }
                else if quiz { Text("The answer is shown after voting or when the quiz closes.") }
            }
        }
        .navigationTitle(quiz ? "New quiz" : "New poll")
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button("Send") {
                    let id = chatId
                    let many = !quiz && multiple
                    done()
                    Task { await AppModel.shared.run { _ = try await $0.sendPoll(chat: id, question: q, options: opts, multiple: many, correctOption: key) } }
                }
                .disabled(q.isEmpty || duplicate || long || opts.count < 2 || (quiz && key == nil))
            }
        }
    }
}

/// A new event.
struct EventComposer: View {
    let chatId: Data
    let done: () -> Void
    @State private var title = ""
    @State private var details = ""
    @State private var place = ""
    @State private var start = Date().addingTimeInterval(3600).rounded(minutes: 15)
    @State private var hasEnd = false
    @State private var end = Date().addingTimeInterval(7200).rounded(minutes: 15)

    var body: some View {
        Form {
            Section {
                TextField("Title", text: $title)
                TextField("Place (optional)", text: $place)
            }
            Section {
                DatePicker("Starts", selection: $start)
                Toggle("Ends", isOn: $hasEnd)
                if hasEnd { DatePicker("Ends", selection: $end, in: start...) }
            }
            Section("Details") { TextField("What's it about?", text: $details, axis: .vertical).lineLimit(3...8) }
        }
        .navigationTitle("Event")
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button("Send") {
                    let id = chatId
                    let t = title.trimmingCharacters(in: .whitespaces)
                    let s = UInt64(start.timeIntervalSince1970 * 1000)
                    let e = hasEnd ? UInt64(end.timeIntervalSince1970 * 1000) : 0
                    let (d, p) = (details, place)
                    done()
                    Task { await AppModel.shared.run { _ = try await $0.sendEvent(chat: id, title: t, description: d, startMs: s, endMs: e, place: p) } }
                }
                .disabled(title.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
    }
}

extension Date {
    func rounded(minutes: Int) -> Date {
        let s = TimeInterval(minutes * 60)
        return Date(timeIntervalSince1970: (timeIntervalSince1970 / s).rounded(.up) * s)
    }
}

/// Share a contact: someone from Songbird's contacts.
struct ContactPicker: View {
    let chatId: Data
    let done: () -> Void
    @State private var query = ""
    /// The usernames of blocked accounts: never offered.
    @State private var blocked: Set<String> = []

    var body: some View {
        let contacts = AppModel.shared.contacts.filter {
            !blocked.contains($0.username.lowercased())
                && (query.isEmpty || $0.name.localizedCaseInsensitiveContains(query) || $0.username.localizedCaseInsensitiveContains(query))
        }
        List {
            if contacts.isEmpty {
                EmptyState(icon: .contact, title: "No contacts", message: "People you save show here.")
            }
            ForEach(contacts, id: \.id) { c in
                Button {
                    let id = chatId
                    done()
                    Task {
                        var account: Data?
                        if !c.username.isEmpty, case .account(let a, _)? = try? await AppModel.shared.core?.find(input: c.username) { account = a }
                        let found = account
                        await AppModel.shared.run { _ = try await $0.sendContact(chat: id, account: found, name: c.name, username: c.username) }
                    }
                } label: {
                    HStack(spacing: 12) {
                        Avatar(name: c.name, id: Data(c.username.utf8), size: 40)
                        VStack(alignment: .leading) {
                            Text(c.name)
                            if !c.username.isEmpty { Text(handle(c.username)).font(.footnote).foregroundStyle(.secondary) }
                        }
                    }
                }
            }
        }
        .searchable(text: $query)
        .navigationTitle("Contact")
        .task {
            guard let core = AppModel.shared.core, let accounts = try? await core.blocked() else { return }
            var names: Set<String> = []
            for a in accounts {
                if let p = try? await core.person(account: a), !p.username.isEmpty { names.insert(p.username.lowercased()) }
            }
            blocked = names
        }
    }
}

/// A field that opens the system's emoji keyboard (all emoji, searchable) and hands over the
/// first emoji chosen, keeping nothing typed. Without the emoji keyboard installed, the
/// person's own keyboard opens, and an emoji from it is taken the same way.
struct EmojiField: UIViewRepresentable {
    /// Raises the keyboard as soon as it shows.
    var focus = false
    let pick: (String) -> Void

    func makeUIView(context: Context) -> UITextField {
        let field = EmojiTextField()
        field.placeholder = "All emoji"
        field.delegate = context.coordinator
        field.font = .preferredFont(forTextStyle: .body)
        field.adjustsFontForContentSizeCategory = true
        field.autocorrectionType = .no
        field.returnKeyType = .done
        field.accessibilityLabel = "All emoji"
        field.accessibilityHint = "Opens the emoji keyboard"
        if focus { Task { @MainActor in field.becomeFirstResponder() } }
        return field
    }

    func updateUIView(_ view: UITextField, context: Context) { context.coordinator.pick = pick }

    func makeCoordinator() -> Coordinator { Coordinator(pick: pick) }

    final class Coordinator: NSObject, UITextFieldDelegate {
        var pick: (String) -> Void
        init(pick: @escaping (String) -> Void) { self.pick = pick }

        func textField(_ field: UITextField, shouldChangeCharactersIn range: NSRange, replacementString string: String) -> Bool {
            if let e = string.first(where: \.isEmoji) {
                field.resignFirstResponder()
                pick(String(e))
            }
            return false
        }

        func textFieldShouldReturn(_ field: UITextField) -> Bool {
            field.resignFirstResponder()
            return true
        }
    }

    final class EmojiTextField: UITextField {
        // A context of its own, so iOS doesn't carry the composer's keyboard over to it.
        override var textInputContextIdentifier: String? { "songbird.emoji" }
        override var textInputMode: UITextInputMode? {
            UITextInputMode.activeInputModes.first { $0.primaryLanguage == "emoji" } ?? super.textInputMode
        }
    }
}

extension Character {
    /// An emoji as people mean it: drawn as a picture by default, or made so by a sequence (a
    /// variation selector, a skin tone, a joined family), not a bare digit or "#".
    var isEmoji: Bool {
        guard let first = unicodeScalars.first else { return false }
        return first.properties.isEmojiPresentation || (first.properties.isEmoji && unicodeScalars.count > 1)
    }
}
