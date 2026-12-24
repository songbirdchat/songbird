import AVFoundation
import SongbirdCore
import SwiftUI
import XCTest
@testable import Songbird

final class SceneTests: XCTestCase {
    @MainActor func testCoverAndLimits() {
        let box = CGSize(width: 350, height: 800)
        for size in [CGSize(width: 1920, height: 1080), CGSize(width: 640, height: 2160)] {
            for zoom: UInt16 in [0, 100, 250, 500, .max] {
                let frame = SceneFrame(x: 0, y: 1000, zoom: zoom, strength: .max)
                let rect = SceneLayout.rect(image: size, in: box, frame: frame)
                XCTAssertGreaterThanOrEqual(rect.width + 0.001, box.width)
                XCTAssertGreaterThanOrEqual(rect.height + 0.001, box.height)
                XCTAssertLessThanOrEqual(rect.width, SceneLayout.rect(image: size, in: box, frame: .whole).width * 5 + 0.001)
                XCTAssertEqual(rect.minX, 0, accuracy: 0.001)
                XCTAssertEqual(rect.maxY, box.height, accuracy: 0.001)
                XCTAssertLessThanOrEqual(frame.opacity, 1)
            }
        }
        XCTAssertEqual(SceneFrame.whole.opacity, 0.14)
    }

