import SwiftUI
import SongbirdCore

/// Review and editing are different presentations. Only the owner of the
/// current layer may close it, including when Escape is used during an export.
struct PhotoCloseState {
    var confirming = false

    mutating func request(changed: Bool, busy: Bool, confirmed: Bool = false, close: () -> Void) {
        guard !busy else { return }
        confirming = changed && !confirmed
        if !confirming { close() }
    }
}

/// Only a new frame or color change needs another pixel render. Crop, ink
/// and text have their own transforms and must never invalidate the decoder.
struct PhotoPreviewRequest: Equatable {
    let frame: Int
    let look: PhotoRecipe

    init(_ edit: PhotoRecipe) {
        frame = edit.selection?.lowerBound ?? 0
        look = PhotoRecipe(filter: edit.filter, brightness: edit.brightness,
                           contrast: edit.contrast, saturation: edit.saturation)
    }
}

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
    private let close: (() -> Void)?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @Environment(\.sb) private var sb
    @Environment(\.verticalSizeClass) private var vertical
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var history: PhotoHistory
    @State private var hd: Bool
    private let originalHD: Bool
    @State private var tool: Tool
    @State private var animated = false
    @State private var source: UIImage?
    @State private var reader: PhotoPreviewSource?
    @State private var displayed: PhotoPreviewRequest?
    @State private var thumbnailFrame: Int?
    @State private var thumbnails: [PhotoRecipe.Filter: UIImage] = [:]
    @State private var failed = false
    @State private var exportJob: Task<Void, Never>?
    private var exporting: Bool { exportJob != nil }
    @State private var exportFailed = false
    @State private var pan: CGSize?
    @State private var pinch: CGFloat?
    @State private var color = 0
    @State private var brush = PhotoRecipe.Brush.pen
    @State private var width: CGFloat = 5
    @State private var selected: Int?
    @State private var moving: Int?
    @State private var dragOrigin = CGPoint.zero
    @State private var typing = false
    @State private var input = ""
    @State private var editing: Int?
    @State private var exitState = PhotoCloseState()

    private var recipe: PhotoRecipe { history.current }

    init(data: Data, hd: Bool, apply: @escaping (FileToSend) -> Void) {
        self.init(data: data, hd: hd, initial: PhotoRecipe()) { _, file in apply(file) }
    }

    init(data: Data, hd: Bool, initial: PhotoRecipe, tool: Tool = .filters,
         close: (() -> Void)? = nil, apply: @escaping (PhotoRecipe, FileToSend) -> Void) {
        self.data = data
        self.apply = apply
        self.close = close
        _tool = State(initialValue: tool)
        _history = State(initialValue: PhotoHistory(initial))
        originalHD = initial.exportHD ?? hd
        _hd = State(initialValue: initial.exportHD ?? hd)
    }

    @State private var firstRecipe: PhotoRecipe?
    private var dirty: Bool { hd != originalHD || firstRecipe.map { $0 != recipe } ?? false }

    var body: some View {
        GeometryReader { bounds in
            // Measure the presented content area, not the physical screen.
            // Keep navigation and completion outside the scrolling tool panel.
            let size = bounds.size
            let sideBySide = size.width >= 580 && (vertical == .compact || size.height < 440)
            VStack(spacing: 4) {
                header
                if sideBySide {
                    HStack(spacing: 8) {
                        canvas
                        scrollingControls.frame(width: min(316, size.width * 0.48))
                    }
                } else {
                    // Reserve space for the canvas *before* selecting the panel.
                    // An unconstrained scroll view would consume the photo's height.
                    canvas.frame(minHeight: max(0, (size.height - 114) * 0.45))
                    ViewThatFits(in: .vertical) {
                        controls.fixedSize(horizontal: false, vertical: true)
                        scrollingControls
                    }
                    .layoutPriority(1)
                }
                footer
            }
            .padding(.horizontal, 12).padding(.vertical, 4)
            .frame(width: size.width, height: size.height)
        }
        .background(sb.bg.ignoresSafeArea())
        .tint(sb.primary).foregroundStyle(sb.fg)
        .privacySensitive()
        .disabled(exporting)
        .overlay {
            if exporting {
                ZStack {
                    sb.overlay.ignoresSafeArea()
                    VStack(spacing: 16) {
                        ProgressView("Applying edits…").tint(sb.primary).foregroundStyle(sb.fg)
                        Button("Cancel", role: .cancel, action: cancelExport)
                            .buttonStyle(.bordered).tint(sb.primary)
                            .accessibilityIdentifier("photo-export-cancel")
                    }
                    .padding(24).background(sb.card, in: RoundedRectangle(cornerRadius: 18))
                }
            }
        }
        .overlay { if phase == .background { sb.bg.ignoresSafeArea() } }
        .interactiveDismissDisabled()
        .onDisappear(perform: cancelExport)
        .accessibilityAction(.escape) {
            if exporting { cancelExport() } else { requestClose() }
        }
        .alert("Couldn’t apply edits", isPresented: $exportFailed) {
            Button("OK", role: .cancel) {}
        } message: { Text("Try a smaller image or a shorter GIF. Your edits are still here.") }
        .alert("Discard edits?", isPresented: $exitState.confirming) {
            Button("Discard edits", role: .destructive) { requestClose(confirmed: true) }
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
            guard reader == nil else { return }
            let decoder = await PhotoPreviewSource.open(data)
            guard !Task.isCancelled else { return }
            guard let decoder else { failed = true; return }
            reader = decoder
            animated = decoder.animated
        }
        // Keep one render in flight. If a slider outruns it, show the result
        // and go straight to the latest value without queueing every tick.
        .task(id: reader != nil && displayed != PhotoPreviewRequest(recipe)) {
            guard let reader else { return }
            while !Task.isCancelled {
                let request = PhotoPreviewRequest(recipe)
                guard displayed != request else { break }
                let image = await reader.image(frame: request.frame)
                guard !Task.isCancelled else { return }
                let first = source == nil
                if let image {
                    let result = await reader.adjusted(image, look: request.look)
                    guard !Task.isCancelled else { return }
                    source = result
                } else {
                    source = nil
                }
                failed = source == nil
                displayed = request
                if first && !failed && tool == .text && recipe.labels.isEmpty { typeLabel() }
            }
        }
        .task(id: tool == .filters ? displayed?.frame : nil) {
            guard tool == .filters, let reader, let frame = displayed?.frame, frame != thumbnailFrame else { return }
            let next = await reader.thumbnails(frame: frame)
            guard !Task.isCancelled else { return }
            thumbnails = next
            thumbnailFrame = frame
        }
    }

    private var scrollingControls: some View {
        ScrollView { controls }
            .scrollBounceBehavior(.basedOnSize)
    }

    private func finishEditing() {
        if let close { close() } else { dismiss() }
    }

    private func requestClose(confirmed: Bool = false) {
        exitState.request(changed: dirty, busy: exporting, confirmed: confirmed, close: finishEditing)
    }

    private func cancelExport() {
        exportJob?.cancel()
        exportJob = nil
    }

    private func export() {
        guard !exporting else { return }
        guard dirty else { finishEditing(); return }
        var edits = recipe
        edits.exportHD = hd
        exportJob = Task {
            let result = await edits.export(data, hd: hd)
            // A new export may have started while an old encoder was finishing.
            guard !Task.isCancelled else { return }
            exportJob = nil
            guard let file = result else { exportFailed = true; return }
            apply(edits, file)
            finishEditing()
        }
    }

    private var header: some View {
        HStack(spacing: 4) {
            Button { requestClose() } label: {
                icon("xmark", "Cancel").foregroundStyle(sb.onSecondary).background(sb.secondary, in: Circle())
            }
            .accessibilityIdentifier("photo-editor-cancel")
            .keyboardShortcut(.cancelAction)
            Spacer(minLength: 0)
            Button { hd.toggle() } label: {
                Text("HD").font(.caption.bold()).dynamicTypeSize(...DynamicTypeSize.xxxLarge).fixedSize().padding(.horizontal, 3).padding(.vertical, 1)
                    .overlay(RoundedRectangle(cornerRadius: 4).stroke(lineWidth: 1.5))
                    .foregroundStyle(hd ? sb.primary : sb.fg).frame(width: 44, height: 44)
            }.accessibilityLabel("HD upload").accessibilityValue(hd ? "On" : "Off")
            ForEach([Tool.crop, .sticker, .text, .draw], id: \.self) { item in
                Button {
                    tool = item
                    if item == .text, recipe.labels.isEmpty { typeLabel() }
                } label: {
                    icon(item.icon, item.rawValue)
                        .foregroundStyle(tool == item ? sb.onPrimary : sb.onSecondary)
                        .background(tool == item ? sb.primary : sb.secondary, in: Circle())
                }.accessibilityAddTraits(tool == item ? .isSelected : [])
            }
        }.buttonStyle(.plain).zIndex(1)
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
                        .foregroundStyle(tool == item ? sb.primary : sb.fg)
                        .frame(minWidth: 52, minHeight: 44).contentShape(Rectangle())
                }.accessibilityAddTraits(tool == item ? .isSelected : [])
                    .accessibilityIdentifier("photo-tool-\(item.rawValue.lowercased())")
            }
            Spacer(minLength: 0)
            Button { export() } label: {
                Text("Done").minimumScaleFactor(0.7)
            }
            .buttonStyle(.sb(.primary, .medium, fill: false))
            .disabled(source == nil)
            .accessibilityIdentifier("photo-editor-done")
        }.padding(.top, 6)
    }

    private var canvas: some View {
        GeometryReader { geo in
            if let source, geo.size.width > 0, geo.size.height > 0 {
                let area = recipe.crop.fit(source.size, in: geo.size)
                viewport(source, area: area)
                    .frame(width: geo.size.width, height: geo.size.height)
            } else {
                Group {
                    if failed { Text("This image couldn’t be opened.") }
                    else { ProgressView() }
                }.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .clipped()
        .contentShape(Rectangle())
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
                if !edit.strokes.isEmpty {
                    PhotoMarks(edit: PhotoRecipe(crop: edit.crop, strokes: edit.strokes), source: image.size).equatable()
                }
                if tool == .draw && edit.strokes.count < 128 {
                    PhotoInkSurface(crop: edit.crop, source: image.size, inverse: edit.transform(image.size, area).inverted(),
                                    brush: brush, color: color, width: width * (brush == .pen ? 1 : 3) / p.size.width) { stroke in
                        history.change { $0.strokes.append(stroke) }
                    }
                }
                if !edit.labels.isEmpty {
                    PhotoMarks(edit: PhotoRecipe(crop: edit.crop, labels: edit.labels), source: image.size).equatable()
                }
            }
            .clipped()
            // Thick grid lines can completely hide a narrow panorama.
            .overlay { if tool == .crop && min(area.width, area.height) >= 36 { grid } }
            .accessibilityLabel(animated ? "GIF preview, first frame" : "Edited photo")
            .contentShape(Rectangle())
            .gesture(drag(image.size, area), including: tool == .draw ? .subviews : .all)
            .simultaneousGesture(MagnifyGesture().onChanged { value in
                guard tool == .crop else { return }
                history.begin()
                let base = pinch ?? recipe.crop.zoom
                pinch = base
                history.current.crop.zoom = min(6, max(1, base * value.magnification))
            }.onEnded { _ in
                guard tool == .crop else { return }
                pinch = nil
                if pan == nil { history.finish() }
            })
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
            // The same grid must stay visible over bright and dark pixels.
            path.addRect(CGRect(origin: .zero, size: size).insetBy(dx: 1, dy: 1))
            ctx.stroke(path, with: .color(sb.bg.opacity(0.85)), lineWidth: sb.highContrast ? 3 : 2)
            ctx.stroke(path, with: .color(sb.fg), lineWidth: sb.highContrast ? 1.5 : 0.75)
        }.allowsHitTesting(false)
    }

    private func drag(_ source: CGSize, _ area: CGSize) -> some Gesture {
        DragGesture(minimumDistance: 0).onChanged { value in
            guard tool == .crop || tool == .sticker || tool == .text else { return }
            let p = recipe.crop.placement(source, area)
            history.begin()
            switch tool {
            case .crop:
                let base = pan ?? p.delta
                pan = base
                history.current.crop.offset = CGSize(
                    width: (base.width + value.translation.width) / max(1, area.width),
                    height: (base.height + value.translation.height) / max(1, area.width))
            case .sticker, .text:
                let t = recipe.transform(source, area)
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
                    Slider(value: $width, in: 1...22).tint(sb.primary).accessibilityLabel("Thickness")
                    Circle().fill(brush == .blackout ? Color.black : Color(uiColor: PhotoRecipe.palette[color].1))
                        .frame(width: width, height: width)
                        .overlay(Circle().stroke(sb.input))
                        .frame(width: 24)
                }
                if recipe.strokes.count >= 128 { Text("Drawing limit reached. Undo a stroke to continue.").font(.caption) }
            case .text, .sticker:
                labelPanel
            case .trim:
                PhotoGIFTrim(data: data, selection: Binding(get: { recipe.selection }, set: { range in
                    history.change { $0.selection = range }
                }), source: reader)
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
                            RoundedRectangle(cornerRadius: 10).fill(sb.muted)
                                .frame(width: 62, height: 62)
                                .overlay {
                                    if let thumbnail = thumbnails[filter] {
                                        Image(uiImage: thumbnail).resizable().scaledToFill()
                                    }
                                }
                                .clipShape(RoundedRectangle(cornerRadius: 10))
                                .padding(3)
                                .overlay {
                                    if recipe.filter == filter { RoundedRectangle(cornerRadius: 13).stroke(sb.primary, lineWidth: 2) }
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
                            let selected = recipe.crop.preset == index
                            Button {
                                history.change { $0.crop.preset = index; $0.crop.offset = .zero }
                            } label: {
                                Text(StoryCrop.ratios[index].0).fixedSize()
                                    .padding(.horizontal, 12).padding(.vertical, 7)
                                    .foregroundStyle(selected ? sb.onPrimary : sb.onSecondary)
                                    .background(selected ? sb.primary : sb.secondary, in: Capsule())
                                    .frame(minHeight: 44).contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityAddTraits(selected ? .isSelected : [])
                        }
                    }
                }
            }
            slider("Straighten", \.crop.degrees, -45...45, unit: "°")
            HStack {
                sliderLabel("Zoom", "magnifyingglass")
                Slider(value: $history.current.crop.zoom, in: 1...6, onEditingChanged: sliding)
                    .tint(sb.primary).accessibilityLabel("Zoom")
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
                .tint(sb.primary).accessibilityLabel(label)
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
                            .overlay(Circle().stroke(sb.input, lineWidth: 1))
                            .padding(4)
                            .overlay(Circle().stroke(color == i ? sb.primary : .clear, lineWidth: 2))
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
                .tint(sb.primary).accessibilityLabel("Size")
            }
        }
        Text("Drag text and stickers to move them.").font(.caption).foregroundStyle(sb.mutedFg)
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

