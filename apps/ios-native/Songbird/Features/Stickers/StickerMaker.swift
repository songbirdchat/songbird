import PhotosUI
import SongbirdCore
import SwiftUI
import UniformTypeIdentifiers

/// Where a sticker made in the maker goes: the chat it was opened from (Send), a pack being
/// made (Add to it), or either, chosen at the end.
struct MakerTarget {
    var chat: Data?
    var draft: Data?
}

/// How the maker opens.
enum MakerStart: Hashable {
    /// On its sources.
    case choose
    /// Straight on the camera.
    case camera
    /// On a picture already chosen (a photo in a chat, a picked file, a GIF): animated when it
    /// moves.
    case picture(Data)
    /// On a video already chosen (shared to Songbird): its trim step.
    case clip(URL)
}

/// What a source hands the maker.
enum MakerInput {
    case picture(Data)
    case video(URL)
}

/// The sticker maker (D-0328, D-0329), full screen, in steps: a source (a photo, a video, a
/// Live Photo, a GIF, the camera, a file, the clipboard); a clip's trim; the edit (cut-out on
/// every frame, erase and restore, crop, outline, text that can move, emoji, drawing, filters,
/// and a still's motion or a clip's speed); its sound; then its emoji and description, and Send
/// or Add to a pack.
struct StickerMaker: View {
    let target: MakerTarget
    var start: MakerStart = .choose
    /// Called as it closes: whether a sticker was sent to the chat.
    let done: (Bool) -> Void
    @State private var model = MakerModel()
    @State private var phase = Phase.source
    @State private var clip: VideoClip?
    @State private var clipAudio: (url: URL, start: Double, length: Double)?
    @State private var made: MadeSticker?
    @State private var art: Artwork?
    @State private var sound: StickerSound?
    @State private var working = false
    @State private var problem: String?
    @State private var leaving = false
    @Environment(\.sb) private var sb

    enum Phase { case source, trim, edit, sound, finish }

    var body: some View {
        Group {
            switch phase {
            case .source:
                MakerSource(start: start, cancel: close) { input in
                    Task { await open(input) }
                }
            case .trim:
                if let clip {
                    MakerTrim(clip: clip, cancel: { phase = .source; self.clip = nil }) { s, l in
                        Task { await trimmed(clip, s, l) }
                    }
                }
            case .edit:
                MakerEditor(model: model, working: working, cancel: { leaving = true }, next: { Task { await render() } })
            case .sound:
                MakerSoundStep(art: art, clipAudio: clipAudio, done: { s in
                    sound = s
                    phase = .finish
                }, back: { phase = .edit })
            case .finish:
                if let made, let art {
                    MakerFinish(target: target, made: made, art: art, sound: sound, back: { phase = .sound }, done: finished)
                }
            }
        }
        .overlay(alignment: .top) {
            if let problem {
                Banner(tone: .danger, icon: .alert, text: problem)
                    .padding(.horizontal, 16).padding(.top, 60)
                    .onTapGesture { self.problem = nil }
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .sbAnimation(problem)
        .confirmationDialog("Discard this sticker?", isPresented: $leaving, titleVisibility: .visible) {
            Button("Discard", role: .destructive, action: close)
        } message: {
            Text("Your edits aren't kept.")
        }
    }

    private func close() { finished(false) }

    private func finished(_ sent: Bool) {
        StickerSoundPlayer.shared.stop()
        MakerFiles.clear()
        done(sent)
    }

    private func open(_ input: MakerInput) async {
        problem = nil
        switch input {
        case .video(let url):
            guard let c = await VideoClip.open(url) else { problem = "That video couldn't be read."; return }
            clip = c
            phase = .trim
        case .picture(let data):
            if let why = StickerPicture.problem(data) { problem = why; return }
            if AnimatedPicture.isAnimated(data) {
                let frames = await Task.detached(priority: .userInitiated) { AnimatedPicture.frames(data) }.value
                guard let frames else { problem = "That GIF couldn't be read."; return }
                clipAudio = nil
                phase = .edit
                await model.load(frames.value)
            } else {
                clipAudio = nil
                phase = .edit
                if !(await model.load(data)) {
                    phase = .source
                    problem = "That picture couldn't be read."
                }
            }
        }
    }

    private func trimmed(_ c: VideoClip, _ s: Double, _ l: Double) async {
        let frames = await c.frames(start: s, length: l)
        guard frames.value.frames.count > 1 else { problem = "That part of the video couldn't be read."; phase = .trim; return }
        clipAudio = c.hasAudio ? (c.url, s, l) : nil
        phase = .edit
        await model.load(frames.value)
    }

    /// Makes the sticker the core keeps: a still one, a still one with motion, or an animated
    /// one from the clip's frames (or from moving text).
    private func render() async {
        guard !working, let core = AppModel.shared.core else { return }
        working = true
        defer { working = false }
        do {
            let out: MadeSticker
            if model.animated || model.textMoves {
                guard let frames = await model.renderFrames(), !frames.isEmpty else { problem = "The sticker couldn't be drawn. Try again."; return }
                let s = model.state
                let playback = StickerPlayback(speedPercent: model.animated ? s.speed : 100, boomerang: model.animated && s.boomerang)
                out = try await core.makeAnimatedSticker(frames: frames, playback: playback)
            } else {
                guard let png = await model.render() else { problem = "The sticker couldn't be drawn. Try again."; return }
                guard png.count <= StickerLimits.pictureBytes else { problem = "That sticker is too big."; return }
                if let motion = model.state.motion {
                    out = try await core.animateSticker(picture: png, motion: motion)
                } else {
                    out = MadeSticker(webp: try await core.makeSticker(picture: png), durationMs: 0)
                }
            }
            let webp = out.webp
            guard let a = await Task.detached(priority: .userInitiated, operation: { Artwork.read(webp, core: core) }).value else {
                problem = "The sticker couldn't be made. Try again."
                return
            }
            made = out
            art = a
            problem = nil
            Haptic.success()
            phase = .sound
        } catch {
            problem = explain(error)
        }
    }
}

// MARK: - Source

/// Where the sticker comes from. Photos are picked without access to the whole library; GIFs
/// are searched through Songbird's privacy proxy; everything is decoded on this phone only.
private struct MakerSource: View {
    let start: MakerStart
    let cancel: () -> Void
    let picked: (MakerInput) -> Void
    @State private var photo: PhotosPickerItem?
    @State private var choosing: PHPickerFilter?
    @State private var camera = false
    @State private var files = false
    @State private var gifs = false
    @State private var loading = false
    @State private var started = false
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 24) {
                    Glyph(.sticker, size: 34).foregroundStyle(sb.primary)
                        .frame(width: 80, height: 80)
                        .background(sb.accent, in: Circle())
                        .padding(.top, 24)
                    VStack(spacing: 6) {
                        Text("Make a sticker").sbFont(.display, .bold)
                        Text("Pick a picture or a clip. Songbird finds its subject and cuts it out, right on this phone.")
                            .sbFont(.preview).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                    }
                    .padding(.horizontal, 32)
                    LazyVGrid(columns: [GridItem(.flexible(), spacing: 12), GridItem(.flexible(), spacing: 12)], spacing: 12) {
                        tile(.image, "Photo") { choosing = .images }
                        tile(.video, "Video") { choosing = .videos }
                        tile(.sparkles, "Live Photo") { choosing = .livePhotos }
                        tile(.search, "GIF") { gifs = true }
                        tile(.camera, "Camera") { camera = true }
                        tile(.file, "Files") { files = true }
                    }
                    .padding(.horizontal, 24)
                    PasteButton(supportedContentTypes: [.gif, .image]) { providers in
                            guard let p = providers.first else { return }
                            let type = p.hasItemConformingToTypeIdentifier(UTType.gif.identifier) ? UTType.gif : UTType.image
                            p.loadDataRepresentation(forTypeIdentifier: type.identifier) { data, _ in
                                guard let data else { return }
                                Task { @MainActor in picked(.picture(data)) }
                            }
                        }
                        .labelStyle(.titleAndIcon)
                        .buttonBorderShape(.capsule)
                        .controlSize(.large)
                        .tint(sb.primary)
                    Text("Pictures up to 20 MB; a clip's best 5 seconds. Nothing of the original file is kept or sent.")
                        .sbFont(.caption).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                        .padding(.horizontal, 32).padding(.bottom, 12)
                }
                .frame(maxWidth: .infinity)
            }
            .background(sb.bg.ignoresSafeArea())
            .overlay { if loading { ProgressView().controlSize(.large) } }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel", action: cancel) } }
        }
        .photosPicker(isPresented: Binding(get: { choosing != nil }, set: { if !$0 { choosing = nil } }), selection: $photo, matching: choosing ?? .images, preferredItemEncoding: .current)
        .onChange(of: photo) { _, item in
            guard let item else { return }
            photo = nil
            loading = true
            Task {
                defer { loading = false }
                if PickedClip.moves(item) {
                    if let url = await PickedClip.video(from: item) { picked(.video(url)) } else { toast("That clip couldn't be read.") }
                } else if let data = try? await item.loadTransferable(type: Data.self) {
                    picked(.picture(data))
                } else {
                    toast("That photo couldn't be read.")
                }
            }
        }
        .sheet(isPresented: $gifs) {
            NavigationStack {
                GifGrid(chatId: nil, picked: { data in
                    gifs = false
                    picked(.picture(data))
                })
                .navigationTitle("GIFs")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { gifs = false } } }
            }
            .presentationDetents([.large])
        }
        .fullScreenCover(isPresented: $camera) {
            CameraPicker { shot in
                camera = false
                switch shot {
                case .photo(let data)?: picked(.picture(data))
                case .movie(let url)?:
                    let mine = MakerFiles.fresh(url.pathExtension.isEmpty ? "mov" : url.pathExtension)
                    if (try? FileManager.default.moveItem(at: url, to: mine)) != nil { picked(.video(mine)) } else { try? FileManager.default.removeItem(at: url) }
                case nil: break
                }
            }
            .ignoresSafeArea()
        }
        .fileImporter(isPresented: $files, allowedContentTypes: [.image, .gif, .movie]) { result in
            guard case .success(let url) = result else { return }
            let ok = url.startAccessingSecurityScopedResource()
            defer { if ok { url.stopAccessingSecurityScopedResource() } }
            if let type = try? url.resourceValues(forKeys: [.contentTypeKey]).contentType, type.conforms(to: .movie) {
                let mine = MakerFiles.fresh(url.pathExtension.isEmpty ? "mov" : url.pathExtension)
                if (try? FileManager.default.copyItem(at: url, to: mine)) != nil { picked(.video(mine)) } else { toast("That video couldn't be read.") }
                return
            }
            let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
            guard size <= StickerLimits.pictureBytes, let data = try? Data(contentsOf: url) else {
                toast("That file couldn't be read, or is over 20 MB.")
                return
            }
            picked(.picture(data))
        }
        .onAppear {
            guard !started else { return }
            started = true
            switch start {
            case .choose: break
            case .camera: camera = true
            case .picture(let data): picked(.picture(data))
            case .clip(let url): picked(.video(url))
            }
        }
    }

    private func tile(_ icon: Icon, _ title: String, run: @escaping () -> Void) -> some View {
        Button(action: run) {
            HStack(spacing: 10) {
                Glyph(icon, size: 22)
                Text(title).sbFont(.body, .semibold)
            }
            .foregroundStyle(sb.primary)
            .frame(maxWidth: .infinity, minHeight: 72)
            .background(sb.accent, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        }
        .buttonStyle(PressDim())
    }
}