    /// Build a tiny local movie. No photo library, signed-in account or network required.
    static func clip() async throws -> URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".mp4")
        let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: 96, AVVideoHeightKey: 64
        ])
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
            kCVPixelBufferWidthKey as String: 96, kCVPixelBufferHeightKey as String: 64
        ])
        writer.add(input)
        guard writer.startWriting() else { throw writer.error ?? CocoaError(.fileWriteUnknown) }
        writer.startSession(atSourceTime: .zero)
        let pool = try XCTUnwrap(adaptor.pixelBufferPool)
        for index in 0..<12 {
            for _ in 0..<200 where !input.isReadyForMoreMediaData { try await Task.sleep(for: .milliseconds(5)) }
            var buffer: CVPixelBuffer?
            XCTAssertEqual(CVPixelBufferPoolCreatePixelBuffer(nil, pool, &buffer), kCVReturnSuccess)
            let pixel = try XCTUnwrap(buffer)
            CVPixelBufferLockBaseAddress(pixel, [])
            memset(CVPixelBufferGetBaseAddress(pixel)!, index < 6 ? 55 : 200, CVPixelBufferGetDataSize(pixel))
            CVPixelBufferUnlockBaseAddress(pixel, [])
            XCTAssertTrue(adaptor.append(pixel, withPresentationTime: CMTime(value: Int64(index), timescale: 24)))
        }
        input.markAsFinished()
        await writer.finishWriting()
        guard writer.status == .completed else { throw writer.error ?? CocoaError(.fileWriteUnknown) }
        return url
    }

    /// A red fallback makes even a faint copy behind the grayscale movie detectable.
    @MainActor func testDimmedMovieReplacesPoster() async throws {
        let url = try await Self.clip()
        defer { try? FileManager.default.removeItem(at: url) }
        let size = CGSize(width: 96, height: 64)
        let poster = UIGraphicsImageRenderer(size: size).image { context in
            UIColor.red.setFill()
            context.fill(CGRect(origin: .zero, size: size))
        }
        let art = SceneArt.video(SceneMovie(installed: url), poster: poster, size: size)
        func canvas(_ strength: UInt16, live: Bool = true) -> some View {
            let frame = SceneFrame(x: 500, y: 500, zoom: 100, strength: strength)
            return SceneCanvas(art: art, frame: frame, live: live)
                .opacity(frame.opacity).background(.black).environment(\.scenePhase, .active)
        }
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let host = UIHostingController(rootView: canvas(100))
        window.rootViewController = host
        window.isHidden = false
        defer { window.isHidden = true; window.rootViewController = nil }
        for _ in 0..<100 where players(in: host.view).first?.playerLayer.isReadyForDisplay != true {
            try await Task.sleep(for: .milliseconds(50))
        }
        XCTAssertTrue(players(in: host.view).first?.playerLayer.isReadyForDisplay == true)
        let original = try XCTUnwrap(player(in: host.view))
        func sample() async throws -> (red: Int, green: Int) {
            try await Task.sleep(for: .milliseconds(200))
            let bounds = host.view.bounds
            let context = try XCTUnwrap(CGContext(data: nil, width: 1, height: 1, bitsPerComponent: 8,
                                                  bytesPerRow: 4, space: CGColorSpaceCreateDeviceRGB(),
                                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue))
            UIGraphicsPushContext(context)
            defer { UIGraphicsPopContext() }
            let rect = bounds.offsetBy(dx: -bounds.midX, dy: -bounds.midY)
            XCTAssertTrue(host.view.drawHierarchy(in: rect, afterScreenUpdates: true))
            let pixel = try XCTUnwrap(context.data).assumingMemoryBound(to: UInt8.self)
            return (Int(pixel[0]), Int(pixel[1]))
        }
        for strength: UInt16 in [50, 14] {
            host.rootView = canvas(strength)
            let color = try await sample()
            XCTAssertTrue(player(in: host.view) === original)
            XCTAssertGreaterThan(color.green, 0)
            XCTAssertLessThanOrEqual(color.green, Int(strength) * 255 / 100 + 1)
            XCTAssertEqual(color.red, color.green, accuracy: 5)
        }
        host.rootView = canvas(50, live: false)
        let still = try await sample()
        XCTAssertEqual(still.red, 128, accuracy: 3)
        XCTAssertEqual(still.green, 0)
    }

    @MainActor func testLoopOnlyInActiveVisibleScenes() async throws {
        let url = try await Self.clip()
        defer { try? FileManager.default.removeItem(at: url) }
        let (poster, size) = await SceneMedia.poster(of: url)
        XCTAssertNotNil(poster)
        XCTAssertEqual(size, CGSize(width: 96, height: 64))
        let art = SceneArt.video(SceneMovie(installed: url), poster: try XCTUnwrap(poster), size: size)
        func canvas(_ phase: ScenePhase, live: Bool = true) -> some View {
            SceneCanvas(art: art, frame: .whole, live: live).environment(\.scenePhase, phase)
        }
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let host = UIHostingController(rootView: canvas(.active))
        window.rootViewController = host
        window.isHidden = false
        defer { window.isHidden = true; window.rootViewController = nil }
        func settle() async throws {
            host.view.layoutIfNeeded()
            try await Task.sleep(for: .milliseconds(300))
        }
        try await settle()
        let first = try XCTUnwrap(player(in: host.view))
        XCTAssertTrue(first.isMuted)
        XCTAssertFalse(first.preventsDisplaySleepDuringVideoPlayback)
        host.rootView = canvas(.inactive)
        try await settle()
        XCTAssertNil(player(in: host.view))
        XCTAssertEqual(first.rate, 0)
        host.rootView = canvas(.background)
        try await settle()
        XCTAssertNil(player(in: host.view))
        host.rootView = canvas(.active)
        try await settle()
        XCTAssertNotNil(player(in: host.view))
        host.rootView = canvas(.active, live: false)
        try await settle()
        XCTAssertNil(player(in: host.view))
    }

    @MainActor func player(in view: UIView) -> AVQueuePlayer? {
        players(in: view).first?.playerLayer.player as? AVQueuePlayer
    }

    @MainActor private func players(in view: UIView) -> [LoopingVideo.PlayerView] {
        var found: [LoopingVideo.PlayerView] = []
        if let source = view as? LoopingVideo.PlayerView, source.playerLayer.player != nil { found.append(source) }
        for child in view.subviews { found += players(in: child) }
        return found
    }

    @MainActor func testPlaybackPolicy() {
        for phase in [ScenePhase.active, .inactive, .background] {
            for mask in 0..<16 {
                let plays = SceneCanvas.plays(live: mask & 1 == 0, visible: mask & 2 == 0,
                                              phase: phase, reduced: mask & 4 != 0, lowPower: mask & 8 != 0)
                XCTAssertEqual(plays, phase == .active && mask == 0)
            }
        }
    }

    @MainActor func testDragBackFromEitherEdge() {
        let image = CGSize(width: 1600, height: 800)
        let box = CGSize(width: 400, height: 800)
        for x: UInt16 in [0, 1000] {
            let frame = SceneFrame(x: x, y: 200, zoom: 100, strength: 40)
            let delta = CGSize(width: x == 0 ? -30 : 30, height: 25)
            let moved = SceneLayout.panned(frame, by: delta, image: image, box: box)
            let before = SceneLayout.rect(image: image, in: box, frame: frame)
            let after = SceneLayout.rect(image: image, in: box, frame: moved)
            XCTAssertEqual(after.minX - before.minX, delta.width, accuracy: 1)
            XCTAssertEqual(moved.y, frame.y)
        }
    }

    @MainActor func testMovieOwnership() throws {
        var movie: SceneMovie? = try SceneMovie(preview: Data([1, 2, 3]))
        let url = try XCTUnwrap(movie?.url)
        XCTAssertTrue(FileManager.default.fileExists(atPath: url.path))
        movie = nil
        XCTAssertFalse(FileManager.default.fileExists(atPath: url.path))
        try Data([4]).write(to: url)
        defer { try? FileManager.default.removeItem(at: url) }
        movie = SceneMovie(installed: url)
        movie = nil
        XCTAssertTrue(FileManager.default.fileExists(atPath: url.path))
    }

    @MainActor func testNotificationSwitchWhileStoreReopens() async throws {
        let first = try await Self.clip()
        defer { try? FileManager.default.removeItem(at: first) }
        let second = try await Self.clip()
        defer { try? FileManager.default.removeItem(at: second) }
        let (image, size) = await SceneMedia.poster(of: first)
        let poster = try XCTUnwrap(image)
        let nav = Nav()
        let old = Data(repeating: 1, count: 16)
        let new = Data(repeating: 2, count: 16)
        let account = Data(repeating: 3, count: 16)
        var attempts = 0
        func backdrop(_ phase: ScenePhase, ready: Bool, generation: Int) -> some View {
            let chat: Data
            if case let .chat(id) = nav.paths[.chats]?.last { chat = id } else { chat = Data() }
            let ref = SceneRef(pack: chat, object: 1, frame: .whole)
            return SceneBackdrop(scene: ref, account: account, generation: generation, ready: ready) { request in
                if request.pack == new {
                    attempts += 1
                    if attempts == 1 { return nil }
                }
                let url = request.pack == new ? second : first
                return .video(SceneMovie(installed: url), poster: poster, size: size)
            }.environment(\.scenePhase, phase)
        }
        nav.open(chat: old)
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let host = UIHostingController(rootView: backdrop(.active, ready: true, generation: 1))
        window.rootViewController = host
        window.isHidden = false
        defer { window.isHidden = true; window.rootViewController = nil }
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertEqual(players(in: host.view).compactMap(\.url), [first])
        let original = try XCTUnwrap(player(in: host.view))
        for destination in [old, new, new] {
            nav.open(chat: destination)
            XCTAssertEqual(nav.paths[.chats], [.chat(destination)])
            host.rootView = backdrop(.background, ready: false, generation: 1)
            try await Task.sleep(for: .milliseconds(200))
            XCTAssertTrue(players(in: host.view).isEmpty)
        }
        XCTAssertEqual(original.rate, 0)
        XCTAssertTrue(original.items().isEmpty)
        host.rootView = backdrop(.active, ready: false, generation: 1)
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertTrue(players(in: host.view).isEmpty)
        XCTAssertEqual(attempts, 0)
        host.rootView = backdrop(.active, ready: true, generation: 2)
        try await Task.sleep(for: .milliseconds(800))
        XCTAssertEqual(attempts, 2)
        XCTAssertEqual(players(in: host.view).compactMap(\.url), [second])
        XCTAssertEqual(nav.paths[.chats], [.chat(new)])
    }
}

