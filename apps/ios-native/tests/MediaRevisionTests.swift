import ImageIO
import SongbirdCore
import UIKit
import XCTest
@testable import Songbird

final class MediaRevisionTests: XCTestCase {
    @MainActor func testAnimatedCopyAndTrim() async throws {
        let data = NSMutableData()
        let writer = try XCTUnwrap(CGImageDestinationCreateWithData(data, "com.compuserve.gif" as CFString, 3, nil))
        for (i, color) in [UIColor.red, UIColor.blue, UIColor.yellow].enumerated() {
            let frame = UIGraphicsImageRenderer(size: CGSize(width: 20, height: 12)).image { context in
                color.setFill()
                context.fill(CGRect(x: 0, y: 0, width: 20, height: 12))
            }
            CGImageDestinationAddImage(writer, try XCTUnwrap(frame.cgImage), [
                kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFDelayTime: Double(i + 1) / 10]
            ] as CFDictionary)
        }
        XCTAssertTrue(CGImageDestinationFinalize(writer))
        let original = data as Data
        XCTAssertTrue(PhotoGIF.isAnimated(original))
        XCTAssertFalse(PhotoGIF.isAnimated(Data([0, 1, 2])))
        var recipe = PhotoRecipe()
        recipe.strokes = [.init(brush: .blackout, color: 0, width: 0.1, points: [.zero, .init(x: 1, y: 1)])]
        let sent = await PhotoGIF.export(data: original, recipe: recipe, hd: false, selection: 1..<3)
        let file = try XCTUnwrap(sent)
        XCTAssertEqual(file.mime, "image/gif")
        XCTAssertTrue(file.gif)
        let source = try XCTUnwrap(CGImageSourceCreateWithData(file.bytes as CFData, nil))
        XCTAssertEqual(CGImageSourceGetCount(source), 2)
        for i in 0..<2 {
            let properties = CGImageSourceCopyPropertiesAtIndex(source, i, nil) as? [CFString: Any]
            let gif = try XCTUnwrap(properties?[kCGImagePropertyGIFDictionary] as? [CFString: Any])
            XCTAssertEqual(try XCTUnwrap(gif[kCGImagePropertyGIFDelayTime] as? Double), Double(i + 2) / 10, accuracy: 0.005)
            XCTAssertNotNil(CGImageSourceCreateImageAtIndex(source, i, nil))
        }
        let invalid = await PhotoGIF.export(data: original, recipe: recipe, hd: true, selection: 0..<4)
        XCTAssertNil(invalid)
    }
}

extension MediaRevisionTests {
    @MainActor func testMediaEditPolicy() {
        let photo = MessageBody.image(caption: "", name: "test.gif", width: 10, height: 10, gif: true, blurhash: "")
        let owner = Data(repeating: 2, count: 16)
        var message = MessageEntry(chat: Data(repeating: 1, count: 16), author: owner, id: Data(repeating: 3, count: 16),
            mine: true, sentMs: 100, storedMs: 100, status: .sent, body: photo, replyAuthor: nil, replyId: nil,
            replyStory: nil, replyText: "", reactions: [], reacted: [], starred: false, pinned: false, forwarded: false, downloaded: true,
            removed: false, edited: false, album: nil, albumIndex: 0, albumCount: 0, files: 1)
        func allowed(_ mode: RevisionMode, _ now: UInt64 = 100) -> Bool {
            message.allowsRevision(mode, owner: owner, at: now)
        }
        XCTAssertFalse(allowed(.caption, 99))
        XCTAssertTrue(allowed(.caption, 900099))
        XCTAssertFalse(allowed(.caption, 900100))
        XCTAssertTrue(allowed(.copy, 900100))
        XCTAssertFalse(message.allowsRevision(.copy, owner: Data(), at: 100))
        message.album = Data([1])
        XCTAssertFalse(allowed(.caption))
        message.album = nil
        message.removed = true
        XCTAssertFalse(allowed(.copy))
        message.removed = false
        message.body = .video(caption: "video", secs: 1)
        XCTAssertTrue(allowed(.caption))
        XCTAssertFalse(allowed(.copy))
        message.body = .deleted
        XCTAssertFalse(allowed(.caption))
        message.body = photo
        for state in [MessageStatus.failed, .sending] {
            message.status = state
            XCTAssertFalse(allowed(.caption))
            XCTAssertFalse(allowed(.copy))
        }
        message.status = .delivered
        message.mine = false
        XCTAssertFalse(allowed(.caption))
        XCTAssertFalse(allowed(.copy))
    }
}
