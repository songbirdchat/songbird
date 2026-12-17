import Accelerate
import CoreImage
import SongbirdCore
import SwiftUI
import UIKit
import Vision

// The sticker maker's engine (D-0344): the subject lifted with Vision on the device, the mask
// the brush edits, crops, the die-cut outline and shadow, and the final render. Nothing here
// touches the network or keeps a file.

/// A value carried across a task boundary that the type system can't prove safe (Core
/// Graphics images are immutable).
struct Carried<T>: @unchecked Sendable {
    let value: T
}

/// One picture's subjects as Vision found them: the observation (to build a mask for any
/// set of them) and its map of which subject each spot belongs to.
final class FoundSubjects: @unchecked Sendable {
    let observation: VNInstanceMaskObservation
    private let handler: VNImageRequestHandler
    /// The instance under each spot of the map (0 is the background), rows top to bottom.
    let labels: [UInt8]
    let width: Int
    let height: Int

    var all: IndexSet { observation.allInstances }

    nonisolated init?(observation: VNInstanceMaskObservation, handler: VNImageRequestHandler) {
        let buffer = observation.instanceMask
        CVPixelBufferLockBaseAddress(buffer, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
        let w = CVPixelBufferGetWidth(buffer), h = CVPixelBufferGetHeight(buffer)
        let row = CVPixelBufferGetBytesPerRow(buffer)
        guard w > 0, h > 0, let base = CVPixelBufferGetBaseAddress(buffer) else { return nil }
        let bytes = base.assumingMemoryBound(to: UInt8.self)
        var out = [UInt8](repeating: 0, count: w * h)
        for y in 0 ..< h {
            for x in 0 ..< w { out[y * w + x] = bytes[y * row + x] }
        }
        self.observation = observation
        self.handler = handler
        labels = out
        width = w
        height = h
    }

    /// The subject at `p` (0…1 of the picture, top-left), nil on the background. A spot just
    /// off a subject's edge still picks it.
    nonisolated func instance(at p: CGPoint) -> Int? {
        let cx = Int(p.x * CGFloat(width)), cy = Int(p.y * CGFloat(height))
        let reach = max(1, max(width, height) / 60)
        var counts: [UInt8: Int] = [:]
        for y in max(0, cy - reach) ... min(height - 1, cy + reach) {
            for x in max(0, cx - reach) ... min(width - 1, cx + reach) {
                let l = labels[y * width + x]
                if l != 0 { counts[l, default: 0] += 1 }
            }
        }
        if cx >= 0, cy >= 0, cx < width, cy < height, labels[cy * width + cx] != 0 { return Int(labels[cy * width + cx]) }
        return counts.max { $0.value < $1.value }.map { Int($0.key) }
    }

    /// A greyscale mask (white kept) of `instances`, the picture's size.
    nonisolated func mask(_ instances: IndexSet) -> CGImage? {
        guard !instances.isEmpty, let buffer = try? observation.generateScaledMaskForImage(forInstances: instances, from: handler) else { return nil }
        let ci = CIImage(cvPixelBuffer: buffer)
        return MakerRender.context.createCGImage(ci, from: ci.extent, format: .L8, colorSpace: CGColorSpaceCreateDeviceGray())
    }

    /// Each subject's box (0…1, top-left).
    nonisolated func boxes() -> [Int: CGRect] {
        var lo: [Int: (Int, Int)] = [:], hi: [Int: (Int, Int)] = [:]
        for y in 0 ..< height {
            for x in 0 ..< width {
                let l = Int(labels[y * width + x])
                guard l != 0 else { continue }
                let a = lo[l] ?? (x, y), b = hi[l] ?? (x, y)
                lo[l] = (min(a.0, x), min(a.1, y))
                hi[l] = (max(b.0, x), max(b.1, y))
            }
        }
        var out: [Int: CGRect] = [:]
        for (l, a) in lo {
            guard let b = hi[l] else { continue }
            out[l] = CGRect(x: CGFloat(a.0) / CGFloat(width), y: CGFloat(a.1) / CGFloat(height), width: CGFloat(b.0 - a.0 + 1) / CGFloat(width), height: CGFloat(b.1 - a.1 + 1) / CGFloat(height))
        }
        return out
    }

    /// The subjects here that carry on `chosen` subjects of `earlier` (a frame before this one):
    /// for each, the one it overlaps most. Nil when one of them overlaps none (it can't be
    /// followed).
    nonisolated func following(_ chosen: IndexSet, of earlier: FoundSubjects) -> IndexSet? {
        guard earlier.width == width, earlier.height == height else { return nil }
        var overlap: [Int: [Int: Int]] = [:]
        for i in labels.indices {
            let a = Int(earlier.labels[i]), b = Int(labels[i])
            guard a != 0, b != 0, chosen.contains(a) else { continue }
            overlap[a, default: [:]][b, default: 0] += 1
        }
        var out = IndexSet()
        for c in chosen {
            guard let best = overlap[c]?.max(by: { $0.value < $1.value }) else { return nil }
            out.insert(best.key)
        }
        return out
    }
}

/// Lifting a picture's subject out of its background (iOS 17's foreground instance mask, on
/// the device only).
enum SubjectLift {
    /// The picture's subjects, or nil when none is found or Vision can't run here.
    nonisolated static func find(_ image: CGImage) async -> FoundSubjects? {
        let input = Carried(value: image)
        return await Task.detached(priority: .userInitiated) { () -> Carried<FoundSubjects?> in
            let request = VNGenerateForegroundInstanceMaskRequest()
            let handler = VNImageRequestHandler(cgImage: input.value, options: [:])
            do { try handler.perform([request]) } catch { return Carried(value: nil) }
            guard let result = request.results?.first, !result.allInstances.isEmpty else { return Carried(value: nil) }
            return Carried(value: FoundSubjects(observation: result, handler: handler))
        }.value.value
    }

