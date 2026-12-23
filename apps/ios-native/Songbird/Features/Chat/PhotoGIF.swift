import ImageIO
import SwiftUI
import SongbirdCore
import UniformTypeIdentifiers

/// Read one composited frame at a time. Only timing and looping are carried into the new file.
enum PhotoGIF {
    private static let cap = 16 * 1024 * 1024

    static func isAnimated(_ data: Data) -> Bool {
        guard data.starts(with: "GIF8".utf8) else { return false }
        // Never silently flatten a GIF outside the editing budget.
        guard data.count <= cap, let source = CGImageSourceCreateWithData(data as CFData, nil) else { return true }
        return CGImageSourceGetCount(source) != 1
    }

    private static func editableCount(_ src: CGImageSource, byteCount: Int) -> Int? {
        guard !Task.isCancelled, byteCount <= cap, CGImageSourceGetType(src) == UTType.gif.identifier as CFString,
              let meta = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any],
              let w = meta[kCGImagePropertyPixelWidth] as? Int,
              let h = meta[kCGImagePropertyPixelHeight] as? Int,
              (1...2048).contains(w), (1...2048).contains(h) else { return nil }
        let count = CGImageSourceGetCount(src)
        guard (2...180).contains(count), w * h * count <= 48_000_000 else { return nil }
        return count
    }

    private static func delay(_ src: CGImageSource, _ i: Int) -> Double {
        let p = CGImageSourceCopyPropertiesAtIndex(src, i, nil) as? [CFString: Any]
        let gif = p?[kCGImagePropertyGIFDictionary] as? [CFString: Any]
        return (gif?[kCGImagePropertyGIFUnclampedDelayTime] as? Double) ??
            (gif?[kCGImagePropertyGIFDelayTime] as? Double) ?? 0.1
    }

    static func export(data: Data, recipe: PhotoRecipe, hd: Bool, selection: Range<Int>? = nil) async -> FileToSend? {
        guard !Task.isCancelled, data.count <= cap, data.starts(with: "GIF8".utf8) else { return nil }
        let job = Task.detached(priority: .userInitiated) { () -> FileToSend? in
            guard let source = PhotoRecipe.source(data) else { return nil }
            return write(source: source, byteCount: data.count, recipe: recipe, hd: hd, selection: selection)
        }
        return await withTaskCancellationHandler { await job.value } onCancel: { job.cancel() }
    }

    static func write(source src: CGImageSource, byteCount: Int, recipe: PhotoRecipe,
                      hd: Bool, selection: Range<Int>?) -> FileToSend? {
        guard let count = editableCount(src, byteCount: byteCount) else { return nil }
        let range = selection ?? 0..<count
        guard range.lowerBound >= 0, range.upperBound <= count, range.count >= 2 else { return nil }
        let bytes = NSMutableData()
        guard let writer = CGImageDestinationCreateWithData(bytes, UTType.gif.identifier as CFString, range.count, nil) else { return nil }
        let meta = CGImageSourceCopyProperties(src, nil) as? [CFString: Any]
        let gif = meta?[kCGImagePropertyGIFDictionary] as? [CFString: Any]
        if let loops = gif?[kCGImagePropertyGIFLoopCount] as? Int {
            CGImageDestinationSetProperties(writer, [kCGImagePropertyGIFDictionary: [
                kCGImagePropertyGIFLoopCount: loops
            ]] as CFDictionary)
        }
        var width = 0, height = 0
        let limit = hd ? 1024 : 768
        let uncropped = recipe.crop == StoryCrop()
        let noMarks = recipe.strokes.isEmpty && recipe.labels.isEmpty
        for i in range {
            guard !Task.isCancelled else { return nil }
            let ok = autoreleasepool {
                // For an uncropped frame, downsample before the filter pass.
                // A trim-only export needs no second full-size renderer.
                guard let image = PhotoRecipe.decode(src, limit: uncropped ? limit : 2048, frame: i) else { return false }
                let rendered = uncropped && noMarks ? recipe.adjusted(image) : recipe.render(image, maxSide: CGFloat(limit))
                guard let output = rendered?.cgImage, !Task.isCancelled else { return false }
                if width == 0 { width = output.width; height = output.height }
                guard output.width == width, output.height == height,
                      width * height * range.count <= 48_000_000 else { return false }
                let seconds = delay(src, i)
                CGImageDestinationAddImage(writer, output, [kCGImagePropertyGIFDictionary: [
                    kCGImagePropertyGIFUnclampedDelayTime: seconds, kCGImagePropertyGIFDelayTime: seconds
                ]] as CFDictionary)
                return bytes.length <= cap
            }
            guard ok else { return nil }
        }
        guard !Task.isCancelled, CGImageDestinationFinalize(writer),
              !Task.isCancelled, bytes.length <= cap else { return nil }
        let result = bytes as Data
        guard let check = PhotoRecipe.source(result),
              editableCount(check, byteCount: result.count) == range.count else { return nil }
        return FileToSend(bytes: result, mime: "image/gif", name: "animation.gif",
                          width: UInt32(width), height: UInt32(height), durationMs: 0,
                          voice: false, gif: true, waveform: Data(), blurhash: "")
    }

    struct Strip: Sendable {
        let stills: [UIImage]
        let delays: [Double]
    }

    static func strip(_ data: Data) async -> Strip? {
        guard data.count <= cap, data.starts(with: "GIF8".utf8),
              let decoder = await PhotoPreviewSource.open(data) else { return nil }
        return await decoder.strip()
    }

    static func strip(source src: CGImageSource, byteCount: Int) -> Strip? {
        guard let count = editableCount(src, byteCount: byteCount) else { return nil }
        var frames: [UIImage] = []
        var previousIndex = -1
        for i in 0..<8 {
            guard !Task.isCancelled else { return nil }
            let index = i * (count - 1) / 7
            if index == previousIndex, let previous = frames.last {
                frames.append(previous)
                continue
            }
            guard let image = autoreleasepool(invoking: { PhotoRecipe.decode(src, limit: 112, frame: index) }) else { return nil }
            frames.append(image)
            previousIndex = index
        }
        var delays: [Double] = []
        delays.reserveCapacity(count)
        for i in 0..<count {
            guard !Task.isCancelled else { return nil }
            delays.append(delay(src, i))
        }
        return Strip(stills: frames, delays: delays)
    }
}

