import UIKit
import CoreImage
import ImageIO
import SongbirdCore

/// All positions and widths are in the original, upright photo's coordinates.
/// Reopening an item in an album always starts with its original pixels.
struct PhotoRecipe: Equatable, Sendable {
    enum Brush: String, CaseIterable { case pen = "Pen", highlight = "Highlight", blackout = "Blackout" }
    struct Stroke: Equatable, Sendable {
        var brush: Brush
        var color: Int
        var width: CGFloat
        var points: [CGPoint]
    }
    struct Label: Equatable, Sendable {
        var text: String
        var position: CGPoint
        var color: Int
        var size: CGFloat
    }

    enum Filter: String, CaseIterable {
        case none = "None", pop = "Pop", mono = "B&W", cool = "Cool", chrome = "Chrome", film = "Film"

        func applied(to image: CIImage) -> CIImage {
            switch self {
            case .none: return image
            case .pop: return image.applyingFilter("CIColorControls", parameters: [
                kCIInputSaturationKey: 1.45, kCIInputContrastKey: 1.13
            ])
            case .mono: return image.applyingFilter("CIPhotoEffectNoir")
            case .cool: return image.applyingFilter("CITemperatureAndTint", parameters: [
                "inputNeutral": CIVector(x: 6500, y: 0), "inputTargetNeutral": CIVector(x: 8500, y: 0)
            ])
            case .chrome: return image.applyingFilter("CIPhotoEffectChrome")
            case .film: return image.applyingFilter("CIPhotoEffectTransfer")
            }
        }
    }

    var exportHD: Bool?
    var selection: Range<Int>?
    var filter = Filter.none
    var crop = StoryCrop()
    var brightness = 0.0
    var contrast = 1.0
    var saturation = 1.0
    var strokes: [Stroke] = []
    var labels: [Label] = []

    static let palette: [(String, UIColor)] = [
        ("White", .white), ("Black", .black), ("Red", .systemRed), ("Orange", .systemOrange),
        ("Yellow", .systemYellow), ("Green", .systemMint), ("Blue", .systemBlue), ("Pink", .systemPink)
    ]

    /// Same mapping for paint, hit testing, preview and full-resolution export.
    func transform(_ source: CGSize, _ area: CGSize) -> CGAffineTransform {
        let p = crop.placement(source, area)
        return CGAffineTransform(translationX: area.width / 2 + p.delta.width, y: area.height / 2 + p.delta.height)
            .rotated(by: crop.radians)
            .scaledBy(x: crop.flipped ? -p.size.width : p.size.width, y: p.size.height)
            .translatedBy(x: -0.5, y: -0.5)
    }

    func drawMarks(in ctx: CGContext, source: CGSize, area: CGSize) {
        let t = transform(source, area)
        let side = crop.placement(source, area).size.width
        ctx.saveGState()
        defer { ctx.restoreGState() }
        ctx.setLineCap(.round)
        ctx.setLineJoin(.round)
        for stroke in strokes {
            guard let start = stroke.points.first?.applying(t) else { continue }
            let ink = stroke.brush == .blackout ? UIColor.black : Self.palette[stroke.color].1
            let width = stroke.width * side
            ctx.setStrokeColor(ink.withAlphaComponent(stroke.brush == .highlight ? 0.45 : 1).cgColor)
            ctx.setLineWidth(width)
            ctx.beginPath()
            ctx.move(to: start)
            for point in stroke.points.dropFirst() { ctx.addLine(to: point.applying(t)) }
            if stroke.points.count == 1 { ctx.addLine(to: start) }
            ctx.strokePath()
        }
        guard !labels.isEmpty else { return }
        UIGraphicsPushContext(ctx)
        defer { UIGraphicsPopContext() }
        for label in labels {
            let at = label.position.applying(t)
            let font = UIFont.systemFont(ofSize: side * label.size, weight: .bold)
            let text = NSAttributedString(string: label.text, attributes: [
                .font: font, .foregroundColor: Self.palette[label.color].1
            ])
            let size = text.size()
            let origin = CGPoint(x: at.x - size.width / 2, y: at.y - size.height / 2)
            ctx.saveGState()
            ctx.setShadow(offset: .zero, blur: font.pointSize / 9,
                          color: (label.color == 1 ? UIColor.white : .black).cgColor)
            text.draw(at: origin)
            ctx.restoreGState()
        }
    }

