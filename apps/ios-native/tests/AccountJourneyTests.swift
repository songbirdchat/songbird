import AVFoundation
import SongbirdCore
import SwiftUI
import XCTest
@testable import Songbird

/// State-bearing tests. Run individual methods in the order documented for
/// the disposable accounts. No credentials enter fixtures or XCTest arguments.
final class AccountJourneys: LocalCase {
    func signedIn() async throws -> SongbirdCore {
        let core = try await ready()
        try await eventually { self.model.onboarded && ["qaapple", "qaappleb", "qaapplelock", "qaapplebackup", "qaappleread", "qaapplelinked"].contains(core.profile().username ?? "") }
        return core
    }

    func testResumeEnrollment() async throws {
        let core = try await ready()
        guard core.account() != nil else { return XCTFail("No local account yet") }
        guard let username = core.profile().username, ["qaapple", "qaappleb", "qaapplelock", "qaapplebackup", "qaappleread", "qaapplelinked"].contains(username)
        else { return XCTFail("No enrolled QA username") }
        guard !model.onboarded else { return }
        let flow = Onboarding()
        flow.resumeRegistration()
        guard [.profile, .recovery, .backupOffer].contains(flow.step)
        else { return XCTFail("Unexpected recovery state") }
        try await core.setProfile(name: username == "qaapple" ? "Apple North" : "Apple South", about: "Local QA")
        flow.confirmRecovery()
        flow.finish(welcome: "Ready")
        // XCTest terminates the host between calls without waiting for defaults.
        UserDefaults.standard.synchronize()
        try await eventually { self.model.onboarded }
        try await Task.sleep(for: .seconds(2))
    }

    func testEnroll() async throws {
        let core = try await ready()
        try XCTSkipUnless(core.account() == nil, "Requires a fresh simulator")
        let path = FileManager.default.temporaryDirectory.appendingPathComponent("qa-enroll")
        NSLog("QA_ENROLL_READY")
        try await eventually { FileManager.default.fileExists(atPath: path.path) }
        let fields = try String(contentsOf: path, encoding: .utf8).split(whereSeparator: \.isNewline).map(String.init)
        try FileManager.default.removeItem(at: path)
        guard fields.count == 2, ["qaapple", "qaappleb", "qaapplelock", "qaapplebackup", "qaappleread", "qaapplelinked"].contains(fields[0]) else { throw CocoaError(.fileReadCorruptFile) }
        let flow = Onboarding()
        flow.go(.invite)
        flow.invite = fields[1]
        flow.go(.username)
        flow.username = fields[0]
        flow.create()
        flow.create()
        try await eventually { flow.step == .profile && core.account() != nil }
        XCTAssertFalse(flow.step.canGoBack)
        try await core.setProfile(name: fields[0] == "qaapple" ? "Apple North" : "Apple South", about: "Local QA")
        flow.confirmRecovery()
        flow.finish(welcome: "Ready")
        // XCTest terminates the host between calls without waiting for defaults.
        UserDefaults.standard.synchronize()
        try await eventually { self.model.onboarded && self.model.profile.about == "Local QA" }
        try await Task.sleep(for: .seconds(2))
        XCTAssertTrue(try core.isMainDevice())
    }

    func peer(_ name: String, _ core: SongbirdCore) async throws -> Data {
        guard case .account(let id, _) = try await core.find(input: name) else { throw CocoaError(.fileReadUnknown) }
        return id
    }

    func testPixelRequest() async throws {
        let core = try await signedIn()
        let other = try await peer(core.profile().username == "qaappleb" ? "qapixelb" : "qapixel", core)
        let id = try await core.sendText(chat: other, text: "Northern lights 🕊️", replyAuthor: nil, replyId: nil)
        let m = try await core.message(author: try XCTUnwrap(model.me), id: id)
        XCTAssertTrue(m?.chat == other)
    }

    func testOtherPixelRequest() async throws {
        let core = try await signedIn()
        try XCTSkipUnless(core.profile().username == "qaapple")
        let other = try await peer("qapixelb", core)
        let id = try await core.sendText(chat: other, text: "Across the fjord", replyAuthor: nil, replyId: nil)
        let m = try await core.message(author: try XCTUnwrap(model.me), id: id)
        XCTAssertEqual(m?.chat, other)
    }

    func testPhoneRequest() async throws {
        let core = try await signedIn()
        let other = try await peer("qaappleb", core)
        _ = try await core.sendText(chat: other, text: "Saffron finch", replyAuthor: nil, replyId: nil)
    }

