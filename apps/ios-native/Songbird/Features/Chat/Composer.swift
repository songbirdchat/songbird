import AVFoundation
import PhotosUI
import SongbirdCore
import SwiftUI
import UniformTypeIdentifiers

/// The composer (MSG-11..14, 26): text with the reply or edit above it, attachments, and the
/// microphone that becomes Send when there's text. Hold the microphone to record; slide left
/// to cancel, up to lock.
struct Composer: View {
    let state: ConversationState
    let chat: ChatEntry?
    let chatId: Data
    @State private var text = ""
    @State private var attaching = false
    @State private var choosingEmoji = false
    @State private var typingSent = false
    @State private var typingStop: Task<Void, Never>?
    @State private var draftSave: Task<Void, Never>?
    @State private var preview: LinkPreview?
    @State private var recorder = VoiceRecorder()
    @FocusState private var focused: Bool
    @Environment(\.sb) private var sb

    private var model: AppModel { AppModel.shared }

    var body: some View {
        VStack(spacing: 0) {
            if let edit = state.editing {
                contextBar(title: "Edit message", text: edit.copyText, icon: .edit, cancel: "Cancel edit") {
                    state.editing = nil
                    text = ""
                }
            } else if let reply = state.replyTo {
                contextBar(title: "Reply to \(model.name(of: reply.author))", text: reply.copyText.isEmpty ? "Attachment" : reply.copyText, icon: .reply, cancel: "Cancel reply") {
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
                .padding(.horizontal, 16).padding(.vertical, 6)
            }
            if recorder.recording {
                RecordingBar(recorder: recorder, send: sendVoice)
            } else {
                HStack(alignment: .bottom, spacing: 8) {
                    IconButton(.plus, "Attach", size: 24) { attaching = true }
                        .disabled(state.editing != nil)
                    HStack(alignment: .bottom, spacing: 4) {
                        TextField("Message", text: $text, axis: .vertical)
                            .sbFont(.body)
                            .lineLimit(1...6)
                            .focused($focused)
                            .padding(.vertical, 9)
                        Button { choosingEmoji = true } label: {
                            Glyph(.smile, size: 20).foregroundStyle(sb.mutedFg).frame(width: 32, height: 38)
                        }
                        .accessibilityLabel("Emoji")
                    }
                        .padding(.leading, 14)
                        .padding(.trailing, 6)
                        .background(sb.control, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 20, style: .continuous).strokeBorder(sb.border, lineWidth: 1))
                        .submitLabel(model.settings?.enterSends == true ? .send : .return)
                        .onSubmit { if model.settings?.enterSends == true { send() } }
                    if text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && state.editing == nil {
                        MicButton(recorder: recorder, send: sendVoice)
                    } else {
                        Button(action: send) {
                            Glyph(.send, size: 20)
                                .foregroundStyle(sb.onPrimary)
                                .frame(width: 40, height: 40)
                                .background(sb.primary, in: Circle())
                        }
                        .accessibilityLabel(state.editing == nil ? "Send" : "Save edit")
                    }
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 8)
            }
        }
        .background(.bar)
        .onAppear { text = chat?.draft ?? "" }
        .onChange(of: state.editing?.id) { _, _ in
            if let e = state.editing { text = e.copyText; focused = true }
        }
        .onChange(of: state.replyTo?.id) { _, id in if id != nil { focused = true } }
        .onChange(of: text) { _, new in changed(new) }
        .onDisappear {
            stopTyping()
            let draft = state.editing == nil ? text : ""
            let id = chatId
            Task { try? await AppModel.shared.core?.setDraft(chat: id, draft: draft) }
        }
        .onChange(of: recorder.capped) { _, capped in
            if capped, let (url, ms) = recorder.stop(send: true) { sendVoice(url, ms) }
        }
        .sheet(isPresented: $choosingEmoji) {
            EmojiSheet { text += $0 }
                .presentationDetents([.height(300)])
        }
        .sheet(isPresented: $attaching) {
            AttachSheet(chatId: chatId) { attaching = false }
                .presentationDetents([.medium, .large])
        }
    }

    private func contextBar(title: String, text: String, icon: Icon, cancel: String, run: @escaping () -> Void) -> some View {
        HStack(spacing: 10) {
            Glyph(icon, size: 16).foregroundStyle(sb.primary)
            VStack(alignment: .leading, spacing: 1) {
                Text(title).sbFont(.caption, .semibold).foregroundStyle(sb.primary)
                Text(text).sbFont(.small).foregroundStyle(sb.mutedFg).lineLimit(1)
            }
            Spacer()
            IconButton(.close, cancel, size: 18, action: run)
        }
        .padding(.horizontal, 16)
        .padding(.top, 8)
    }

