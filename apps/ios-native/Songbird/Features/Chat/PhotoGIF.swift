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

    private static func open(_ data: Data) -> CGImageSource? {
        guard data.count <= cap, data.starts(with: "GIF8".utf8),
              let src = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary),
              let meta = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any],
              let w = meta[kCGImagePropertyPixelWidth] as? Int,
              let h = meta[kCGImagePropertyPixelHeight] as? Int,
              (1...2048).contains(w), (1...2048).contains(h),
              (2...180).contains(CGImageSourceGetCount(src)),
              w * h * CGImageSourceGetCount(src) <= 48_000_000 else { return nil }
        return src
    }

    private static func delay(_ src: CGImageSource, _ i: Int) -> Double {
        let p = CGImageSourceCopyPropertiesAtIndex(src, i, nil) as? [CFString: Any]
        let gif = p?[kCGImagePropertyGIFDictionary] as? [CFString: Any]
        return (gif?[kCGImagePropertyGIFUnclampedDelayTime] as? Double) ??
            (gif?[kCGImagePropertyGIFDelayTime] as? Double) ?? 0.1
    }

    static func export(data: Data, recipe: PhotoRecipe, hd: Bool, selection: Range<Int>? = nil) async -> FileToSend? {
        let job = Task.detached(priority: .userInitiated) { () -> FileToSend? in
            guard let src = open(data) else { return nil }
            let count = CGImageSourceGetCount(src)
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
            for i in range {
                guard !Task.isCancelled else { return nil }
                let ok = autoreleasepool {
                    guard let cg = CGImageSourceCreateImageAtIndex(src, i, [kCGImageSourceShouldCache: false] as CFDictionary),
                          let output = recipe.render(UIImage(cgImage: cg), maxSide: hd ? 1024 : 768)?.cgImage else { return false }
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
            guard !Task.isCancelled, CGImageDestinationFinalize(writer), bytes.length <= cap,
                  let check = open(bytes as Data), CGImageSourceGetCount(check) == range.count else { return nil }
            return FileToSend(bytes: bytes as Data, mime: "image/gif", name: "animation.gif",
                              width: UInt32(width), height: UInt32(height), durationMs: 0,
                              voice: false, gif: true, waveform: Data(), blurhash: "")
        }
        return await withTaskCancellationHandler { await job.value } onCancel: { job.cancel() }
    }

    struct Strip: Sendable {
        let stills: [UIImage]
        let delays: [Double]
    }

    static func strip(_ data: Data) async -> Strip? {
        await Task.detached(priority: .userInitiated) {
            guard let src = open(data) else { return nil as Strip? }
            let count = CGImageSourceGetCount(src)
            let frames = (0..<8).compactMap { i -> UIImage? in
                guard let image = CGImageSourceCreateThumbnailAtIndex(src, i * (count - 1) / 7, [
                    kCGImageSourceCreateThumbnailFromImageAlways: true,
                    kCGImageSourceThumbnailMaxPixelSize: 112
                ] as CFDictionary) else { return nil }
                return UIImage(cgImage: image)
            }
            return Strip(stills: frames, delays: (0..<count).map { delay(src, $0) })
        }.value
    }
}

struct PhotoGIFTrim: View {
    let data: Data
    @Binding var selection: Range<Int>?
    @State private var strip: PhotoGIF.Strip?
    @State private var failed = false

    var body: some View {
        VStack(spacing: 4) {
            if let strip {
                let count = strip.delays.count
                let range = selection ?? 0..<count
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
            let result = await PhotoGIF.strip(data)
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
