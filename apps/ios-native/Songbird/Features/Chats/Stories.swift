import SwiftUI
import SongbirdCore
import PhotosUI
import AVKit
import UniformTypeIdentifiers

private let colors: [Color] = [.indigo, .purple, .pink, .red, .orange, .brown, .green, .teal, .cyan, .blue, .gray, .black]
private let styles: [Font.Design] = [.rounded, .serif, .monospaced, .default]

private func canvas(_ index: Int) -> LinearGradient {
    let c = colors[index % colors.count]
    return LinearGradient(colors: [c, .black.opacity(0.92)], startPoint: .topLeading, endPoint: .bottomTrailing)
}

private let inks: [Color] = [.white, .black, .yellow, .pink, .mint, .cyan]
private let storyAlignments: [TextAlignment] = [.center, .leading, .trailing]
private let preferenceChanged = Notification.Name("songbird.stories.preferenceChanged")

struct StoryPreference: View {
    @State private var enabled: Bool?
    @State private var confirming = false
    @State private var busy = false
    var body: some View {
        VStack(alignment: .leading) {
            Toggle("Stories on this device", isOn: Binding(get: { enabled == true }, set: {
                if $0 { update(true) } else { confirming = true }
            })).disabled(enabled == nil || busy)
            Text("Shared with people you choose. Turning this off clears your feed here.").font(.footnote).foregroundStyle(.secondary)
        }.padding()
        .task { enabled = try? await AppModel.shared.core?.storiesEnabled() }
        .confirmationDialog("Clear Stories on this device?", isPresented: $confirming) {
            Button("Clear and turn off", role: .destructive) { update(false) }
        }
    }

    private func update(_ value: Bool) {
        busy = true
        Task {
            if await AppModel.shared.run({ try await $0.setStoriesEnabled(enabled: value) }) {
                enabled = value
                NotificationCenter.default.post(name: preferenceChanged, object: nil)
            }
            busy = false
        }
    }
}

struct StoryRail: View {
    @State private var model = AppModel.shared
    @State private var enabled = false
    @State private var frames = [StoryFrame]()
    @State private var creating = false
    @State private var refreshID = UUID()
    @State private var watching: ChatEntry?
    @State private var playlist: [StoryFrame] = []
    @Environment(\.scenePhase) private var phase

    var body: some View {
        Group {
            if enabled {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 10) {
                        Button { creating = true } label: {
                            VStack {
                                Image(systemName: "plus").font(.title2.bold()).frame(width: 56, height: 56)
                                    .background(.tint.opacity(0.12), in: Circle()).padding(4)
                                Text("Add story").font(.caption)
                            }
                        }
                        ForEach(model.chats.filter { c in
                            !c.locked && !c.blocked && !c.request && frames.contains { $0.author == c.id }
                        }, id: \.id) { c in
                            Button {
                                playlist = frames.filter { $0.author == c.id && $0.expiresMs > Times.nowMs }
                                watching = c
                            } label: {
                                VStack {
                                    PresenceAvatar(name: c.displayTitle, id: c.id, size: 56, photo: c.avatarPhoto, online: false, group: false)
                                        .padding(4).overlay(Circle().stroke(AngularGradient(colors: [.purple,.pink,.orange,.purple], center: .center),lineWidth: 3))
                                    Text(c.displayTitle).font(.caption).lineLimit(1).frame(width: 76)
                                }
                            }
                        }
                    }.padding(.horizontal, 18).padding(.vertical, 8)
                }.buttonStyle(.plain)
            } else { Color.clear.frame(height: 0) }
        }
        .onReceive(NotificationCenter.default.publisher(for: preferenceChanged)) { _ in
            enabled = false; watching = nil; playlist = []; creating = false; frames = []; refreshID = UUID()
        }
        .onChange(of: phase) { _,_ in refreshID = UUID() }
        .task(id: refreshID) {
            guard phase == .active else { return }
            while !Task.isCancelled {
                enabled = (try? await model.core?.storiesEnabled()) == true
                guard enabled else { frames = []; watching = nil; return }
                frames = (try? await model.core?.stories()) ?? []
                try? await Task.sleep(for: .seconds(10))
            }
        }
        .fullScreenCover(isPresented: $creating) { StoryStudio() }
        .fullScreenCover(isPresented: Binding(get: { watching != nil }, set: { if !$0 { watching = nil; playlist = [] } })) {
            if let c = watching { StoryViewer(title: c.displayTitle, frames: playlist) }
        }
    }
}