// MARK: - Editor

/// The editor's tools.
enum MakerTool: String, CaseIterable, Identifiable {
    case cut, brush, outline, text, emoji, draw, filter, motion, speed
    var id: String { rawValue }

    /// The tools for a still picture, or for a clip (whose speed replaces a still's motion).
    static func tools(animated: Bool) -> [MakerTool] {
        animated ? [.cut, .brush, .outline, .text, .emoji, .draw, .filter, .speed]
            : [.cut, .brush, .outline, .text, .emoji, .draw, .filter, .motion]
    }

    var title: String {
        switch self {
        case .cut: "Cut"
        case .brush: "Erase"
        case .outline: "Outline"
        case .text: "Text"
        case .emoji: "Emoji"
        case .draw: "Draw"
        case .filter: "Filters"
        case .motion: "Motion"
        case .speed: "Speed"
        }
    }

    /// Songbird's glyph where it has one; the system's where it hasn't (eraser, crop, text).
    @MainActor @ViewBuilder var image: some View {
        switch self {
        case .cut: Image(systemName: "scissors").font(.system(size: 19, weight: .regular))
        case .brush: Image(systemName: "eraser").font(.system(size: 19, weight: .regular))
        case .outline: Image(systemName: "circle.dashed").font(.system(size: 19, weight: .regular))
        case .text: Image(systemName: "textformat").font(.system(size: 18, weight: .regular))
        case .emoji: Glyph(.smile, size: 22)
        case .draw: Image(systemName: "scribble.variable").font(.system(size: 19, weight: .regular))
        case .filter: Image(systemName: "camera.filters").font(.system(size: 19, weight: .regular))
        case .motion: Glyph(.zap, size: 22)
        case .speed: Image(systemName: "gauge.with.dots.needle.33percent").font(.system(size: 19, weight: .regular))
        }
    }
}

/// The first choice in the editor: how the sticker is cut from the picture.
enum CutMode: String, CaseIterable, Identifiable {
    case smart, freehand, square, circle, rounded, whole
    var id: String { rawValue }

    var title: String {
        switch self {
        case .smart: "Smart select"
        case .freehand: "Freehand"
        case .square: "Square"
        case .circle: "Circle"
        case .rounded: "Rounded"
        case .whole: "Whole picture"
        }
    }

    var symbol: String {
        switch self {
        case .smart: "wand.and.stars"
        case .freehand: "lasso"
        case .square: "square"
        case .circle: "circle"
        case .rounded: "app"
        case .whole: "photo"
        }
    }
}

private struct MakerEditor: View {
    let model: MakerModel
    let working: Bool
    let cancel: () -> Void
    let next: () -> Void
    @State private var tool = MakerTool.cut
    @State private var erase = true
    @State private var brush: CGFloat = 26
    @State private var zoom: CGFloat = 1
    @State private var pan: CGSize = .zero
    @State private var touch: CGPoint?
    @State private var lassoing: [CGPoint] = []
    @State private var lassoMode = false
    @State private var selected: UUID?
    @State private var editingText: UUID?
    @State private var choosingEmoji = false
    @State private var customOutline = Color.yellow
    /// Brush strokes on a clip: on every frame, or on the one shown.
    @State private var allFrames = true
    @State private var ink = Color.white
    @State private var inkWidth: CGFloat = 0.018
    @State private var doodle: [CGPoint] = []
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    private var drawing: Bool { tool == .brush || tool == .draw || (tool == .cut && lassoMode) }
    private static let inks: [Color] = [.white, .black, Color(red: 1, green: 0.23, blue: 0.19), Color(red: 1, green: 0.8, blue: 0), Color(red: 0.2, green: 0.78, blue: 0.35), Color(red: 0, green: 0.48, blue: 1), Color(red: 0.69, green: 0.32, blue: 0.87)]

