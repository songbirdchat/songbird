import AVFoundation
import SongbirdCore
import SwiftUI
import XCTest
@testable import Songbird

final class StoryRingTests: LocalCase {
    private func frames(_ seen: [Bool], author: UInt8 = 1) -> [StoryFrame] {
        seen.enumerated().map { index, viewed in
            StoryFrame(seen: viewed, author: Data(repeating: author, count: 16),
                       id: Data(repeating: UInt8(index), count: 16), expiresMs: 200,
                       text: "Post", palette: 0, font: 0, mime: "")
        }
    }

    func testLivePostsAndResume() throws {
        var posts = frames([true, true, false, true, false])
        posts[1].expiresMs = 100
        let live = StoryPlaylist.grouped(posts + frames([false], author: 2), at: 100)
        XCTAssertEqual(live.count, 2)
        let active = try XCTUnwrap(live[posts[0].author])
        XCTAssertEqual(active.map(\.id), [posts[0], posts[2], posts[3], posts[4]].map(\.id))
        let progress = StoryProgress(active, mine: false)
        XCTAssertEqual(progress.seen, [true, false, true, false])
        XCTAssertEqual(progress.start, 1)
        XCTAssertEqual(active[progress.start - 1].id, posts[0].id)
        XCTAssertEqual(progress.description, "4 posts, 2 unseen")
        XCTAssertTrue(StoryPlaylist.grouped(posts, at: 200).isEmpty)
        let replay = StoryProgress(frames([true, true]), mine: false)
        XCTAssertEqual(replay.start, 0)
        XCTAssertEqual(replay.description, "2 posts, all seen")
        let own = StoryProgress(active, mine: true)
        XCTAssertEqual(own.start, 0)
        XCTAssertEqual(own.seen, [false, false, false, false])
        XCTAssertEqual(own.description, "4 posts")
        XCTAssertEqual(StoryProgress(frames([false]), mine: true).description, "1 post")
        XCTAssertEqual(StoryProgress(frames([false]), mine: false).description, "1 post, 1 unseen")
    }

    func testRingSpacing() {
        for count in 2...24 {
            let arcs = StoryRing.arcs(count: count, radius: 32)
            let pitch = 2 * Double.pi / Double(count)
            let gap = min(3 / 32.0, pitch / 4)
            XCTAssertEqual(arcs.count, count)
            for (index, arc) in arcs.enumerated() {
                let start = -Double.pi / 2 + Double(index) * pitch
                XCTAssertEqual(arc.lowerBound, start + gap / 2, accuracy: 1e-8)
                XCTAssertEqual(arc.upperBound, start + pitch - gap / 2, accuracy: 1e-8)
            }
        }
        XCTAssertEqual(StoryRing.arcs(count: 0, radius: 32), [])
        XCTAssertEqual(StoryRing.arcs(count: 1, radius: 32), [])
    }

    func testImageMustDisplay() async throws {
        _ = try await ready()
        let jpeg = try XCTUnwrap(image().jpegData(compressionQuality: 0.8))
        var openings = 0
        try await snapshot("invalid-image", StoryDisplay(mime: "image/jpeg", bytes: Data()) { openings += 1 })
        XCTAssertEqual(openings, 0)
        try await snapshot("displayed-image", StoryDisplay(mime: "image/jpeg", bytes: jpeg) { openings += 1 })
        XCTAssertEqual(openings, 1)
    }

    func testShortClipRequiresPlayback() async throws {
        _ = try await ready()
        let url = try XCTUnwrap(Bundle(for: StoryRingTests.self).url(forResource: "live-20s", withExtension: "mp4"))
        let item = AVPlayerItem(url: url)
        item.forwardPlaybackEndTime = CMTime(value: 3, timescale: 60)
        let player = AVPlayer(playerItem: item)
        player.isMuted = true
        var opened = false
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let previous = scene.keyWindow
        let window = UIWindow(windowScene: scene)
        let view = StoryPlayer(player: player) { opened = true }
        window.rootViewController = UIHostingController(rootView: view.environment(\.scenePhase, .active))
        window.makeKeyAndVisible()
        defer {
            player.pause()
            window.isHidden = true
            window.rootViewController = nil
            previous?.makeKeyAndVisible()
        }
        try await eventually { item.status == .readyToPlay }
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertFalse(opened, "Loading a poster must not mark the story")
        player.play()
        try await eventually { opened && player.timeControlStatus == .paused }
        XCTAssertGreaterThan(player.currentTime().seconds, 0)
    }

    func testRingAppearance() async throws {
        _ = try await ready()
        for dark in [false, true] {
            var theme = SBTheme.make(dark: dark, highContrast: false)
            if dark { theme.tint = 10 }
            let sample = VStack(spacing: 24) {
                HStack(spacing: 10) {
                    sampleAvatar("Your story", 1, [true, true, true], mine: true)
                    sampleAvatar("Mira", 2, [false])
                    sampleAvatar("Jae", 3, [true, false, false])
                    sampleAvatar("Alex", 4, [true, true])
                }
                HStack(spacing: 10) {
                    sampleAvatar("Sun", 5, [true])
                    sampleAvatar("Lina", 6, [false, false])
                    sampleAvatar("Casey", 7, [true, true, false, true, false])
                    sampleAvatar("Sam", 8, (0..<24).map { $0 < 16 })
                }
            }.foregroundStyle(theme.fg).padding(18).background(theme.bg).environment(\.sb, theme)
            let renderer = ImageRenderer(content: sample)
            renderer.scale = 3
            let rendered = try XCTUnwrap(renderer.uiImage)
            let attachment = XCTAttachment(image: rendered)
            attachment.name = dark ? "story-ring-dark" : "story-ring-light"
            attachment.lifetime = .keepAlways
            add(attachment)
        }
    }

    private func sampleAvatar(_ name: String, _ id: UInt8, _ seen: [Bool], mine: Bool = false) -> some View {
        let posts = frames(seen, author: id)
        return StoryAvatar(name: name, id: posts[0].author, photo: nil,
                           progress: StoryProgress(posts, mine: mine))
    }
}