private struct StoryDisplay: View {
    let mime: String
    let bytes: Data
    @State private var still: UIImage?
    @State private var player: AVPlayer?
    @State private var path: URL?
    @State private var failed = false
    @Environment(\.scenePhase) private var phase
    var body: some View {
        Group {
            if let image = still {
                Image(uiImage: image).resizable().scaledToFit()
            } else if let player {
                VStack {
                    if mime.hasPrefix("audio/") { Image(systemName: "waveform").font(.system(size: 64)) }
                    VideoPlayer(player: player).frame(maxHeight: mime.hasPrefix("audio/") ? 140 : .infinity)
                }
            } else if failed { Text("Media unavailable") }
        }
        .task(id: bytes) {
            clear()
            failed = false
            if mime == "image/jpeg" {
                still = storyImage(bytes)
                failed = still == nil
            } else if !bytes.isEmpty {
                let ext = mime == "video/mp4" ? "mp4" : mime == "audio/mpeg" ? "mp3" : "m4a"
                let url = FileManager.default.temporaryDirectory.appendingPathComponent("story-\(UUID().uuidString).\(ext)")
                do {
                    try bytes.write(to: url, options: [.atomic, .completeFileProtection])
                    path = url
                    player = AVPlayer(url: url)
                } catch { failed = true }
            }
        }
        .onChange(of: phase) { _, value in if value != .active { player?.pause() } }
        .onDisappear { clear() }
    }

    private func clear() {
        player?.pause()
        player = nil
        still = nil
        if let path { try? FileManager.default.removeItem(at: path) }
        path = nil
    }
}

private func storyImage(_ bytes: Data) -> UIImage? {
    guard let source = CGImageSourceCreateWithData(bytes as CFData, nil),
          let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 1600
          ] as CFDictionary) else { return nil }
    return UIImage(cgImage: image)
}

private struct StoryViewer: View {
    let title: String
    let frames: [StoryFrame]
    @GestureState private var holding = false
    @State private var pressStart: Date?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @Environment(\.accessibilityReduceMotion) private var reduce
    @State private var index = 0
    @State private var elapsed = 0
    @State private var paused = false
    @State private var media = Data()
    @State private var failed = false

    var body: some View {
        if frames.indices.contains(index) {
            let frame = frames[index]
            VStack {
                HStack(spacing: 4) {
                    ForEach(frames.indices, id: \.self) { i in
                        ProgressView(value: i < index ? 1 : i == index ? Double(elapsed)/80 : 0).tint(.white)
                    }
                }
                HStack {
                    Text(title).bold().lineLimit(1)
                    Spacer()
                    if frame.mime.isEmpty || frame.mime == "image/jpeg" {
                        Button(paused ? "Resume" : "Pause") { paused.toggle() }
                    }
                    Button("Done") { dismiss() }
                }.frame(minHeight: 44)
                GeometryReader { area in
                    let still = frame.mime.isEmpty || frame.mime == "image/jpeg"
                    VStack {
                        if failed { Text("Story unavailable") }
                        else if !frame.mime.isEmpty {
                            if media.isEmpty { ProgressView() }
                            else { StoryDisplay(mime: frame.mime, bytes: media).id(frame.id) }
                        }
                        if !frame.text.isEmpty {
                            Text(frame.text).font(.system(size: frame.mime.isEmpty ? 36 : 22, weight: .bold, design: styles[Int(frame.font)]))
                                .minimumScaleFactor(0.32).multilineTextAlignment(.center).shadow(radius: 3)
                        }
                    }
                    .frame(width: area.size.width, height: area.size.height)
                    .contentShape(Rectangle())
                    .simultaneousGesture(DragGesture(minimumDistance: 0)
                        .updating($holding) { _, state, _ in state = true }
                        .onEnded { v in
                            let delta = v.translation
                            if delta.height > 90 && delta.height > abs(delta.width) { dismiss() }
                            else if abs(delta.width) > 48 { move(delta.width < 0 ? 1 : -1) }
                            else if still && abs(delta.width) < 12 && abs(delta.height) < 12 &&
                                        v.time.timeIntervalSince(pressStart ?? .distantPast) < 0.3 {
                                move(v.startLocation.x < area.size.width * 0.33 ? -1 : 1)
                            }
                            pressStart = nil
                        }
                        .onChanged { v in if pressStart == nil { pressStart = v.time } })
                    .onChange(of: holding) { _, down in if !down { pressStart = nil } }
                }
                HStack {
                    Button("Previous") { move(-1) }.disabled(index == 0)
                    Spacer()
                    Text("24h · Private").font(.caption)
                    Spacer()
                    Button(index + 1 == frames.count ? "Close" : "Next") { move(1) }
                }.frame(minHeight: 48)
            }.padding().foregroundStyle(.white)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(canvas(Int(frame.palette)).ignoresSafeArea())
            .animation(reduce ? nil : .easeOut(duration: 0.16), value: frame.palette)
            .task(id: index) {
                if !frame.mime.isEmpty {
                    let result = try? await AppModel.shared.core?.storyMedia(author: frame.author, id: frame.id)
                    guard !Task.isCancelled else { return }
                    media = result ?? Data()
                    failed = media.isEmpty
                }
            }
            .task(id: frame.id) {
                while !Task.isCancelled {
                    guard frame.expiresMs > Times.nowMs, AppModel.shared.chats.contains(where: {
                        $0.id == frame.author && !$0.locked && !$0.blocked && !$0.request
                    }) else { dismiss(); return }
                    do { try await Task.sleep(for: .milliseconds(100)) } catch { return }
                    if !holding && !paused && !reduce && !UIAccessibility.isVoiceOverRunning && phase == .active &&
                        (frame.mime.isEmpty || (frame.mime == "image/jpeg" && !media.isEmpty)) {
                        elapsed += 1
                        if elapsed >= 80 { move(1); return }
                    }
                }
            }
        } else { Color.black.onAppear { dismiss() } }
    }

