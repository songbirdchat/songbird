import SwiftUI
import SongbirdCore

/// Non-destructive until Done. The same editor serves camera, albums, paste and
/// Edit a copy. Nothing here writes back to the library or sends a message.
struct ChatPhotoEditor: View {
    enum Tool: String, CaseIterable {
        case crop = "Crop", sticker = "Stickers", text = "Text", draw = "Draw"
        case filters = "Filters", adjust = "Adjust", trim = "Trim"
        var icon: String {
            switch self {
            case .crop: "crop"
            case .sticker: "face.smiling"
            case .text: "textformat"
            case .draw: "pencil.tip"
            case .filters: "camera.filters"
            case .adjust: "slider.horizontal.3"
            case .trim: "scissors"
            }
        }
    }

    let data: Data
    private let apply: (PhotoRecipe, FileToSend) -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @Environment(\.verticalSizeClass) private var vertical
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var history: PhotoHistory
    @State private var hd: Bool
    private let originalHD: Bool
    @State private var tool: Tool
    @State private var animated = false
    @State private var source: UIImage?
    @State private var preview: UIImage?
    @State private var thumbnails: [PhotoRecipe.Filter: UIImage] = [:]
    @State private var failed = false
    @State private var exporting = false
    @State private var exportFailed = false
    @State private var pan: CGSize?
    @State private var pinch: CGFloat?
    @State private var color = 0
    @State private var brush = PhotoRecipe.Brush.pen
    @State private var width: CGFloat = 5
    @State private var drawing = false
    @State private var selected: Int?
    @State private var moving: Int?
    @State private var dragOrigin = CGPoint.zero
    @State private var typing = false
    @State private var input = ""
    @State private var editing: Int?
    @State private var showDiscard = false

    private var recipe: PhotoRecipe { history.current }
    private let mint = Color(red: 0.39, green: 0.93, blue: 0.79)

    init(data: Data, hd: Bool, apply: @escaping (FileToSend) -> Void) {
        self.init(data: data, hd: hd, initial: PhotoRecipe()) { _, file in apply(file) }
    }

    init(data: Data, hd: Bool, initial: PhotoRecipe, tool: Tool = .filters, apply: @escaping (PhotoRecipe, FileToSend) -> Void) {
        self.data = data
        self.apply = apply
        _tool = State(initialValue: tool)
        _history = State(initialValue: PhotoHistory(initial))
        originalHD = initial.exportHD ?? hd
        _hd = State(initialValue: initial.exportHD ?? hd)
    }

    @State private var firstRecipe: PhotoRecipe?
    private var dirty: Bool { hd != originalHD || firstRecipe.map { $0 != recipe } ?? false }