    /// A greyscale mask of every subject, the picture's size (white kept); nil when none is found
    /// or Vision can't run here.
    nonisolated static func mask(_ image: CGImage) async -> CGImage? {
        guard let found = await find(image) else { return nil }
        let input = Carried(value: found)
        return await Task.detached(priority: .userInitiated) { Carried(value: input.value.mask(input.value.all)) }.value.value
    }

    /// The picture with only its subject kept, or nil when no subject is found.
    static func lifted(_ image: UIImage) async -> UIImage? {
        guard let cg = image.cgImage, let m = await mask(cg) else { return nil }
        let input = Carried(value: (cg, m))
        let out = await Task.detached { Carried(value: MakerRender.masked(input.value.0, input.value.1)) }.value.value
        return out.map { UIImage(cgImage: $0) }
    }
}

/// How the picture is cut to a shape, in the picture's own coordinates (0…1, top-left).
enum CropShape: Equatable {
    case none
    case square(CGRect)
    case circle(CGRect)
    case rounded(CGRect)
    case lasso([CGPoint])

    var name: String {
        switch self {
        case .none: "None"
        case .square: "Square"
        case .circle: "Circle"
        case .rounded: "Rounded"
        case .lasso: "Lasso"
        }
    }

    /// The shape's path in a picture `size` pixels big, top-left origin.
    func path(in size: CGSize) -> CGPath? {
        func r(_ n: CGRect) -> CGRect { CGRect(x: n.minX * size.width, y: n.minY * size.height, width: n.width * size.width, height: n.height * size.height) }
        switch self {
        case .none: return nil
        case .square(let n): return CGPath(rect: r(n), transform: nil)
        case .circle(let n): return CGPath(ellipseIn: r(n), transform: nil)
        case .rounded(let n):
            let rect = r(n)
            let c = min(rect.width, rect.height) * 0.22
            return CGPath(roundedRect: rect, cornerWidth: c, cornerHeight: c, transform: nil)
        case .lasso(let pts):
            guard pts.count > 2 else { return nil }
            let p = CGMutablePath()
            p.addLines(between: pts.map { CGPoint(x: $0.x * size.width, y: $0.y * size.height) })
            p.closeSubpath()
            return p
        }
    }
}

/// The outline's colour.
enum OutlineChoice: Equatable {
    case none, white, black
    case custom(UIColor)

    var color: UIColor? {
        switch self {
        case .none: nil
        case .white: .white
        case .black: .black
        case .custom(let c): c
        }
    }
}

/// The maker's fonts for text: a few with character, all on the device.
enum MakerFont: String, CaseIterable, Identifiable {
    case rounded, serif, marker, typewriter, chalk
    var id: String { rawValue }

    var name: String {
        switch self {
        case .rounded: "Bold"
        case .serif: "Classic"
        case .marker: "Marker"
        case .typewriter: "Typewriter"
        case .chalk: "Chalk"
        }
    }

    func ui(_ size: CGFloat) -> UIFont {
        switch self {
        case .rounded:
            let base = UIFont.systemFont(ofSize: size, weight: .heavy)
            return base.fontDescriptor.withDesign(.rounded).map { UIFont(descriptor: $0, size: size) } ?? base
        case .serif:
            let base = UIFont.systemFont(ofSize: size, weight: .bold)
            return base.fontDescriptor.withDesign(.serif).map { UIFont(descriptor: $0, size: size) } ?? base
        case .marker: return UIFont(name: "MarkerFelt-Wide", size: size) ?? .systemFont(ofSize: size, weight: .bold)
        case .typewriter: return UIFont(name: "AmericanTypewriter-Bold", size: size) ?? .monospacedSystemFont(ofSize: size, weight: .bold)
        case .chalk: return UIFont(name: "ChalkboardSE-Bold", size: size) ?? .systemFont(ofSize: size, weight: .bold)
        }
    }
}

/// A text or an emoji over the sticker. Where it sits is in the canvas's coordinates (0…1).
struct Overlay: Identifiable, Equatable {
    let id: UUID
    var text: String
    var emoji: Bool
    var font: MakerFont = .rounded
    var color: UIColor = .white
    /// How it's set off from the sticker: today's look is white with an automatic outline.
    var style = TextStyle.outline
    /// The outline's colour; nil picks black or white against the text.
    var outlineColor: UIColor?
    /// The outline's width, as a share of the type size in percent (thin 8 … bold 40).
    var outlineWidth: CGFloat = 22
    /// A label's colour; nil uses the text's colour.
    var background: UIColor?
    var center = CGPoint(x: 0.5, y: 0.78)
    var scale: CGFloat = 1
    var rotation: Double = 0
    /// How it moves in an animated sticker (D-0345).
    var motion = TextMotion.none

    init(text: String, emoji: Bool) {
        id = UUID()
        self.text = text
        self.emoji = emoji
        if emoji {
            center = CGPoint(x: 0.75, y: 0.25)
            style = .simple
        }
    }