    func testLocalPreferences() async throws {
        let core = try await signedIn()
        XCTAssertTrue(core.profile().username == "qaapple")
        var settings = core.settings()
        settings.theme = .dark
        settings.animations = false
        settings.chatWallpaper = 2
        settings.hideInSwitcher = true
        settings.blockScreenshots = true
        settings.notifySound = true
        settings.groupTone = "Flutter"
        settings.hideNotificationContent = true
        settings.autoPhotosCellular = false
        settings.autoVideoCellular = false
        settings.autoAudioCellular = false
        settings.autoDocsCellular = false
        settings.typingIndicators = false
        settings.readReceipts = false
        settings.nudges = false
        settings.hdUploads = true
        settings.lists = ["Field notes"]
        try await core.setSettings(settings: settings)
        try await core.setProfile(name: "Apple North", about: "Local QA")
        try await core.setStatus(text: "Observing", emoji: "🌊", expiresMs: Times.nowMs + 3_600_000, audience: .nobody)
        try await eventually { self.model.settings?.theme == .dark && self.model.profile.status == "Observing" }
        Shield.shared.captured = true
        XCTAssertTrue(Shield.shared.covered && Shield.shared.showing)
        Shield.shared.captured = false
        XCTAssertFalse(Shield.shared.covered)
        let devices = try await core.devices()
        XCTAssertTrue(devices.count == 1 && devices[0].primary && devices[0].current)
        try await core.renameDevice(device: devices[0].id, name: "Northern phone")
        let updated = try await core.devices()
        XCTAssertTrue(updated.first?.name == "Northern phone")
        try await core.setStoriesEnabled(enabled: false)
        XCTAssertFalse(core.storiesEnabledNow())
        try await core.setStoriesEnabled(enabled: true)
        XCTAssertTrue(core.storiesEnabledNow())
        let shortcut = try await core.closeFriends()
        XCTAssertTrue(shortcut.isEmpty)
        let gif = try animation()
        let shelf = model.gifShelf
        let entry = GifShelf.Entry(gif: GifInfo(id: "localSample", width: 240, height: 160, still: "", gif: ""), data: gif)
        shelf.load()
        try await eventually { shelf.ready }
        if !shelf.saved("localSample") { shelf.toggle(entry) }
        shelf.used(entry)
        shelf.used(entry)
        try await eventually { shelf.saved("localSample") && shelf.entries("recent").count == 1 }
        shelf.clearRecent()
        try await eventually { shelf.entries("recent").isEmpty }
        XCTAssertTrue(shelf.saved("localSample"))
        verifyPreferences(core)
    }

    private func verifyPreferences(_ core: SongbirdCore) {
        let settings = core.settings()
        XCTAssertTrue(settings.hideInSwitcher && settings.blockScreenshots)
        XCTAssertTrue(settings.hideNotificationContent && settings.notifySound && settings.groupTone == "Flutter")
        XCTAssertTrue(settings.theme == .dark && settings.chatWallpaper == 2 && !settings.animations)
        XCTAssertFalse(settings.typingIndicators || settings.readReceipts || settings.nudges)
        XCTAssertFalse(settings.autoPhotosCellular || settings.autoVideoCellular ||
                       settings.autoAudioCellular || settings.autoDocsCellular)
        XCTAssertTrue(settings.hdUploads)
        XCTAssertTrue(core.profile().status == "Observing" && core.profile().statusEmoji == "🌊")
    }

    func testSpace() async throws {
        let core = try await signedIn()
        let other = try await peer("qaappleb", core)
        let group = try await core.createGroup(title: "Island", members: [other])
        try await core.setGroupInfo(group: group, title: "Island notes", about: "Field journal")
        let info = try await core.groupInfo(group: group)
        XCTAssertTrue(info.title == "Island notes" && info.about == "Field journal")
        let space = try await core.createCommunity(title: "Archipelago", members: [])
        try await core.communityAddGroup(community: space, group: group)
        let groups = try await core.communityGroups(community: space)
        XCTAssertTrue(groups?.contains(group) == true)
        let channel = try await core.createChannel(title: "Bulletin")
        let details = try await core.groupInfo(group: channel)
        XCTAssertTrue(details.channel)
        _ = try await core.sendText(chat: channel, text: "First bulletin", replyAuthor: nil, replyId: nil)
    }

    func testCallLinks() async throws {
        let core = try await signedIn()
        let call = try await core.createCallLink(name: "Forest", video: true, lobby: true)
        let description = try await core.describeCallLink(url: call.url)
        XCTAssertTrue(description?.video == true && description?.lobby == true)
        let calls = try await core.callLinks()
        XCTAssertTrue(calls.contains { $0.url == call.url })
        try await core.revokeCallLink(url: call.url)
        let remaining = try await core.callLinks()
        XCTAssertFalse(remaining.contains { $0.url == call.url })
    }

    // A one-shot quota rehearsal on the dedicated local stack. The first
    // refusal must be explicit, and the next launch must not retry it.
    private var quotaFile: URL {
        URL.applicationSupportDirectory.appendingPathComponent("qaRefusedGroupIndex")
    }
    private func title(_ index: Int) -> String { "QA local limit \(index)" }