    private func changed(_ new: String) {
        // Typing (MSG-15): said once, stopped after five quiet seconds or when cleared.
        if model.settings?.typingIndicators ?? true {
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
        if state.editing == nil {
            let id = chatId
            draftSave = Task {
                try? await Task.sleep(for: .seconds(1.5))
                guard !Task.isCancelled else { return }
                try? await AppModel.shared.core?.setDraft(chat: id, draft: new)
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
        text = ""
        preview = nil
        stopTyping()
        if let edit = state.editing {
            state.editing = nil
            Task { await model.run { try await $0.edit(chat: edit.chat, id: edit.id, text: body) } }
            return
        }
        let reply = state.replyTo
        state.replyTo = nil
        let id = chatId
        Task {
            await model.run { _ = try await $0.sendText(chat: id, text: body, replyAuthor: reply?.author, replyId: reply?.id) }
            try? await model.core?.setDraft(chat: id, draft: "")
        }
    }

    private func sendVoice(_ url: URL, _ ms: UInt32) {
        guard let file = Outgoing.voice(at: url, ms: ms, waveform: recorder.waveform) else { toast("Couldn't send the voice message."); return }
        try? FileManager.default.removeItem(at: url)
        let id = chatId
        Task { await model.run { _ = try await $0.sendFiles(chat: id, files: [file], caption: "") } }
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
    /// The longest note (the NSH app's recorder's): it sends itself when reached (MSG-46).
    static let maxSeconds: Double = 600
    /// Set when a note reaches [`maxSeconds`]; the composer sends it.
    private(set) var capped = false
    @ObservationIgnored private var recorder: AVAudioRecorder?
    @ObservationIgnored private var meter: Timer?

    func start() async {
        guard !recording else { return }
        let session = AVAudioSession.sharedInstance()
        let allowed: Bool = await withCheckedContinuation { c in AVAudioApplication.requestRecordPermission { c.resume(returning: $0) } }
        guard allowed else { toast("Allow Songbird to use the microphone, then record again."); return }
        do {
            try session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker, .allowBluetooth])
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

/// The microphone: hold to record, release to send, slide left to cancel, up to lock.
private struct MicButton: View {
    let recorder: VoiceRecorder
    let send: (URL, UInt32) -> Void
    @State private var holding = false
    @State private var pressed = Date()
    @Environment(\.sb) private var sb

    var body: some View {
        Glyph(.mic, size: 22)
            .foregroundStyle(holding ? sb.onPrimary : sb.fg)
            .frame(width: 40, height: 40)
            .background(holding ? sb.primary : Color.clear, in: Circle())
            .scaleEffect(holding ? 1.25 : 1)
            .animation(.spring(duration: 0.2), value: holding)
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { v in
                        if !holding {
                            holding = true
                            pressed = Date()
                            Task { await recorder.start() }
                        }
                        guard recorder.recording, !recorder.locked else { return }
                        recorder.cancelling = v.translation.width < -110
                        if v.translation.height < -70 { recorder.lock() }
                    }
                    .onEnded { v in
                        holding = false
                        // A tap starts a locked recording, with Delete and Send (MSG-46).
                        if Date().timeIntervalSince(pressed) < 0.3, abs(v.translation.width) < 10, abs(v.translation.height) < 10 {
                            if recorder.recording { recorder.lock() } else { Task { await recorder.start(); recorder.lock() } }
                            return
                        }
                        guard recorder.recording, !recorder.locked else { return }
                        if let (url, ms) = recorder.stop(send: !recorder.cancelling) { send(url, ms) }
                    }
            )
            .accessibilityLabel("Record voice message")
            .accessibilityHint("Hold to record, release to send. Tap to record hands-free.")
            .accessibilityAction {
                if recorder.recording {
                    if let (url, ms) = recorder.stop(send: true) { send(url, ms) }
                } else {
                    Task { await recorder.start(); recorder.lock() }
                }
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
                        Glyph(.send, size: 20).foregroundStyle(sb.onPrimary).frame(width: 40, height: 40).background(sb.primary, in: Circle())
                    }
                    .accessibilityLabel("Send voice message")
                } else {
                    Text(recorder.cancelling ? "Release to cancel" : "‹ Slide to cancel").sbFont(.small).foregroundStyle(recorder.cancelling ? sb.destructive : sb.mutedFg)
                    Text("Slide up to lock").sbFont(.caption).foregroundStyle(sb.mutedFg)
                }
            }
            .padding(.horizontal, 16)
            .frame(height: 56)
        }
    }
}

// MARK: - Attach

/// What can be attached (MSG-16..20): photos and videos, the camera, a file, a place, a contact,
/// a poll, an event.
struct AttachSheet: View {
    let chatId: Data
    let done: () -> Void
    @State private var photos: [PhotosPickerItem] = []
    @State private var pickingPhotos = false
    @State private var camera = false
    @State private var files = false
    @State private var viewOnce: PhotosPickerItem?
    @State private var pickingViewOnce = false
    @State private var page: Page?
    @State private var sending = false
    @Environment(\.sb) private var sb