    /// Its type size as a share of the canvas's width, before its own scale.
    var base: CGFloat { emoji ? 0.2 : 0.11 }
}

/// One brush stroke on the mask, in the picture's pixels (top-left origin): on one frame of a
/// clip, or on all of them.
struct Stroke: Equatable {
    var points: [CGPoint]
    var radius: CGFloat
    var erase: Bool
    var frame: Int?
}

/// A line drawn over the sticker, in the canvas's coordinates (0…1).
struct Doodle: Equatable {
    var points: [CGPoint]
    var color: UIColor
    /// Its width, as a share of the canvas's width.
    var width: CGFloat
}

/// How a text moves in an animated sticker: each loops once over the sticker's length, and
/// rests as placed.
enum TextMotion: String, CaseIterable, Identifiable {
    case none, pop, bounce, wave, pulse, blink
    var id: String { rawValue }

    var title: String {
        switch self {
        case .none: "Still"
        case .pop: "Pop in"
        case .bounce: "Bounce"
        case .wave: "Wave"
        case .pulse: "Pulse"
        case .blink: "Blink"
        }
    }

    /// Where the text is at `p` (0…1 of the loop): offset (share of the canvas's height),
    /// scale, turn (radians) and opacity.
    func pose(_ p: Double) -> (dy: CGFloat, scale: CGFloat, turn: Double, alpha: CGFloat) {
        switch self {
        case .none: return (0, 1, 0, 1)
        case .pop:
            // In over the first quarter with a small overshoot, then held.
            let x = min(1, p / 0.25)
            let back = 1 + 2.2 * pow(x - 1, 3) + 1.2 * pow(x - 1, 2)
            return (0, CGFloat(max(0, back)), 0, CGFloat(min(1, x * 2)))
        case .bounce: return (CGFloat(-abs(sin(2 * .pi * p)) * 0.05), 1, 0, 1)
        case .wave: return (0, 1, sin(2 * .pi * p) * 0.14, 1)
        case .pulse: return (0, CGFloat(1 + 0.1 * sin(4 * .pi * p)), 0, 1)
        case .blink: return (0, 1, 0, (p * 3).truncatingRemainder(dividingBy: 1) < 0.62 ? 1 : 0.12)
        }
    }
}

/// The maker's colour filters, applied to the picture before it's cut out.
enum MakerFilter: String, CaseIterable, Identifiable {
    case none, vivid, warm, cool, mono, noir, fade, instant
    var id: String { rawValue }

    var title: String {
        switch self {
        case .none: "Original"
        case .vivid: "Vivid"
        case .warm: "Warm"
        case .cool: "Cool"
        case .mono: "Mono"
        case .noir: "Noir"
        case .fade: "Fade"
        case .instant: "Instant"
        }
    }

    nonisolated func apply(_ image: CIImage) -> CIImage {
        switch self {
        case .none: return image
        case .vivid: return image.applyingFilter("CIColorControls", parameters: ["inputSaturation": 1.45, "inputContrast": 1.08])
        case .warm: return image.applyingFilter("CITemperatureAndTint", parameters: ["inputNeutral": CIVector(x: 6500, y: 0), "inputTargetNeutral": CIVector(x: 4800, y: 0)])
        case .cool: return image.applyingFilter("CITemperatureAndTint", parameters: ["inputNeutral": CIVector(x: 6500, y: 0), "inputTargetNeutral": CIVector(x: 9000, y: 0)])
        case .mono: return image.applyingFilter("CIPhotoEffectMono")
        case .noir: return image.applyingFilter("CIPhotoEffectNoir")
        case .fade: return image.applyingFilter("CIPhotoEffectFade")
        case .instant: return image.applyingFilter("CIPhotoEffectInstant")
        }
    }
}

extension StickerMotion {
    var title: String {
        switch self {
        case .bounce: "Bounce"
        case .wiggle: "Wiggle"
        case .pulse: "Pulse"
        case .spin: "Spin"
        case .shake: "Shake"
        case .float: "Float"
        case .pop: "Pop"
        case .jelly: "Jelly"
        }
    }

    /// The live preview's pose at `p` (0…1 of a loop), close to what the core makes: offset (a
    /// share of the side), scale x and y, turn (radians). Each starts at rest.
    func pose(_ p: Double) -> (dx: CGFloat, dy: CGFloat, sx: CGFloat, sy: CGFloat, turn: Double) {
        let s = sin(2 * .pi * p)
        switch self {
        case .bounce: return (0, CGFloat(-abs(sin(.pi * p)) * 0.12), 1, 1, 0)
        case .wiggle: return (0, 0, 1, 1, s * 0.16)
        case .pulse: return (0, 0, CGFloat(1 + 0.08 * (1 - cos(2 * .pi * p)) / 2 * 2), CGFloat(1 + 0.08 * (1 - cos(2 * .pi * p)) / 2 * 2), 0)
        case .spin: return (0, 0, 1, 1, 2 * .pi * p)
        case .shake: return (CGFloat(sin(6 * .pi * p) * 0.05), 0, 1, 1, 0)
        case .float: return (0, CGFloat(-(1 - cos(2 * .pi * p)) / 2 * 0.08), 1, 1, s * 0.03)
        case .pop:
            let k = p < 0.3 ? sin(.pi * p / 0.3) : 0
            return (0, 0, CGFloat(1 + 0.18 * k), CGFloat(1 + 0.18 * k), 0)
        case .jelly: return (0, 0, CGFloat(1 + 0.08 * s), CGFloat(1 - 0.08 * s), 0)
        }
    }