    func testCreateLimit() async throws {
        let core = try await signedIn()
        let other = try await peer("qaappleb", core)
        guard core.profile().username == "qaapple",
              !core.chatList().chats.contains(where: { $0.title.hasPrefix("QA local limit ") })
        else { return XCTFail("Requires a clean local group fixture") }
        for index in 0..<5 {
            do {
                _ = try await core.createGroup(title: title(index), members: [other])
            } catch CoreFailure.explained(let message) {
                XCTAssertEqual(message, "Too many groups, channels or Spaces created. Wait a few minutes and try again.")
                try String(index).write(to: quotaFile, atomically: true, encoding: .utf8)
                NSLog("QA_EXPLICIT_LIMIT accepted=%d", index)
                try await Task.sleep(for: .seconds(2))
                XCTAssertFalse(core.chatList().chats.contains { $0.title == self.title(index) })
                return
            }
        }
        XCTFail("Expected the local creation quota to be reached")
    }

    func testCreateLimitAfterRestart() async throws {
        let core = try await signedIn()
        let index = try XCTUnwrap(Int(String(contentsOf: quotaFile, encoding: .utf8)))
        guard (0..<5).contains(index) else { return XCTFail("Invalid quota fixture index") }
        try await Task.sleep(for: .seconds(6))
        let rows = core.chatList().chats
        for i in 0..<index {
            XCTAssertEqual(rows.filter { $0.title == self.title(i) }.count, 1)
        }
        XCTAssertFalse(rows.contains { $0.title == self.title(index) })
    }

    func testAvatar() async throws {
        let core = try await signedIn()
        let me = try XCTUnwrap(model.me)
        let bytes = try XCTUnwrap(image().jpegData(compressionQuality: 0.8))
        try await core.setAvatar(image: bytes)
        let saved = try await core.avatar(account: me)
        XCTAssertTrue(saved == bytes)
        try await core.removeAvatar()
        let after = try await core.avatar(account: me)
        XCTAssertNil(after)
    }

    func testHarborReview() async throws {
        let core = try await signedIn()
        let group = try XCTUnwrap(model.chats.first { $0.title == "Harbor" })
        try await eventually {
            let rows = try await core.messages(chat: group.id, beforeMs: nil, limit: 50)
            return rows.contains {
                if case .poll(_, let options, _, _, _, _) = $0.body {
                    return options.reduce(0) { $0 + Int($1.votes) } == 3
                }
                return false
            }
        }
        let rows = try await core.messages(chat: group.id, beforeMs: nil, limit: 50)
        XCTAssertTrue(rows.contains { $0.copyText == "See you there" && $0.replyId != nil })
    }

    func testHarbor() async throws {
        let core = try await signedIn()
        let south = try await peer("qaappleb", core)
        let pixel = try await peer("qapixel", core)
        guard !core.chatList().chats.contains(where: { $0.title == "Harbor" }) else {
            return XCTFail("Existing Harbor group. Review the earlier attempt before creating.")
        }
        let group = try await core.createGroup(title: "Harbor", members: [south, pixel])
        try await postToHarbor(core, group)
    }

    /// If the server temporarily throttled creation, inspect the existing
    /// group on restart. Never create again as a side effect of this check.
    func testPendingHarbor() async throws {
        let core = try await signedIn()
        let group = try XCTUnwrap(model.chats.first { $0.title == "Harbor" })
        let rows = try await core.messages(chat: group.id, beforeMs: nil, limit: 50)
        XCTAssertFalse(rows.contains { $0.copyText == "Meet at noon" })
        try await postToHarbor(core, group.id)
    }

    private func postToHarbor(_ core: SongbirdCore, _ group: Data) async throws {
        let details = try await core.groupInfo(group: group)
        XCTAssertEqual(details.members.count, 3)
        _ = try await core.sendText(chat: group, text: "Meet at noon", replyAuthor: nil, replyId: nil)
        let poll = try await core.sendPoll(chat: group, question: "Which pier?", options: ["One", "Two"], multiple: false, correctOption: nil)
        let author = try XCTUnwrap(model.me)
        try await core.vote(chat: group, author: author, id: poll, options: [0])
        try await quote(core, chat: group)
        try await Task.sleep(for: .seconds(3))
    }

    func testReviewHarborInvitation() async throws {
        let core = try await signedIn()
        let reviews = try await core.groupKeyReviews()
        NSLog("QA_HARBOR reviews=%d matching=%d visible=%d", reviews.count,
              reviews.filter { $0.invitation && $0.title == "Harbor" }.count,
              model.chats.filter { $0.title == "Harbor" }.count)
        if let review = reviews.first(where: { $0.invitation && !$0.outgoing && $0.title == "Harbor" }) {
            try await core.requestGroupKeys(token: review.token)
        }
        try await eventually { self.model.chats.contains { $0.title == "Harbor" } }
    }

    func testHarborReply() async throws {
        let core = try await signedIn()
        try await eventually { self.model.chats.contains { $0.title == "Harbor" } }
        let group = try XCTUnwrap(model.chats.first { $0.title == "Harbor" })
        let rows = try await core.messages(chat: group.id, beforeMs: nil, limit: 50)
        let invitation = try XCTUnwrap(rows.first { $0.copyText == "Meet at noon" })
        let poll = try XCTUnwrap(rows.first { if case .poll = $0.body { true } else { false } })
        try await core.vote(chat: group.id, author: poll.author, id: poll.id, options: [1])
        _ = try await core.sendText(chat: group.id, text: "See you there", replyAuthor: invitation.author, replyId: invitation.id)
        try await Task.sleep(for: .seconds(3))
    }