    private func move(_ step: Int) {
        guard index + step >= 0 else { return }
        guard frames.indices.contains(index + step) else { dismiss(); return }
        media = Data(); failed = false; elapsed = 0; index += step
    }
}

private struct StoryLayer: Identifiable {
    var id = UUID()
    var text = ""
    var sticker: UIImage?
    var font = 0
    var highlight = false
    var ink = 0
    var alignment = 0
    var x = 0.5
    var y = 0.5
    var zoom = 1.0
    var angle = Angle.zero
}

private struct StoryCanvas: View {
    let palette: Int
    let image: UIImage?
    let layers: [StoryLayer]
    let select: (StoryLayer) -> Void
    let change: (StoryLayer) -> Void

    var body: some View {
        GeometryReader { geo in
            let size = geo.size
            ZStack {
                canvas(palette)
                if let image { Image(uiImage: image).resizable().scaledToFit() }
                ForEach(layers) { item in
                    MovableLayer(item: item, size: size, select: select, change: change)
                }
            }.frame(width: size.width, height: size.height).clipped()
        }
    }
}

// Position against the rotated bounds, including when a word is added near
// an edge. Both the interactive canvas and ImageRenderer use the same layout.
private struct StoryPlacement: Layout {
    let point: CGPoint
    let scale: CGFloat
    let angle: Angle

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        proposal.replacingUnspecifiedDimensions()
    }
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let fit = ProposedViewSize(width: bounds.width * 0.9, height: bounds.height)
        let c = abs(cos(angle.radians)), s = abs(sin(angle.radians))
        for child in subviews {
            let size = child.sizeThatFits(fit)
            let x = min(bounds.width / 2, (size.width * c + size.height * s) * scale / 2 + 2)
            let y = min(bounds.height / 2, (size.height * c + size.width * s) * scale / 2 + 2)
            child.place(at: CGPoint(x: bounds.minX + max(x, min(point.x, bounds.width - x)),
                                    y: bounds.minY + max(y, min(point.y, bounds.height - y))),
                        anchor: .center, proposal: fit)
        }
    }
}

private struct MovableLayer: View {
    let item: StoryLayer
    let size: CGSize
    let select: (StoryLayer) -> Void
    let change: (StoryLayer) -> Void
    private struct Transform {
        var offset = CGSize.zero
        var scale: CGFloat = 1
        var rotation = Angle.zero
    }
    @GestureState private var transform = Transform()

    // Commit one combined value. Independent end callbacks can overwrite
    // the other finger's scale or angle with the layer from gesture start.
    private var manipulate: some Gesture {
        DragGesture(coordinateSpace: .global)
            .simultaneously(with: MagnifyGesture().simultaneously(with: RotateGesture()))
            .updating($transform) { value, state, _ in
                if let drag = value.first { state.offset = drag.translation }
                if let pinch = value.second?.first { state.scale = pinch.magnification }
                if let twist = value.second?.second { state.rotation = twist.rotation }
            }
            .onEnded { value in
                var next = item
                if let drag = value.first {
                    next.x = bound(item.x + drag.translation.width / max(1,size.width))
                    next.y = bound(item.y + drag.translation.height / max(1,size.height))
                }
                if let pinch = value.second?.first { next.zoom = zoom(item.zoom * pinch.magnification) }
                if let twist = value.second?.second { next.angle += twist.rotation }
                change(next)
            }
    }