    var body: some View {
        VStack(spacing: 4) {
            header
            if vertical == .compact {
                HStack {
                    canvas
                    ScrollView { controls }.frame(width: 316)
                }
            } else {
                canvas
                controls
            }
            footer
        }
        .padding(.horizontal, 12).padding(.bottom, 4)
        .background(Color(white: 0.044).ignoresSafeArea())
        .preferredColorScheme(.dark).tint(.white).foregroundStyle(.white)
        .privacySensitive()
        .disabled(exporting)
        .overlay {
            if exporting {
                ZStack {
                    Color.black.opacity(0.65).ignoresSafeArea()
                    ProgressView("Applying edits…").tint(.white)
                }
            }
        }
        .overlay { if phase == .background { Color.black.ignoresSafeArea() } }
        .interactiveDismissDisabled()
        .alert("Couldn’t apply edits", isPresented: $exportFailed) {
            Button("OK", role: .cancel) {}
        } message: { Text("Try a smaller image or a shorter GIF. Your edits are still here.") }
        .confirmationDialog("Discard edits?", isPresented: $showDiscard) {
            Button("Discard edits", role: .destructive) { dismiss() }
            Button("Keep editing", role: .cancel) {}
        }
        .alert(editing == nil ? "Add text" : "Edit text", isPresented: $typing) {
            TextField("Text or emoji", text: $input)
            Button("Cancel", role: .cancel) {}
            Button("Apply") { saveLabel() }
                .disabled(input.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || input.utf8.count > 240)
        }
        .task {
            if firstRecipe == nil { firstRecipe = recipe }
            let bytes = data
            let first = recipe.selection?.lowerBound ?? 0
            let (image, gif) = await Task.detached {
                (PhotoRecipe.decode(bytes, frame: first), PhotoGIF.isAnimated(bytes))
            }.value
            guard !Task.isCancelled, let image else { failed = true; return }
            source = image
            animated = gif
            if tool == .text && recipe.labels.isEmpty { typeLabel() }
            thumbnails = await Task.detached {
                var out: [PhotoRecipe.Filter: UIImage] = [:]
                guard let small = PhotoRecipe.decode(bytes, limit: 180) else { return out }
                for filter in PhotoRecipe.Filter.allCases {
                    out[filter] = PhotoRecipe(filter: filter).adjusted(small)
                }
                return out
            }.value
        }
        .task(id: recipe.selection?.lowerBound) {
            guard animated else { return }
            let frame = recipe.selection?.lowerBound ?? 0
            let bytes = data
            try? await Task.sleep(for: .milliseconds(50))
            guard !Task.isCancelled else { return }
            let image = await Task.detached { PhotoRecipe.decode(bytes, frame: frame) }.value
            guard !Task.isCancelled, let image else { return }
            source = image
        }
    }

    private func export() {
        guard dirty else { dismiss(); return }
        exporting = true
        var edits = recipe
        edits.exportHD = hd
        Task {
            defer { exporting = false }
            guard let file = await edits.export(data, hd: hd) else { exportFailed = true; return }
            apply(edits, file)
            dismiss()
        }
    }

    private var header: some View {
        HStack(spacing: 4) {
            Button {
                if dirty { showDiscard = true } else { dismiss() }
            } label: { icon("xmark", "Cancel").background(Color(white: 0.14), in: Circle()) }
            Spacer()
            Button { hd.toggle() } label: {
                Text("HD").font(.caption.bold()).dynamicTypeSize(...DynamicTypeSize.xxxLarge).fixedSize().padding(.horizontal, 3).padding(.vertical, 1)
                    .overlay(RoundedRectangle(cornerRadius: 4).stroke(lineWidth: 1.5))
                    .foregroundStyle(hd ? mint : .white).frame(width: 44, height: 44)
            }.accessibilityLabel("HD upload").accessibilityValue(hd ? "On" : "Off")
            ForEach([Tool.crop, .sticker, .text, .draw], id: \.self) { item in
                Button {
                    tool = item
                    if item == .text, recipe.labels.isEmpty { typeLabel() }
                } label: {
                    icon(item.icon, item.rawValue).foregroundStyle(tool == item ? mint : .white)
                        .background(tool == item ? mint.opacity(0.14) : Color(white: 0.14), in: Circle())
                }.accessibilityAddTraits(tool == item ? .isSelected : [])
            }
        }.buttonStyle(.plain)
    }

    private func icon(_ symbol: String, _ label: String) -> some View {
        Image(systemName: symbol).font(.system(size: 20, weight: .medium))
            .frame(width: 44, height: 44).contentShape(Rectangle()).accessibilityLabel(label)
    }

