import Foundation

// swiftc -parse-as-library Songbird/Features/Chat/GifFrames.swift tests/GifFramesTest.swift -o /tmp/gif-test
@main struct GifFramesTest {
    static func main() async {
        let ratios: [CGFloat] = [1, 2, 1, 0.6, 1.5, 1]
        let columns = GifLayout.columns(ratios)
        precondition(columns == [[0, 4], [1, 3], [2, 5]])
        precondition(GifLayout.columns(Array(ratios.prefix(4))) == [[0], [1, 3], [2]])
        precondition(GifLayout.columns([]) == [[], [], []])
        // A 1x1 two-frame GIF with distinct pixels and delays.
        let head = Array("GIF89a".utf8) + [1,0,1,0,128,0,0,0,0,0,255,255,255]
        func frame(_ delay: UInt8, _ pixel: UInt8) -> [UInt8] {
            [33,249,4,0,delay,0,0,0,44,0,0,0,0,1,0,1,0,0,2,2,pixel,1,0]
        }
        let bytes = Data(head + frame(0,68) + frame(25,76) + [59])
        guard let decoder = GifFrames(bytes, maxSide: 320),
              let first = await decoder.next(), let second = await decoder.next(),
              let third = await decoder.next() else { fatalError("Missing GIF frames") }
        precondition(first.delay == 0.1 && second.delay == 0.25 && third.delay == first.delay)
        precondition(first.image.dataProvider?.data != nil)
        precondition(GifFrames(Data(bytes.prefix(8)), maxSide: 320) == nil)
        var huge = bytes
        huge[6] = 255
        huge[7] = 255
        precondition(GifFrames(huge, maxSide: 320) == nil)
        print("GIF layout, timing, looping and malformed header checks passed")
    }
}