    enum Page: Hashable { case poll, event, contact, location, sticker }

    var body: some View {
        NavigationStack {
            Group {
                if sending {
                    VStack(spacing: 12) { ProgressView(); Text("Preparing…").sbFont(.small).foregroundStyle(sb.mutedFg) }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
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
            .navigationTitle("Attach")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel", action: done) } }
            .navigationDestination(item: $page) { p in
                switch p {
                case .poll: PollComposer(chatId: chatId, done: done)
                case .event: EventComposer(chatId: chatId, done: done)
                case .contact: ContactPicker(chatId: chatId, done: done)
                case .location: LocationShare(chatId: chatId, done: done)
                case .sticker: StickerPicker(chatId: chatId, done: done)
                }
            }
        }
        .photosPicker(isPresented: $pickingPhotos, selection: $photos, maxSelectionCount: 30, matching: .any(of: [.images, .videos]))
        .photosPicker(isPresented: $pickingViewOnce, selection: $viewOnce, matching: .any(of: [.images, .videos]))
        .onChange(of: viewOnce) { _, item in
            guard let item else { return }
            Task { await sendViewOnce(item) }
        }
        .onChange(of: photos) { _, items in
            guard !items.isEmpty else { return }
            Task { await sendPicked(items) }
        }
        .fullScreenCover(isPresented: $camera) {
            CameraPicker { data in
                camera = false
                guard let data, let file = Outgoing.photo(data, hd: AppModel.shared.settings?.hdUploads ?? false) else { return }
                send([file])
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
        for item in items {
            if item.supportedContentTypes.contains(where: { $0.conforms(to: .movie) }) {
                if let movie = try? await item.loadTransferable(type: PickedMovie.self), let f = await Outgoing.video(at: movie.url) {
                    out.append(f)
                    try? FileManager.default.removeItem(at: movie.url)
                }
            } else if let data = try? await item.loadTransferable(type: Data.self), let f = Outgoing.photo(data, hd: hd) {
                out.append(f)
            }
        }
        if out.count < items.count { toast("Some items couldn't be read.") }
        if !out.isEmpty { send(out) }
    }

    /// One photo or video to be viewed once (MSG-51).
    private func sendViewOnce(_ item: PhotosPickerItem) async {
        sending = true
        defer { sending = false; viewOnce = nil }
        var file: FileToSend?
        if item.supportedContentTypes.contains(where: { $0.conforms(to: .movie) }) {
            if let movie = try? await item.loadTransferable(type: PickedMovie.self) {
                file = await Outgoing.video(at: movie.url)
                try? FileManager.default.removeItem(at: movie.url)
            }
        } else if let data = try? await item.loadTransferable(type: Data.self) {
            file = Outgoing.photo(data, hd: AppModel.shared.settings?.hdUploads ?? false)
        }
        guard var f = file else { toast("That couldn't be read."); return }
        f.gif = false
        let (id, ready) = (chatId, f)
        done()
        Task { await AppModel.shared.run { _ = try await $0.sendViewOnce(chat: id, file: ready) } }
    }

    private func send(_ files: [FileToSend]) {
        let id = chatId
        done()
        Task { await AppModel.shared.run { _ = try await $0.sendFiles(chat: id, files: files, caption: "") } }
    }
}

/// The camera, for one photo.
struct CameraPicker: UIViewControllerRepresentable {
    let done: (Data?) -> Void

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let c = UIImagePickerController()
        c.sourceType = UIImagePickerController.isSourceTypeAvailable(.camera) ? .camera : .photoLibrary
        c.delegate = context.coordinator
        return c
    }

    func updateUIViewController(_ controller: UIImagePickerController, context: Context) {}
    func makeCoordinator() -> Coordinator { Coordinator(done: done) }

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let done: (Data?) -> Void
        init(done: @escaping (Data?) -> Void) { self.done = done }

        func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            let image = info[.originalImage] as? UIImage
            done(image?.jpegData(compressionQuality: 0.9))
        }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) { done(nil) }
    }
}

/// A new poll (MSG-18): a question, two to twelve options, one answer or several.
struct PollComposer: View {
    let chatId: Data
    let done: () -> Void
    @State private var question = ""
    @State private var options = ["", ""]
    @State private var multiple = false