    private var footer: some View {
        HStack(spacing: typeSize.isAccessibilitySize ? 10 : 4) {
            ForEach(animated ? [Tool.filters, .adjust, .trim] : [.filters, .adjust], id: \.self) { item in
                Button { tool = item } label: {
                    VStack(spacing: 3) {
                        Image(systemName: item.icon).font(.system(size: typeSize.isAccessibilitySize ? 24 : 20))
                        if !typeSize.isAccessibilitySize {
                            Text(item.rawValue).font(.caption2.weight(.medium)).lineLimit(1).minimumScaleFactor(0.75)
                        }
                    }.accessibilityElement(children: .ignore).accessibilityLabel(item.rawValue)
                        .foregroundStyle(tool == item ? mint : .white)
                        .frame(minWidth: 52, minHeight: 44).contentShape(Rectangle())
                }.accessibilityAddTraits(tool == item ? .isSelected : [])
            }
            Spacer(minLength: 0)
            Button { export() } label: {
                Text("Done").font(.headline).lineLimit(1).minimumScaleFactor(0.7).foregroundStyle(.black)
                    .padding(.horizontal, typeSize.isAccessibilitySize ? 14 : 22).frame(minHeight: 44).background(mint, in: Capsule())
            }.disabled(source == nil)
        }.padding(.top, 6)
    }

