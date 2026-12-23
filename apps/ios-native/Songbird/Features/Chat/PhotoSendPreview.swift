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
    @Environment(\.sb) private var sb
    @State private var drafts: [PhotoDraft]
    @State private var active = 0
    @State private var editor: Edit?
    @State private var caption: String
    @State private var sending = false
    @State private var exitState = PhotoCloseState()
    @FocusState private var focused: Bool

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
        GeometryReader { bounds in
            let compact = focused || bounds.size.height < 380
            VStack(spacing: compact ? 4 : 10) {
                header
                pages
                if drafts.count > 1 && !compact { strip }
                if current?.editable == true && !focused { editButtons }
                sendBar(compact: compact)
            }
            .padding(.vertical, compact ? 4 : 8)
            .frame(width: bounds.size.width, height: bounds.size.height)
        }
        .disabled(sending)
        .background(sb.bg.ignoresSafeArea())
        .tint(sb.primary).foregroundStyle(sb.fg)
        .privacySensitive()
        .overlay { if phase == .background { sb.bg.ignoresSafeArea() } }
        .accessibilityHidden(editor != nil)
        .accessibilityAction(.escape) { requestClose() }
        .interactiveDismissDisabled(changed || sending)
        .alert("Discard changes?", isPresented: $exitState.confirming) {
            Button("Discard changes", role: .destructive) { requestClose(confirmed: true) }
            Button("Keep editing", role: .cancel) {}
        }
        .fullScreenCover(item: $editor) { edit in
            let draft = drafts[edit.id]
            ChatPhotoEditor(data: inputs[edit.id] ?? draft.original.bytes, hd: AppModel.shared.settings?.hdUploads ?? false,
                            initial: draft.recipe, tool: edit.tool, close: { editor = nil }) { recipe, file in
                drafts[edit.id].apply(recipe, file)
            }
        }
    }

    private var current: PhotoDraft? {
        drafts.indices.contains(active) ? drafts[active] : nil
    }

    // Only the media owns the space left by the close and send rows. A page
    // controller can otherwise extend its hit area into those controls.
    private var pages: some View {
        GeometryReader { bounds in
            if drafts.count == 1 {
                page(0, size: bounds.size)
            } else if !drafts.isEmpty {
                TabView(selection: $active) {
                    ForEach(drafts.indices, id: \.self) { i in
                        page(i, size: bounds.size).tag(i)
                    }
                }
                .tabViewStyle(.page(indexDisplayMode: .never))
                .frame(width: bounds.size.width, height: bounds.size.height)
            }
        }
        .clipped()
        .contentShape(Rectangle())
    }

    private func page(_ i: Int, size: CGSize) -> some View {
        let item = drafts[i]
        return Group {
            if !item.editable {
                Label("Video · \(item.file.durationMs / 1000)s", systemImage: "video")
            } else if item.file.gif {
                GifPlayer(data: item.file.bytes, active: i == active && editor == nil, controls: true)
            } else {
                DraftImage(data: item.file.bytes, thumbnail: false)
            }
        }
        .id(item.revision)
        .frame(width: size.width, height: size.height)
        .clipped()
        .contentShape(Rectangle())
        .onTapGesture { focused = false }
    }

    @ViewBuilder private func sendBar(compact: Bool) -> some View {
        HStack(spacing: 12) {
            if viewOnce {
                Label("View once", systemImage: "1.circle")
                Spacer()
            } else if fixedCaption {
                Text(caption).lineLimit(compact ? 1 : 3).frame(maxWidth: .infinity, alignment: .leading)
            } else {
                TextField("Add a caption", text: $caption,
                          prompt: Text("Add a caption").foregroundColor(sb.mutedFg), axis: .vertical)
                    .focused($focused)
                    .lineLimit(1...(compact ? 1 : 4)).padding(.horizontal, 16).padding(.vertical, 11)
                    .background(sb.card, in: RoundedRectangle(cornerRadius: 22))
                    .overlay(RoundedRectangle(cornerRadius: 22).stroke(focused ? sb.primary : sb.input,
                                                                        lineWidth: focused || sb.highContrast ? 2 : 1)
                        .allowsHitTesting(false))
            }
            Button {
                guard !sending, current != nil else { return }
                focused = false
                sending = true
                Task {
                    await send(drafts.map(\.file), caption.trimmingCharacters(in: .whitespacesAndNewlines))
                    sending = false
                }
            } label: {
                Group {
                    if sending { ProgressView().tint(sb.onPrimary) }
                    else { Image(systemName: "paperplane.fill").font(.title3).foregroundStyle(sb.onPrimary) }
                }.frame(width: 48, height: 48).background(sb.primary, in: Circle())
            }
            .disabled(current == nil || caption.utf8.count > 4096)
            .accessibilityLabel("Send").accessibilityIdentifier("photo-review-send")
        }.padding(.horizontal, 14)
        if caption.utf8.count > 4096 { Text("Caption too long").font(.caption).foregroundStyle(sb.destructive) }
    }

    private func requestClose(confirmed: Bool = false) {
        guard editor == nil else { return }
        focused = false
        exitState.request(changed: changed, busy: sending, confirmed: confirmed, close: cancel)
    }

    private var header: some View {
        HStack(spacing: 4) {
            Button { requestClose() } label: { action("xmark", "Cancel") }
                .accessibilityIdentifier("photo-review-cancel")
                .keyboardShortcut(.cancelAction)
            Spacer()
            if focused {
                Button("Done") { focused = false }
                    .frame(minWidth: 44, minHeight: 44)
                    .accessibilityLabel("Done editing caption")
            } else if current?.editable == true {
                ForEach([ChatPhotoEditor.Tool.crop, .sticker, .text, .draw], id: \.self) { tool in
                    Button { open(tool) } label: { action(tool.icon, tool.rawValue) }
                }
            }
        }.buttonStyle(.plain).padding(.horizontal, 12).zIndex(1)
    }

    private func action(_ icon: String, _ label: String) -> some View {
        Image(systemName: icon).font(.system(size: 18, weight: .medium))
            .frame(width: 38, height: 38).foregroundStyle(sb.onSecondary).background(sb.secondary, in: Circle())
            .frame(width: 44, height: 44).contentShape(Rectangle()).accessibilityLabel(label)
    }

    private func open(_ tool: ChatPhotoEditor.Tool) {
        focused = false
        editor = Edit(id: active, tool: tool)
    }

    private var editButtons: some View {
        ViewThatFits(in: .horizontal) {
            editActions.fixedSize()
            // Keep Revert visible alongside Trim on narrow screens. Labels
            // still supply their accessibility names in the compact layout.
            editActions.labelStyle(.iconOnly).fixedSize()
        }
    }

    private var editActions: some View {
        HStack(spacing: 8) {
            if current?.file.gif == true {
                Button { open(.trim) } label: { Label("Trim", systemImage: "scissors") }
            }
            Button { open(.filters) } label: { Label("Filters", systemImage: "camera.filters") }
            Button { open(.adjust) } label: { Label("Adjust", systemImage: "slider.horizontal.3") }
            if current?.edited != nil {
                Button { drafts[active].revert() } label: { Image(systemName: "arrow.counterclockwise") }
                    .accessibilityLabel("Revert to original")
            }
        }
        .buttonStyle(.sb(.secondary, .medium, fill: false))
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
    }

    private var strip: some View {
        ScrollViewReader { reader in
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 10) {
                    ForEach(drafts.indices, id: \.self) { i in
                        Button { active = i } label: {
                            RoundedRectangle(cornerRadius: 8).fill(sb.muted)
                                .frame(width: 52, height: 52)
                                .overlay {
                                    if drafts[i].editable {
                                        DraftImage(data: drafts[i].file.bytes, thumbnail: true).id(drafts[i].revision)
                                    } else { Image(systemName: "video") }
                                }
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                                .overlay(alignment: .bottomTrailing) {
                                    if drafts[i].edited != nil {
                                        Image(systemName: "pencil.circle.fill")
                                            .foregroundStyle(sb.onPrimary, sb.primary)
                                            .background(sb.primary, in: Circle())
                                    }
                                }
                                .padding(3).overlay(RoundedRectangle(cornerRadius: 11).stroke(i == active ? sb.primary : .clear, lineWidth: 2))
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
            guard image == nil, !failed else { return }
            let reader = await PhotoPreviewSource.open(data)
            let result = await reader?.image(limit: thumbnail ? 150 : 1400)
            guard !Task.isCancelled else { return }
            image = result
            failed = result == nil
        }
    }
}