    func testGroupQuote() async throws {
        let core = try await signedIn()
        let group = try XCTUnwrap(core.chatList().chats.first { $0.title == "Bird notes" })
        try await quote(core, chat: group.id)
    }

    func testLongQuote() async throws {
        let core = try await signedIn()
        let other = try await peer("qaappleb", core)
        try await quote(core, chat: other)
    }

    private func quote(_ core: SongbirdCore, chat other: Data) async throws {
        let author = try XCTUnwrap(model.me)
        for count in [24, 100] {
            let line = "Tern 🐦 " + String(repeating: "مرحبا 👩🏽‍🚀 ", count: count)
            let first = try await core.sendText(chat: other, text: line, replyAuthor: nil, replyId: nil)
            let reply = try await core.sendText(chat: other, text: "Reply", replyAuthor: author, replyId: first)
            let message = try await core.message(author: author, id: reply)
            XCTAssertTrue(message?.replyId == first && message?.replyAuthor == author)
        }
    }

    func testLocalChat() async throws {
        let core = try await signedIn()
        let other = try await peer("qaappleb", core)
        let group: Data
        if let existing = core.chatList().chats.first(where: { $0.title == "Bird notes" && !$0.pinned }) {
            group = existing.id
        } else {
            group = try await core.createGroup(title: "Bird notes", members: [other])
        }
        let author = try XCTUnwrap(model.me)
        let line = "Tern 🐦 " + String(repeating: "مرحبا 👩🏽‍🚀 ", count: 24)
        let first = try await core.sendText(chat: group, text: line, replyAuthor: nil, replyId: nil)
        let reply = try await core.sendText(chat: group, text: "Reply", replyAuthor: author, replyId: first)
        let saved = try await core.message(author: author, id: reply)
        XCTAssertTrue(saved?.replyId == first && saved?.replyAuthor == author)
        let poll = try await core.sendPoll(chat: group, question: "Which shore?", options: ["East", "West"], multiple: false, correctOption: nil)
        try await core.vote(chat: group, author: author, id: poll, options: [0])
        try await core.vote(chat: group, author: author, id: poll, options: [1])
        try await core.closePoll(chat: group, id: poll)
        try core.setStarred(chat: group, author: author, id: first, starred: true)
        try core.setPinned(chat: group, pinned: true)
        try core.setMutedUntil(chat: group, untilMs: .max)
        try core.setChatLists(chat: group, lists: ["Field notes"])
        try core.setChatTone(chat: group, tone: "Pip")
        XCTAssertThrowsError(try core.setChatTheme(chat: group, theme: 2))
        try core.setChatTheme(chat: group, theme: 0)
        try await core.setDraft(chat: group, draft: "未发送 🕊️")
        try await eventually { self.model.chat(group)?.draft == "未发送 🕊️" }
        try await checkLocalChat(core)
    }

    private func checkLocalChat(_ core: SongbirdCore) async throws {
        let group = try XCTUnwrap(core.chatList().chats.first { $0.title == "Bird notes" && $0.pinned })
        XCTAssertTrue(group.draft == "未发送 🕊️")
        XCTAssertTrue(group.lists == ["Field notes"] && group.pinned && group.muted)
        XCTAssertTrue(group.tone == "Pip" && group.theme == 0)
        let saved = try await core.starred()
        XCTAssertTrue(saved.contains { $0.chat == group.id && $0.copyText.hasPrefix("Tern") })
        let rows = try await core.messages(chat: group.id, beforeMs: nil, limit: 50)
        XCTAssertTrue(rows.contains { $0.replyId != nil })
        XCTAssertTrue(Set(rows.map(\.id)).count == rows.count)
    }

    func testRelaunch() async throws {
        let core = try await signedIn()
        verifyPreferences(core)
        try await checkLocalChat(core)
        let devices = try await core.devices()
        XCTAssertTrue(devices.first?.name == "Northern phone")
        let shelf = model.gifShelf
        shelf.load()
        try await eventually { shelf.ready }
        XCTAssertTrue(shelf.saved("localSample") && shelf.entries("recent").isEmpty)
        let space = try XCTUnwrap(core.chatList().chats.first { $0.title == "Archipelago" })
        let island = try XCTUnwrap(core.chatList().chats.first { $0.title == "Island notes" })
        let groups = try await core.communityGroups(community: space.id)
        XCTAssertTrue(groups?.contains(island.id) == true)
        let details = try await core.groupInfo(group: island.id)
        XCTAssertTrue(details.about == "Field journal")
    }