    var body: some View {
        VStack(spacing: 0) {
            topBar
            GeometryReader { g in stage(g.size) }
                .clipped()
            panel
                .frame(minHeight: 120, alignment: .top)
            toolBar
        }
        .background(Color(white: 0.08).ignoresSafeArea())
        .environment(\.colorScheme, .dark)
        .onChange(of: tool) { old, new in
            Haptic.selection()
            selected = nil
            if !(new == .brush || new == .cut) {
                withAnimation(reduce ? nil : .spring(response: 0.35, dampingFraction: 0.85)) { zoom = 1; pan = .zero }
            }
            if new != .cut { lassoMode = false }
            if new == .cut, model.animated, model.current != 0 { model.show(0) }
        }
        .sheet(isPresented: $choosingEmoji) {
            EmojiOverlayPicker { e in
                var layer = Overlay(text: e, emoji: true)
                layer.center = CGPoint(x: 0.5 + Double.random(in: -0.15 ... 0.15), y: 0.3 + Double.random(in: -0.1 ... 0.1))
                model.edit { $0.layers.append(layer) }
                selected = layer.id
            }
            .presentationDetents([.height(240)])
        }
        .overlay {
            if let id = editingText, let layer = model.state.layers.first(where: { $0.id == id }) {
                TextLayerEditor(layer: layer) { updated in
                    editingText = nil
                    if updated.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        model.edit { $0.layers.removeAll { $0.id == id } }
                    } else {
                        model.edit { s in if let i = s.layers.firstIndex(where: { $0.id == id }) { s.layers[i] = updated } }
                        selected = id
                    }
                }
            }
        }
    }

    // MARK: Bars

    private var topBar: some View {
        HStack(spacing: 4) {
            Button("Cancel", action: cancel).foregroundStyle(.white).padding(.horizontal, 12).frame(height: 44)
            Spacer()
            Button { model.undo(); Haptic.selection() } label: {
                Image(systemName: "arrow.uturn.backward").font(.system(size: 18)).frame(width: 44, height: 44)
            }
            .disabled(!model.canUndo)
            .accessibilityLabel("Undo")
            Button { model.redo(); Haptic.selection() } label: {
                Image(systemName: "arrow.uturn.forward").font(.system(size: 18)).frame(width: 44, height: 44)
            }
            .disabled(!model.canRedo)
            .accessibilityLabel("Redo")
            Spacer()
            Button(action: next) {
                HStack(spacing: 6) {
                    if working { ProgressView().tint(sb.onPrimary) }
                    Text("Next")
                }
            }
            .buttonStyle(.sb(.primary, .small, fill: false))
            .disabled(working || model.lifting || model.image == nil)
            .padding(.trailing, 12)
        }
        .foregroundStyle(.white)
        .padding(.top, 4)
    }

    private var toolBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
        HStack(spacing: 0) {
            ForEach(MakerTool.tools(animated: model.animated)) { t in
                Button {
                    withAnimation(reduce ? nil : .spring(response: 0.3, dampingFraction: 0.8)) { tool = t }
                    if t == .text { addText() }
                    if t == .emoji { choosingEmoji = true }
                } label: {
                    VStack(spacing: 4) {
                        t.image.frame(height: 24)
                        Text(t.title).font(.system(size: 11, weight: .medium))
                    }
                    .foregroundStyle(tool == t ? sb.primary : .white.opacity(0.8))
                    .frame(width: 64, height: 52)
                    .contentShape(Rectangle())
                }
                .buttonStyle(PressDim())
                .accessibilityAddTraits(tool == t ? .isSelected : [])
            }
        }
        .padding(.horizontal, 8)
        }
        .padding(.bottom, 4)
    }

    @ViewBuilder private var panel: some View {
        VStack(alignment: .leading, spacing: 12) {
            switch tool {
            case .cut:
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(CutMode.allCases) { m in
                            cutChip(m)
                        }
                    }
                }
                Text(cutHint).sbFont(.small).foregroundStyle(.white.opacity(0.65))
                    .fixedSize(horizontal: false, vertical: true)
            case .brush:
                Picker("Brush", selection: $erase) {
                    Text("Erase").tag(true)
                    Text("Restore").tag(false)
                }
                .pickerStyle(.segmented)
                if model.animated {
                    framesRow
                }
                HStack(spacing: 12) {
                    Circle().fill(.white.opacity(0.8)).frame(width: 8, height: 8)
                    Slider(value: $brush, in: 8 ... 70).tint(sb.primary).accessibilityLabel("Brush size")
                    Circle().fill(.white.opacity(0.8)).frame(width: 22, height: 22)
                }
                Text("Pinch to zoom. Move with two fingers.").sbFont(.small).foregroundStyle(.white.opacity(0.65))
            case .outline:
                HStack(spacing: 10) {
                    swatch(nil, on: model.state.outline == .none, label: "No outline") { model.edit { $0.outline = .none } }
                    swatch(.white, on: model.state.outline == .white, label: "White outline") { model.edit { $0.outline = .white } }
                    swatch(.black, on: model.state.outline == .black, label: "Black outline") { model.edit { $0.outline = .black } }
                    ColorPicker("Outline colour", selection: Binding(get: { customOutline }, set: { c in
                        customOutline = c
                        model.edit { $0.outline = .custom(UIColor(c)) }
                    }), supportsOpacity: false)
                    .labelsHidden()
                    .frame(width: 36, height: 36)
                    Spacer()
                    Toggle("Shadow", isOn: Binding(get: { model.state.shadow }, set: { on in model.edit { $0.shadow = on } }))
                        .fixedSize()
                        .tint(sb.primary)
                }
                HStack(spacing: 12) {
                    Text("Width").sbFont(.small).foregroundStyle(.white.opacity(0.65))
                    Slider(value: Binding(get: { model.state.thickness }, set: { v in model.setLive { $0.thickness = v } }), in: 0.006 ... 0.06) { editing in
                        if !editing { let v = model.state.thickness; model.setLive { $0.thickness = v - 0.0001 }; model.edit { $0.thickness = v } }
                    }
                    .tint(sb.primary)
                    .disabled(model.state.outline == .none)
                    .accessibilityLabel("Outline width")
                }
            case .text:
                if let id = selected, let layer = model.state.layers.first(where: { $0.id == id && !$0.emoji }) {
                    HStack(spacing: 8) {
                        Button("Edit text") { editingText = id }.buttonStyle(.sb(.secondary, .small, fill: false))
                        Button("Delete", role: .destructive) { remove(id) }.buttonStyle(.sb(.plainDestructive, .small, fill: false))
                        Spacer()
                        Text(layer.font.name).sbFont(.small).foregroundStyle(.white.opacity(0.65))
                    }
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 8) {
                            ForEach(TextMotion.allCases) { m in
                                cropChip(m.title, on: layer.motion == m) {
                                    model.edit { s in if let i = s.layers.firstIndex(where: { $0.id == id }) { s.layers[i].motion = m } }
                                }
                            }
                        }
                    }
                } else {
                    Button { addText() } label: { Label("Add text", systemImage: "plus") }.buttonStyle(.sb(.secondary, .small, fill: false))
                }
                Text("Drag, pinch and turn a text to place it. Double-tap to change it.").sbFont(.small).foregroundStyle(.white.opacity(0.65))
            case .draw:
                HStack(spacing: 6) {
                    ForEach(Array(Self.inks.enumerated()), id: \.offset) { _, c in
                        swatch(c, on: ink == c, label: "Ink colour") { ink = c }
                    }
                    ColorPicker("Ink colour", selection: $ink, supportsOpacity: false).labelsHidden().frame(width: 36, height: 36)
                }
                HStack(spacing: 12) {
                    Circle().fill(ink).frame(width: 6, height: 6)
                    Slider(value: $inkWidth, in: 0.006 ... 0.05).tint(sb.primary).accessibilityLabel("Line width")
                    Circle().fill(ink).frame(width: 18, height: 18)
                    Button("Clear") { Haptic.warning(); model.edit { $0.doodles = [] } }
                        .buttonStyle(.sb(.plainDestructive, .small, fill: false))
                        .disabled(model.state.doodles.isEmpty)
                }
            case .filter:
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(MakerFilter.allCases) { f in
                            cropChip(f.title, on: model.state.filter == f) { model.edit { $0.filter = f } }
                        }
                    }
                }
                Text("Changes the picture's colours, under its outline and text.").sbFont(.small).foregroundStyle(.white.opacity(0.65))
            case .motion:
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        cropChip("None", on: model.state.motion == nil) { model.edit { $0.motion = nil } }
                        ForEach([StickerMotion.bounce, .wiggle, .pulse, .spin, .shake, .float, .pop, .jelly], id: \.self) { m in
                            cropChip(m.title, on: model.state.motion == m) { model.edit { $0.motion = m } }
                        }
                    }
                }
                Text(model.state.motion == nil ? "Makes a still sticker move, round and round." : reduce ? "Reduce Motion is on, so the preview stays still. The sticker still moves for others." : "The sticker moves like this when it's sent.")
                    .sbFont(.small).foregroundStyle(.white.opacity(0.65))
            case .speed:
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(Self.speeds, id: \.0) { v, title in
                            cropChip(title, on: model.state.speed == v) { model.edit { $0.speed = v } }
                        }
                    }
                }
                Toggle(isOn: Binding(get: { model.state.boomerang }, set: { on in model.edit { $0.boomerang = on } })) {
                    Text("Boomerang").sbFont(.body)
                }
                .tint(sb.primary)
                Text(model.state.boomerang ? "Plays forward, then backward." : String(format: "Plays for %.1f s, then again.", model.loopSeconds))
                    .sbFont(.small).foregroundStyle(.white.opacity(0.65))
            case .emoji:
                HStack(spacing: 8) {
                    Button { choosingEmoji = true } label: { Label("Add emoji", systemImage: "plus") }.buttonStyle(.sb(.secondary, .small, fill: false))
                    if let id = selected, model.state.layers.contains(where: { $0.id == id && $0.emoji }) {
                        Button("Delete", role: .destructive) { remove(id) }.buttonStyle(.sb(.plainDestructive, .small, fill: false))
                    }
                }
                Text("Drag, pinch and turn an emoji to place it.").sbFont(.small).foregroundStyle(.white.opacity(0.65))
            }
        }
        .foregroundStyle(.white)
        .padding(.horizontal, 20)
        .padding(.top, 14)
        .animation(SBMotion.settle(reduce: reduce), value: tool)
    }

    private static let speeds: [(UInt32, String)] = [(25, "¼×"), (50, "½×"), (100, "1×"), (150, "1.5×"), (200, "2×"), (300, "3×"), (400, "4×")]

    /// The clip's frames: which one is shown, and whether the brush works on it or on all.
    private var framesRow: some View {
        VStack(alignment: .leading, spacing: 8) {
            Picker("Frames", selection: $allFrames) {
                Text("All frames").tag(true)
                Text("This frame").tag(false)
            }
            .pickerStyle(.segmented)
            HStack(spacing: 10) {
                Text("Frame \(model.current + 1)").font(.system(size: 13, weight: .medium).monospacedDigit()).foregroundStyle(.white.opacity(0.65))
                    .frame(width: 70, alignment: .leading)
                Slider(value: Binding(get: { Double(model.current) }, set: { v in
                    let i = Int(v.rounded())
                    if i != model.current { model.show(i); Haptic.selection() }
                }), in: 0 ... Double(max(model.frameCount - 1, 1)), step: 1)
                .tint(sb.primary)
                .accessibilityLabel("Frame")
                .accessibilityValue("\(model.current + 1) of \(model.frameCount)")
            }
        }
    }

    /// How the picture is cut, as chosen now.
    private var cutMode: CutMode {
        if lassoMode { return .freehand }
        switch model.state.crop {
        case .lasso: return .freehand
        case .square: return .square
        case .circle: return .circle
        case .rounded: return .rounded
        case .none: return model.state.useCutout && model.hasSubject ? .smart : .whole
        }
    }

    /// Choosing smart select, and the subjects are on show to tap.
    private var choosingSubjects: Bool { tool == .cut && cutMode == .smart && !model.lifting && !model.subjectBoxes.isEmpty }

    private var cutHint: String {
        if model.lifting { return model.animated ? "Finding the subject in frame \(model.lifted) of \(model.frameCount)…" : "Finding the subject…" }
        switch cutMode {
        case .smart:
            let tap = model.subjectBoxes.count > 1 ? "Tap a subject to keep or drop it." : "The subject is cut out."
            return model.loose ? "\(tap) A subject you chose couldn't be followed through the whole clip, so some frames keep every subject." : "\(tap) Fix the edge with Erase."
        case .freehand: return "Draw round what you want to keep."
        case .square, .circle, .rounded: return "Keeps what's inside the shape."
        case .whole: return model.noSubject ? "No subject was found, so the whole picture is kept. Cut it with a shape, or draw round it." : "The whole picture is kept."
        }
    }

    private func cutChip(_ m: CutMode) -> some View {
        let on = cutMode == m
        let off = m == .smart && !model.hasSubject
        return Button {
            Haptic.selection()
            switch m {
            case .smart:
                lassoMode = false
                model.edit { $0.useCutout = true; $0.crop = .none }
            case .freehand:
                lassoMode = true
            case .square, .circle, .rounded:
                lassoMode = false
                let b = model.shapeBox()
                model.edit { s in
                    s.useCutout = false
                    s.crop = m == .square ? .square(b) : m == .circle ? .circle(b) : .rounded(b)
                }
            case .whole:
                lassoMode = false
                model.edit { $0.useCutout = false; $0.crop = .none }
            }
        } label: {
            HStack(spacing: 6) {
                Image(systemName: m.symbol).font(.system(size: 13, weight: .medium))
                Text(m.title).sbFont(.small, .medium)
            }
            .padding(.horizontal, 14).frame(height: 32)
            .foregroundStyle(on ? sb.onPrimary : .white)
            .background(on ? sb.primary : Color.white.opacity(0.12), in: Capsule())
        }
        .buttonStyle(PressDim())
        .disabled(off || model.lifting)
        .opacity(off ? 0.4 : 1)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func cropChip(_ title: String, on: Bool, run: @escaping () -> Void) -> some View {
        Button { Haptic.selection(); run() } label: {
            Text(title).sbFont(.small, .medium)
                .padding(.horizontal, 14).frame(height: 32)
                .foregroundStyle(on ? sb.onPrimary : .white)
                .background(on ? sb.primary : Color.white.opacity(0.12), in: Capsule())
        }
        .buttonStyle(PressDim())
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func swatch(_ color: Color?, on: Bool, label: String, run: @escaping () -> Void) -> some View {
        Button { Haptic.selection(); run() } label: {
            ZStack {
                if let color {
                    Circle().fill(color)
                } else {
                    Circle().stroke(.white.opacity(0.5), lineWidth: 1.5)
                    Rectangle().fill(.white.opacity(0.6)).frame(width: 1.5, height: 26).rotationEffect(.degrees(45))
                }
            }
            .frame(width: 30, height: 30)
            .overlay(Circle().strokeBorder(on ? sb.primary : .white.opacity(0.25), lineWidth: on ? 3 : 1).padding(-4))
            .frame(width: 44, height: 44)
        }
        .buttonStyle(PressDim())
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func addText() {
        let layer = Overlay(text: "", emoji: false)
        model.setLive { $0.layers.append(layer) }
        editingText = layer.id
    }

    private func remove(_ id: UUID) {
        Haptic.warning()
        model.edit { $0.layers.removeAll { $0.id == id } }
        selected = nil
    }

    // MARK: Stage

    private func stage(_ area: CGSize) -> some View {
        let px = model.pixelSize
        let canvas = MakerRender.canvas(px.width, px.height)
        let fit = canvas.width > 0 ? min((area.width - 24) / canvas.width, (area.height - 24) / canvas.height) : 1
        let cw = canvas.width * fit, ch = canvas.height * fit
        let canvasRect = CGRect(x: (area.width - cw) / 2, y: (area.height - ch) / 2, width: cw, height: ch)
        let p = MakerRender.pad * max(px.width, px.height) * fit
        let imageRect = canvasRect.insetBy(dx: p, dy: p)

        return ZStack(alignment: .topLeading) {
            moving(canvasRect: canvasRect) {
                ZStack(alignment: .topLeading) {
                    content(canvasRect: canvasRect, imageRect: imageRect)
                    doodles(canvasRect: canvasRect)
                }
            }
            .scaleEffect(zoom)
            .offset(pan)
            if choosingSubjects {
                Color.clear
                    .contentShape(Rectangle())
                    .onTapGesture { p in pickSubject(at: p, area: area, imageRect: imageRect) }
                    .accessibilityHidden(true)
                subjectElements(imageRect: imageRect)
            }
            if !drawing {
                layers(canvasRect: canvasRect)
            }
            if drawing {
                TouchCanvas(
                    draw: { phase, point in handle(phase, point, area: area, canvasRect: canvasRect, imageRect: imageRect) },
                    pinch: { scale in zoom = min(6, max(1, zoom * scale)) },
                    pan: { d in pan = CGSize(width: pan.width + d.width, height: pan.height + d.height) },
                    twoFingers: { model.cancelStroke(); lassoing = []; doodle = []; touch = nil }
                )
                .accessibilityLabel(tool == .draw ? "Drawing area" : tool == .brush ? (erase ? "Erase area" : "Restore area") : "Lasso area")
                .accessibilityHint("Draw with one finger")
            }
            if let t = touch, drawing {
                loupe(at: t, area: area, canvasRect: canvasRect, imageRect: imageRect)
            }
        }
        .frame(width: area.width, height: area.height, alignment: .topLeading)
        .contentShape(Rectangle())
        .onTapGesture { selected = nil }
    }

    /// A still sticker's motion, played live round its canvas (still under Reduce Motion, and
    /// while it's being edited by hand).
    @ViewBuilder private func moving(canvasRect: CGRect, @ViewBuilder _ build: () -> some View) -> some View {
        let inner = build()
        if let m = model.state.motion, !model.animated, !drawing, !reduce {
            TimelineView(.animation) { t in
                let p = t.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: m.loopSeconds) / m.loopSeconds
                let pose = m.pose(p)
                inner
                    .frame(width: canvasRect.maxX + canvasRect.minX, height: canvasRect.maxY + canvasRect.minY, alignment: .topLeading)
                    .scaleEffect(x: pose.sx, y: pose.sy, anchor: .center)
                    .rotationEffect(.radians(pose.turn), anchor: .center)
                    .offset(x: pose.dx * canvasRect.width, y: pose.dy * canvasRect.height)
            }
        } else {
            inner
        }
    }

    /// The lines drawn, and the one being drawn.
    private func doodles(canvasRect: CGRect) -> some View {
        Canvas { ctx, size in
            func stroke(_ pts: [CGPoint], _ color: Color, _ width: CGFloat) {
                guard let first = pts.first else { return }
                var path = Path()
                if pts.count == 1 {
                    let r = width * size.width / 2
                    path.addEllipse(in: CGRect(x: first.x * size.width - r, y: first.y * size.height - r, width: r * 2, height: r * 2))
                    ctx.fill(path, with: .color(color))
                    return
                }
                path.addLines(pts.map { CGPoint(x: $0.x * size.width, y: $0.y * size.height) })
                ctx.stroke(path, with: .color(color), style: StrokeStyle(lineWidth: width * size.width, lineCap: .round, lineJoin: .round))
            }
            for d in model.state.doodles { stroke(d.points, Color(uiColor: d.color), d.width) }
            if !doodle.isEmpty { stroke(doodle, ink, inkWidth) }
        }
        .frame(width: canvasRect.width, height: canvasRect.height)
        .offset(x: canvasRect.minX, y: canvasRect.minY)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    /// The picture as it now is: while drawing, the picture under its live mask (the rest
    /// faint, to restore from); otherwise the rendered sticker with its outline and shadow.
    @ViewBuilder private func content(canvasRect: CGRect, imageRect: CGRect) -> some View {
        ZStack(alignment: .topLeading) {
            Checkerboard(cell: 12)
                .frame(width: canvasRect.width, height: canvasRect.height)
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .opacity(0.5)
                .offset(x: canvasRect.minX, y: canvasRect.minY)
            if let image = model.image {
                if choosingSubjects, let preview = model.preview {
                    // The others dim; the chosen ones glow softly behind the cut-out.
                    Image(uiImage: image).resizable()
                        .frame(width: imageRect.width, height: imageRect.height)
                        .opacity(0.28)
                        .offset(x: imageRect.minX, y: imageRect.minY)
                    if let a = model.selectionAlpha {
                        SubjectGlow(alpha: a)
                            .frame(width: imageRect.width, height: imageRect.height)
                            .offset(x: imageRect.minX, y: imageRect.minY)
                    }
                    Image(uiImage: preview).resizable()
                        .frame(width: canvasRect.width, height: canvasRect.height)
                        .offset(x: canvasRect.minX, y: canvasRect.minY)
                        .opacity(model.choosing ? 0.6 : 1)
                        .accessibilityHidden(true)
                } else if drawing || model.preview == nil {
                    Image(uiImage: image).resizable()
                        .frame(width: imageRect.width, height: imageRect.height)
                        .opacity(drawing ? 0.22 : 0)
                        .offset(x: imageRect.minX, y: imageRect.minY)
                    Image(uiImage: image).resizable()
                        .frame(width: imageRect.width, height: imageRect.height)
                        .mask {
                            if let m = model.maskImage {
                                Image(uiImage: m).resizable().luminanceToAlpha()
                            } else {
                                Rectangle()
                            }
                        }
                        .offset(x: imageRect.minX, y: imageRect.minY)
                } else if model.animated, !model.loop.isEmpty {
                    LoopPreview(frames: model.loop, delays: model.delays, speed: model.state.speed, boomerang: model.state.boomerang)
                        .frame(width: canvasRect.width, height: canvasRect.height)
                        .offset(x: canvasRect.minX, y: canvasRect.minY)
                        .accessibilityLabel("The sticker, playing")
                } else if let preview = model.preview {
                    Image(uiImage: preview).resizable()
                        .frame(width: canvasRect.width, height: canvasRect.height)
                        .offset(x: canvasRect.minX, y: canvasRect.minY)
                        .accessibilityLabel("The sticker")
                }
                if model.lifting {
                    ScanSweep()
                        .frame(width: imageRect.width, height: imageRect.height)
                        .offset(x: imageRect.minX, y: imageRect.minY)
                }
                if !lassoing.isEmpty {
                    Path { path in
                        path.addLines(lassoing.map { CGPoint(x: imageRect.minX + $0.x * imageRect.width, y: imageRect.minY + $0.y * imageRect.height) })
                    }
                    .stroke(sb.primary, style: StrokeStyle(lineWidth: 2.5 / zoom, lineCap: .round, lineJoin: .round, dash: [6 / zoom, 4 / zoom]))
                }
            } else {
                Shimmer(corner: 16)
                    .frame(width: canvasRect.width, height: canvasRect.height)
                    .offset(x: canvasRect.minX, y: canvasRect.minY)
            }
        }
    }

    /// The text and emoji, each dragged, pinched and turned on its own.
    private func layers(canvasRect: CGRect) -> some View {
        ZStack(alignment: .topLeading) {
            ForEach(model.state.layers) { l in
                OverlayView(layer: l, canvas: canvasRect.size, selected: selected == l.id, moves: !reduce && selected != l.id) { changed in
                    model.setLive { s in if let i = s.layers.firstIndex(where: { $0.id == l.id }) { s.layers[i] = changed } }
                } commit: { before in
                    // One step of undo for the whole gesture.
                    let now = model.state.layers
                    model.setLive { s in if let i = s.layers.firstIndex(where: { $0.id == l.id }) { s.layers[i] = before } }
                    model.edit { $0.layers = now }
                } select: {
                    selected = l.id
                    Haptic.selection()
                    if tool != .text && tool != .emoji { tool = l.emoji ? .emoji : .text }
                } edit: {
                    if l.emoji { choosingEmoji = true } else { editingText = l.id }
                }
                .offset(x: canvasRect.minX, y: canvasRect.minY)
            }
        }
    }

    /// A magnified circle over the finger, so what's under it shows.
    private func loupe(at t: CGPoint, area: CGSize, canvasRect: CGRect, imageRect: CGRect) -> some View {
        let r: CGFloat = 56
        let above = t.y > r * 2 + 40
        let shift: CGFloat = above ? -(r * 2 + 10) : (r * 2 + 10)
        return content(canvasRect: canvasRect, imageRect: imageRect)
            .scaleEffect(zoom)
            .offset(pan)
            .frame(width: area.width, height: area.height, alignment: .topLeading)
            .scaleEffect(2, anchor: UnitPoint(x: t.x / max(area.width, 1), y: t.y / max(area.height, 1)))
            .mask { Circle().frame(width: r * 2, height: r * 2).position(t) }
            .overlay {
                ZStack {
                    Circle().strokeBorder(.white, lineWidth: 2)
                    Circle().stroke(.white.opacity(0.8), lineWidth: 1)
                        .frame(width: tool == .brush ? brush * 2 : 6, height: tool == .brush ? brush * 2 : 6)
                }
                .frame(width: r * 2, height: r * 2)
                .position(t)
            }
            .background { Circle().fill(Color(white: 0.15)).frame(width: r * 2, height: r * 2).position(t) }
            .shadow(color: .black.opacity(0.4), radius: 8, y: 2)
            .offset(y: shift)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }

    /// A tap in smart select: the subject under it is kept or dropped.
    private func pickSubject(at point: CGPoint, area: CGSize, imageRect: CGRect) {
        let center = CGPoint(x: area.width / 2, y: area.height / 2)
        let x = center.x + (point.x - center.x - pan.width) / zoom
        let y = center.y + (point.y - center.y - pan.height) / zoom
        let n = CGPoint(x: (x - imageRect.minX) / imageRect.width, y: (y - imageRect.minY) / imageRect.height)
        guard (0 ... 1).contains(n.x), (0 ... 1).contains(n.y), let i = model.subject(at: n) else { return }
        toggleSubject(i)
    }

    private func toggleSubject(_ i: Int) {
        if let said = model.toggle(i) {
            Haptic.selection()
            UIAccessibility.post(notification: .announcement, argument: said)
        } else {
            // The last subject kept stays: "Whole picture" is the way to keep none cut out.
            Haptic.warning()
            UIAccessibility.post(notification: .announcement, argument: "At least one subject stays selected")
        }
    }

    /// Each subject as its own VoiceOver element, over where it is.
    private func subjectElements(imageRect: CGRect) -> some View {
        ZStack(alignment: .topLeading) {
            ForEach(model.subjectOrder, id: \.self) { i in
                if let b = model.subjectBoxes[i] {
                    Color.clear
                        .frame(width: b.width * imageRect.width, height: b.height * imageRect.height)
                        .offset(x: imageRect.minX + b.minX * imageRect.width, y: imageRect.minY + b.minY * imageRect.height)
                        .accessibilityElement()
                        .accessibilityLabel(model.describe(i))
                        .accessibilityAddTraits(.isButton)
                        .accessibilityHint("Double-tap to keep or drop it")
                        .accessibilityAction { toggleSubject(i) }
                        .allowsHitTesting(false)
                }
            }
        }
        .scaleEffect(zoom)
        .offset(pan)
    }

    /// A one-finger stroke on the stage: the brush, or the lasso.
    private func handle(_ phase: TouchCanvas.Phase, _ point: CGPoint, area: CGSize, canvasRect: CGRect, imageRect: CGRect) {
        let center = CGPoint(x: area.width / 2, y: area.height / 2)
        // Back through the zoom and pan, into the picture.
        let x = center.x + (point.x - center.x - pan.width) / zoom
        let y = center.y + (point.y - center.y - pan.height) / zoom
        let nx = (x - imageRect.minX) / imageRect.width
        let ny = (y - imageRect.minY) / imageRect.height
        let px = model.pixelSize
        let pixel = CGPoint(x: nx * px.width, y: ny * px.height)
        switch phase {
        case .began: touch = point
        case .moved: touch = point
        case .ended: touch = nil
        }
        if tool == .draw {
            touch = nil
            let c = CGPoint(x: (x - canvasRect.minX) / canvasRect.width, y: (y - canvasRect.minY) / canvasRect.height)
            switch phase {
            case .began: doodle = [c]
            case .moved: doodle.append(c)
            case .ended:
                let line = Doodle(points: doodle, color: UIColor(ink), width: inkWidth)
                doodle = []
                if !line.points.isEmpty { model.edit { $0.doodles.append(line) } }
                Haptic.selection()
            }
        } else if tool == .brush {
            let radius = brush / zoom / imageRect.width * px.width
            switch phase {
            case .began: model.beginStroke(at: pixel, radius: radius, erase: erase, allFrames: allFrames)
            case .moved: model.extendStroke(to: pixel)
            case .ended: model.endStroke(); Haptic.selection()
            }
        } else {
            switch phase {
            case .began: lassoing = [CGPoint(x: nx, y: ny)]
            case .moved: lassoing.append(CGPoint(x: nx, y: ny))
            case .ended:
                let pts = lassoing
                lassoing = []
                if pts.count > 8 {
                    model.edit { $0.crop = .lasso(pts); $0.useCutout = false }
                    lassoMode = false
                    Haptic.success()
                }
            }
        }
    }
}

/// The chosen subjects' soft edge, breathing slowly (still under Reduce Motion).
private struct SubjectGlow: View {
    let alpha: UIImage
    @State private var bright = false
    @Environment(\.accessibilityReduceMotion) private var reduce

    var body: some View {
        Image(uiImage: alpha).resizable()
            .renderingMode(.template)
            .foregroundStyle(.white)
            .blur(radius: 9)
            .opacity(reduce ? 0.7 : bright ? 0.95 : 0.4)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            .onAppear {
                guard !reduce else { return }
                withAnimation(.easeInOut(duration: 1.2).repeatForever(autoreverses: true)) { bright = true }
            }
    }
}

/// The sweep that plays over the picture while its subject is found: a band of light passing
/// down, again and again (a still tint under Reduce Motion).
private struct ScanSweep: View {
    @State private var y: CGFloat = -0.3
    @Environment(\.accessibilityReduceMotion) private var reduce
    @Environment(\.sb) private var sb

    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .top) {
                Color.black.opacity(0.25)
                if !reduce {
                    LinearGradient(colors: [.clear, sb.primary.opacity(0.55), .white.opacity(0.7), sb.primary.opacity(0.55), .clear], startPoint: .top, endPoint: .bottom)
                        .frame(height: g.size.height * 0.28)
                        .offset(y: y * g.size.height)
                        .blendMode(.screen)
                }
            }
        }
        .onAppear {
            guard !reduce else { return }
            withAnimation(.easeInOut(duration: 1.3).repeatForever(autoreverses: true)) { y = 1.0 }
        }
        .allowsHitTesting(false)
        .accessibilityLabel("Finding the subject")
    }
}