    private func bound(_ value: Double) -> Double { max(0.06, min(0.94, value)) }
    private func zoom(_ factor: Double) -> Double { max(0.4, min(2.8, factor)) }
    var body: some View {
        let scale = zoom(item.zoom * transform.scale)
        let rotation = item.angle + transform.rotation
        let point = CGPoint(x: item.x * size.width + transform.offset.width,
                            y: item.y * size.height + transform.offset.height)
        StoryPlacement(point: point, scale: scale, angle: rotation) {
        Group {
            if let sticker = item.sticker {
                Image(uiImage: sticker).resizable().scaledToFit().frame(width: size.width * 0.33)
            } else {
                Text(item.text).font(.system(size: size.width * 0.083, weight: .bold, design: styles[item.font]))
                    .foregroundStyle(item.highlight && item.ink == 0 ? Color.black : inks[item.ink])
                    .multilineTextAlignment(storyAlignments[item.alignment]).padding(size.width * 0.018)
                    .background(item.highlight ? (item.ink < 2 ? Color.white : Color.black) : .clear, in: RoundedRectangle(cornerRadius: size.width * 0.028))
                    .shadow(color: .black.opacity(0.5),radius: size.width * 0.01)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .scaleEffect(scale).rotationEffect(rotation)
        .onTapGesture { select(item) }
        .gesture(manipulate)
        .accessibilityLabel(item.sticker == nil ? item.text : "Sticker")
        }
    }
}

private struct StoryPackSheet: View {
    let add: (UIImage) -> Void
    @State private var packs = [PackInfo]()
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        NavigationStack {
            ScrollView {
                if packs.isEmpty { Text("Add a sticker pack to get started.").padding() }
                ForEach(packs, id: \.id) { pack in
                    Text(pack.title).font(.headline)
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 72))]) {
                        ForEach(pack.items, id: \.object) { item in
                            let key = ArtKey.pack(pack.id,item.object)
                            Button {
                                Task {
                                    if let art = await StickerArt.shared.artwork(key) {
                                        add(art.still); dismiss()
                                    } else { toast("Sticker unavailable") }
                                }
                            } label: { StickerArtView(key:key,emoji:item.emoji).frame(width:68,height:68) }
                        }
                    }.padding()
                }
            }.navigationTitle("Stickers").toolbar { Button("Done") { dismiss() } }
        }.task { packs = ((try? await AppModel.shared.core?.packs()) ?? []).filter { $0.kind != .scene && $0.kind != .sounds } }
    }
}