    func testLiveScene() async throws {
        let core = try await signedIn()
        let directID = try await peer("qaappleb", core)
        let contact = try XCTUnwrap(model.chat(directID))
        let url = try XCTUnwrap(Bundle(for: AccountJourneys.self).url(forResource: "live-20s", withExtension: "mp4"))
        let draft = await SceneMedia.video(url, quiet: true)
        let image = try XCTUnwrap(draft?.image)
        let frame = SceneFrame(x: 270, y: 680, zoom: 135, strength: 52)
        let pack = try await core.sceneFromPhoto(chat: contact.id, image: image, frame: frame, forBoth: false)
        try await eventually { self.model.chat(contact.id)?.scene == pack.id }
        let ref = try XCTUnwrap(SceneRef(chat: model.chat(contact.id)))
        XCTAssertTrue(ref.frame == frame)
        guard case let .video(movie, _, _)? = await SceneArtwork.art(ref) else {
            return XCTFail("Missing initial video")
        }
        let asset = AVURLAsset(url: movie.url)
        let duration = try await asset.load(.duration)
        let tracks = try await asset.loadTracks(withMediaType: .audio)
        XCTAssertLessThanOrEqual(duration.seconds, 15.1)
        XCTAssertTrue(tracks.isEmpty)
        // Simulate an interrupted write of the disposable playback copy. The
        // installed pack remains the source of truth.
        try Data(image.bytes.prefix(16)).write(to: movie.url, options: [.atomic, .completeFileProtection])
        guard case let .video(reloaded, _, _)? = await SceneArtwork.art(ref) else {
            return XCTFail("Did not recover the truncated movie")
        }
        XCTAssertTrue(try Data(contentsOf: reloaded.url) == image.bytes)
    }

    func testSwitch() async throws {
        let initial = try await signedIn()
        verifyPreferences(initial)
        let owner = try XCTUnwrap(model.me)
        let generation = model.storeGeneration
        let contact = try await peer("qaappleb", initial)
        let ref = try XCTUnwrap(SceneRef(chat: model.chat(contact)))
        let route = try XCTUnwrap(NoticeOpen(hex: contact.hex, owner: owner))
        let background = UIApplication.shared.beginBackgroundTask(withName: "Observe app handoff")
        defer { UIApplication.shared.endBackgroundTask(background) }
        NSLog("QA_SWITCH_OUT")
        try await eventually { self.model.parked }
        XCTAssertTrue(Shield.shared.away && Shield.shared.covered)
        XCTAssertFalse(model.ready)
        model.openRequest = route
        NSLog("QA_SWITCH_IN")
        try await eventually { self.model.ready && self.model.storeGeneration > generation }
        let current = try XCTUnwrap(model.core)
        XCTAssertTrue(model.me == owner && current !== initial)
        XCTAssertFalse(Shield.shared.away || Shield.shared.covered)
        try await eventually { Nav.shared.paths[.chats] == [.chat(contact)] && self.model.openRequest == nil }
        XCTAssertTrue(SceneRef(chat: model.chat(contact)) == ref)
        guard case let .video(_, poster, _)? = await SceneArtwork.art(ref) else {
            return XCTFail("No video after notification route")
        }
        XCTAssertGreaterThan(poster.size.width, 0)
        verifyPreferences(current)
        try await checkLocalChat(current)
        let shelf = model.gifShelf
        shelf.load()
        try await eventually { shelf.ready }
        XCTAssertTrue(shelf.saved("localSample") && shelf.entries("recent").isEmpty)
    }
}

extension AccountJourneys {
    private func batch(_ core: SongbirdCore, to person: Data) async throws {
        let photo = image()
        let raw = try XCTUnwrap(photo.pngData())
        var recipe = PhotoRecipe(filter: .film)
        recipe.crop.preset = 3
        recipe.labels = [.init(text: "Sunrise", position: .init(x: 0.5, y: 0.2), color: 0, size: 0.08)]
        let result = await recipe.export(raw, hd: false)
        let file = try XCTUnwrap(result)
        let gif = try animation()
        recipe.selection = 1..<3
        let trimmed = await recipe.export(gif, hd: true)
        let loop = try XCTUnwrap(trimmed)
        _ = try await core.sendFiles(chat: person, files: [file], caption: "Square sunrise")
        _ = try await core.sendFiles(chat: person, files: [loop], caption: "Looping sunset")
        _ = try await core.sendPoll(chat: person, question: "Which season?", options: ["Summer", "Winter"],
                                    multiple: false, correctOption: 0)
        _ = try await core.requestLocation(chat: person)
        _ = try await core.sendViewOnce(chat: person, file: file)
        try await core.setCloseFriends(peers: [person])
        let audience = try await core.closeFriends()
        XCTAssertTrue(audience == [person])
        var crop = StoryCrop()
        crop.preset = 1
        crop.flipped = true
        crop.degrees = 7
        let bytes = try XCTUnwrap(crop.render(photo).jpegData(compressionQuality: 0.8))
        _ = try await core.postStory(peers: audience, text: "", palette: 0, font: 0, mime: "image/jpeg", bytes: bytes)
    }