/// One text or emoji on the stage.
private struct OverlayView: View {
    let layer: Overlay
    let canvas: CGSize
    let selected: Bool
    /// Whether its motion plays (not while it's chosen to edit, nor under Reduce Motion).
    var moves = false
    let change: (Overlay) -> Void
    let commit: (Overlay) -> Void
    let select: () -> Void
    let edit: () -> Void
    @State private var before: Overlay?
    @Environment(\.sb) private var sb

    var body: some View {
        let size = layer.base * canvas.width
        animated(size)
            .padding(8)
            .overlay {
                if selected {
                    RoundedRectangle(cornerRadius: 8).strokeBorder(.white.opacity(0.9), style: StrokeStyle(lineWidth: 1.5, dash: [5, 4]))
                }
            }
            .scaleEffect(layer.scale)
            .rotationEffect(.radians(layer.rotation))
            .position(x: layer.center.x * canvas.width, y: layer.center.y * canvas.height)
            .gesture(
                DragGesture(minimumDistance: 2)
                    .onChanged { v in
                        let start = before ?? layer
                        if before == nil { before = layer; select() }
                        var l = layer
                        l.center = CGPoint(x: start.center.x + v.translation.width / canvas.width, y: start.center.y + v.translation.height / canvas.height)
                        change(l)
                    }
                    .onEnded { _ in finish() }
                    .simultaneously(with: MagnifyGesture()
                        .onChanged { v in
                            let start = before ?? layer
                            if before == nil { before = layer }
                            var l = layer
                            l.scale = min(6, max(0.25, start.scale * v.magnification))
                            change(l)
                        }
                        .onEnded { _ in finish() })
                    .simultaneously(with: RotateGesture()
                        .onChanged { v in
                            let start = before ?? layer
                            if before == nil { before = layer }
                            var l = layer
                            l.rotation = start.rotation + v.rotation.radians
                            change(l)
                        }
                        .onEnded { _ in finish() })
            )
            .onTapGesture(count: 2) { edit() }
            .onTapGesture { select() }
            .accessibilityElement()
            .accessibilityLabel(layer.emoji ? "Emoji \(layer.text)" : "Text: \(layer.text)")
            .accessibilityHint("Double-tap to change it")
            .accessibilityAction(named: "Edit") { edit() }
    }

