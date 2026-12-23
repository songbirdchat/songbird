import SwiftUI

struct StoryCrop: Equatable, Sendable {
    static let ratios: [(String, CGFloat)] = [
        ("Original", 0), ("9:16", 9/16), ("4:5", 4/5), ("1:1", 1), ("3:2", 3/2), ("16:9", 16/9),
        ("5:4", 5/4), ("3:4", 3/4), ("4:3", 4/3)
    ]
    var preset = 0
    var turns = 0
    var flipped = false
    var degrees: Double = 0
    var zoom: CGFloat = 1
    // Translation measured in fractions of the crop width, independent of screen size.
    var offset = CGSize.zero
    var radians: CGFloat { CGFloat(degrees + Double(turns * 90)) * .pi / 180 }

    func fit(_ image: CGSize, in bounds: CGSize) -> CGSize {
        let native = image.width / image.height
        let ratio = preset == 0 ? (turns.isMultiple(of: 2) ? native : 1/native) : Self.ratios[preset].1
        let w = min(bounds.width, bounds.height * ratio)
        return CGSize(width: w, height: w / ratio)
    }

    // Work in the unrotated image axes. Project all four crop corners onto
    // each axis so even the most tilted frame can never pan past the edges.
    func placement(_ source: CGSize, _ crop: CGSize) -> (size: CGSize, delta: CGSize) {
        let c = cos(radians), s = sin(radians)
        let w = abs(c)*crop.width + abs(s)*crop.height
        let h = abs(s)*crop.width + abs(c)*crop.height
        let scale = zoom * max(w/source.width, h/source.height)
        let size = CGSize(width: source.width*scale, height: source.height*scale)
        let dx = max(0, (size.width-w)/2), dy = max(0, (size.height-h)/2)
        let x = min(dx, max(-dx, (c*offset.width + s*offset.height)*crop.width))
        let y = min(dy, max(-dy, (c*offset.height - s*offset.width)*crop.width))
        return (size, CGSize(width: x*c-y*s, height: x*s+y*c))
    }

    func render(_ image: UIImage) -> UIImage {
        let bounds = fit(image.size, in: CGSize(width: 1600, height: 1600))
        let crop = CGSize(width: max(1,bounds.width.rounded()), height: max(1,bounds.height.rounded()))
        let p = placement(image.size, crop)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        return UIGraphicsImageRenderer(size: crop, format: format).image { renderer in
            let ctx = renderer.cgContext
            ctx.interpolationQuality = .high
            ctx.translateBy(x: crop.width/2 + p.delta.width, y: crop.height/2 + p.delta.height)
            ctx.rotate(by: radians)
            ctx.scaleBy(x: flipped ? -1 : 1, y: 1)
            image.draw(in: CGRect(origin: CGPoint(x: -p.size.width/2, y: -p.size.height/2), size: p.size))
        }
    }
}

struct StoryPhotoEditor: View {
    let source: UIImage
    @State var crop: StoryCrop
    let apply: (StoryCrop, UIImage) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var anchor: CGSize?
    @State private var magnification: CGFloat = 1
    @State private var grid = true