    private var canvas: some View {
        GeometryReader { geo in
            if let source {
                let area = recipe.crop.fit(source.size, in: geo.size)
                let look = PhotoRecipe(filter: recipe.filter, brightness: recipe.brightness,
                                       contrast: recipe.contrast, saturation: recipe.saturation)
                viewport(preview ?? source, area: area)
                    .frame(width: geo.size.width, height: geo.size.height)
                    .task(id: look) {
                        if look == PhotoRecipe() { preview = nil; return }
                        try? await Task.sleep(for: .milliseconds(24))
                        guard !Task.isCancelled else { return }
                        let result = await Task.detached { look.adjusted(source) }.value
                        if !Task.isCancelled { preview = result }
                    }
                    .id(ObjectIdentifier(source))
            } else {
                Group {
                    if failed { Text("This image couldn’t be opened.") }
                    else { ProgressView() }
                }.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    private func viewport(_ image: UIImage, area: CGSize) -> some View {
        let edit = recipe
        let p = edit.crop.placement(image.size, area)
        return Image(uiImage: image).resizable()
            .frame(width: p.size.width, height: p.size.height)
            .scaleEffect(x: edit.crop.flipped ? -1 : 1, y: 1)
            .rotationEffect(.radians(edit.crop.radians))
            .offset(p.delta)
            .frame(width: area.width, height: area.height)
            .overlay {
                Canvas { context, bounds in
                    context.withCGContext { edit.drawMarks(in: $0, source: image.size, area: bounds) }
                }
            }
            .clipped()
            .overlay { if tool == .crop { grid } }
            .accessibilityLabel(animated ? "GIF preview, first frame" : "Edited photo")
            .contentShape(Rectangle())
            .gesture(drag(image.size, area))
            .simultaneousGesture(MagnifyGesture().onChanged { value in
                guard tool == .crop else { return }
                history.begin()
                let base = pinch ?? recipe.crop.zoom
                pinch = base
                history.current.crop.zoom = min(6, max(1, base * value.magnification))
            }.onEnded { _ in pinch = nil; if pan == nil { history.finish() } })
    }

    private var grid: some View {
        Canvas { ctx, size in
            var path = Path()
            for f: CGFloat in [1/3, 2/3] {
                path.move(to: CGPoint(x: size.width*f, y: 0))
                path.addLine(to: CGPoint(x: size.width*f, y: size.height))
                path.move(to: CGPoint(x: 0, y: size.height*f))
                path.addLine(to: CGPoint(x: size.width, y: size.height*f))
            }
            ctx.stroke(path, with: .color(.white.opacity(0.72)), lineWidth: 0.7)
        }.border(.white.opacity(0.85))
    }

    private func drag(_ source: CGSize, _ area: CGSize) -> some Gesture {
        DragGesture(minimumDistance: 0).onChanged { value in
            let p = recipe.crop.placement(source, area)
            let t = recipe.transform(source, area)
            let at = value.location.applying(t.inverted())
            history.begin()
            switch tool {
            case .crop:
                let base = pan ?? p.delta
                pan = base
                history.current.crop.offset = CGSize(
                    width: (base.width + value.translation.width) / max(1, area.width),
                    height: (base.height + value.translation.height) / max(1, area.width))
            case .draw:
                if !drawing {
                    guard recipe.strokes.count < 128 else { return }
                    drawing = true
                    let size = width * (brush == .pen ? 1 : 3) / p.size.width
                    history.current.strokes.append(.init(brush: brush, color: color, width: size, points: [at]))
                } else if let last = recipe.strokes.last, last.points.count < 2048 {
                    let i = recipe.strokes.count - 1
                    history.current.strokes[i].points.append(at)
                }
            case .sticker, .text:
                if moving == nil {
                    moving = recipe.labels.indices.reversed().first { i in
                        let mark = recipe.labels[i]
                        let center = mark.position.applying(t)
                        let font = UIFont.systemFont(ofSize: mark.size * p.size.width, weight: .bold)
                        let size = (mark.text as NSString).size(withAttributes: [.font: font])
                        return abs(center.x - value.startLocation.x) < max(24, size.width/2) &&
                               abs(center.y - value.startLocation.y) < max(24, size.height/2)
                    }
                    selected = moving
                    if let moving {
                        dragOrigin = recipe.labels[moving].position.applying(t)
                        color = recipe.labels[moving].color
                    }
                }
                if let moving, recipe.labels.indices.contains(moving), value.translation != .zero {
                    let x = min(area.width, max(0, dragOrigin.x + value.translation.width))
                    let y = min(area.height, max(0, dragOrigin.y + value.translation.height))
                    history.current.labels[moving].position = CGPoint(x: x, y: y).applying(t.inverted())
                }
            default: break
            }
        }.onEnded { _ in
            drawing = false
            moving = nil
            pan = nil
            if pinch == nil { history.finish() }
        }
    }

    @ViewBuilder private var controls: some View {
        VStack(spacing: 4) {
            HStack(spacing: 0) {
                Button { history.undo(); selected = nil } label: { icon("arrow.uturn.backward", "Undo") }
                    .disabled(!history.canUndo).opacity(history.canUndo ? 1 : 0.4)
                Button { history.redo(); selected = nil } label: { icon("arrow.uturn.forward", "Redo") }
                    .disabled(!history.canRedo).opacity(history.canRedo ? 1 : 0.4)
                Spacer()
                Text(tool.rawValue).font(.subheadline.weight(.semibold)).lineLimit(1).minimumScaleFactor(0.65)
                Spacer()
                Button {
                    history.change { $0 = PhotoRecipe() }
                    selected = nil
                } label: {
                    ViewThatFits(in: .horizontal) {
                        Text("Reset").fixedSize()
                        icon("arrow.counterclockwise", "Reset")
                    }.frame(width: 88, height: 44).contentShape(Rectangle())
                }.disabled(recipe == PhotoRecipe()).opacity(recipe == PhotoRecipe() ? 0.4 : 1)
            }
            switch tool {
            case .filters: filterRail
            case .crop: cropPanel
            case .adjust:
                slider("Brightness", \.brightness, -0.5...0.5)
                slider("Contrast", \.contrast, 0...2)
                slider("Saturation", \.saturation, 0...2)
            case .draw:
                Picker("Brush", selection: $brush) {
                    ForEach(PhotoRecipe.Brush.allCases, id: \.self) { Text($0.rawValue) }
                }.pickerStyle(.segmented)
                if brush != .blackout { palette }
                HStack {
                    Text("Thickness").font(.caption)
                    Slider(value: $width, in: 1...22).tint(mint).accessibilityLabel("Thickness")
                    Circle().fill(brush == .blackout ? Color.black : Color(uiColor: PhotoRecipe.palette[color].1))
                        .frame(width: width, height: width)
                        .overlay(Circle().stroke(.gray))
                        .frame(width: 24)
                }
                if recipe.strokes.count >= 128 { Text("Drawing limit reached. Undo a stroke to continue.").font(.caption) }
            case .text, .sticker:
                labelPanel
            case .trim:
                PhotoGIFTrim(data: data, selection: Binding(get: { recipe.selection }, set: { range in
                    history.change { $0.selection = range }
                }))
            }
        }
        .font(.subheadline)
        .padding(.horizontal, 4)
    }

    private var filterRail: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 12) {
                ForEach(PhotoRecipe.Filter.allCases, id: \.self) { filter in
                    Button { history.change { $0.filter = filter } } label: {
                        VStack(spacing: 8) {
                            RoundedRectangle(cornerRadius: 10).fill(Color(white: 0.13))
                                .frame(width: 62, height: 62)
                                .overlay {
                                    if let thumbnail = thumbnails[filter] {
                                        Image(uiImage: thumbnail).resizable().scaledToFill()
                                    }
                                }
                                .clipShape(RoundedRectangle(cornerRadius: 10))
                                .padding(3)
                                .overlay {
                                    if recipe.filter == filter { RoundedRectangle(cornerRadius: 13).stroke(mint, lineWidth: 2) }
                                }
                            Text(filter.rawValue).font(.caption)
                        }
                    }.accessibilityAddTraits(recipe.filter == filter ? .isSelected : [])
                }
            }.padding(3)
        }
    }