    /// The text, moving as it will in the sticker.
    private func animated(_ size: CGFloat) -> some View {
        TimelineView(.animation(paused: !moves || layer.motion == .none)) { t in
            posed(size, at: t.date)
        }
    }

    private func posed(_ size: CGFloat, at date: Date) -> some View {
        let p: Double = date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 2) / 2
        let pose = moves ? layer.motion.pose(p) : TextMotion.none.pose(0)
        let dy: CGFloat = pose.dy * canvas.height
        return label(size)
            .scaleEffect(pose.scale)
            .rotationEffect(.radians(pose.turn))
            .opacity(Double(pose.alpha))
            .offset(y: dy)
    }

    @ViewBuilder private func label(_ size: CGFloat) -> some View {
        if layer.emoji {
            Text(layer.text).font(.system(size: size))
        } else {
            // Drawn by the same code as the sticker itself, so the preview is exact.
            let m = size * TextArt.margin
            Image(uiImage: TextArt.image(layer, size: size)).padding(-m)
        }
    }

    private func finish() {
        guard let b = before else { return }
        before = nil
        commit(b)
    }
}

/// Writing a text layer: the normal keyboard (emoji can be typed too), a few fonts, a style
/// (simple, outline, shadow, label) and colours from quick swatches or the full picker.
private struct TextLayerEditor: View {
    @State var layer: Overlay
    let done: (Overlay) -> Void
    @FocusState private var focused: Bool
    @Environment(\.sb) private var sb