extension SceneTests {
    /// Hold a non-cooperative load open until another notification changes the chat.
    /// Its eventual result must not replace the new scene or restart its player.
    @MainActor func testLateArtworkCannotReplaceNewChat() async throws {
        let first = try await Self.clip()
        defer { try? FileManager.default.removeItem(at: first) }
        let second = try await Self.clip()
        defer { try? FileManager.default.removeItem(at: second) }
        let (image, size) = await SceneMedia.poster(of: first)
        let poster = try XCTUnwrap(image)
        var waiting: CheckedContinuation<Void, Never>?
        defer { waiting?.resume() }
        func backdrop(_ index: UInt32) -> some View {
            let ref = SceneRef(pack: Data(repeating: 1, count: 16), object: index, frame: .whole)
            return SceneBackdrop(scene: ref, account: Data([1]), generation: 1, ready: true) { target in
                if target.object == 1 { await withCheckedContinuation { waiting = $0 } }
                let url = target.object == 1 ? first : second
                return .video(SceneMovie(installed: url), poster: poster, size: size)
            }.environment(\.scenePhase, .active)
        }
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let host = UIHostingController(rootView: backdrop(1))
        window.rootViewController = host
        window.isHidden = false
        defer { window.isHidden = true; window.rootViewController = nil }
        for _ in 0..<40 where waiting == nil { try await Task.sleep(for: .milliseconds(50)) }
        XCTAssertNotNil(waiting)
        host.rootView = backdrop(2)
        try await Task.sleep(for: .milliseconds(500))
        let current = try XCTUnwrap(player(in: host.view))
        XCTAssertEqual(players(in: host.view).compactMap(\.url), [second])
        waiting?.resume()
        waiting = nil
        try await Task.sleep(for: .milliseconds(400))
        XCTAssertEqual(players(in: host.view).compactMap(\.url), [second])
        XCTAssertTrue(player(in: host.view) === current)
    }