    /// Its loop's length for the preview, in seconds.
    var loopSeconds: Double {
        switch self {
        case .spin: 1.6
        case .float: 2.0
        case .shake: 0.9
        default: 1.2
        }
    }
}

/// Everything an edit can change: one step of undo.
struct EditState: Equatable {
    var useCutout = true
    /// The subjects kept, by Vision's instance numbers on the first frame; nil keeps them all.
    var picked: IndexSet?
    var strokes: [Stroke] = []
    var crop = CropShape.none
    var outline = OutlineChoice.white
    /// The outline's width, as a share of the picture's longer side.
    var thickness: CGFloat = 0.022
    var shadow = false
    var layers: [Overlay] = []
    var doodles: [Doodle] = []
    var filter = MakerFilter.none
    /// A clip's speed (25…400, 100 as it was) and whether it plays forth and back.
    var speed: UInt32 = 100
    var boomerang = false
    /// A still sticker's motion, made by the core as it's saved.
    var motion: StickerMotion?
}

/// Drawing a sticker: the same steps for the editor's preview and the final picture.
enum MakerRender {
    nonisolated static let context = CIContext(options: [.cacheIntermediates: false])
    /// The canvas round the picture, as a share of its longer side: room for the outline,
    /// the shadow and text past its edge.
    nonisolated static let pad: CGFloat = 0.14

    /// The canvas's size for a picture `w` × `h`.
    nonisolated static func canvas(_ w: CGFloat, _ h: CGFloat) -> CGSize {
        let p = pad * max(w, h)
        return CGSize(width: w + 2 * p, height: h + 2 * p)
    }

    /// The picture with `mask` applied, its size (no canvas, no effects).
    nonisolated static func masked(_ image: CGImage, _ mask: CGImage) -> CGImage? {
        let img = CIImage(cgImage: image)
        let m = CIImage(cgImage: mask).transformed(by: CGAffineTransform(scaleX: CGFloat(image.width) / CGFloat(mask.width), y: CGFloat(image.height) / CGFloat(mask.height)))
        let cut = img.applyingFilter("CIBlendWithMask", parameters: ["inputBackgroundImage": CIImage.empty(), "inputMaskImage": m])
        return context.createCGImage(cut, from: img.extent)
    }

    /// The sticker on its canvas at `scale` of the picture's pixels: the mask and the crop
    /// applied, then the outline and the shadow. Text and emoji are drawn over it after.
    nonisolated static func compose(image: CGImage, mask: CGImage, state: EditState, scale: CGFloat) -> CGImage? {
        let w = CGFloat(image.width) * scale, h = CGFloat(image.height) * scale
        let longest = max(w, h)
        let img = state.filter.apply(CIImage(cgImage: image)).transformed(by: CGAffineTransform(scaleX: scale, y: scale))
        var m = CIImage(cgImage: mask).transformed(by: CGAffineTransform(scaleX: w / CGFloat(mask.width), y: h / CGFloat(mask.height)))
        if let shape = cropMask(state.crop, size: CGSize(width: w, height: h)) {
            m = CIImage(cgImage: shape).applyingFilter("CIMultiplyCompositing", parameters: ["inputBackgroundImage": m])
        }
        let p = pad * longest
        let canvas = CGRect(x: -p, y: -p, width: w + 2 * p, height: h + 2 * p).integral
        let black = CIImage(color: .black).cropped(to: canvas)
        let shapeMask = m.cropped(to: CGRect(x: 0, y: 0, width: w, height: h)).composited(over: black)
        let cut = img.applyingFilter("CIBlendWithMask", parameters: ["inputBackgroundImage": CIImage.empty(), "inputMaskImage": shapeMask])
        var result = cut
        var outer = shapeMask
        if let color = state.outline.color, state.thickness > 0 {
            let r = max(1, state.thickness * longest)
            let grown = shapeMask
                .applyingFilter("CIMorphologyMaximum", parameters: ["inputRadius": r])
                .applyingGaussianBlur(sigma: max(0.6, r * 0.05))
                .cropped(to: canvas)
            let ring = CIImage(color: CIColor(color: color)).cropped(to: canvas)
                .applyingFilter("CIBlendWithMask", parameters: ["inputBackgroundImage": CIImage.empty(), "inputMaskImage": grown])
            result = cut.composited(over: ring)
            outer = grown
        }
        if state.shadow {
            let soft = outer.applyingGaussianBlur(sigma: 0.018 * longest)
                .transformed(by: CGAffineTransform(translationX: 0, y: -0.014 * longest))
                .cropped(to: canvas)
            let shade = CIImage(color: CIColor(red: 0, green: 0, blue: 0, alpha: 0.34)).cropped(to: canvas)
                .applyingFilter("CIBlendWithMask", parameters: ["inputBackgroundImage": CIImage.empty(), "inputMaskImage": soft])
            result = result.composited(over: shade)
        }
        return context.createCGImage(result, from: canvas)
    }

    /// The crop as a greyscale mask `size` big (Core Image's bottom-left origin).
    nonisolated static func cropMask(_ crop: CropShape, size: CGSize) -> CGImage? {
        guard let path = crop.path(in: size) else { return nil }
        let w = Int(size.width.rounded()), h = Int(size.height.rounded())
        guard w > 0, h > 0, let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue) else { return nil }
        ctx.setFillColor(gray: 0, alpha: 1)
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
        ctx.translateBy(x: 0, y: CGFloat(h))
        ctx.scaleBy(x: 1, y: -1)
        ctx.addPath(path)
        ctx.setFillColor(gray: 1, alpha: 1)
        ctx.fillPath()
        return ctx.makeImage()
    }