    var body: some View {
        ZStack {
            Color.black.opacity(0.9).ignoresSafeArea().onTapGesture { done(layer) }
            VStack(spacing: 14) {
                HStack {
                    Spacer()
                    Button("Done") { done(layer) }.buttonStyle(.sb(.primary, .small, fill: false))
                }
                .padding(.horizontal, 16)
                Spacer()
                TextField("Text", text: $layer.text, axis: .vertical)
                    .font(Font(layer.font.ui(34)))
                    .foregroundStyle(Color(layer.ink))
                    .multilineTextAlignment(.center)
                    .lineLimit(1 ... 3)
                    .focused($focused)
                    .modifier(FieldStyle(layer: layer))
                    .onChange(of: layer.text) { _, t in if t.count > 60 { layer.text = String(t.prefix(60)) } }
                    .padding(.horizontal, 24)
                Spacer()
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(MakerFont.allCases) { f in
                            Button { layer.font = f; Haptic.selection() } label: {
                                Text(f.name).font(Font(f.ui(15)))
                                    .padding(.horizontal, 14).frame(height: 34)
                                    .foregroundStyle(layer.font == f ? sb.onPrimary : .white)
                                    .background(layer.font == f ? sb.primary : Color.white.opacity(0.14), in: Capsule())
                            }
                            .buttonStyle(PressDim())
                            .accessibilityAddTraits(layer.font == f ? .isSelected : [])
                        }
                    }
                    .padding(.horizontal, 16)
                }
                Picker("Style", selection: Binding(get: { layer.style }, set: { st in
                    Haptic.selection()
                    withAnimation(.snappy) { layer.style = st }
                })) {
                    ForEach(TextStyle.allCases) { Text($0.title).tag($0) }
                }
                .pickerStyle(.segmented)
                .padding(.horizontal, 16)
                if layer.style == .outline {
                    ColorRow(title: "Outline colour", selection: layer.outlineColor, automatic: layer.color.contrastInk) { layer.outlineColor = $0 }
                    HStack(spacing: 12) {
                        Text("Thin").sbFont(.small).foregroundStyle(.white.opacity(0.65))
                        Slider(value: $layer.outlineWidth, in: 8 ... 40) { editing in if !editing { Haptic.selection() } }
                            .tint(sb.primary)
                            .accessibilityLabel("Outline thickness")
                            .accessibilityValue(layer.outlineWidth < 16 ? "Thin" : layer.outlineWidth < 30 ? "Medium" : "Bold")
                        Text("Bold").sbFont(.small).foregroundStyle(.white.opacity(0.65))
                    }
                    .padding(.horizontal, 16)
                    .transition(.opacity)
                }
                if layer.style == .label {
                    ColorRow(title: "Label colour", selection: layer.labelColor) { c in if let c { layer.background = c } }
                } else {
                    ColorRow(title: "Text colour", selection: layer.color) { c in if let c { layer.color = c } }
                }
            }
            .padding(.top, 8)
            .padding(.bottom, 8)
        }
        .onAppear { focused = true }
    }
}