    private static let context = CIContext(options: [.cacheIntermediates: false])

    func adjusted(_ image: UIImage) -> UIImage? {
        guard filter != .none || brightness != 0 || contrast != 1 || saturation != 1 else { return image }
        guard let cg = image.cgImage else { return nil }
        let pixels = filter.applied(to: CIImage(cgImage: cg)).applyingFilter("CIColorControls", parameters: [
            kCIInputBrightnessKey: brightness, kCIInputContrastKey: contrast, kCIInputSaturationKey: saturation
        ])
        guard let result = Self.context.createCGImage(pixels, from: pixels.extent) else { return nil }
        return UIImage(cgImage: result)
    }

    func render(_ image: UIImage, maxSide: CGFloat) -> UIImage? {
        guard let source = adjusted(image), source.size.width > 0, source.size.height > 0 else { return nil }
        let bound = crop.fit(source.size, in: CGSize(width: maxSide, height: maxSide))
        let scale = min(1, source.size.width / crop.placement(source.size, bound).size.width)
        let area = CGSize(width: max(1, (bound.width * scale).rounded()), height: max(1, (bound.height * scale).rounded()))
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.preferredRange = .standard
        return UIGraphicsImageRenderer(size: area, format: format).image { renderer in
            let ctx = renderer.cgContext
            ctx.saveGState()
            ctx.interpolationQuality = .high
            ctx.concatenate(transform(source.size, area))
            source.draw(in: CGRect(x: 0, y: 0, width: 1, height: 1))
            ctx.restoreGState()
            drawMarks(in: ctx, source: source.size, area: area)
        }
    }

    /// Downsample at decode, including EXIF orientation. Never copy original metadata.
    static func decode(_ data: Data, limit: Int = 1400, frame: Int = 0) -> UIImage? {
        guard !data.isEmpty, data.count <= 100 * 1024 * 1024,
              let source = CGImageSourceCreateWithData(data as CFData, nil),
              frame >= 0, frame < CGImageSourceGetCount(source),
              let props = CGImageSourceCopyPropertiesAtIndex(source, frame, nil) as? [CFString: Any],
              let w = props[kCGImagePropertyPixelWidth] as? Int, let h = props[kCGImagePropertyPixelHeight] as? Int,
              w > 0, h > 0, w <= 65536, h <= 65536, w * h <= 128_000_000 else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: limit
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, frame, options as CFDictionary).map { UIImage(cgImage: $0) }
    }

    func export(_ data: Data, hd: Bool) async -> FileToSend? {
        if PhotoGIF.isAnimated(data) { return await PhotoGIF.export(data: data, recipe: self, hd: hd, selection: selection) }
        let limit = hd ? 4096 : 1600
        guard let image = Self.decode(data, limit: limit),
              let result = render(image, maxSide: CGFloat(limit)),
              let jpeg = result.jpegData(compressionQuality: hd ? 0.9 : 0.8) else { return nil }
        return FileToSend(bytes: jpeg, mime: "image/jpeg", name: "photo.jpg",
                          width: UInt32(result.size.width), height: UInt32(result.size.height),
                          durationMs: 0, voice: false, gif: false, waveform: Data(),
                          blurhash: await Blur.hash(of: result))
    }
}

/// A slider drag or a whole stroke is one step. History holds operations, never decoded images.
struct PhotoHistory {
    var current: PhotoRecipe
    private var start: PhotoRecipe?
    private var past: [PhotoRecipe] = []
    private var future: [PhotoRecipe] = []
    var canUndo: Bool { !past.isEmpty }
    var canRedo: Bool { !future.isEmpty }

    init(_ initial: PhotoRecipe = PhotoRecipe()) { current = initial }
    mutating func begin() { if start == nil { start = current } }
    mutating func finish() {
        defer { start = nil }
        guard let start, current != start else { return }
        past.append(start)
        if past.count > 32 { past.removeFirst() }
        future.removeAll()
    }
    mutating func change(_ update: (inout PhotoRecipe) -> Void) {
        begin()
        update(&current)
        finish()
    }
    mutating func undo() {
        finish()
        guard let entry = past.popLast() else { return }
        future.append(current)
        current = entry
    }
    mutating func redo() {
        finish()
        guard let entry = future.popLast() else { return }
        past.append(current)
        current = entry
    }
}
