import SwiftUI
import SongbirdCore

/// Each slot retains its original compressed file. Changing an edit re-renders from
/// that file instead of repeatedly recompressing the last result.
struct PhotoDraft: Identifiable {
    let id = UUID()
    let original: FileToSend
    private(set) var recipe = PhotoRecipe()
    private(set) var edited: FileToSend?
    private(set) var revision = 0

    var file: FileToSend { edited ?? original }
    var editable: Bool { original.mime.hasPrefix("image/") }

    mutating func apply(_ recipe: PhotoRecipe, _ file: FileToSend) {
        self.recipe = recipe
        edited = file
        revision += 1
    }

    mutating func revert() {
        recipe = PhotoRecipe()
        edited = nil
        revision += 1
    }
}

/// Keep a bounded set of full-size inputs in this sheet only. Only a sanitized
/// FileToSend can leave the review, even on cancellation or revert.
struct PhotoInputs {
    private var remaining = 32 * 1024 * 1024
    private var sources: [Int: Data] = [:]
    mutating func keep(_ data: Data, at index: Int) {
        guard data.count <= remaining, sources[index] == nil else { return }
        sources[index] = data
        remaining -= data.count
    }
    subscript(index: Int) -> Data? { sources[index] }
}

struct PhotoSendPreview: View {
    private let inputs: PhotoInputs
    private struct Edit: Identifiable {
        let id: Int
        let tool: ChatPhotoEditor.Tool
    }
    private let viewOnce: Bool
    private let fixedCaption: Bool
    private let cancel: () -> Void
    private let send: ([FileToSend], String) async -> Void
    @Environment(\.scenePhase) private var phase
    @State private var drafts: [PhotoDraft]
    @State private var active = 0
    @State private var editor: Edit?
    @State private var caption: String
    @State private var sending = false
    @State private var discard = false
    @FocusState private var focused: Bool
    private let mint = Color(red: 0.39, green: 0.93, blue: 0.79)

    init(files: [FileToSend], inputs: PhotoInputs = PhotoInputs(), viewOnce: Bool = false, fixedCaption: String? = nil,
         cancel: @escaping () -> Void, send: @escaping ([FileToSend], String) async -> Void) {
        self.inputs = inputs
        self.viewOnce = viewOnce
        self.fixedCaption = fixedCaption != nil
        self.cancel = cancel
        self.send = send
        _drafts = State(initialValue: files.map { PhotoDraft(original: $0) })
        _caption = State(initialValue: fixedCaption ?? "")
    }

    private var changed: Bool {
        drafts.contains(where: { $0.edited != nil }) || (!fixedCaption && !caption.isEmpty)
    }

    var body: some View {
        VStack(spacing: 10) {
            header
            TabView(selection: $active) {
                ForEach(drafts.indices, id: \.self) { i in
                    let item = drafts[i]
                    Group {
                        if !item.editable {
                            Label("Video · \(item.file.durationMs / 1000)s", systemImage: "video")
                        } else if item.file.gif {
                            GifPlayer(data: item.file.bytes, active: i == active && editor == nil, controls: true)
                        } else {
                            DraftImage(data: item.file.bytes, thumbnail: false)
                        }
                    }
                    .id(item.revision)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .contentShape(Rectangle())
                    .onTapGesture { focused = false }
                    .tag(i)
                }
            }.tabViewStyle(.page(indexDisplayMode: .never))
            if drafts.count > 1 { strip }
            if drafts[active].editable { editButtons }
            HStack(spacing: 12) {
                if viewOnce {
                    Label("View once", systemImage: "1.circle")
                    Spacer()
                } else if fixedCaption {
                    Text(caption).lineLimit(3).frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    TextField("Add a caption", text: $caption, axis: .vertical)
                        .focused($focused)
                        .lineLimit(1...4).padding(.horizontal, 16).padding(.vertical, 11)
                        .background(Color(white: 0.12), in: RoundedRectangle(cornerRadius: 22))
                }
                Button {
                    guard !sending else { return }
                    focused = false
                    sending = true
                    Task {
                        await send(drafts.map(\.file), caption.trimmingCharacters(in: .whitespacesAndNewlines))
                        sending = false
                    }
                } label: {
                    Group {
                        if sending { ProgressView().tint(.black) }
                        else { Image(systemName: "paperplane.fill").font(.title3).foregroundStyle(.black) }
                    }.frame(width: 48, height: 48).background(mint, in: Circle())
                }.disabled(caption.utf8.count > 4096).accessibilityLabel("Send")
            }.padding(.horizontal, 14)
            if caption.utf8.count > 4096 { Text("Caption too long").font(.caption).foregroundStyle(.red) }
        }
        .padding(.vertical, 8)
        .disabled(sending)
        .background(Color(white: 0.044).ignoresSafeArea())
        .preferredColorScheme(.dark).tint(.white).foregroundStyle(.white)
        .privacySensitive()
        .overlay { if phase == .background { Color.black.ignoresSafeArea() } }
        .interactiveDismissDisabled(changed || sending)
        .confirmationDialog("Discard changes?", isPresented: $discard) {
            Button("Discard changes", role: .destructive, action: cancel)
            Button("Keep editing", role: .cancel) {}
        }
        .fullScreenCover(item: $editor) { edit in
            let draft = drafts[edit.id]
            ChatPhotoEditor(data: inputs[edit.id] ?? draft.original.bytes, hd: AppModel.shared.settings?.hdUploads ?? false,
                            initial: draft.recipe, tool: edit.tool) { recipe, file in
                drafts[edit.id].apply(recipe, file)
            }
        }
    }