    @MainActor func testSameSceneLoopsAfterRapidWake() async throws {
        let url = try await Self.clip()
        defer { try? FileManager.default.removeItem(at: url) }
        let (image, size) = await SceneMedia.poster(of: url)
        let art = SceneArt.video(SceneMovie(installed: url), poster: try XCTUnwrap(image), size: size)
        func canvas(_ phase: ScenePhase) -> some View {
            SceneCanvas(art: art, frame: .whole).environment(\.scenePhase, phase)
        }
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let host = UIHostingController(rootView: canvas(.active))
        window.rootViewController = host
        window.isHidden = false
        defer { window.isHidden = true; window.rootViewController = nil }
        for _ in 0..<2 {
            try await Task.sleep(for: .milliseconds(300))
            let prior = try XCTUnwrap(player(in: host.view))
            host.rootView = canvas(.background)
            try await Task.sleep(for: .milliseconds(200))
            XCTAssertTrue(prior.items().isEmpty)
            XCTAssertTrue(players(in: host.view).isEmpty)
            host.rootView = canvas(.active)
        }
        try await Task.sleep(for: .milliseconds(400))
        let resumed = try XCTUnwrap(player(in: host.view))
        for _ in 0..<60 where resumed.currentItem?.status != .readyToPlay {
            try await Task.sleep(for: .milliseconds(50))
        }
        let item = try XCTUnwrap(resumed.currentItem)
        XCTAssertEqual(item.status, .readyToPlay)
        for _ in 0..<60 where resumed.currentItem === item { try await Task.sleep(for: .milliseconds(50)) }
        XCTAssertNotNil(resumed.currentItem)
        XCTAssertFalse(resumed.currentItem === item)
        XCTAssertTrue(resumed.isMuted)
        XCTAssertEqual(players(in: host.view).compactMap(\.url), [url])
    }
}

extension SceneTests {
    /// An existing poster can outlive the on-disk video. Resume without changing chat or core.
    @MainActor func testMissingMovieIsRestoredOnWake() async throws {
        let url = try await Self.clip()
        defer { try? FileManager.default.removeItem(at: url) }
        let bytes = try Data(contentsOf: url)
        let (image, size) = await SceneMedia.poster(of: url)
        let poster = try XCTUnwrap(image)
        var loads = 0
        func backdrop(_ phase: ScenePhase) -> some View {
            let ref = SceneRef(pack: Data(repeating: 3, count: 16), object: 1, frame: .whole)
            return SceneBackdrop(scene: ref, account: Data([1]), generation: 1, ready: true) { _ in
                loads += 1
                if loads > 1 { try? bytes.write(to: url, options: .atomic) }
                return .video(SceneMovie(installed: url), poster: poster, size: size)
            }.environment(\.scenePhase, phase)
        }
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let host = UIHostingController(rootView: backdrop(.active))
        window.rootViewController = host
        window.isHidden = false
        defer { window.isHidden = true; window.rootViewController = nil }
        for _ in 0..<60 where player(in: host.view) == nil { try await Task.sleep(for: .milliseconds(50)) }
        XCTAssertEqual(loads, 1)
        XCTAssertNotNil(player(in: host.view))
        host.rootView = backdrop(.background)
        for _ in 0..<60 where player(in: host.view) != nil { try await Task.sleep(for: .milliseconds(50)) }
        XCTAssertNil(player(in: host.view))
        try FileManager.default.removeItem(at: url)
        host.rootView = backdrop(.active)
        for _ in 0..<60 where player(in: host.view)?.currentItem?.status != .readyToPlay {
            try await Task.sleep(for: .milliseconds(50))
        }
        XCTAssertEqual(loads, 2)
        XCTAssertTrue(FileManager.default.fileExists(atPath: url.path))
        XCTAssertEqual(player(in: host.view)?.currentItem?.status, .readyToPlay)
    }
}