    func testSouthReply() async throws {
        let core = try await signedIn()
        let north = try await peer("qaapple", core)
        try await eventually { self.model.chat(north)?.request == true }
        try await core.acceptRequest(account: north)
        try await eventually { self.model.chat(north)?.request == false }
        let rows = try await core.messages(chat: north, beforeMs: nil, limit: 50)
        let request = try XCTUnwrap(rows.first { $0.copyText == "Saffron finch" })
        _ = try await core.sendText(chat: north, text: "سلام 👩🏽‍🚀", replyAuthor: north, replyId: request.id)
        try await core.react(chat: north, author: north, id: request.id, emoji: "🌊")
        try await batch(core, to: north)
        try await Task.sleep(for: .seconds(3))
    }

    private func respond(_ core: SongbirdCore, to peer: Data) async throws {
        let rows = try await core.messages(chat: peer, beforeMs: nil, limit: 75)
        let quiz = try XCTUnwrap(rows.first { if case .poll = $0.body { true } else { false } })
        try await core.vote(chat: peer, author: peer, id: quiz.id, options: [0])
        if let location = rows.first(where: { if case .locationRequest = $0.body { true } else { false } }) {
            try await core.declineLocationRequest(chat: peer, author: peer, id: location.id)
        }
        let media = rows.filter { $0.isVisual }
        var photo = false, animation = false
        for row in media {
            guard case .image(_, _, let w, let h, let isGIF, _) = row.body else { continue }
            let data = try await core.file(author: row.author, id: row.id, idx: 0)
            let decoded = try XCTUnwrap(PhotoRecipe.decode(data, limit: 4096))
            XCTAssertTrue(decoded.size.width == CGFloat(w) && decoded.size.height == CGFloat(h))
            if isGIF {
                let strip = await PhotoGIF.strip(data)
                XCTAssertGreaterThan(strip?.delays.count ?? 0, 1)
                animation = true
            } else { photo = true }
        }
        XCTAssertTrue(photo && animation)
        let frames = try await core.stories()
        let story = try XCTUnwrap(frames.first { $0.author == peer })
        try await core.viewStory(author: peer, id: story.id)
        if story.mime == "image/jpeg" {
            let frame = try await core.storyMedia(author: peer, id: story.id)
            XCTAssertNotNil(PhotoRecipe.decode(frame))
        }
        if let once = rows.first(where: { if case .viewOnce = $0.body { true } else { false } }) {
            let bytes = try await core.file(author: peer, id: once.id, idx: 0)
            XCTAssertNotNil(PhotoRecipe.decode(bytes))
            try await core.consumeViewOnce(author: peer, id: once.id)
            do {
                try await core.consumeViewOnce(author: peer, id: once.id)
                XCTFail("Duplicate view accepted")
            } catch {}
        }
    }

    func testNorthReview() async throws {
        let core = try await signedIn()
        let south = try await peer("qaappleb", core)
        try await eventually {
            let rows = try await core.messages(chat: south, beforeMs: nil, limit: 50)
            return rows.contains { if case .viewOnce = $0.body { true } else { false } }
        }
        let rows = try await core.messages(chat: south, beforeMs: nil, limit: 50)
        XCTAssertTrue(rows.filter { $0.replyId != nil && $0.copyText.contains("سلام") }.count == 1)
        XCTAssertTrue(rows.contains { if case .locationRequest = $0.body { true } else { false } })
        try await respond(core, to: south)
        try await Task.sleep(for: .seconds(3))
    }

    func testPixelReview() async throws {
        let core = try await signedIn()
        let pixel = try await peer(core.profile().username == "qaappleb" ? "qapixelb" : "qapixel", core)
        try await eventually {
            let rows = try await core.messages(chat: pixel, beforeMs: nil, limit: 75)
            return rows.contains {
                if case .image(let caption, _, _, _, true, _) = $0.body {
                    return caption == "Moving stripe revised" && $0.edited
                }
                return false
            }
        }
        let rows = try await core.messages(chat: pixel, beforeMs: nil, limit: 75)
        XCTAssertTrue(rows.contains {
            if case .image(let caption, _, _, _, false, _) = $0.body {
                return caption == "Sunrise revised" && $0.edited
            }
            return false
        })
        XCTAssertTrue(rows.contains {
            if case .location("Test island", _, 0, 0, _, _, _, _, _) = $0.body { return true }
            return false
        })
        try await respond(core, to: pixel)
        try await Task.sleep(for: .seconds(3))
    }

    func testBlock() async throws {
        let core = try await signedIn()
        let other = try await peer("qaapple", core)
        try await core.block(account: other)
        try await eventually { self.model.chat(other)?.blocked == true }
    }

    func testBlockedOnReturn() async throws {
        let core = try await signedIn()
        let owner = try XCTUnwrap(model.me)
        let other = try await peer("qaapple", core)
        let blocked = try await core.blocked()
        XCTAssertTrue(blocked.contains(other))
        let request = try XCTUnwrap(NoticeOpen(hex: other.hex, owner: owner))
        model.openRequest = request
        try await eventually { self.model.openRequest == nil }
        XCTAssertFalse(Nav.shared.paths[.chats] == [.chat(other)])
        try await core.unblock(account: other)
        try await eventually { self.model.chat(other)?.blocked == false }
        let remaining = try await core.blocked()
        XCTAssertFalse(remaining.contains(other))
    }