    /// Draws the lines, then the text and emoji, over a composed canvas `size` big; `phase`
    /// (0…1 of the loop) moves text that moves, nil leaves it as placed.
    @MainActor static func draw(_ layers: [Overlay], doodles: [Doodle] = [], in size: CGSize, phase: Double? = nil) {
        guard let ctx = UIGraphicsGetCurrentContext() else { return }
        for d in doodles where !d.points.isEmpty {
            ctx.saveGState()
            ctx.setStrokeColor(d.color.cgColor)
            ctx.setFillColor(d.color.cgColor)
            ctx.setLineWidth(d.width * size.width)
            ctx.setLineCap(.round)
            ctx.setLineJoin(.round)
            let pts = d.points.map { CGPoint(x: $0.x * size.width, y: $0.y * size.height) }
            if pts.count == 1, let p = pts.first {
                let r = d.width * size.width / 2
                ctx.fillEllipse(in: CGRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2))
            } else {
                ctx.addLines(between: pts)
                ctx.strokePath()
            }
            ctx.restoreGState()
        }
        for l in layers where !l.text.isEmpty {
            let pose = phase.map { l.motion.pose($0) } ?? (0, 1, 0, 1)
            let fontSize = l.base * size.width * l.scale
            ctx.saveGState()
            ctx.setAlpha(pose.alpha)
            ctx.translateBy(x: l.center.x * size.width, y: (l.center.y + pose.dy) * size.height)
            ctx.rotate(by: CGFloat(l.rotation + pose.turn))
            ctx.scaleBy(x: pose.scale, y: pose.scale)
            TextArt.draw(l, size: fontSize)
            ctx.restoreGState()
        }
    }
}

/// The maker's state: a picture or a clip's frames, the subject's mask for each, and every
/// edit, with undo and redo.
@MainActor
@Observable
final class MakerModel {
    /// The frame being edited, as shown.
    private(set) var image: UIImage?
    @ObservationIgnored private(set) var cg: CGImage?
    @ObservationIgnored private var frames: [CGImage] = []
    @ObservationIgnored private var subjects: [CGImage?] = []
    /// What Vision found in each frame, to choose subjects from.
    @ObservationIgnored private var found: [FoundSubjects?] = []
    /// The first frame's subjects' boxes (0…1), by instance.
    private(set) var subjectBoxes: [Int: CGRect] = [:]
    /// The chosen subjects of the first frame as an alpha mask, for the glow while choosing.
    private(set) var selectionAlpha: UIImage?
    /// A clip where a chosen subject couldn't be followed: some frames keep every subject.
    private(set) var loose = false
    /// The masks being made again after the choice of subjects changed.
    private(set) var choosing = false
    @ObservationIgnored private var chooser: Task<Void, Never>?
    /// How long each frame shows, in milliseconds (one entry for a still picture).
    private(set) var delays: [Int] = []
    private(set) var frameCount = 0
    /// The frame being edited.
    private(set) var current = 0
    private(set) var lifting = false
    /// Frames looked through for their subject, while lifting a clip.
    private(set) var lifted = 0
    private(set) var noSubject = false
    private(set) var hasSubject = false
    private(set) var state = EditState()
    private var past: [EditState] = []
    private var future: [EditState] = []
    /// The mask as the brush leaves it, drawn live while editing.
    private(set) var maskImage: UIImage?
    @ObservationIgnored private var mask: CGContext?
    /// The sticker as it will look (without text and lines), at preview size: the frame
    /// being edited.
    private(set) var preview: UIImage?
    /// A clip's every frame as it will look, at preview size, for the looping preview.
    private(set) var loop: [UIImage] = []
    @ObservationIgnored private var generation = 0
    @ObservationIgnored private var loopGeneration = 0
    @ObservationIgnored private var live: Stroke?
    @ObservationIgnored private var lifter: Task<Void, Never>?

    var canUndo: Bool { !past.isEmpty }
    var canRedo: Bool { !future.isEmpty }
    var pixelSize: CGSize { cg.map { CGSize(width: $0.width, height: $0.height) } ?? .zero }
    /// A clip (more than one frame), rather than a still picture.
    var animated: Bool { frameCount > 1 }
    /// Text that moves makes even a still picture an animated sticker.
    var textMoves: Bool { state.layers.contains { $0.motion != .none && !$0.text.isEmpty } }
    /// The loop's length as it plays, in seconds: a clip's at its speed (twice for a
    /// boomerang), else two seconds for moving text.
    var loopSeconds: Double {
        guard animated else { return 2 }
        let base = Double(delays.reduce(0, +)) / 1000 * 100 / Double(max(state.speed, 25))
        return state.boomerang ? base * 2 : base
    }

    /// Starts from a picture: decoded on the device (at most 1536 px a side for editing), then
    /// its subject looked for.
    func load(_ data: Data) async -> Bool {
        guard let picture = StickerPicture.decode(data, maxSide: 1536), let cg = picture.cgImage else { return false }
        await load(ClipFrames(frames: [cg], delays: [0]))
        return true
    }

    /// Starts from a clip's frames (or one picture): the subject looked for in each, the masks
    /// smoothed over time.
    func load(_ clip: ClipFrames) async {
        lifter?.cancel()
        frames = clip.frames
        delays = clip.delays
        frameCount = clip.frames.count
        subjects = Array(repeating: nil, count: frameCount)
        found = Array(repeating: nil, count: frameCount)
        subjectBoxes = [:]
        selectionAlpha = nil
        loose = false
        state = EditState()
        past = []
        future = []
        noSubject = false
        hasSubject = false
        loop = []
        show(0)
        lifting = true
        lifted = 0
        if frameCount == 1 {
            let f = await SubjectLift.find(clip.frames[0])
            found = [f]
            subjects = [await Self.maskOf(f, nil)]
            hasSubject = subjects[0] != nil
        } else if let all = await SubjectLift.findAll(clip.frames, progress: { [weak self] n in self?.lifted = n }), all.count == frameCount {
            found = all
            let made = await SubjectLift.masks(all, first: nil)
            if let masks = made.masks?.value, masks.count == frameCount {
                subjects = masks.map { Optional($0) }
                hasSubject = true
            }
        }
        if let f = found.first ?? nil { subjectBoxes = f.boxes() }
        updateSelection()
        lifting = false
        noSubject = !hasSubject
        rebuildMask()
        refreshLoop()
    }