private struct PhotoMarks: View, Equatable {
    let edit: PhotoRecipe
    let source: CGSize

    var body: some View {
        Canvas { context, bounds in
            context.withCGContext { edit.drawMarks(in: $0, source: source, area: bounds) }
        }
        .allowsHitTesting(false)
    }
}

/// Isolate per-point updates in a transparent layer between the committed ink
/// and the labels. Publish just one change to the editor and undo history.
private struct PhotoInkSurface: View {
    let crop: StoryCrop
    let source: CGSize
    let inverse: CGAffineTransform
    let brush: PhotoRecipe.Brush
    let color: Int
    let width: CGFloat
    let commit: (PhotoRecipe.Stroke) -> Void
    @State private var stroke: PhotoRecipe.Stroke?
    @GestureState private var drawing = false

    var body: some View {
        Color.clear.contentShape(Rectangle())
            .overlay {
                if let stroke {
                    PhotoMarks(edit: PhotoRecipe(crop: crop, strokes: [stroke]), source: source)
                }
            }
            .gesture(DragGesture(minimumDistance: 0)
                .updating($drawing) { _, active, _ in active = true }
                .onChanged { value in
                    let point = value.location.applying(inverse)
                    if stroke == nil {
                        stroke = .init(brush: brush, color: color, width: width, points: [point])
                    } else if (stroke?.points.count ?? 0) < 2048, stroke?.points.last != point {
                        stroke?.points.append(point)
                    }
                }
                .onEnded { _ in finish() })
            .onChange(of: drawing) { _, active in if !active { finish() } }
    }

    private func finish() {
        guard let stroke else { return }
        self.stroke = nil
        commit(stroke)
    }
}