    var body: some View {
        Form {
            Section("Question") { TextField("Ask something", text: $question, axis: .vertical) }
            Section("Options") {
                ForEach(options.indices, id: \.self) { i in
                    TextField("Option \(i + 1)", text: $options[i])
                }
                .onDelete { options.remove(atOffsets: $0); if options.count < 2 { options.append("") } }
                if options.count < 12 { Button("Add an option") { options.append("") } }
            }
            Section { Toggle("Allow more than one answer", isOn: $multiple) }
        }
        .navigationTitle("Poll")
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button("Send") {
                    let q = question.trimmingCharacters(in: .whitespacesAndNewlines)
                    let opts = options.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }
                    let id = chatId
                    let multiple = multiple
                    done()
                    Task { await AppModel.shared.run { _ = try await $0.sendPoll(chat: id, question: q, options: opts, multiple: multiple) } }
                }
                .disabled(question.trimmingCharacters(in: .whitespaces).isEmpty || options.filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }.count < 2)
            }
        }
    }
}

/// A new event (MSG-19).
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

/// Share a contact (MSG-20): someone from Songbird's contacts.
struct ContactPicker: View {
    let chatId: Data
    let done: () -> Void
    @State private var query = ""
    /// The usernames of blocked accounts: never offered (MSG-54).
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

/// Share a place (MSG-17): this device's location, once, after asking.
struct LocationShare: View {
    let chatId: Data
    let done: () -> Void
    @State private var finder = LocationFinder()
    @State private var label = ""
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 16) {
            switch finder.state {
            case .idle, .finding:
                ProgressView()
                Text("Finding where you are…").sbFont(.small).foregroundStyle(sb.mutedFg)
            case .denied:
                EmptyState(icon: .mapPin, title: "Location is off for Songbird", message: "Allow location in Settings to share where you are.") {
                    Button("Open Settings") { if let u = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(u) } }
                        .buttonStyle(.sb(.secondary, .medium, fill: false))
                }
            case .found(let lat, let lon, let accuracy):
                VStack(alignment: .leading, spacing: 12) {
                    Text("Your location").sbFont(.title, .semibold)
                    Text(String(format: "%.5f, %.5f · within %.0f m", lat, lon, accuracy)).font(.footnote.monospacedDigit()).foregroundStyle(sb.mutedFg)
                    SBField(placeholder: "Name this place (optional)", text: $label, autocap: .words, limit: 80)
                    Banner(tone: .secure, icon: .lock, text: "Only the people in this chat see it. It's sent once; it doesn't follow you.")
                    Button("Send this location") {
                        let id = chatId
                        let name = label
                        done()
                        Task { await AppModel.shared.run { _ = try await $0.sendLocation(chat: id, lat: lat, lon: lon, name: name) } }
                    }
                    .buttonStyle(.sbPrimary)
                }
                .padding(20)
            case .failed:
                EmptyState(icon: .mapPin, title: "Couldn't find your location", message: "Check that location services are on, then try again.") {
                    Button("Try again") { finder.find() }.buttonStyle(.sb(.secondary, .medium, fill: false))
                }
            }
            Spacer()
        }
        .padding(.top, 24)
        .navigationTitle("Location")
        .onAppear { finder.find() }
    }
}

/// The 48 emoji the NSH app offers (MSG-45, MSG-20): into the draft, or as a reaction.
struct EmojiSheet: View {
    static let emoji = [
        "😀", "😂", "🥲", "😊", "😍", "🥰", "😘", "😉", "😎", "🤔", "😴", "😅", "😭", "😡", "😮", "🙄",
        "👍", "👎", "👏", "🙏", "🙌", "👋", "💪", "🤝", "❤️", "🧡", "💛", "💚", "💙", "💜", "🔥", "✨",
        "🎉", "🎂", "☕", "🍷", "🍕", "🌻", "🏡", "🚴", "⚽", "📚", "📞", "📷", "✅", "❌", "⏰", "🐦",
    ]
    let pick: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        ScrollView {
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 4), count: 8), spacing: 4) {
                ForEach(Self.emoji, id: \.self) { e in
                    Button {
                        pick(e)
                        dismiss()
                    } label: {
                        Text(e).font(.system(size: 30)).frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(PressDim())
                    .accessibilityLabel(e)
                }
            }
            .padding(16)
        }
    }
}