    func testSouthDelivery() async throws {
        let core = try await signedIn()
        let north = try await peer("qaapple", core)
        let rows = try await core.messages(chat: north, beforeMs: nil, limit: 50)
        XCTAssertTrue(rows.contains {
            if case .poll(_, let options, _, _, _, _) = $0.body { return options.first?.votes == 1 }
            return false
        })
        XCTAssertTrue(rows.contains {
            if case .locationRequest(_, let answers) = $0.body { return answers.count == 1 }
            return false
        })
        let audience = try await core.closeFriends()
        XCTAssertTrue(audience == [north])
        let frames = try await core.stories()
        let mine = try XCTUnwrap(frames.first { $0.author == model.me })
        let viewers = try await core.storyActivity(id: mine.id)
        XCTAssertTrue(viewers.isEmpty)
        _ = try await core.deleteStory(id: mine.id)
        let after = try await core.stories()
        XCTAssertFalse(after.contains { $0.id == mine.id })
    }
}

extension AccountJourneys {
    private var lockFixture: URL { URL.applicationSupportDirectory.appendingPathComponent("qaDisposableLock") }

    func testPrepareLockedChat() async throws {
        let core = try await signedIn()
        try XCTSkipUnless(core.profile().username == "qaapplelock")
        let other = try await peer("qakeypad", core)
        try await eventually { self.model.chat(other)?.request == true }
        try await core.acceptRequest(account: other)
        try await eventually { self.model.chat(other)?.request == false }
        let code = String(Int.random(in: 100000...999999))
        try code.write(to: lockFixture, atomically: true, encoding: .utf8)
        try await core.setAppPasscode(code: code)
        try await core.setLocked(chat: other, locked: true)
        try await eventually { self.model.chat(other)?.locked == true }
        try await Task.sleep(for: .seconds(2))
    }

    func testLockedNotice() async throws {
        let core = try await signedIn()
        try XCTSkipUnless(core.profile().username == "qaapplelock")
        let other = try await peer("qakeypad", core)
        let chat = try XCTUnwrap(model.chat(other))
        XCTAssertTrue(chat.locked)
        let shield = Shield.shared
        try await eventually { shield.locked && !shield.checking }
        let notice = try XCTUnwrap(NoticeOpen(hex: other.hex, owner: model.me))
        model.openRequest = notice
        try await Task.sleep(for: .seconds(1))
        XCTAssertTrue(shield.showing && model.openRequest == notice)
        XCTAssertTrue(Nav.shared.paths[.chats]?.isEmpty ?? true)
        XCTAssertTrue(model.chat(other)?.unread == chat.unread)
        let code = try String(contentsOf: lockFixture, encoding: .utf8)
        guard case .opened = try await core.checkAppPasscode(code: code) else { return XCTFail("Fixture failed") }
        shield.unlock()
        try await eventually { self.model.openRequest == nil }
        XCTAssertTrue(Nav.shared.paths[.chats] == [.locked])
        try await Task.sleep(for: .seconds(1))
        XCTAssertTrue(model.chat(other)?.unread == chat.unread)
        XCTAssertTrue(model.chat(other)?.locked == true)
    }
}

extension AccountJourneys {
    func testLockedBlockedNotice() async throws {
        let core = try await signedIn()
        try XCTSkipUnless(core.profile().username == "qaapplelock")
        let other = try await peer("qakeypad", core)
        let shield = Shield.shared
        try await eventually { shield.locked && !shield.checking }
        let chat = try XCTUnwrap(model.chat(other))
        XCTAssertTrue(chat.locked)
        let notice = try XCTUnwrap(NoticeOpen(hex: other.hex, owner: model.me))
        model.openRequest = notice
        try await core.block(account: other)
        try await eventually { self.model.chat(other)?.blocked == true }
        XCTAssertTrue(shield.showing && model.openRequest == notice)
        let code = try String(contentsOf: lockFixture, encoding: .utf8)
        guard case .opened = try await core.checkAppPasscode(code: code) else { return XCTFail("Fixture failed") }
        shield.unlock()
        try await eventually { self.model.openRequest == nil }
        XCTAssertTrue(Nav.shared.paths[.chats]?.isEmpty ?? true)
        try await core.unblock(account: other)
        try await eventually { self.model.chat(other)?.blocked == false }
        try await Task.sleep(for: .seconds(1))
        XCTAssertTrue(Nav.shared.paths[.chats]?.isEmpty ?? true)
        XCTAssertTrue(model.chat(other)?.locked == true)
    }
}

extension AccountJourneys {
    private var backupMarker: URL {
        URL.applicationSupportDirectory.appendingPathComponent("qaPreviousBackupTime")
    }

    /// Prepare the same server defaults as the wizard without exposing any
    /// part of a recovery key to UI automation, screenshots or arguments.
    func testPrepareBackup() async throws {
        let core = try await signedIn()
        try XCTSkipUnless(core.profile().username == "qaapplebackup")
        try await core.setBackupSettings(settings: .fresh)
        let settings = try await core.backupSettings()
        XCTAssertTrue(settings.on && settings.place == .server && settings.second == nil)
        let state = core.backupState()
        XCTAssertFalse(state.running)
        try String(state.lastMs).write(to: backupMarker, atomically: true, encoding: .utf8)
    }

