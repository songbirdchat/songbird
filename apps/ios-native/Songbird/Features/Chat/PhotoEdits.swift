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
        guard !Task.isCancelled else { return nil }
        guard filter != .none || brightness != 0 || contrast != 1 || saturation != 1 else { return image }
        guard let cg = image.cgImage else { return nil }
        var pixels = filter.applied(to: CIImage(cgImage: cg))
        if brightness != 0 || contrast != 1 || saturation != 1 {
            pixels = pixels.applyingFilter("CIColorControls", parameters: [
                kCIInputBrightnessKey: brightness, kCIInputContrastKey: contrast, kCIInputSaturationKey: saturation
            ])
        }
        guard !Task.isCancelled, let result = Self.context.createCGImage(pixels, from: pixels.extent),
              !Task.isCancelled else { return nil }
        return UIImage(cgImage: result)
    }

    func render(_ image: UIImage, maxSide: CGFloat) -> UIImage? {
        guard (1...4096).contains(maxSide), let source = adjusted(image),
              source.size.width > 0, source.size.height > 0 else { return nil }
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

    static func source(_ data: Data) -> CGImageSource? {
        guard !Task.isCancelled, !data.isEmpty, data.count <= 100 * 1024 * 1024 else { return nil }
        if data.starts(with: "GIF8".utf8), GifFrames.dimensions(data) == nil { return nil }
        return CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary)
    }

    /// Downsample at decode, including EXIF orientation. Never copy original metadata.
    static func decode(_ data: Data, limit: Int = 1400, frame: Int = 0) -> UIImage? {
        guard let source = source(data) else { return nil }
        return decode(source, limit: limit, frame: frame)
    }

    static func decode(_ source: CGImageSource, limit: Int, frame: Int) -> UIImage? {
        guard !Task.isCancelled, (1...4096).contains(limit),
              frame >= 0, frame < CGImageSourceGetCount(source),
              let props = CGImageSourceCopyPropertiesAtIndex(source, frame, nil) as? [CFString: Any],
              let w = props[kCGImagePropertyPixelWidth] as? Int, let h = props[kCGImagePropertyPixelHeight] as? Int,
              w > 0, h > 0, w <= 65536, h <= 65536, w * h <= 128_000_000 else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceShouldCache: false,
            kCGImageSourceThumbnailMaxPixelSize: limit
        ]
        guard !Task.isCancelled, let image = CGImageSourceCreateThumbnailAtIndex(source, frame, options as CFDictionary),
              !Task.isCancelled else { return nil }
        return UIImage(cgImage: image)
    }

    static func thumbnail(_ image: UIImage, side: CGFloat) -> UIImage {
        let scale = side / max(image.size.width, image.size.height)
        guard scale < 1 else { return image }
        let size = CGSize(width: max(1, (image.size.width * scale).rounded()),
                          height: max(1, (image.size.height * scale).rounded()))
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.preferredRange = .standard
        return UIGraphicsImageRenderer(size: size, format: format).image { _ in
            image.draw(in: CGRect(origin: .zero, size: size))
        }
    }

    func export(_ data: Data, hd: Bool) async -> FileToSend? {
        guard !Task.isCancelled else { return nil }
        let job = Task.detached(priority: .userInitiated) { () -> FileToSend? in
            guard let source = Self.source(data), !Task.isCancelled else { return nil }
            if data.starts(with: "GIF8".utf8), CGImageSourceGetCount(source) != 1 {
                return PhotoGIF.write(source: source, byteCount: data.count, recipe: self, hd: hd, selection: selection)
            }
            // Drop full-size bitmaps before asking the main actor for a blurhash.
            let rendered = autoreleasepool { () -> (Data, CGSize, UIImage)? in
                let limit = hd ? 4096 : 1600
                guard let image = Self.decode(source, limit: limit, frame: 0),
                      let result = render(image, maxSide: CGFloat(limit)), !Task.isCancelled,
                      let jpeg = result.jpegData(compressionQuality: hd ? 0.9 : 0.8), !Task.isCancelled else { return nil }
                return (jpeg, result.size, Self.thumbnail(result, side: 32))
            }
            guard let (jpeg, size, small) = rendered, !Task.isCancelled else { return nil }
            let blurhash = await Blur.hash(of: small)
            guard !Task.isCancelled else { return nil }
            return FileToSend(bytes: jpeg, mime: "image/jpeg", name: "photo.jpg",
                              width: UInt32(size.width), height: UInt32(size.height),
                              durationMs: 0, voice: false, gif: false, waveform: Data(), blurhash: blurhash)
        }
        return await withTaskCancellationHandler { await job.value } onCancel: { job.cancel() }
    }
}

/// One decoder per editor. Actor isolation serializes slider work, GIF seeking
/// and strip generation. Cancelled requests never start another expensive draw.
actor PhotoPreviewSource {
    private let source: CGImageSource
    private let byteCount: Int
    nonisolated let animated: Bool
    private var last: (frame: Int, limit: Int, image: UIImage)?
    private var cachedStrip: PhotoGIF.Strip?

    private init?(_ data: Data) {
        guard let source = PhotoRecipe.source(data), !Task.isCancelled else { return nil }
        self.source = source
        byteCount = data.count
        animated = data.starts(with: "GIF8".utf8) && CGImageSourceGetCount(source) != 1
    }

    static func open(_ data: Data) async -> PhotoPreviewSource? {
        guard !Task.isCancelled else { return nil }
        let job = Task.detached(priority: .userInitiated) { PhotoPreviewSource(data) }
        return await withTaskCancellationHandler { await job.value } onCancel: { job.cancel() }
    }

    func image(frame: Int = 0, limit: Int = 1400) -> UIImage? {
        guard !Task.isCancelled else { return nil }
        if let last, last.frame == frame, last.limit == limit { return last.image }
        guard let image = autoreleasepool(invoking: { PhotoRecipe.decode(source, limit: limit, frame: frame) }) else { return nil }
        last = (frame, limit, image)
        return image
    }

    func adjusted(_ image: UIImage, look: PhotoRecipe) -> UIImage? {
        guard !Task.isCancelled else { return nil }
        return autoreleasepool { look.adjusted(image) }
    }

    func thumbnails(frame: Int = 0) -> [PhotoRecipe.Filter: UIImage] {
        guard !Task.isCancelled, let original = image(frame: frame) else { return [:] }
        let small = PhotoRecipe.thumbnail(original, side: 180)
        var thumbnails: [PhotoRecipe.Filter: UIImage] = [:]
        for filter in PhotoRecipe.Filter.allCases {
            guard !Task.isCancelled else { return [:] }
            thumbnails[filter] = adjusted(small, look: PhotoRecipe(filter: filter))
        }
        return thumbnails
    }

    func strip() -> PhotoGIF.Strip? {
        guard !Task.isCancelled, animated else { return nil }
        if let cachedStrip { return cachedStrip }
        cachedStrip = PhotoGIF.strip(source: source, byteCount: byteCount)
        return cachedStrip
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