/// The text field dressed like the text on the sticker: its outline, shadow or label.
private struct FieldStyle: ViewModifier {
    let layer: Overlay

    func body(content: Content) -> some View {
        switch layer.style {
        case .simple:
            content
        case .outline:
            let ink = Color(layer.outlineInk)
            let o = 34 * layer.outlineWidth / 100 / 2
            content.shadow(color: ink, radius: 0, x: o, y: 0).shadow(color: ink, radius: 0, x: -o, y: 0)
                .shadow(color: ink, radius: 0, x: 0, y: o).shadow(color: ink, radius: 0, x: 0, y: -o)
        case .shadow:
            content.shadow(color: .black.opacity(0.55), radius: 34 * 0.12, x: 0, y: 34 * 0.06)
        case .label:
            content.padding(.horizontal, 12).padding(.vertical, 4)
                .background(Color(layer.labelColor), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        }
    }
}

/// Picking an emoji to place: the ones used lately, then the system's emoji keyboard.
private struct EmojiOverlayPicker: View {
    let pick: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Add emoji").sbFont(.title, .semibold).padding(.top, 20)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(StickerEmojiHistory.suggestions(), id: \.self) { e in
                        Button { pick(e); dismiss() } label: {
                            Text(e).font(.system(size: 28)).frame(width: 48, height: 48)
                                .background(sb.muted, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                        }
                        .buttonStyle(PressDim())
                        .accessibilityLabel(e)
                    }
                }
            }
            EmojiField { e in pick(e); dismiss() }
                .frame(height: 44)
                .padding(.horizontal, 12)
                .background(sb.secondary, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        }
        .padding(.horizontal, 16)
        .frame(maxHeight: .infinity, alignment: .top)
    }
}

/// UIKit's touches for the stage: one finger draws (brush or lasso); two fingers pinch to zoom
/// and move the picture.
struct TouchCanvas: UIViewRepresentable {
    enum Phase { case began, moved, ended }
    let draw: (Phase, CGPoint) -> Void
    let pinch: (CGFloat) -> Void
    let pan: (CGSize) -> Void
    let twoFingers: () -> Void