struct PhotoGIFTrim: View {
    let data: Data
    @Binding var selection: Range<Int>?
    var source: PhotoPreviewSource?
    @State private var strip: PhotoGIF.Strip?
    @State private var failed = false

    var body: some View {
        VStack(spacing: 4) {
            if let strip {
                let count = strip.delays.count
                let range = selection.flatMap { value in
                    value.lowerBound >= 0 && value.upperBound <= count && value.count >= 2 ? value : nil
                } ?? 0..<count
                GeometryReader { geo in
                    let step = max(1, geo.size.width - 44) / CGFloat(count)
                    ZStack(alignment: .leading) {
                        HStack(spacing: 0) {
                            ForEach(strip.stills.indices, id: \.self) { i in
                                strip.stills[i].asThumbnail
                            }
                        }.padding(.horizontal, 22)
                        Rectangle().fill(.black.opacity(0.65)).frame(width: 22 + step * CGFloat(range.lowerBound))
                        Rectangle().fill(.black.opacity(0.65))
                            .frame(width: 22 + step * CGFloat(count - range.upperBound))
                            .frame(maxWidth: .infinity, alignment: .trailing)
                        handle(true, range, count, step)
                        handle(false, range, count, step)
                    }.coordinateSpace(name: "gifStrip").clipShape(RoundedRectangle(cornerRadius: 9))
                }.frame(height: 44)
                let duration = String(format: "%.2f s", strip.delays[range].reduce(0, +))
                let size = ByteCountFormatter.string(fromByteCount: Int64(data.count), countStyle: .file)
                HStack {
                    ViewThatFits(in: .horizontal) {
                        Text("\(duration) · \(size) original").fixedSize()
                        Text("\(duration) · \(size)").fixedSize()
                        Text(duration).fixedSize()
                    }.monospacedDigit().accessibilityLabel("\(duration), \(size) original")
                    Spacer()
                    if selection != nil {
                        Button { selection = nil } label: {
                            ViewThatFits(in: .horizontal) {
                                Text("Full GIF").fixedSize()
                                Image(systemName: "arrow.counterclockwise")
                            }.frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
                        }.accessibilityLabel("Full GIF")
                    }
                }.font(.caption)
            } else if failed {
                Text("This GIF can’t be trimmed. Try a smaller file.").font(.caption)
            }
        }
        .task(id: data) {
            let result: PhotoGIF.Strip?
            if let source { result = await source.strip() }
            else { result = await PhotoGIF.strip(data) }
            guard !Task.isCancelled else { return }
            strip = result
            failed = result == nil
        }
    }

    private func handle(_ first: Bool, _ range: Range<Int>, _ count: Int, _ step: CGFloat) -> some View {
        let frame = first ? range.lowerBound : range.upperBound
        func move(_ n: Int) {
            let updated = first ? min(max(0, n), range.upperBound - 2)..<range.upperBound
                                : range.lowerBound..<max(range.lowerBound + 2, min(count, n))
            if updated != range { selection = updated == 0..<count ? nil : updated }
        }
        return Image(systemName: first ? "chevron.left" : "chevron.right")
            .font(.caption.bold()).foregroundStyle(.black)
            .frame(width: 18, height: 44).background(.white, in: RoundedRectangle(cornerRadius: 6))
            .frame(width: 44).contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0, coordinateSpace: .named("gifStrip")).onChanged {
                move(Int((($0.location.x - 22) / step).rounded()))
            })
            .accessibilityLabel(first ? "First frame" : "Last frame")
            .accessibilityValue(String(first ? frame + 1 : frame))
            .accessibilityAdjustableAction { move(frame + ($0 == .increment ? 1 : -1)) }
            .offset(x: CGFloat(frame) * step)
    }
}

private extension UIImage {
    var asThumbnail: some View {
        Color.clear.frame(maxWidth: .infinity, maxHeight: .infinity)
            .overlay { Image(uiImage: self).resizable().scaledToFill() }.clipped().accessibilityHidden(true)
    }
}
