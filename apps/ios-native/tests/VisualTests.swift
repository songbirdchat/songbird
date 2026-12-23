import SwiftUI
import XCTest
@testable import Songbird

final class VisualTests: XCTestCase {
    /// A check alone can be visible even when the filled circles disappear.
    /// Require a substantial area of the actual rendered mark to stand out.
    @MainActor func testReadReceiptStandsOutOnTheChatCanvas() throws {
        for dark in [false, true] {
            for highContrast in [false, true] {
                let sb = SBTheme.make(dark: dark, highContrast: highContrast)
                let ink = BubbleInk.of(theme: 0, sb: sb)
                let view = ReceiptMark(status: .read, ink: ink)
                    .padding(2)
                    .background(ink.canvas)
                    .environment(\.sb, sb)
                    .environment(\.colorScheme, dark ? .dark : .light)
                let renderer = ImageRenderer(content: view)
                renderer.scale = 3
                let image = try XCTUnwrap(renderer.cgImage)
                let width = image.width, height = image.height
                let context = try XCTUnwrap(CGContext(data: nil, width: width, height: height,
                    bitsPerComponent: 8, bytesPerRow: width, space: CGColorSpaceCreateDeviceGray(),
                    bitmapInfo: CGImageAlphaInfo.none.rawValue))
                context.draw(image, in: CGRect(x: 0, y: 0, width: CGFloat(width), height: CGFloat(height)))
                let distinct = try withExtendedLifetime(context) {
                    let pixels = try XCTUnwrap(context.data).assumingMemoryBound(to: UInt8.self)
                    let background = Int(pixels[0])
                    return (0..<(width * height)).filter { abs(Int(pixels[$0]) - background) > 70 }.count
                }
                XCTAssertGreaterThan(distinct, width * height / 5,
                                     "dark=\(dark) highContrast=\(highContrast)")
            }
        }
    }
}
