import Foundation
import ImageIO

// swiftc -swift-version 6 -parse-as-library Songbird/Features/Chat/GifFrames.swift tests/GifPlaybackPerformanceTest.swift -o /tmp/gif-playback
@main struct GifPlaybackPerformanceTest {
    static func main() async throws {
        let header = Array("GIF89a".utf8) + [1,0,1,0,128,0,0,0,0,0,255,255,255]
        func frame(_ pixel: UInt8) -> [UInt8] {
            [33,249,4,0,10,0,0,0,44,0,0,0,0,1,0,1,0,0,2,2,pixel,1,0]
        }
        let bytes = Data(header + frame(68) + frame(76) + [59])
        let slice = (Data([1,2,3]) + bytes).dropFirst(3)
        precondition(GifFrames.dimensions(slice)?.width == 1)
        precondition(GifFrames.dimensions(bytes.prefix(8)) == nil)
        precondition(GifFrames(bytes, maxSide: 0) == nil)
        precondition(GifFrames(bytes, maxSide: Int.max) == nil)
        guard let decoder = GifFrames(slice, maxSide: 320),
              let first = await decoder.next(), let second = await decoder.next() else {
            fatalError("Missing GIF frames")
        }
        let cancelled = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return await decoder.next()
        }
        let result = await cancelled.value
        precondition(result == nil)
        for _ in 0..<100 {
            let a = await decoder.next()
            let b = await decoder.next()
            precondition(a?.image === first.image && b?.image === second.image)
        }
        print("GIF cancellation, frame reuse, input bounds and non-zero Data indices passed")
    }
}
