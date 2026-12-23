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

/// One frame at a time, away from the UI thread. Never expand a whole animation into bitmaps.
actor GifFrames {
    struct Frame: Sendable {
        let image: CGImage
        let delay: Double
        let animated: Bool
    }

    private let source: CGImageSource
    private let maxSide: Int
    private var index = 0

    init?(_ data: Data, maxSide: Int) {
        guard (13...32 * 1024 * 1024).contains(data.count),
              data.starts(with: "GIF89a".utf8) || data.starts(with: "GIF87a".utf8) else { return nil }
        let header = Array(data.prefix(10))
        let width = Int(header[6]) + Int(header[7]) * 256
        let height = Int(header[8]) + Int(header[9]) * 256
        guard (1...4096).contains(width), (1...4096).contains(height), width * height <= 8_388_608,
              let source = CGImageSourceCreateWithData(data as CFData, nil),
              (1...2000).contains(CGImageSourceGetCount(source)) else { return nil }
        self.source = source
        self.maxSide = maxSide
    }

    func next() -> Frame? {
        let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true,
                                       kCGImageSourceThumbnailMaxPixelSize: maxSide,
                                       kCGImageSourceShouldCacheImmediately: true,
                                       kCGImageSourceShouldCache: false]
        guard !Task.isCancelled,
              let image = CGImageSourceCreateThumbnailAtIndex(source, index, options as CFDictionary) else { return nil }
        let properties = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any]
        let info = properties?[kCGImagePropertyGIFDictionary] as? [CFString: Any]
        let delay = (info?[kCGImagePropertyGIFUnclampedDelayTime] ?? info?[kCGImagePropertyGIFDelayTime]) as? Double ?? 0.1
        let count = CGImageSourceGetCount(source)
        index = (index + 1) % count
        return Frame(image: image, delay: delay < 0.02 ? 0.1 : min(delay, 10), animated: count > 1)
    }
}