    private func viewport(_ size: CGSize) -> some View {
        let area = crop.fit(source.size, in: size)
        let p = crop.placement(source.size, area)
        return Image(uiImage: source).resizable()
            .frame(width: p.size.width, height: p.size.height)
            .scaleEffect(x: crop.flipped ? -1 : 1, y: 1)
            .rotationEffect(.radians(crop.radians))
            .offset(p.delta)
            .frame(width: area.width, height: area.height)
            .clipped()
            .overlay {
                if grid {
                    Canvas { ctx, size in
                        var path = Path()
                        for fraction: CGFloat in [1/3, 2/3] {
                            let x = size.width*fraction, y = size.height*fraction
                            path.move(to: CGPoint(x:x,y:0))
                            path.addLine(to: CGPoint(x:x,y:size.height))
                            path.move(to: CGPoint(x:0,y:y))
                            path.addLine(to: CGPoint(x:size.width,y:y))
                        }
                        ctx.stroke(path, with: .color(.white.opacity(0.65)), lineWidth: 0.6)
                    }.border(.white.opacity(0.9))
                }
            }.contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 1).onChanged { v in
                let base = anchor ?? p.delta
                anchor = base
                crop.offset = CGSize(width: (base.width + v.translation.width)/max(1, area.width),
                                     height: (base.height + v.translation.height)/max(1, area.width))
            }.onEnded { _ in anchor = nil })
            .simultaneousGesture(MagnifyGesture().onChanged { v in
                crop.zoom = min(6, max(1, crop.zoom * v.magnification / magnification))
                magnification = v.magnification
            }.onEnded { _ in magnification = 1 })
            .frame(width: size.width, height: size.height)
    }

    @Environment(\.verticalSizeClass) private var vertical

    var body: some View {
        VStack(spacing: 12) {
            HStack {
                Button { dismiss() } label: { action("Cancel", "xmark") }
                Spacer()
                Button { crop = StoryCrop() } label: { action("Reset", "arrow.counterclockwise") }
                Spacer()
                Button { apply(crop, crop.render(source)); dismiss() } label: { action("Done", "checkmark").bold() }
            }
            if vertical == .compact {
                HStack {
                    GeometryReader { geo in viewport(geo.size) }
                    ScrollView { controls }.frame(width: 290)
                }
            } else {
                GeometryReader { geo in viewport(geo.size) }
                controls
            }
        }.padding().background(.black).preferredColorScheme(.dark).tint(.white).privacySensitive()
    }

    private func action(_ title: String, _ symbol: String) -> some View {
        ViewThatFits(in: .horizontal) {
            Text(title).fixedSize()
            Image(systemName: symbol)
        }
        .frame(minWidth: 44, minHeight: 44)
        .contentShape(Rectangle())
        .accessibilityLabel(title)
    }

    private var controls: some View {
        VStack(spacing: 8) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack {
                    ForEach(StoryCrop.ratios.indices, id: \.self) { i in
                        Button(StoryCrop.ratios[i].0) { crop.preset = i; crop.offset = .zero }
                            .buttonStyle(.borderedProminent).buttonBorderShape(.capsule)
                            .tint(crop.preset == i ? .indigo : .white.opacity(0.15))
                    }
                }
            }
            HStack {
                Button { crop.turns = (crop.turns+1)%4; crop.offset = .zero } label: { tool("Rotate", "rotate.right") }
                Spacer()
                Button { crop.flipped.toggle() } label: { tool("Flip", "arrow.left.and.right.righttriangle.left.righttriangle.right") }
                Spacer()
                Button { grid.toggle() } label: { tool("Grid", "grid") }
            }
            HStack {
                ViewThatFits(in: .horizontal) {
                    Text("Straighten").font(.caption).fixedSize()
                    Image(systemName: "level")
                }.accessibilityHidden(true)
                Slider(value: $crop.degrees, in: -45...45, step: 0.5).frame(minWidth: 112).accessibilityLabel("Straighten")
                Text(String(format: "%.1f°", crop.degrees)).monospacedDigit().font(.caption).fixedSize()
            }
            HStack {
                Image(systemName: "magnifyingglass")
                Slider(value: $crop.zoom, in: 1...6).accessibilityLabel("Zoom")
                Text(String(format: "%.1f×", crop.zoom)).monospacedDigit().font(.caption).fixedSize()
            }
        }
    }

    private func tool(_ title: String, _ symbol: String) -> some View {
        ViewThatFits(in: .horizontal) {
            Label(title, systemImage: symbol).fixedSize()
            Image(systemName: symbol)
        }
        .frame(maxWidth: .infinity, minHeight: 44)
        .contentShape(Rectangle())
        .accessibilityLabel(title)
    }
}