    // MARK: Choosing subjects

    /// The first frame's subjects, left to right.
    var subjectOrder: [Int] { subjectBoxes.sorted { $0.value.minX < $1.value.minX }.map(\.key) }

    /// The subjects kept.
    var chosen: IndexSet { state.picked ?? (found.first ?? nil)?.all ?? [] }

    /// The subject at `p` (0…1 of the picture) on the first frame.
    func subject(at p: CGPoint) -> Int? { (found.first ?? nil)?.instance(at: p) }

    /// Keeps or drops subject `instance` as one step of undo. The last one kept can't be
    /// dropped (choose "Whole picture" for that). Returns what VoiceOver says, nil when
    /// nothing changed.
    @discardableResult func toggle(_ instance: Int) -> String? {
        guard let all = (found.first ?? nil)?.all, all.contains(instance) else { return nil }
        var next = chosen
        if next.contains(instance) {
            guard next.count > 1 else { return nil }
            next.remove(instance)
        } else {
            next.insert(instance)
        }
        edit { s in
            s.picked = next == all ? nil : next
            s.useCutout = true
            s.crop = .none
        }
        return describe(instance)
    }

    /// "Subject 2 of 3, selected".
    func describe(_ instance: Int) -> String {
        let order = subjectOrder
        let n = (order.firstIndex(of: instance) ?? 0) + 1
        return "Subject \(n) of \(order.count), \(chosen.contains(instance) ? "selected" : "not selected")"
    }

    nonisolated private static func maskOf(_ f: FoundSubjects?, _ picked: IndexSet?) async -> CGImage? {
        guard let f else { return nil }
        let input = Carried(value: (f, picked))
        return await Task.detached(priority: .userInitiated) { () -> Carried<CGImage?> in
            let (f, picked) = input.value
            let set = picked.map { $0.intersection(f.all) }.flatMap { $0.isEmpty ? nil : $0 } ?? f.all
            return Carried(value: f.mask(set))
        }.value.value
    }

    /// Makes every frame's mask again for the subjects now chosen.
    private func reselect() {
        chooser?.cancel()
        let picked = state.picked
        let found = found
        choosing = true
        chooser = Task {
            var masks: [CGImage?]
            var lost = false
            if found.count > 1 {
                let made = await SubjectLift.masks(found, first: picked)
                guard !Task.isCancelled, let m = made.masks?.value, m.count == found.count else { return }
                masks = m.map { Optional($0) }
                lost = made.loose
            } else {
                masks = [await Self.maskOf(found.first ?? nil, picked)]
            }
            guard !Task.isCancelled else { return }
            subjects = masks
            loose = lost && picked != nil
            choosing = false
            rebuildMask()
            refreshLoop()
            updateSelection()
        }
    }

    /// The glow's mask: the chosen subjects of the first frame.
    private func updateSelection() {
        guard let f = found.first ?? nil else { selectionAlpha = nil; return }
        let set = chosen
        let input = Carried(value: f)
        Task {
            let out = await Task.detached(priority: .userInitiated) { () -> Carried<CGImage?> in
                guard let m = input.value.mask(set) else { return Carried(value: nil) }
                let alpha = CIImage(cgImage: m).applyingFilter("CIMaskToAlpha")
                return Carried(value: MakerRender.context.createCGImage(alpha, from: alpha.extent))
            }.value.value
            selectionAlpha = out.map { UIImage(cgImage: $0) }
        }
    }

    /// Shows frame `i` for editing.
    func show(_ i: Int) {
        guard frames.indices.contains(i) else { return }
        current = i
        cg = frames[i]
        image = UIImage(cgImage: frames[i])
        rebuildMask()
    }

    // MARK: Edits

    /// Changes the state as one step of undo.
    func edit(_ change: (inout EditState) -> Void) {
        var next = state
        change(&next)
        guard next != state else { return }
        past.append(state)
        if past.count > 60 { past.removeFirst() }
        future = []
        apply(next)
    }

    func undo() {
        guard let last = past.popLast() else { return }
        future.append(state)
        apply(last)
    }

    func redo() {
        guard let next = future.popLast() else { return }
        past.append(state)
        apply(next)
    }

    private func apply(_ next: EditState) {
        let reselecting = next.picked != state.picked
        let maskChanged = next.useCutout != state.useCutout || next.strokes != state.strokes
        let looks = maskChanged || next.crop != state.crop || next.outline != state.outline || next.thickness != state.thickness || next.shadow != state.shadow || next.filter != state.filter
        state = next
        if reselecting { reselect(); return }
        if maskChanged { rebuildMask() } else { refresh() }
        if looks { refreshLoop() }
    }

    /// Changes a layer while it's dragged, without a step of undo each frame.
    func setLive(_ change: (inout EditState) -> Void) {
        change(&state)
    }

    // MARK: Mask