private struct StoryStudio: View {
    @State private var model = AppModel.shared
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @State private var text = ""
    @State private var layers = [StoryLayer]()
    @State private var selected: UUID?
    @State private var editing: UUID?
    @State private var draft = ""
    @State private var removed: StoryLayer?
    @State private var visible = false
    @State private var preview: UIImage?
    @Environment(\.accessibilityReduceMotion) private var reduced
    @State private var stickerSheet = false
    @State private var background: UIImage?
    private var still: Bool { mime.isEmpty || mime == "image/jpeg" }
    @State private var palette = 0
    @State private var font = 0
    @State private var recipients = Set<Data>()
    @State private var friends = Set<Data>()
    @State private var audience = false
    @State private var filter = ""
    @State private var selectedOnly = false
    @State private var busy = false
    @State private var confirm = false
    @State private var discard = false
    @State private var camera = false
    @State private var music = false
    @State private var recorder = VoiceRecorder()
    @State private var picks: [PhotosPickerItem] = []
    @State private var bytes = Data()
    @State private var mime = ""
    @State private var problem = ""
    @FocusState private var typing: Bool
    private var contacts: [ChatEntry] {
        model.chats.filter { !$0.isGroup && !$0.locked && !$0.request && !$0.blocked && $0.kind == .direct }
    }
    private var ready: Bool {
        !busy && !recorder.recording && text.utf8.count <= 1024 &&
        (!layers.isEmpty || !bytes.isEmpty || !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
    }

    var body: some View {
        VStack(spacing: 12) {
            HStack {
                Button { if typing { typing = false } else if !layers.isEmpty || ready || !text.isEmpty || recorder.recording { discard = true } else { dismiss() } } label: {
                    Image(systemName: typing ? "checkmark" : "xmark")
                }.accessibilityLabel(typing ? "Done typing" : "Close")
                Spacer()
                if still && ready && (!layers.isEmpty || background != nil) {
                    Button { if let data = renderedStill() { preview = UIImage(data: data) } } label: {
                        Label("Preview", systemImage: "eye")
                    }.accessibilityLabel("Preview story")
                } else { Text("Private story").font(.headline) }
                Spacer()
                Button("Aa") { font = (font + 1) % styles.count }.accessibilityLabel("Change typeface")
            }.buttonStyle(.bordered).buttonBorderShape(.capsule)
            if recorder.recording { recordingControls } else if still && (!layers.isEmpty || background != nil) {
                design.aspectRatio(9.0/16.0,contentMode:.fit)
                    .clipShape(RoundedRectangle(cornerRadius: 16))
                    .overlay(RoundedRectangle(cornerRadius: 16).stroke(.white.opacity(0.24)))
                    .overlay(alignment: .topTrailing) {
                        if background != nil {
                            Button("Remove photo") { bytes = Data(); background = nil; mime = "" }
                                .buttonStyle(.borderedProminent).tint(.black.opacity(0.55)).padding(6)
                        }
                    }
            } else if !bytes.isEmpty {
                StoryDisplay(mime: mime, bytes: bytes)
                    .overlay(alignment: .topTrailing) {
                        Button("Remove") { bytes = Data(); mime = "" }.buttonStyle(.borderedProminent).tint(.black.opacity(0.55))
                    }
            } else { Spacer() }
            TextField("", text: $text, prompt: Text(bytes.isEmpty && layers.isEmpty ? "Write something…" : "Add a caption").foregroundColor(.white.opacity(0.75)), axis: .vertical)
                .focused($typing).lineLimit(1...7).multilineTextAlignment(.center)
                .font(.system(size: bytes.isEmpty && layers.isEmpty && text.count < 90 ? 34 : 21, weight: .bold, design: styles[font]))
                .textInputAutocapitalization(.sentences).shadow(radius: 3).tint(.white).padding(.horizontal)
            if still && !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                Button("Place text") {
                    guard layers.count < 12 && text.count <= 160 else { problem = "Use up to 160 characters per layer and 12 layers."; return }
                    let layer = StoryLayer(text:text,font:font)
                    layers.append(layer); selected = layer.id; text = ""; typing = false; problem = ""
                }.buttonStyle(.bordered)
            }
            if bytes.isEmpty && layers.isEmpty { Spacer() }
            if text.utf8.count > 1024 { Text("Shorten your text to 1,024 bytes.").font(.footnote) }
            if !problem.isEmpty { Text(problem).font(.footnote).padding(8).background(.black.opacity(0.4), in: Capsule()) }
            if selected != nil && !typing {
                layerActions.frame(height: 46)
            } else {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 10) {
                    ForEach(colors.indices,id: \.self) { i in
                        Button { withAnimation(reduced ? nil : .easeInOut(duration: 0.22)) { palette = i } } label: {
                            Circle().fill(colors[i]).frame(width: 40,height: 40)
                                .overlay(Circle().stroke(.white.opacity(i == palette ? 1 : 0.35),lineWidth: i == palette ? 3 : 1))
                                .overlay { if i == palette { Image(systemName: "checkmark").bold().shadow(radius: 1) } }
                        }.accessibilityLabel("Color \(i+1)").accessibilityAddTraits(i == palette ? .isSelected : [])
                    }
                }.padding(3)
            }
            }
            if !typing && !recorder.recording { tools }
            if !recorder.recording {
                HStack {
                    Button(recipients.isEmpty ? "Audience" : "\(recipients.count) selected") { audience = true }
                    Button("♡ Close friends") {
                        recipients = friends
                        audience = true
                    }
                    Spacer()
                    Button { if recipients.isEmpty || !recipients.isSubset(of: availableIDs) { audience = true } else { confirm = true } } label: {
                        Image(systemName: "arrow.up").bold().foregroundStyle(.black).frame(width: 46,height: 46).background(.white,in:Circle())
                    }.disabled(!ready).opacity(ready ? 1 : 0.45).accessibilityLabel("Review story")
                }.font(.subheadline.bold()).buttonStyle(.bordered).buttonBorderShape(.capsule)
            }
        }.padding().foregroundStyle(.white).tint(.white).frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(canvas(palette).ignoresSafeArea()).preferredColorScheme(.dark)
        .disabled(busy).overlay { if busy { ProgressView().padding().background(.ultraThinMaterial,in: Circle()) } }
        .sheet(isPresented: $stickerSheet) {
            StoryPackSheet { image in
                let layer = StoryLayer(sticker: image)
                layers.append(layer); selected = layer.id
            }
        }
        .fullScreenCover(isPresented: Binding(get: { preview != nil }, set: { if !$0 { preview = nil } })) {
            ZStack {
                canvas(palette).ignoresSafeArea()
                VStack {
                    Button("Done") { preview = nil }.buttonStyle(.bordered).frame(maxWidth:.infinity,alignment:.trailing)
                    Spacer()
                    if let preview { Image(uiImage:preview).resizable().scaledToFit() }
                    if !text.isEmpty {
                        Text(text).font(.system(size:22, weight:.bold, design:styles[font]))
                            .multilineTextAlignment(.center).minimumScaleFactor(0.35)
                    }
                    Spacer()
                }.padding().foregroundStyle(.white)
            }
        }
        .sheet(isPresented: $audience, onDismiss: { filter = ""; selectedOnly = false }) {
            audiencePicker.onAppear { recipients.formIntersection(availableIDs) }
        }
        .fullScreenCover(isPresented: $camera) {
            CameraPicker { shot in
                camera = false
                switch shot {
                case .photo(let data): photo([data])
                case .movie(let url): Task { await movie(url) }
                case nil: break
                }
            }.ignoresSafeArea()
        }
        .fileImporter(isPresented: $music, allowedContentTypes: [.mp3, .mpeg4Audio]) { result in
            if case .success(let url) = result { Task { await song(url) } }
        }
        .task { friends = Set((try? await model.core?.closeFriends()) ?? []) }
        .task(id: picks) { await importPicks() }
        .task(id: recorder.recording) {
            if recorder.recording {
                do { try await Task.sleep(for: .seconds(59)); stopVoice() } catch {}
            }
        }
        .onChange(of: phase) { _, value in if value == .background { stopVoice() } }
        .privacySensitive()
        .onAppear { visible = true }
        .onDisappear { visible = false; _ = recorder.stop(send: false) }
        .alert("Edit text", isPresented: Binding(get: { editing != nil },set: { _ in })) {
            TextField("Text", text: $draft)
            Button("Done") {
                if let i = layers.firstIndex(where: { $0.id == editing }) { layers[i].text = draft }
                editing = nil
            }.disabled(draft.count > 160 || draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            Button("Cancel", role: .cancel) { editing = nil }
        }
        .confirmationDialog("Discard this story?",isPresented: $discard) {
            Button("Discard",role: .destructive) { dismiss() }
        }
        .alert("Share for 24 hours?", isPresented: $confirm) {
            Button("Cancel", role: .cancel) {}
            Button("Share") { share() }
        } message: { Text(contacts.filter { recipients.contains($0.id) }.map(\.displayTitle).joined(separator: ", ")) }
    }

    @ViewBuilder private var recordingControls: some View {
                Spacer()
                TimelineView(.periodic(from: .now, by: 0.1)) { _ in
                    VStack {
                        Image(systemName: "waveform").font(.largeTitle).scaleEffect(1 + CGFloat(recorder.level))
                        Text(recorder.started, style: .timer).monospacedDigit()
                        Button("Stop recording") { stopVoice() }.buttonStyle(.bordered)
                    }.padding(24)
                }
    }

    private var design: some View {
        StoryCanvas(palette: palette, image: background, layers: layers) { item in
            selected = item.id
        } change: { item in
            if let i = layers.firstIndex(where: { $0.id == item.id }) { layers[i] = item; selected = item.id }
        }
    }

    @ViewBuilder private var layerActions: some View {
        if let i = layers.firstIndex(where: { $0.id == selected }) {
            ScrollView(.horizontal,showsIndicators:false) {
                HStack {
                    Button("Palette") { selected = nil }
                    if layers[i].sticker == nil {
                        Button("Highlight") { layers[i].highlight.toggle() }
                        Button("Font") { layers[i].font = (layers[i].font + 1) % styles.count }
                        Button("Edit") { draft = layers[i].text; editing = layers[i].id }
                        Button("Ink") { layers[i].ink = (layers[i].ink + 1) % inks.count }
                        Button("Align") { layers[i].alignment = (layers[i].alignment + 1) % storyAlignments.count }
                    }
                    Button("Center") { layers[i].x = 0.5; layers[i].y = 0.5; layers[i].angle = .zero; layers[i].zoom = 1 }
                    if i < layers.count - 1 {
                        Button("To front") { let top = layers.remove(at:i); layers.append(top) }
                    }
                    if layers.count < 12 { Button("Duplicate") { duplicate(layers[i]) } }
                    Button("Remove") { removed = layers.remove(at:i); selected = layers.last?.id }
                }
            }.buttonStyle(.bordered).font(.subheadline.bold())
        }
    }

    private func duplicate(_ item: StoryLayer) {
        var copy = item
        copy.id = UUID()
        copy.y += item.y < 0.7 ? 0.12 : -0.12
        layers.append(copy); selected = copy.id
    }

    private var tools: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 22) {
                if let restore = removed, still, layers.count < 12 {
                    Button { layers.append(restore); selected = restore.id; removed = nil } label: { tool("Restore","arrow.uturn.backward") }
                }
                Button { typing = true } label: { tool("Text","textformat") }
                if still && layers.count < 12 { Button { stickerSheet = true } label: { tool("Stickers","face.smiling") } }
                PhotosPicker(selection: $picks, maxSelectionCount: 1, matching: .images) { tool("Photo","photo") }
                PhotosPicker(selection: $picks, maxSelectionCount: 4, selectionBehavior: .ordered, matching: .images) { tool("Layout","rectangle.split.2x2") }
                if layers.isEmpty {
                PhotosPicker(selection: $picks, maxSelectionCount: 1, matching: .videos) { tool("Video","video") }
                Button {
                    Task {
                        await recorder.start()
                        if !visible || phase == .background { _ = recorder.stop(send:false) }
                    }
                } label: { tool("Voice","mic") }
                Button { music = true } label: { tool("Music","music.note") }
                }
                if UIImagePickerController.isSourceTypeAvailable(.camera) { Button { camera = true } label: { tool("Camera","camera") } }
            }.padding(.vertical, 4)
        }.buttonStyle(.plain)
    }

    nonisolated private func tool(_ word:String,_ symbol:String) -> some View {
        VStack {
            Image(systemName: symbol).font(.title3).frame(width: 48,height: 44).background(.white.opacity(0.14),in:Capsule())
            Text(word).font(.caption)
        }
    }

    private var availableIDs: Set<Data> { Set(contacts.map(\.id)) }

    private func listShortcut(_ title: String, _ symbol: String, _ ids: Set<Data>) -> some View {
        let eligible = ids.intersection(availableIDs)
        let extra = eligible.subtracting(recipients).count
        let fits = recipients.count + extra <= 64
        return Button {
            recipients.formUnion(eligible)
        } label: {
            HStack {
                Label(title, systemImage: symbol)
                Spacer()
                if extra == 0 { Image(systemName: "checkmark") }
                else { Text(fits ? "Add \(extra)" : "\(extra) more · over limit").font(.subheadline) }
            }
        }.disabled(extra == 0 || !fits)
    }

    private var shortcuts: some View {
        Section {
            if !friends.isDisjoint(with: availableIDs) {
                listShortcut("Close friends", "heart.fill", friends)
            }
            let favourites = Set(contacts.filter(\.favourite).map(\.id))
            if !favourites.isEmpty { listShortcut("Favourites", "star.fill", favourites) }
            ForEach(model.settings?.lists ?? [], id: \.self) { name in
                let members = Set(contacts.filter { $0.lists.contains(name) }.map(\.id))
                if !members.isEmpty { listShortcut(name, "folder", members) }
            }
        } header: { Text("Add from chat lists") }
          footer: { Text("Only people in eligible direct chats are included. Overlaps count once. Up to 64 per story.") }
    }

    private var audiencePicker: some View {
        NavigationStack {
            List {
                if !recipients.isEmpty || selectedOnly {
                    Section {
                        Toggle("Selected only", isOn: $selectedOnly)
                        Button("Clear selection") { recipients.removeAll(); selectedOnly = false }
                    }
                }
                if !selectedOnly && filter.isEmpty &&
                    (!friends.isDisjoint(with: availableIDs) || contacts.contains(where: { $0.favourite || !$0.lists.isEmpty })) {
                    shortcuts
                }
                Section("Only people you select can see this story") {
                    if contacts.isEmpty { Text("Start a private chat first.") }
                    ForEach(contacts.filter {
                        (!selectedOnly || recipients.contains($0.id)) &&
                        (filter.isEmpty || $0.displayTitle.localizedCaseInsensitiveContains(filter))
                    },id:\.id) { c in
                        Button {
                            if recipients.contains(c.id) { recipients.remove(c.id) }
                            else if recipients.count < 64 { recipients.insert(c.id) }
                        } label: {
                            HStack {
                                PresenceAvatar(name:c.displayTitle,id:c.id,size:40,photo:c.avatarPhoto,online:false,group:false)
                                Text(c.displayTitle)
                                Spacer()
                                Image(systemName: recipients.contains(c.id) ? "checkmark.circle.fill" : "circle")
                            }
                        }
                    }
                }
                if !friends.isEmpty || !recipients.isEmpty {
                Section {
                Button(recipients.isEmpty ? "Clear close friends" : "Save selection as close friends") {
                    let ids = Array(recipients.intersection(availableIDs))
                    Task {
                        if await model.run({ try await $0.setCloseFriends(peers: ids) }) { friends = Set(ids); audience = false }
                    }
                }
                } footer: {
                    Text("Close friends saves these names on this device. People aren’t notified. Changing a chat list won’t change your saved names.")
                }
                }
            }.searchable(text: $filter, prompt: "Search people")
                .navigationTitle("Audience · \(recipients.count)")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { Button("Done") { audience = false } }
        }
    }

    private func renderedStill() -> Data? {
        if layers.isEmpty { return bytes }
        let renderer = ImageRenderer(content: design.frame(width: 360,height: 640))
        renderer.scale = 3
        guard let jpeg = renderer.uiImage?.jpegData(compressionQuality: 0.92) else {
            problem = "Couldn’t render the canvas."; return nil
        }
        return jpeg
    }

    private func share() {
        let ids = Array(recipients)
        guard ready, let core = model.core, (1...64).contains(ids.count), recipients.isSubset(of: Set(contacts.map(\.id))) else {
            problem = "Your audience changed. Review it again."; recipients.removeAll(); return
        }
        busy = true
        Task {
            defer { busy = false }
            do {
                guard let payload = renderedStill() else { return }
                let sent = try await core.postStory(peers: ids, text: text, palette: UInt32(palette),font: UInt32(font),mime: layers.isEmpty ? mime : "image/jpeg",bytes: payload)
                if sent > 0 { toast("Shared with \(sent) of \(ids.count) for 24 hours"); dismiss() }
                else { problem = "Couldn’t share. Check your connection." }
            } catch { problem = "Check your audience and try again." }
        }
    }

    private func stopVoice() {
        guard let (url,_) = recorder.stop(send:true) else {return}
        defer { try? FileManager.default.removeItem(at:url) }
        read(url,"audio/mp4")
    }

    private func read(_ url: URL,_ type:String) {
        guard layers.isEmpty else { problem = "Remove layers before switching to a clip."; return }
        guard let size = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= 16_777_216,
              let data = try? Data(contentsOf:url), !data.isEmpty else {problem = "Choose a clip under 16 MB."; return}
        problem = ""; background = nil; bytes = data; mime = type
    }

    private func song(_ url: URL) async {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        busy = true
        defer { busy = false }
        let asset = AVURLAsset(url: url)
        guard let seconds = try? await asset.load(.duration).seconds, seconds > 0, seconds <= 60,
              let session = AVAssetExportSession(asset:asset,presetName:AVAssetExportPresetAppleM4A) else {
            problem = "Choose up to 60 seconds of your own audio."; return
        }
        let out = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString+".m4a")
        defer { try? FileManager.default.removeItem(at:out) }
        session.metadata = []; session.metadataItemFilter = .forSharing()
        session.outputURL = out; session.outputFileType = .m4a
        await withCheckedContinuation { (c:CheckedContinuation<Void,Never>) in session.exportAsynchronously { c.resume() } }
        read(out,"audio/mp4")
    }

    private func movie(_ url: URL) async {
        busy = true
        defer { busy = false; try? FileManager.default.removeItem(at:url) }
        guard let seconds = try? await AVURLAsset(url:url).load(.duration).seconds, seconds > 0, seconds <= 60,
              let clean = await CameraPicker.stripped(url,hd:false) else {problem = "Choose a video up to 60 seconds.";return}
        defer { try? FileManager.default.removeItem(at:clean) }
        guard clean.pathExtension == "mp4" else {problem = "Choose an MP4 video.";return}
        read(clean,"video/mp4")
    }

    private func importPicks() async {
        guard let first = picks.first else {return}
        busy = true
        defer { busy = false; picks = [] }
        if first.supportedContentTypes.contains(where: { $0.conforms(to: .movie) }) {
            if let movie = try? await first.loadTransferable(type:PickedMovie.self) { await self.movie(movie.url) }
            else { problem = "Video unavailable" }
        } else {
            var images = [Data]()
            for pick in picks {
                guard let data = try? await pick.loadTransferable(type:Data.self) else {problem = "Photo unavailable";return}
                images.append(data)
            }
            photo(images)
        }
    }

    private func photo(_ data: [Data]) {
        let images = data.compactMap(storyImage)
        guard !images.isEmpty, images.count == data.count else {problem = "Photo unavailable";return}
        let single = images[0]
        let image = images.count == 1 ? single : UIGraphicsImageRenderer(size:CGSize(width:360,height:640)).image { context in
            for (i,picture) in images.enumerated() {
                let columns = images.count == 2 || (images.count == 3 && i == 2) ? 1 : 2
                let rect = CGRect(x: i % columns * 180,y: (i * 2 / images.count) * 320,width:360/columns,height:320).insetBy(dx:1,dy:1)
                let scale = max(rect.width/picture.size.width,rect.height/picture.size.height)
                let w = picture.size.width*scale, h = picture.size.height*scale
                context.cgContext.saveGState(); context.cgContext.clip(to:rect)
                picture.draw(in:CGRect(x:rect.midX-w/2,y:rect.midY-h/2,width:w,height:h))
                context.cgContext.restoreGState()
            }
        }
        guard let jpeg = image.jpegData(compressionQuality:0.85) else {problem = "Photo unavailable";return}
        bytes = jpeg; background = storyImage(jpeg); mime = "image/jpeg"; problem = ""
    }
}