    private var cropPanel: some View {
        VStack(spacing: 4) {
            HStack(spacing: 0) {
                Button {
                    history.change { $0.crop.turns = ($0.crop.turns + 1) % 4; $0.crop.offset = .zero }
                } label: { icon("rotate.right", "Rotate right") }
                Button {
                    history.change { $0.crop.flipped.toggle() }
                } label: { icon("arrow.left.and.right.righttriangle.left.righttriangle.right", "Flip") }
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack {
                        ForEach(StoryCrop.ratios.indices, id: \.self) { index in
                            Button(StoryCrop.ratios[index].0) {
                                history.change { $0.crop.preset = index; $0.crop.offset = .zero }
                            }
                            .buttonStyle(.bordered).buttonBorderShape(.capsule)
                            .tint(recipe.crop.preset == index ? mint : .white)
                            .accessibilityAddTraits(recipe.crop.preset == index ? .isSelected : [])
                        }
                    }
                }
            }
            slider("Straighten", \.crop.degrees, -45...45, unit: "°")
            HStack {
                sliderLabel("Zoom", "magnifyingglass")
                Slider(value: $history.current.crop.zoom, in: 1...6, onEditingChanged: sliding)
                    .tint(mint).accessibilityLabel("Zoom")
                Text(String(format: "%.1f×", recipe.crop.zoom)).font(.caption.monospacedDigit()).fixedSize().frame(minWidth: 48, alignment: .trailing)
            }
        }
    }

    private func sliderLabel(_ label: String, _ symbol: String) -> some View {
        ViewThatFits(in: .horizontal) {
            Text(label).font(.caption).fixedSize()
            Image(systemName: symbol).font(.title3).dynamicTypeSize(...DynamicTypeSize.xxxLarge)
        }.frame(width: typeSize.isAccessibilitySize ? 44 : 72, alignment: .leading)
            .accessibilityHidden(true)
    }

    private func sliding(_ active: Bool) {
        if active { history.begin() } else { history.finish() }
    }

    private func slider(_ label: String, _ path: WritableKeyPath<PhotoRecipe, Double>,
                        _ range: ClosedRange<Double>, unit: String = "") -> some View {
        HStack {
            sliderLabel(label, unit == "°" ? "level" : (path == \.brightness ? "sun.max" :
                path == \.contrast ? "circle.lefthalf.filled" : "drop"))
            Slider(value: $history.current[dynamicMember: path], in: range,
                   step: unit == "°" ? 0.5 : 0.01, onEditingChanged: sliding)
                .tint(mint).accessibilityLabel(label)
            Text(String(format: unit == "°" ? "%.1f°" : "%.2f", recipe[keyPath: path]))
                .font(.caption.monospacedDigit()).fixedSize().frame(minWidth: 48, alignment: .trailing)
        }
    }

    private var palette: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 0) {
                ForEach(PhotoRecipe.palette.indices, id: \.self) { i in
                    Button {
                        color = i
                        if tool == .text, let selected, recipe.labels.indices.contains(selected) {
                            history.change { $0.labels[selected].color = i }
                        }
                    } label: {
                        Circle().fill(Color(uiColor: PhotoRecipe.palette[i].1))
                            .frame(width: 25, height: 25)
                            .overlay(Circle().stroke(.gray, lineWidth: 1))
                            .padding(4)
                            .overlay(Circle().stroke(color == i ? mint : .clear, lineWidth: 2))
                            .frame(width: 44, height: 44)
                    }.accessibilityLabel(PhotoRecipe.palette[i].0).accessibilityAddTraits(color == i ? .isSelected : [])
                }
            }
        }
    }

    @ViewBuilder private var labelPanel: some View {
        if tool == .sticker {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack {
                    ForEach(["❤️", "✨", "😂", "🔥", "😍", "🎉", "🌈", "🤍", "🐥", "😎", "🫶", "🥹", "🤩", "👀", "🌻", "💫"], id: \.self) { emoji in
                        Button(emoji) { editing = nil; input = emoji; saveLabel() }.font(.title).frame(minWidth: 44, minHeight: 44)
                    }
                }
            }.disabled(recipe.labels.count >= 24)
        } else { palette }
        HStack {
            Button { typeLabel() } label: { Label("Add text", systemImage: "plus") }
                .buttonStyle(.bordered).buttonBorderShape(.capsule).disabled(recipe.labels.count >= 24)
            Spacer()
            if let selected, recipe.labels.indices.contains(selected) {
                Button {
                    editing = selected
                    input = recipe.labels[selected].text
                    typing = true
                } label: { icon("pencil", "Edit text") }
                Button {
                    history.change { $0.labels.remove(at: selected) }
                    self.selected = nil
                } label: { icon("trash", "Delete text or sticker") }
            }
        }
        if let selected, recipe.labels.indices.contains(selected) {
            HStack {
                Text("Size").font(.caption)
                Slider(value: Binding(get: {
                    recipe.labels.indices.contains(selected) ? recipe.labels[selected].size : 0.1
                }, set: { value in
                    if recipe.labels.indices.contains(selected) { history.current.labels[selected].size = value }
                }), in: 0.005...0.4, onEditingChanged: sliding)
                .tint(mint).accessibilityLabel("Size")
            }
        }
        Text("Drag text and stickers to move them.").font(.caption).foregroundStyle(.secondary)
    }

    private func typeLabel() {
        editing = nil
        input = ""
        typing = true
    }

    private func saveLabel() {
        let value = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !value.isEmpty, value.utf8.count <= 240, let source else { return }
        if let editing, recipe.labels.indices.contains(editing) {
            history.change { $0.labels[editing].text = value }
        } else {
            guard recipe.labels.count < 24 else { return }
            let area = recipe.crop.fit(source.size, in: CGSize(width: 1, height: 1))
            let center = CGPoint(x: area.width / 2, y: area.height / 2)
            let at = center.applying(recipe.transform(source.size, area).inverted())
            let pixels = recipe.crop.placement(source.size, area).size.width
            let size = min(value.count == 1 ? 0.18 : 0.09, 1 / CGFloat(value.count)) * area.width / pixels
            let label = PhotoRecipe.Label(text: value, position: at, color: color, size: size)
            selected = recipe.labels.count
            history.change { $0.labels.append(label) }
        }
    }
}