    /// Run in a new host after each Back up now tap. The UI rounds times to
    /// minutes, so compare persisted millisecond timestamps on the core.
    func testConfirmBackup() async throws {
        let core = try await signedIn()
        try XCTSkipUnless(core.profile().username == "qaapplebackup")
        let settings = try await core.backupSettings()
        XCTAssertTrue(settings.on && settings.place == .server)
        let previous = try XCTUnwrap(UInt64(String(contentsOf: backupMarker, encoding: .utf8)))
        let state = core.backupState()
        XCTAssertFalse(state.running)
        XCTAssertTrue(state.problem == nil)
        XCTAssertGreaterThan(state.lastMs, previous)
        XCTAssertGreaterThan(state.lastBytes, 0)
        NSLog("QA_BACKUP progressed=%d nonempty=%d signedOut=%d", state.lastMs > previous ? 1 : 0,
              state.lastBytes > 0 ? 1 : 0, state.problemKind == .signedOut ? 1 : 0)
        if state.lastMs > previous {
            try String(state.lastMs).write(to: backupMarker, atomically: true, encoding: .utf8)
        }
    }
}

extension AccountJourneys {
    func testConfirmEncryptedFileBackup() async throws {
        let core = try await signedIn()
        try XCTSkipUnless(core.profile().username == "qaapplebackup")
        let settings = try await core.backupSettings()
        XCTAssertTrue(settings.on && settings.place == .folder)
        let directory = URL.documentsDirectory.appendingPathComponent("Backups", isDirectory: true)
        let previous = try XCTUnwrap(UInt64(String(contentsOf: backupMarker, encoding: .utf8)))
        let state = core.backupState()
        XCTAssertTrue(!state.running && state.problem == nil && state.lastMs > previous)
        try inspectBackupFiles(in: directory)
    }

    private func inspectBackupFiles(in directory: URL) throws {
        guard let paths = FileManager.default.enumerator(at: directory,
                includingPropertiesForKeys: [.isRegularFileKey, .fileSizeKey]) else {
            return XCTFail("No backup directory after restart")
        }
        var count = 0
        var bytes = 0
        for case let file as URL in paths {
            let properties = try file.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
            if properties.isRegularFile == true, let size = properties.fileSize, size > 0 {
                count += 1
                bytes += size
            }
        }
        XCTAssertGreaterThan(count, 0)
        XCTAssertGreaterThan(bytes, 0)
        NSLog("QA_FILE_BACKUP count=%d bytes=%d", count, bytes)
    }
}

extension AccountJourneys {
    func testRequestReadPeer() async throws {
        let core = try await signedIn()
        try XCTSkipUnless(core.profile().username == "qaappleread")
        let other = try await peer("qaapplebackup", core)
        try XCTSkipUnless(model.chat(other) == nil)
        let author = try XCTUnwrap(model.me)
        let request = try await core.sendText(chat: other, text: "Evening light · 0", replyAuthor: nil, replyId: nil)
        try await eventually {
            guard let status = try await core.message(author: author, id: request)?.status else { return false }
            return [.sent, .delivered, .read].contains(status)
        }
    }

    func testAcceptReadPeer() async throws {
        let core = try await signedIn()
        try XCTSkipUnless(core.profile().username == "qaapplebackup")
        let other = try await peer("qaappleread", core)
        try await eventually { self.model.chat(other)?.request == true }
        try await core.acceptRequest(account: other)
        try await eventually { self.model.chat(other)?.request == false }
    }

    /// Paired with testKeyboardIncoming. Verify the sender's receipts, not only
    /// the in-app badge. Using a fresh sender permits exactly one request.
    func testSendReadSequence() async throws {
        let core = try await signedIn()
        try XCTSkipUnless(core.profile().username == "qaappleread")
        let other = try await peer("qaapplebackup", core)
        let author = try XCTUnwrap(model.me)
        func send(_ line: Int) async throws -> Data {
            try await core.sendText(chat: other, text: "Evening light · \(line)", replyAuthor: nil, replyId: nil)
        }
        func wait(_ id: Data, _ status: MessageStatus) async throws {
            try await eventually { try await core.message(author: author, id: id)?.status == status }
        }
        try XCTSkipUnless(model.chat(other) != nil)
        for number in 1...24 { _ = try await send(number) }
        let initial = try await send(25)
        NSLog("QA_RECEIPT_INITIAL")
        try await wait(initial, .read)
        // Allow the reader to scroll into history and raise the keyboard.
        try await Task.sleep(for: .seconds(7))
        let hidden = try await send(26)
        try await wait(hidden, .delivered)
        try await Task.sleep(for: .seconds(2))
        let held = try await core.message(author: author, id: hidden)
        XCTAssertEqual(held?.status, .delivered)
        try await wait(hidden, .read)
        let visible = try await send(27)
        try await wait(visible, .read)
    }
}