    /// Frame `i`'s mask: its subject (or all of it), then the strokes for it or for every frame.
    nonisolated private static func maskContext(width w: Int, height h: Int, subject: CGImage?, strokes: [Stroke], frame: Int) -> CGContext? {
        guard let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue) else { return nil }
        if let subject {
            ctx.draw(subject, in: CGRect(x: 0, y: 0, width: w, height: h))
        } else {
            ctx.setFillColor(gray: 1, alpha: 1)
            ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
        }
        // From here on, the picture's own top-left coordinates.
        ctx.translateBy(x: 0, y: CGFloat(h))
        ctx.scaleBy(x: 1, y: -1)
        ctx.setLineCap(.round)
        ctx.setLineJoin(.round)
        for s in strokes where s.frame == nil || s.frame == frame { draw(s, in: ctx) }
        return ctx
    }

    private func rebuildMask() {
        guard let cg else { return }
        let subject = state.useCutout ? subjects[safe: current] ?? nil : nil
        mask = Self.maskContext(width: cg.width, height: cg.height, subject: subject, strokes: state.strokes, frame: current)
        publishMask()
        refresh()
    }

    nonisolated private static func draw(_ s: Stroke, in ctx: CGContext, from: Int = 0) {
        ctx.setStrokeColor(gray: s.erase ? 0 : 1, alpha: 1)
        ctx.setFillColor(gray: s.erase ? 0 : 1, alpha: 1)
        ctx.setLineWidth(s.radius * 2)
        let pts = Array(s.points[max(0, from - 1)...])
        if pts.count == 1, let p = pts.first {
            ctx.fillEllipse(in: CGRect(x: p.x - s.radius, y: p.y - s.radius, width: s.radius * 2, height: s.radius * 2))
        } else {
            ctx.addLines(between: pts)
            ctx.strokePath()
        }
    }

    private func publishMask() {
        maskImage = mask?.makeImage().map { UIImage(cgImage: $0) }
    }

    /// Starts a brush stroke; on a clip, on this frame only or on every frame.
    func beginStroke(at p: CGPoint, radius: CGFloat, erase: Bool, allFrames: Bool = true) {
        live = Stroke(points: [p], radius: radius, erase: erase, frame: animated && !allFrames ? current : nil)
        if let mask, let live { Self.draw(live, in: mask) }
        publishMask()
    }

    func extendStroke(to p: CGPoint) {
        guard var s = live, let last = s.points.last, hypot(p.x - last.x, p.y - last.y) > 1 else { return }
        s.points.append(p)
        live = s
        if let mask { Self.draw(s, in: mask, from: s.points.count - 1) }
        publishMask()
    }

    func endStroke() {
        guard let s = live else { return }
        live = nil
        // The mask has it already: recorded for undo without drawing it again.
        past.append(state)
        future = []
        state.strokes.append(s)
        refresh()
        refreshLoop()
    }

    /// A stroke a second finger interrupted (a pinch): it's taken back.
    func cancelStroke() {
        guard live != nil else { return }
        live = nil
        rebuildMask()
    }

    // MARK: Crop

    /// Where the kept part of the picture is (0…1): the subject, or the whole picture.
    func keptBox() -> CGRect {
        guard let mask = mask?.makeImage() else { return CGRect(x: 0, y: 0, width: 1, height: 1) }
        let side = 96
        guard let ctx = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue) else { return CGRect(x: 0, y: 0, width: 1, height: 1) }
        ctx.draw(mask, in: CGRect(x: 0, y: 0, width: side, height: side))
        guard let data = ctx.data else { return CGRect(x: 0, y: 0, width: 1, height: 1) }
        let px = data.bindMemory(to: UInt8.self, capacity: side * side)
        var minX = side, minY = side, maxX = -1, maxY = -1
        for y in 0 ..< side {
            for x in 0 ..< side where px[y * side + x] > 127 {
                minX = min(minX, x); maxX = max(maxX, x)
                minY = min(minY, y); maxY = max(maxY, y)
            }
        }
        guard maxX >= minX, maxY >= minY else { return CGRect(x: 0, y: 0, width: 1, height: 1) }
        // Rows in memory run top to bottom.
        return CGRect(x: CGFloat(minX) / CGFloat(side), y: CGFloat(minY) / CGFloat(side), width: CGFloat(maxX - minX + 1) / CGFloat(side), height: CGFloat(maxY - minY + 1) / CGFloat(side))
    }

    /// A square (in pixels) round the kept part, a little larger, in 0…1 of each side.
    func shapeBox() -> CGRect {
        let b = keptBox()
        let size = pixelSize
        guard size.width > 0, size.height > 0 else { return b }
        // Round what's kept, but never past the picture's edges (a shape cut off by the
        // picture's side isn't the shape any more).
        let side = min(max(b.width * size.width, b.height * size.height) * 1.08, min(size.width, size.height))
        let cx = min(max(b.midX * size.width, side / 2), size.width - side / 2)
        let cy = min(max(b.midY * size.height, side / 2), size.height - side / 2)
        return CGRect(x: (cx - side / 2) / size.width, y: (cy - side / 2) / size.height, width: side / size.width, height: side / size.height)
    }

    // MARK: Rendering

    /// Draws the frame being edited again, off the main thread; the newest request wins.
    func refresh() {
        guard let cg, let m = mask?.makeImage() else { return }
        generation &+= 1
        let mine = generation
        let s = state
        let scale = min(1, 720 / CGFloat(max(cg.width, cg.height)))
        let input = Carried(value: (cg, m))
        Task {
            let out = await Task.detached(priority: .userInitiated) {
                Carried(value: MakerRender.compose(image: input.value.0, mask: input.value.1, state: s, scale: scale))
            }.value.value
            guard mine == generation, let out else { return }
            preview = UIImage(cgImage: out)
        }
    }

    /// Draws a clip's every frame again for the looping preview, a moment after the last
    /// change (so a slider being dragged doesn't redraw sixty frames each step).
    func refreshLoop() {
        guard animated else { return }
        loopGeneration &+= 1
        let mine = loopGeneration
        let s = state
        let input = Carried(value: (frames, subjects))
        Task {
            try? await Task.sleep(for: .milliseconds(220))
            guard mine == loopGeneration else { return }
            let out = await Task.detached(priority: .userInitiated) { () -> Carried<[CGImage]> in
                let (frames, subjects) = input.value
                var images: [CGImage] = []
                for (i, f) in frames.enumerated() {
                    let scale = min(1, 360 / CGFloat(max(f.width, f.height)))
                    let subject = s.useCutout ? subjects[i] : nil
                    guard let m = MakerModel.maskContext(width: f.width, height: f.height, subject: subject, strokes: s.strokes, frame: i)?.makeImage(),
                          let c = MakerRender.compose(image: f, mask: m, state: s, scale: scale) else { continue }
                    images.append(c)
                }
                return Carried(value: images)
            }.value.value
            guard mine == loopGeneration else { return }
            loop = out.map { UIImage(cgImage: $0) }
        }
    }

    /// The finished still sticker as a PNG, at the picture's full editing size, lines, text and
    /// emoji drawn in (as placed).
    func render() async -> Data? {
        guard let cg, let m = mask?.makeImage() else { return nil }
        let s = state
        let input = Carried(value: (cg, m))
        guard let base = await Task.detached(priority: .userInitiated, operation: {
            Carried(value: MakerRender.compose(image: input.value.0, mask: input.value.1, state: s, scale: 1))
        }).value.value else { return nil }
        let size = CGSize(width: base.width, height: base.height)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = false
        return UIGraphicsImageRenderer(size: size, format: format).pngData { _ in
            UIImage(cgImage: base).draw(in: CGRect(origin: .zero, size: size))
            MakerRender.draw(s.layers, doodles: s.doodles, in: size)
        }
    }

    /// The finished animated sticker's frames for the core: every frame composed (or the still
    /// picture 30 times, for moving text), its lines and text drawn at its moment in the loop,
    /// at most 512 px a side, as straight (not premultiplied) RGBA.
    func renderFrames() async -> [StickerFrame]? {
        let s = state
        let clip: [CGImage]
        let subs: [CGImage?]
        let times: [Int]
        if animated {
            clip = frames
            subs = subjects
            times = delays
        } else {
            guard let only = frames.first else { return nil }
            clip = Array(repeating: only, count: 30)
            subs = Array(repeating: subjects.first ?? nil, count: 30)
            times = Array(repeating: 66, count: 30)
        }
        let total = Double(max(1, times.reduce(0, +)))
        let input = Carried(value: (clip, subs))
        let repeated = !animated
        let bases = await Task.detached(priority: .userInitiated) { () -> Carried<[CGImage]> in
            let (clip, subs) = input.value
            var out: [CGImage] = []
            var still: CGImage?
            for (i, f) in clip.enumerated() {
                // A still picture is composed once.
                if repeated, let still { out.append(still); continue }
                let canvas = MakerRender.canvas(CGFloat(f.width), CGFloat(f.height))
                let scale = min(1, 512 / max(canvas.width, canvas.height))
                guard let m = MakerModel.maskContext(width: f.width, height: f.height, subject: s.useCutout ? subs[i] : nil, strokes: s.strokes, frame: i)?.makeImage(),
                      let c = MakerRender.compose(image: f, mask: m, state: s, scale: scale) else { return Carried(value: []) }
                out.append(c)
                still = c
            }
            return Carried(value: out)
        }.value.value
        guard bases.count == clip.count, let first = bases.first else { return nil }
        let size = CGSize(width: first.width, height: first.height)
        var result: [StickerFrame] = []
        var elapsed = 0
        for (i, base) in bases.enumerated() {
            let phase = Double(elapsed) / total
            elapsed += times[i]
            guard let rgba = Self.straightRGBA(base, size: size, draw: { MakerRender.draw(s.layers, doodles: s.doodles, in: size, phase: phase) }) else { return nil }
            result.append(StickerFrame(rgba: rgba, width: UInt32(size.width), height: UInt32(size.height), delayMs: UInt32(max(1, times[i]))))
        }
        return result
    }

    /// A frame drawn with `draw` over it, as straight RGBA bytes.
    private static func straightRGBA(_ base: CGImage, size: CGSize, draw: () -> Void) -> Data? {
        let w = Int(size.width), h = Int(size.height)
        guard let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        ctx.clear(CGRect(x: 0, y: 0, width: w, height: h))
        ctx.draw(base, in: CGRect(x: 0, y: 0, width: w, height: h))
        // UIKit's drawing (text) in top-left coordinates.
        ctx.translateBy(x: 0, y: CGFloat(h))
        ctx.scaleBy(x: 1, y: -1)
        UIGraphicsPushContext(ctx)
        draw()
        UIGraphicsPopContext()
        guard let data = ctx.data else { return nil }
        var buffer = vImage_Buffer(data: data, height: vImagePixelCount(h), width: vImagePixelCount(w), rowBytes: w * 4)
        guard vImageUnpremultiplyData_RGBA8888(&buffer, &buffer, vImage_Flags(kvImageNoFlags)) == kvImageNoError else { return nil }
        return Data(bytes: data, count: w * h * 4)
    }
}

extension Array {
    subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil }
}
