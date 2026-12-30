import AVFoundation
import SongbirdCore
import SwiftUI
import XCTest
@testable import Songbird

final class StoryRingTests: LocalCase {
    private func frames(_ seen: [Bool], author: UInt8 = 1) -> [StoryFrame] {
        seen.enumerated().map { index, viewed in
            StoryFrame(seen: viewed, liked: false, allowLikes: true, allowReplies: true, author: Data(repeating: author, count: 16),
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

    func testReplyLayoutAndShortBubbles() async throws {
        let theme = SBTheme.make(dark: true, highContrast: false)
        let author = Data(repeating: 1, count: 16)
        let id = Data(repeating: 2, count: 16)
        let back = LinearGradient(colors: [.indigo, .purple], startPoint: .topLeading, endPoint: .bottomTrailing)
        let replying = StoryReplying(to: "Mira", sent: {})
        try await snapshot("story-reply", StoryReplyBar(author: author, story: id, replying: replying)
            .frame(maxHeight: .infinity, alignment: .bottom).background(back)
            .environment(\.colorScheme, .dark).environment(\.sb, theme))
        XCTAssertEqual(replying.engagement, .none, "a story goes on until its field is used")
        let examples = VStack(spacing: 8) {
            ForEach(0..<4) { index in
                let entry = MessageEntry(
                    chat: Data(repeating: 1, count: 16), author: Data(repeating: 2, count: 16),
                    id: Data(repeating: UInt8(index), count: 16), mine: index < 2, sentMs: 1, storedMs: 1, status: .read,
                    body: .text(text: index.isMultiple(of: 2) ? "i" : "Longer text", linkUrl: nil,
                                linkTitle: "", linkDescription: "", pictures: [], packLink: nil),
                    replyAuthor: nil, replyId: nil, replyStory: nil, replyText: "", reactions: [], reacted: [], starred: false,
                    pinned: false, forwarded: false, downloaded: true, removed: false, edited: false,
                    album: nil, albumIndex: 0, albumCount: 0, files: 0)
                MessageBubble(item: MessageItem(m: entry), group: false, ink: .of(theme: 0, sb: theme),
                              latestMine: false, onReply: { _ in }, onJump: { _ in })
            }
        }.environment(\.sb, theme).frame(maxHeight: .infinity).background(theme.bg.ignoresSafeArea())
        try await snapshot("short-bubbles", examples)
    }

    /// Above an answer: the story's picture, or its words on its colors.
    @MainActor func testThumbnails() async throws {
        let theme = SBTheme.make(dark: false, highContrast: false)
        let noise = UIGraphicsImageRenderer(size: CGSize(width: 900, height: 1600)).image { context in
            for y in stride(from: 0, to: 1600, by: 10) {
                for x in stride(from: 0, to: 900, by: 10) {
                    UIColor(hue: CGFloat((x * 7 + y * 13) % 97) / 97, saturation: 0.9, brightness: CGFloat((x * 31 + y * 17) % 89) / 89, alpha: 1).setFill()
                    context.fill(CGRect(x: x, y: y, width: 10, height: 10))
                }
            }
        }
        let clip = try Data(contentsOf: XCTUnwrap(Bundle(for: StoryRingTests.self).url(forResource: "live-20s", withExtension: "mp4")))
        var pictures = [UIImage]()
        for (media, mime) in [(try XCTUnwrap(noise.jpegData(compressionQuality: 1)), "image/jpeg"), (clip, "video/mp4")] {
            let small = await StoryPicture.small(media, mime: mime)
            let jpeg = try XCTUnwrap(small, mime)
            XCTAssertLessThanOrEqual(jpeg.count, StoryPicture.most)
            let picture = try XCTUnwrap(UIImage(data: jpeg))
            XCTAssertLessThanOrEqual(max(picture.size.width, picture.size.height), CGFloat(StoryPicture.side))
            pictures.append(picture)
        }
        let none = await StoryPicture.small(clip, mime: "audio/mp4")
        XCTAssertNil(none)
        func post(_ mime: String, _ text: String, _ palette: UInt32) -> StoryFrame {
            var frame = frames([true])[0]
            frame.mime = mime
            frame.text = text
            frame.palette = palette
            return frame
        }
        try await snapshot("story-thumbnails", HStack(spacing: 12) {
            StoryThumbnail(frame: post("", "Sunday hike was worth every step", 7), picture: nil)
            StoryThumbnail(frame: post("image/jpeg", "", 1), picture: pictures[0])
            StoryThumbnail(frame: post("video/mp4", "", 1), picture: pictures[1])
            StoryThumbnail(frame: post("audio/mp4", "", 4), picture: nil)
            StoryThumbnail(frame: nil, picture: nil)
        }.frame(maxWidth: .infinity, maxHeight: .infinity).background(theme.bg.ignoresSafeArea()).environment(\.sb, theme))
    }

    @MainActor func testLikeShowsAtOnceAndFollowsTheLastTap() async throws {
        let frame = frames([false])[0]
        let likes = StoryLikes()
        var sent = [Bool]()
        for _ in 0..<3 {
            likes.toggle(frame) { wanted in
                sent.append(wanted)
                try? await Task.sleep(for: .milliseconds(50))
                return true
            }
        }
        XCTAssertTrue(likes.liked(frame), "the heart doesn't wait for the server")
        try await eventually { sent.last == true }
        try await Task.sleep(for: .milliseconds(150))
        XCTAssertEqual(sent, [true], "taps that cancel out send nothing more")
        likes.toggle(frame) { _ in false }
        XCTAssertFalse(likes.liked(frame))
        try await eventually { likes.liked(frame) }
    }

    func testTimeLeftAndSummary() {
        XCTAssertEqual(StoryViewer.left(5 * 3_600_000, at: 0), "5h left")
        XCTAssertEqual(StoryViewer.left(59 * 60_000, at: 0), "59m left")
        XCTAssertEqual(StoryViewer.left(1, at: 5), "1m left")
        XCTAssertEqual(StorySummary.words(seen: 2, people: 3), "Seen by 2")
        XCTAssertEqual(StorySummary.words(seen: 0, people: 1), "Activity")
        XCTAssertEqual(StorySummary.words(seen: 0, people: 0), "No views yet")
    }

    /// A clip in a story starts by itself, waits while something is over it, and says when it ends.
    func testClipPlaysByItself() async throws {
        _ = try await ready()
        let bytes = try Data(contentsOf: XCTUnwrap(Bundle(for: StoryRingTests.self).url(forResource: "live-20s", withExtension: "mp4")))
        var opened = false, ended = false
        var clip: AVPlayer?
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let previous = scene.keyWindow
        let window = UIWindow(windowScene: scene)
        func show(_ running: Bool) -> some View {
            StoryDisplay(mime: "video/mp4", bytes: bytes, opened: { opened = true }, playback: { clip = $0 },
                         running: running, ended: { ended = true }).environment(\.scenePhase, .active)
        }
        let host = UIHostingController(rootView: show(true))
        window.rootViewController = host
        window.makeKeyAndVisible()
        defer { window.isHidden = true; window.rootViewController = nil; previous?.makeKeyAndVisible() }
        try await eventually { opened && (clip?.currentTime().seconds ?? 0) > 0 }
        host.rootView = show(false)
        try await eventually { clip?.timeControlStatus == .paused }
        host.rootView = show(true)
        await clip?.seek(to: CMTime(seconds: 19.5, preferredTimescale: 600))
        try await eventually { ended }
    }

    func testOwnerBadge() throws {
        let theme = SBTheme.make(dark: true, highContrast: false)
        let sample = HStack(spacing: 10) {
            StoryOwnerBadge(name: "Ana", id: Data(repeating: 1, count: 16), photo: nil,
                            posts: frames([false, false]), create: {}, watch: {})
            sampleAvatar("Mira", 2, [false])
            sampleAvatar("Jae", 3, [true, false, false])
            sampleAvatar("Alex", 4, [true, true])
        }.buttonStyle(.plain).foregroundStyle(theme.fg).padding(18).background(theme.bg).environment(\.sb, theme)
        let renderer = ImageRenderer(content: sample)
        renderer.scale = 3
        let image = try XCTUnwrap(renderer.uiImage)
        let attachment = XCTAttachment(image: image)
        attachment.name = "story-row"
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    func testStoryClock() {
        var clock = StoryClock()
        clock.setRunning(true, at: 1)
        XCTAssertEqual(clock.seconds(at: 1.016), 0.016, accuracy: 0.0001)
        clock.setRunning(false, at: 3)
        XCTAssertEqual(clock.seconds(at: 24), 2)
        clock.setRunning(true, at: 24)
        clock.setRunning(true, at: 26)
        XCTAssertEqual(clock.seconds(at: 30), 8)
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
        try await snapshot("invalid-image", StoryDisplay(mime: "image/jpeg", bytes: Data(), opened: { openings += 1 }))
        XCTAssertEqual(openings, 0)
        try await snapshot("displayed-image", StoryDisplay(mime: "image/jpeg", bytes: jpeg, opened: { openings += 1 }))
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

final class VoiceHoldTests: XCTestCase {
    private let still = CGSize.zero

    func testLiftingSendsAndATapLocks() {
        var hold = VoiceHold()
        XCTAssertTrue(hold.press())
        XCTAssertFalse(hold.press())
        XCTAssertEqual(hold.settle(recording: true, locked: false), .none)
        hold.release(after: 2, translation: still)
        XCTAssertEqual(hold.settle(recording: true, locked: false), .send)
        XCTAssertEqual(hold.settle(recording: true, locked: false), .none)

        XCTAssertTrue(hold.press())
        hold.release(after: 0.1, translation: still)
        XCTAssertEqual(hold.settle(recording: true, locked: false), .lock)
    }

    func testAFingerGoneBeforeRecordingStartsStillCounts() {
        var hold = VoiceHold()
        _ = hold.press()
        hold.release(after: 1, translation: CGSize(width: -140, height: 0))
        XCTAssertEqual(hold.settle(recording: false, locked: false), .none)
        XCTAssertEqual(hold.settle(recording: true, locked: false), .cancel)
    }

    func testATouchTheSystemTookLeavesTheRecordingWithItsButtons() {
        var hold = VoiceHold()
        _ = hold.press()
        hold.interrupt()
        XCTAssertEqual(hold.settle(recording: false, locked: false), .none)
        XCTAssertEqual(hold.settle(recording: true, locked: false), .lock)
        // After a real end, the late word from the system changes nothing.
        _ = hold.press()
        hold.release(after: 2, translation: still)
        hold.interrupt()
        XCTAssertEqual(hold.settle(recording: true, locked: false), .send)
    }

    func testALockedRecordingIsOnlyEndedByItsButtons() {
        var hold = VoiceHold()
        _ = hold.press()
        hold.release(after: 3, translation: CGSize(width: 0, height: -90))
        XCTAssertEqual(hold.settle(recording: true, locked: true), .none)
        XCTAssertEqual(hold.settle(recording: true, locked: false), .none)
    }
}
