import Foundation
import ImageIO

enum GifLayout {
    // Append to the shortest column. Paging never reorders the tiles already visible.
    static func columns(_ ratios: [CGFloat]) -> [[Int]] {
        var result = [[Int]](repeating: [], count: 3)
        var heights = [CGFloat](repeating: 0, count: 3)
        for (index, ratio) in ratios.enumerated() {
            let column = heights[1] < heights[0] ? 1 : 0
            let shortest = heights[2] < heights[column] ? 2 : column
            result[shortest].append(index)
            heights[shortest] += 1 / max(0.55, min(2, ratio)) + 0.03
        }
        return result
    }
}

/// Decode one frame at a time away from the UI thread. Only retain a loop
/// when every bitmap fits the small per-player budget. Never pre-decode.
actor GifFrames {
    struct Frame: Sendable {
        let image: CGImage
        let delay: Double
        let animated: Bool
    }

    private let source: CGImageSource
    private let options: CFDictionary
    private let count: Int
    private var index = 0
    private var delays: [Double] = []
    private var loop: [Frame] = []
    private var available = 0

    static func dimensions(_ data: Data) -> (width: Int, height: Int)? {
        guard (13...32 * 1024 * 1024).contains(data.count),
              data.starts(with: "GIF89a".utf8) || data.starts(with: "GIF87a".utf8) else { return nil }
        let start = data.startIndex
        let width = Int(data[start + 6]) + Int(data[start + 7]) * 256
        let height = Int(data[start + 8]) + Int(data[start + 9]) * 256
        guard (1...4096).contains(width), (1...4096).contains(height),
              width * height <= 8_388_608 else { return nil }
        return (width, height)
    }

    init?(_ data: Data, maxSide: Int) {
        guard !Task.isCancelled, (1...4096).contains(maxSide), let size = Self.dimensions(data),
              let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary)
        else { return nil }
        let count = CGImageSourceGetCount(source)
        guard !Task.isCancelled, (1...2000).contains(count) else { return nil }
        self.source = source
        self.count = count
        let side = min(maxSide, max(size.width, size.height))
        self.options = [kCGImageSourceCreateThumbnailFromImageAlways: true,
                        kCGImageSourceThumbnailMaxPixelSize: side,
                        kCGImageSourceShouldCacheImmediately: true,
                        kCGImageSourceShouldCache: false] as CFDictionary
        let budget = 1 << 20
        if (2...24).contains(count), min(side, size.width) * min(side, size.height) * 4 * count <= budget {
            available = budget
        }
    }

    func next() -> Frame? {
        guard !Task.isCancelled else { return nil }
        if loop.count == count {
            defer { index = (index + 1) % count }
            return loop[index]
        }
        return autoreleasepool {
            guard let image = CGImageSourceCreateThumbnailAtIndex(source, index, options),
                  !Task.isCancelled else { return nil }
            if delays.count == index {
                let properties = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any]
                let info = properties?[kCGImagePropertyGIFDictionary] as? [CFString: Any]
                let delay = (info?[kCGImagePropertyGIFUnclampedDelayTime] ?? info?[kCGImagePropertyGIFDelayTime]) as? Double ?? 0.1
                delays.append(delay.isFinite && delay >= 0.02 ? min(delay, 10) : 0.1)
            }
            let frame = Frame(image: image, delay: delays[index], animated: count > 1)
            if available > 0 {
                let bytes = image.bytesPerRow * image.height
                if bytes <= available / (count - index) {
                    available -= bytes
                    loop.append(frame)
                } else {
                    available = 0
                    loop.removeAll()
                }
            }
            index = (index + 1) % count
            return frame
        }
    }
}