    private var header: some View {
        HStack(spacing: 4) {
            Button {
                if changed { discard = true } else { cancel() }
            } label: { action("xmark", "Cancel") }
            Spacer()
            if drafts[active].editable {
                ForEach([ChatPhotoEditor.Tool.crop, .sticker, .text, .draw], id: \.self) { tool in
                    Button { open(tool) } label: { action(tool.icon, tool.rawValue) }
                }
            }
        }.padding(.horizontal, 12)
    }

    private func action(_ icon: String, _ label: String) -> some View {
        Image(systemName: icon).font(.system(size: 18, weight: .medium))
            .frame(width: 38, height: 38).background(Color(white: 0.14), in: Circle())
            .frame(width: 44, height: 44).contentShape(Rectangle()).accessibilityLabel(label)
    }

    private func open(_ tool: ChatPhotoEditor.Tool) {
        focused = false
        editor = Edit(id: active, tool: tool)
    }

    private var editButtons: some View {
        HStack(spacing: 8) {
            if drafts[active].file.gif {
                Button { open(.trim) } label: { Label("Trim", systemImage: "scissors") }
            }
            Button { open(.filters) } label: { Label("Filters", systemImage: "camera.filters") }
            Button { open(.adjust) } label: { Label("Adjust", systemImage: "slider.horizontal.3") }
            if drafts[active].edited != nil {
                Button { drafts[active].revert() } label: { Image(systemName: "arrow.counterclockwise") }
                    .accessibilityLabel("Revert to original")
            }
        }.buttonStyle(.bordered).buttonBorderShape(.capsule).font(.subheadline)
    }

    private var strip: some View {
        ScrollViewReader { reader in
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 10) {
                    ForEach(drafts.indices, id: \.self) { i in
                        Button { active = i } label: {
                            RoundedRectangle(cornerRadius: 8).fill(Color(white: 0.18))
                                .frame(width: 52, height: 52)
                                .overlay {
                                    if drafts[i].editable {
                                        DraftImage(data: drafts[i].file.bytes, thumbnail: true).id(drafts[i].revision)
                                    } else { Image(systemName: "video") }
                                }
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                                .overlay(alignment: .bottomTrailing) {
                                    if drafts[i].edited != nil {
                                        Image(systemName: "pencil.circle.fill").background(.black, in: Circle())
                                    }
                                }
                                .padding(3).overlay(RoundedRectangle(cornerRadius: 11).stroke(i == active ? mint : .clear, lineWidth: 2))
                        }
                        .id(i).accessibilityLabel("Item \(i + 1) of \(drafts.count)")
                        .accessibilityAddTraits(i == active ? .isSelected : [])
                    }
                }.padding(.horizontal, 14)
            }
            .frame(height: 62)
            .onChange(of: active) { _, i in reader.scrollTo(i, anchor: .center) }
        }
    }
}

private struct DraftImage: View {
    let data: Data
    let thumbnail: Bool
    @State private var image: UIImage?
    @State private var failed = false

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().aspectRatio(contentMode: thumbnail ? .fill : .fit)
                    .accessibilityLabel("Photo")
            } else if failed { Image(systemName: "photo.badge.exclamationmark").accessibilityLabel("Preview unavailable") }
            else { ProgressView() }
        }
        .task {
            let bytes = data
            let limit = thumbnail ? 150 : 1400
            let result = await Task.detached { PhotoRecipe.decode(bytes, limit: limit) }.value
            guard !Task.isCancelled else { return }
            image = result
            failed = result == nil
        }
    }
}