    func makeUIView(context: Context) -> UIView {
        let v = UIView()
        v.backgroundColor = .clear
        let c = context.coordinator
        let one = UIPanGestureRecognizer(target: c, action: #selector(Coordinator.one(_:)))
        one.maximumNumberOfTouches = 1
        let two = UIPanGestureRecognizer(target: c, action: #selector(Coordinator.two(_:)))
        two.minimumNumberOfTouches = 2
        let zoom = UIPinchGestureRecognizer(target: c, action: #selector(Coordinator.zoom(_:)))
        let tap = UILongPressGestureRecognizer(target: c, action: #selector(Coordinator.press(_:)))
        tap.minimumPressDuration = 0
        tap.numberOfTouchesRequired = 1
        two.delegate = c
        zoom.delegate = c
        tap.delegate = c
        one.delegate = c
        [one, two, zoom, tap].forEach(v.addGestureRecognizer)
        return v
    }

    func updateUIView(_ view: UIView, context: Context) { context.coordinator.parent = self }
    func makeCoordinator() -> Coordinator { Coordinator(parent: self) }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var parent: TouchCanvas
        private var drawing = false
        init(parent: TouchCanvas) { self.parent = parent }

        /// A touch starts drawing at once (no wait for the pan to be recognised).
        @objc func press(_ g: UILongPressGestureRecognizer) {
            let p = g.location(in: g.view)
            switch g.state {
            case .began:
                drawing = true
                parent.draw(.began, p)
            case .changed: if drawing { parent.draw(.moved, p) }
            case .ended, .cancelled, .failed:
                if drawing { drawing = false; parent.draw(.ended, p) }
            default: break
            }
        }

        @objc func one(_ g: UIPanGestureRecognizer) {}

        @objc func two(_ g: UIPanGestureRecognizer) {
            if g.state == .began, drawing { drawing = false; parent.twoFingers() }
            let t = g.translation(in: g.view)
            parent.pan(CGSize(width: t.x, height: t.y))
            g.setTranslation(.zero, in: g.view)
        }

        @objc func zoom(_ g: UIPinchGestureRecognizer) {
            if g.state == .began, drawing { drawing = false; parent.twoFingers() }
            parent.pinch(g.scale)
            g.scale = 1
        }

        func gestureRecognizer(_ g: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool { true }
    }
}

// MARK: - Finish

/// The sticker as it will be (the exact picture the core made, playing as it will), its emoji
/// and description (a caption for its sound when it has one), then Send or Add to a pack.
private struct MakerFinish: View {
    let target: MakerTarget
    let made: MadeSticker
    let art: Artwork
    let sound: StickerSound?
    let back: () -> Void
    let done: (Bool) -> Void
    @State private var emoji: [String] = []
    @State private var description = ""
    @State private var choosingPack = false
    @State private var working = false
    @State private var problem: String?
    @State private var replay = 0
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb

    private var draft: DraftPack? { target.draft.flatMap { id in model.shelf.drafts.first { $0.id == id } } }
    private var trimmed: String { description.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        NavigationStack {
            SBPage {
                ZStack {
                    Checkerboard(cell: 10).clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous)).opacity(0.6)
                    StickerArtView(key: nil, emoji: "", ready: art, sound: sound != nil, replay: replay).padding(12)
                        .popIn(true)
                }
                .frame(width: 200, height: 200)
                .frame(maxWidth: .infinity)
                .padding(.top, 12)
                .contentShape(Rectangle())
                .onTapGesture {
                    replay &+= 1
                    if let sound { StickerSoundPlayer.shared.play(sound.m4a) }
                }
                .accessibilityElement()
                .accessibilityLabel(trimmed.isEmpty ? "Your sticker" : trimmed)
                .accessibilityHint(sound != nil ? "Plays it with its sound" : art.animated != nil ? "Plays it again" : "")
                .accessibilityAddTraits(.isButton)
                StickerDetailsFields(emoji: $emoji, description: $description, descriptionTitle: sound != nil ? "Sound caption" : nil)
                if let problem {
                    Banner(tone: .danger, icon: .alert, text: problem).padding(.horizontal, 16).padding(.top, 12)
                }
                VStack(spacing: 8) {
                    if let draft {
                        Button { Task { await add(to: draft) } } label: { busyLabel("Add to \(draft.title.isEmpty ? "pack" : draft.title)") }
                            .buttonStyle(.sb(.primary))
                    } else {
                        if target.chat != nil {
                            Button { Task { await send() } } label: { busyLabel("Send") }
                                .buttonStyle(.sb(.primary))
                        }
                        Button { choosingPack = true } label: { Text("Add to a pack…") }
                            .buttonStyle(.sb(target.chat != nil ? .secondary : .primary))
                    }
                    if emoji.isEmpty {
                        Text("Choose at least one emoji first.").sbFont(.small).foregroundStyle(sb.mutedFg)
                    }
                }
                .disabled(emoji.isEmpty || working)
                .padding(16)
            }
            .navigationTitle("Your sticker")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button { back() } label: { Label("Sound", image: Icon.back.rawValue) }
                }
            }
        }
        .sheet(isPresented: $choosingPack) {
            AddToPackSheet(source: .made(made.webp, sound: sound?.m4a, emoji: emoji, description: trimmed)) { _ in
                Task {
                    try? await Task.sleep(for: .milliseconds(300))
                    done(false)
                }
            }
        }
        .onAppear { if emoji.isEmpty, let first = StickerEmojiHistory.recent.first { emoji = [first] } }
    }

    private func busyLabel(_ title: String) -> some View {
        HStack(spacing: 8) {
            if working { ProgressView().tint(sb.onPrimary) }
            Text(title)
        }
    }

    private func send() async {
        guard let chat = target.chat, !emoji.isEmpty else { return }
        working = true
        defer { working = false }
        let text = trimmed, webp = made.webp, m4a = sound?.m4a, emo = emoji.joined()
        guard await model.run({ _ = try await $0.sendMadeSticker(chat: chat, webp: webp, description: text, emoji: emo, sound: m4a) }) else { return }
        StickerEmojiHistory.used(emoji)
        Haptic.light()
        done(true)
    }

    private func add(to d: DraftPack) async {
        working = true
        defer { working = false }
        guard let core = model.core else { return }
        do {
            _ = try await core.addMadeToDraft(draft: d.id, webp: made.webp, sound: sound?.m4a, emoji: emoji, description: trimmed)
            StickerEmojiHistory.used(emoji)
            Haptic.success()
            toast("Added to \(d.title.isEmpty ? "your pack" : d.title)")
            done(false)
        } catch {
            problem = explain(error)
        }
    }
}

/// A clip's frames playing round and round at the chosen speed, forth and back for a boomerang
/// (frame 1, still, under Reduce Motion).
private struct LoopPreview: View {
    let frames: [UIImage]
    let delays: [Int]
    let speed: UInt32
    let boomerang: Bool
    @Environment(\.accessibilityReduceMotion) private var reduce

    var body: some View {
        TimelineView(.animation(paused: reduce)) { t in
            Image(uiImage: frames[reduce ? 0 : index(at: t.date)]).resizable()
        }
    }

    private func index(at date: Date) -> Int {
        let count = frames.count
        guard count > 1 else { return 0 }
        let scale = 100 / Double(max(speed, 25))
        let times = (0 ..< count).map { Double(delays.indices.contains($0) ? max(delays[$0], 20) : 66) * scale / 1000 }
        let order = boomerang ? Array(0 ..< count) + Array((1 ..< count - 1).reversed()) : Array(0 ..< count)
        let total = order.reduce(0) { $0 + times[$1] }
        var t = date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: max(total, 0.01))
        for i in order {
            if t < times[i] { return i }
            t -= times[i]
        }
        return 0
    }
}
