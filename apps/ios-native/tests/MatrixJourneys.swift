import AVFoundation
import CoreLocation
import Photos
import SongbirdCore
import SwiftUI
import XCTest
@testable import Songbird

extension LocalCase {
    /// Require a local refusal, not a network timeout or a missing fixture.
    func refused(_ label: String, _ perform: () async throws -> Void) async {
        do {
            try await perform()
            XCTFail("Accepted invalid action: \(label)")
        } catch let failure as CoreFailure {
            switch failure {
            case .noAccount, .alreadyRegistered, .noCall, .notCallable, .invalidArgument,
                 .rejected, .refused, .invalidInvite, .explained, .linkGone: break
            default: XCTFail("Unexpected failure: \(label)")
            }
        } catch { XCTFail("Unexpected error: \(label)") }
    }
}

extension FreshJourneys {
    func testUnsignedMatrix() async throws {
        let c = try await ready()
        try XCTSkipUnless(c.account() == nil && !model.onboarded)
        let missing = Data(repeating: 3, count: 16)
        XCTAssertTrue(c.chatList().chats.isEmpty)
        XCTAssertTrue(c.conversation().messages.isEmpty && c.conversation().chat == nil)
        XCTAssertTrue(c.savedContacts().contacts.isEmpty && c.profile().username == nil)
        XCTAssertTrue(c.callHistory().calls.isEmpty && model.call == nil)
        XCTAssertFalse(c.backupState().running)
        XCTAssertEqual(c.backupState().lastBytes, 0)
        XCTAssertEqual(c.transferStage(), .idle)
        XCTAssertEqual(c.state(), .ready)
        XCTAssertFalse(c.supportLog().contains("No account test text"))
        XCTAssertNil(Tones.file("None"))
        XCTAssertEqual(Tones.title("sbmsg-missing"), "Unavailable · Chirp")
        XCTAssertTrue(c.mapMaxZoom() > 0 && c.mapLineWidth(class: .motorway, zoom: 15) > 0)
        XCTAssertNil(SceneRef(chat: nil))
        XCTAssertFalse(c.settings().appLock)
        XCTAssertTrue(c.uploads().uploads.isEmpty)
        XCTAssertFalse(LinkCode.matches("SONGBIRD:CHILD:invalid"))
        await refused("story") { _ = try await c.postStory(peers: [missing], text: "Offline", palette: 0, font: 0, mime: "", bytes: Data()) }
        await refused("receipt") { try await c.viewStory(author: missing, id: missing) }
        await refused("call") { _ = try await c.startCall(peer: missing, video: false) }
        await refused("chat") { _ = try await c.sendText(chat: missing, text: "No account test text", replyAuthor: nil, replyId: nil) }
        await refused("group") { _ = try await c.createGroup(title: "Unsaved", members: []) }
        await refused("space") { _ = try await c.createCommunity(title: "Unsaved", members: []) }
        await refused("link") { _ = try await c.linkDevice(code: "SONGBIRD:LINK:invalid") }
        await refused("poll") { _ = try await c.sendPoll(chat: missing, question: "Test", options: ["One","Two"], multiple: false, correctOption: nil) }
        await refused("timer") { try await c.setTimer(chat: missing, secs: 86_400) }
        await refused("signal") { try await c.markPlayed(author: missing, id: missing) }
        await refused("location") { _ = try await c.requestLocation(chat: missing) }
        await refused("store") { try await c.markRead(chat: missing) }
        await refused("vault") { _ = try await c.backUpNow() }
        await refused("plan") { _ = try await c.familyInvite(name: "Pending") }
        await refused("discover") { try await c.acceptRequest(account: missing) }
        await refused("report") { _ = try await c.reportAndBlock(account: missing, reason: 1, messages: []) }
        XCTAssertFalse(c.supportLog().contains("No account test text"))
        XCTAssertTrue(c.chatList().chats.isEmpty && model.contacts.isEmpty)
        XCTAssertNil(c.account())
    }
}

extension AccountJourneys {
    func testSendPixelNorth() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaappleb")
        let pixel = try await peer("qapixel", c)
        let id = try await c.sendText(chat: pixel, text: "Island aurora", replyAuthor: nil, replyId: nil)
        let me = try XCTUnwrap(model.me)
        try await eventually {
            guard let status = try await c.message(author: me, id: id)?.status else { return false }
            return [.sent, .delivered, .read].contains(status)
        }
    }

    func testConnectPixelSouth() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaappleb")
        let pixel = try await peer("qapixelb", c)
        try await eventually { self.model.chat(pixel)?.request == true }
        try await c.acceptRequest(account: pixel)
        _ = try await c.sendText(chat: pixel, text: "Harbor reply", replyAuthor: nil, replyId: nil)
        try await eventually { self.model.chat(pixel)?.request == false }
        try await Task.sleep(for: .seconds(2))
    }
}

extension AccountJourneys {
    private func localFeatures(_ c: SongbirdCore, tag: String) async throws {
        let me = try XCTUnwrap(model.me)
        let username = try XCTUnwrap(c.profile().username)
        XCTAssertTrue(["qaapple", "qaappleb", "qaappleread"].contains(username))
        // Art, GIF and Story manipulations stay on device in every connectivity state.
        let emoji = c.searchEmoji(query: "bird", language: "en", most: 8)
        XCTAssertFalse(emoji.isEmpty)
        try await c.noteEmojiUsed(emoji: "🐦")
        let recent = try await c.frequentEmoji(most: 8)
        XCTAssertTrue(recent.contains("🐦"))
        let gif = try animation()
        let edited = await PhotoGIF.export(data: gif, recipe: .init(filter: .mono), hd: true, selection: 1..<3)
        let file = try XCTUnwrap(edited)
        let strip = await PhotoGIF.strip(file.bytes)
        XCTAssertTrue(file.gif && strip?.delays.count == 2)
        let source = image()
        let raw = try XCTUnwrap(source.jpegData(compressionQuality: 0.9))
        var crop = StoryCrop()
        crop.preset = 1
        crop.turns = 1
        crop.flipped = true
        crop.degrees = 11
        XCTAssertEqual(crop.render(source).size, CGSize(width: 900, height: 1600))
        var recipe = PhotoRecipe(filter: .film)
        recipe.crop = crop
        recipe.labels = [.init(text: "Sunrise", position: .init(x: 0.5, y: 0.2), color: 0, size: 0.08)]
        let picture = await recipe.export(raw, hd: false)
        let exported = try XCTUnwrap(picture)
        let bitmap = try XCTUnwrap(PhotoRecipe.decode(exported.bytes))
        XCTAssertTrue(bitmap.size.width < bitmap.size.height)
        let old = try await c.stories()
        let rail = StoryProgress(old, mine: false)
        XCTAssertEqual(rail.start, old.firstIndex(where: { !$0.seen }) ?? 0)
        let after = try await c.stories()
        XCTAssertTrue(old.allSatisfy { frame in after.first { $0.id == frame.id }?.seen == frame.seen })
        let audience = try await c.closeFriends()
        let eligible = c.chatList().chats.filter(\.storyEligible)
        let selected = Set(audience).intersection(eligible.map(\.id))
        XCTAssertFalse(selected.contains(me))
        XCTAssertFalse(eligible.contains { $0.request || $0.blocked || $0.locked || $0.isGroup })
        NSLog("QA_MATRIX_ART %@", tag)

        // Account and ownership boundaries. Malformed codes cannot replace the local account.
        await refused("duplicate registration") { _ = try await c.registerWithUsername(invite: "invalid", username: username) }
        await refused("invalid device link") { try await c.linkDevice(code: "SONGBIRD:LINK:invalid") }
        await refused("invalid parent QR") { try await c.scanParentCode(text: "SONGBIRD:LINK:invalid") }
        let rules = try await c.supervisionRules()
        XCTAssertNil(rules)
        XCTAssertTrue(try c.isMainDevice())
        let recovery = try c.recoveryKey()
        XCTAssertFalse(recovery.isEmpty)
        XCTAssertTrue(c.profile().username == username && model.me == me)
        let lock = try await c.appLockStatus()
        XCTAssertFalse(lock.on || Shield.shared.locked)
        XCTAssertNil(NoticeOpen(hex: "invalid", owner: me))
        let settings = c.settings()
        var changed = settings
        changed.autoPhotosCellular.toggle()
        changed.typingIndicators.toggle()
        changed.readReceipts.toggle()
        changed.hideNotificationContent.toggle()
        changed.animations.toggle()
        changed.theme = settings.theme == .dark ? .light : .dark
        changed.defaultTimerSecs = settings.defaultTimerSecs == 86_400 ? 0 : 86_400
        try await c.setSettings(settings: changed)
        try await eventually { c.settings().defaultTimerSecs == changed.defaultTimerSecs }
        let current = c.settings()
        XCTAssertEqual(current.autoPhotosCellular, changed.autoPhotosCellular)
        XCTAssertEqual(current.typingIndicators, changed.typingIndicators)
        XCTAssertEqual(current.readReceipts, changed.readReceipts)
        XCTAssertEqual(current.hideNotificationContent, changed.hideNotificationContent)
        XCTAssertEqual(current.animations, changed.animations)
        XCTAssertEqual(current.theme, changed.theme)
        try await c.setSettings(settings: settings)
        try await eventually { c.settings().defaultTimerSecs == settings.defaultTimerSecs }
        XCTAssertEqual(Tones.title("sbmsg-missing"), "Unavailable · Chirp")
        let files = try await c.storedFiles()
        XCTAssertTrue(c.account() != nil && c.state() == .ready)
        let diagnostics = c.supportLog()
        XCTAssertFalse(diagnostics.contains(username) || diagnostics.contains(recovery) || diagnostics.contains("Island aurora"))
        var endpoint = ServerSetting.Endpoints.at("example.invalid")
        endpoint.api = "https://example.invalid:65536"
        XCTAssertNotNil(endpoint.problem)
        XCTAssertNil(ProxySetting.address)
        let tasks = try await c.liveSharesHere()
        XCTAssertTrue(tasks.isEmpty)
        XCTAssertTrue(c.mapLineWidth(class: .motorway, zoom: 16) > 0)
        XCTAssertNil(model.call)
        XCTAssertTrue(c.callHistory().calls.isEmpty)
        let backup = try await c.backupSettings()
        var other = backup
        other.every = backup.every == .day ? .week : .day
        other.on = false
        try await c.setBackupSettings(settings: other)
        let stored = try await c.backupSettings()
        XCTAssertTrue(!stored.on && stored.every == other.every)
        try await c.setBackupSettings(settings: backup)
        XCTAssertFalse(c.backupState().running)
        XCTAssertEqual(try c.recoveryKey().isEmpty, false)
        XCTAssertEqual(c.plan().tier, .free)
        let previous = c.profile()
        try await c.setProfile(name: previous.name, about: "Local QA \(tag)")
        try await eventually { c.profile().about == "Local QA \(tag)" }
        try await c.setProfile(name: previous.name, about: previous.about)
        try await eventually { c.profile().about == previous.about }
        let storedAgain = try await c.storedFiles()
        XCTAssertEqual(files.count, storedAgain.count)
        NSLog("QA_MATRIX_LOCAL %@", tag)
    }

    private func inspectThread(_ c: SongbirdCore, chat: Data, tag: String) async throws {
        let row = try XCTUnwrap(c.chatList().chats.first { $0.id == chat })
        let list = try await c.messages(chat: chat, beforeMs: nil, limit: 150)
        XCTAssertFalse(list.isEmpty)
        XCTAssertTrue(list.allSatisfy { $0.chat == chat })
        XCTAssertEqual(Set(list.map(\.id)).count, list.count)
        let restored = try await c.messages(chat: chat, beforeMs: nil, limit: 150)
        XCTAssertEqual(list.map(\.id), restored.map(\.id))
        let state = ConversationState(chatId: chat)
        state.older = list
        XCTAssertEqual(state.messages(list).map(\.id), list.map(\.id))
        let found = try await c.search(query: list.first?.copyText ?? "", limit: 100)
        XCTAssertTrue(found.allSatisfy { $0.chat.count == 16 })
        try c.setMutedUntil(chat: chat, untilMs: .max)
        try await eventually { c.chatList().chats.first { $0.id == chat }?.muted == true }
        try c.setMutedUntil(chat: chat, untilMs: row.mutedUntil)
        try await eventually { c.chatList().chats.first { $0.id == chat }?.muted == row.muted }
        let ids = try await c.liveSharesIn(chat: chat)
        XCTAssertTrue(ids.isEmpty)
        XCTAssertTrue(c.chatList().chats.first { $0.id == chat }?.request == row.request)
        NSLog("QA_MATRIX_THREAD %@", tag)
    }

    func testSlowRequestMatrix() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaappleread" && AppModel.endpoints.wsAddr == "127.0.0.1:21860")
        let p = try await peer("qaapple", c)
        try await eventually { self.model.chat(p)?.request == true && c.link() == .connected }
        let request = try XCTUnwrap(model.chat(p))
        XCTAssertFalse(request.storyEligible)
        try await inspectThread(c, chat: p, tag: "request")
        try await localFeatures(c, tag: "request")
        try await noWrites(c, target: p, tag: "request")
        try await networkBoundaries(c, tag: "request")
        try await c.markRead(chat: p)
        let pending = try await c.isRequest(account: p)
        XCTAssertTrue(pending)
        let rows = try await c.messages(chat: p, beforeMs: nil, limit: 50)
        XCTAssertTrue(rows.allSatisfy { !$0.mine && $0.author == p })
        try await snapshot("request-slow", RequestBar(chat: request))
    }
}

extension AccountJourneys {
    func testAcceptNorthAndIntroduce() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaapple")
        let p = try await peer("qapixel", c)
        try await eventually { self.model.chat(p)?.request == true }
        try await c.acceptRequest(account: p)
        try await eventually { self.model.chat(p)?.request == false }
        let line = try await c.sendText(chat: p, text: "North accepted", replyAuthor: nil, replyId: nil)
        let south = try await peer("qaappleb", c)
        let request = try await c.sendText(chat: south, text: "Saffron finch", replyAuthor: nil, replyId: nil)
        let author = try XCTUnwrap(model.me)
        for id in [line, request] {
            try await eventually {
                guard let status = try await c.message(author: author, id: id)?.status else { return false }
                return [.sent, .delivered, .read].contains(status)
            }
        }
    }

    private func launchGroup(_ count: Int) async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaapple")
        let title = count == 3 ? "Harbor Three" : "Harbor Four"
        let south = try await peer("qaappleb", c)
        let north = try await peer("qapixel", c)
        var participants = [south, north]
        if count == 4 { participants.append(try await peer("qapixelb", c)) }
        guard !c.chatList().chats.contains(where: { $0.title == title }) else {
            return XCTFail("Already created")
        }
        let group = try await c.createGroup(title: title, members: participants)
        let info = try await c.groupInfo(group: group)
        XCTAssertEqual(info.members.count, count)
        XCTAssertEqual(Set(info.members.filter { !$0.me }.map(\.account)), Set(participants))
        try await c.setGroupInfo(group: group, title: nil, about: "Shared harbor")
        _ = try await c.sendText(chat: group, text: "Meet at noon", replyAuthor: nil, replyId: nil)
        let poll = try await c.sendPoll(chat: group, question: "Which pier?", options: ["One","Two"], multiple: false, correctOption: nil)
        try await c.vote(chat: group, author: try XCTUnwrap(model.me), id: poll, options: [0])
        try await c.setDraft(chat: group, draft: "Reserved note")
        try await eventually { self.model.chat(group)?.draft == "Reserved note" }
        try await Task.sleep(for: .seconds(2))
    }

    func testHarborFour() async throws { try await launchGroup(4) }
    func testHarborThree() async throws { try await launchGroup(3) }
}

extension AccountJourneys {
    private func receivedGroup(_ title: String, _ c: SongbirdCore) async throws -> Data {
        try await eventually {
            if self.model.chats.contains(where: { $0.title == title }) { return true }
            let reviews = try await c.groupKeyReviews()
            if let review = reviews.first(where: { $0.invitation && !$0.outgoing && $0.title == title }) {
                try await c.requestGroupKeys(token: review.token)
                return true
            }
            return false
        }
        try await eventually { self.model.chats.contains { $0.title == title } }
        return try XCTUnwrap(model.chats.first { $0.title == title }?.id)
    }

    private func voteInHarbor(_ title: String, count: Int) async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaappleb")
        let group = try await receivedGroup(title, c)
        let info = try await c.groupInfo(group: group)
        XCTAssertEqual(info.members.count, count)
        XCTAssertEqual(info.myRole, .member)
        try await eventually {
            try await c.messages(chat: group, beforeMs: nil, limit: 50).contains {
                if case .poll = $0.body { true } else { false }
            }
        }
        let rows = try await c.messages(chat: group, beforeMs: nil, limit: 50)
        let poll = try XCTUnwrap(rows.first { if case .poll = $0.body { true } else { false } })
        try await c.vote(chat: group, author: poll.author, id: poll.id, options: [1])
        _ = try await c.sendText(chat: group, text: "Island arrival", replyAuthor: poll.author, replyId: poll.id)
        try await Task.sleep(for: .seconds(2))
    }

    func testSouthThree() async throws { try await voteInHarbor("Harbor Three", count: 3) }
    func testSouthFour() async throws { try await voteInHarbor("Harbor Four", count: 4) }

    func testCrossPixel() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaapple")
        XCTAssertFalse(c.chatList().chats.contains { $0.title == "Harbor Four" })
        let p = try await peer("qapixelb", c)
        try await eventually { self.model.chat(p)?.request == true }
        try await c.acceptRequest(account: p)
        _ = try await c.sendText(chat: p, text: "Crossing boats", replyAuthor: nil, replyId: nil)
        try await eventually { self.model.chat(p)?.request == false }
        try await Task.sleep(for: .seconds(2))
    }
}

extension AccountJourneys {
    private func networkBoundaries(_ c: SongbirdCore, tag: String) async throws {
        try await eventually { c.link() == .connected }
        let devices = try await c.devices()
        XCTAssertTrue(devices.count == 1 && devices[0].primary && devices[0].current)
        let factors = try await c.factors()
        XCTAssertFalse(factors.pin || factors.passkeys != 0)
        let child = try await c.supervisedChild()
        XCTAssertNil(child)
        let ownedSeat = try await c.hasSeat()
        XCTAssertFalse(ownedSeat)
        let call = try await c.createCallLink(name: "Lagoon", video: true, lobby: true)
        let details = try await c.describeCallLink(url: call.url)
        XCTAssertTrue(details?.lobby == true && details?.video == true)
        try await c.revokeCallLink(url: call.url)
        let links = try await c.callLinks()
        XCTAssertFalse(links.contains { $0.url == call.url })
        NSLog("QA_MATRIX_NET %@", tag)
    }

    private func noWrites(_ c: SongbirdCore, target: Data, tag: String) async throws {
        let before = try await c.messages(chat: target, beforeMs: nil, limit: 150)
        await refused("empty poll") {
            _ = try await c.sendPoll(chat: target, question: "Missing choices", options: [], multiple: false, correctOption: nil)
        }
        await refused("empty group name") { _ = try await c.createGroup(title: " ", members: [target]) }
        await refused("empty space name") { _ = try await c.createCommunity(title: " ", members: []) }
        await refused("empty caption and files") { _ = try await c.sendFiles(chat: target, files: [], caption: "") }
        await refused("invalid location") {
            _ = try await c.sendLocation(chat: target, lat: 100, lon: 0, name: "Outside", address: "")
        }
        let after = try await c.messages(chat: target, beforeMs: nil, limit: 150)
        XCTAssertEqual(before.map(\.id), after.map(\.id))
        NSLog("QA_MATRIX_INVALID %@", tag)
    }

    private func ownPoll(_ c: SongbirdCore, chat: Data, tag: String) async throws {
        let me = try XCTUnwrap(model.me)
        let poll = try await c.sendPoll(chat: chat, question: "Lagoon \(tag)", options: ["Tea","Coffee"],
                                        multiple: false, correctOption: nil)
        try await c.vote(chat: chat, author: me, id: poll, options: [0])
        try await c.vote(chat: chat, author: me, id: poll, options: [1])
        try await c.closePoll(chat: chat, id: poll)
        guard case let .poll(_, options, mine, _, _, closed)? = try await c.message(author: me, id: poll)?.body else {
            return XCTFail("Missing poll")
        }
        XCTAssertEqual(options.map(\.votes), [0,1])
        XCTAssertTrue(closed && mine == [1])
        NSLog("QA_MATRIX_POLL %@", tag)
    }

    private func verifyHarbor(_ c: SongbirdCore, count: Int) async throws {
        let title = count == 3 ? "Harbor Three" : "Harbor Four"
        let group = try XCTUnwrap(c.chatList().chats.first { $0.title == title })
        let info = try await c.groupInfo(group: group.id)
        XCTAssertEqual(info.members.count, count)
        XCTAssertEqual(info.myRole, .owner)
        XCTAssertEqual(info.about, "Shared harbor")
        XCTAssertEqual(group.draft, "Reserved note")
        try await inspectThread(c, chat: group.id, tag: title)
        try await localFeatures(c, tag: title)
        try await networkBoundaries(c, tag: title)
        try await noWrites(c, target: group.id, tag: title)
        try await ownPoll(c, chat: group.id, tag: title)
        let author = try XCTUnwrap(model.me)
        let initial = try await c.sendText(chat: group.id, text: "🌊 مرحبا \(title)", replyAuthor: nil, replyId: nil)
        let reply = try await c.sendText(chat: group.id, text: "Reply", replyAuthor: author, replyId: initial)
        try await c.edit(chat: group.id, id: reply, text: "Edited reply")
        let updated = try await c.message(author: author, id: reply)
        XCTAssertTrue(updated?.replyId == initial && updated?.edited == true && updated?.copyText == "Edited reply")
        try await c.react(chat: group.id, author: author, id: initial, emoji: "🌅")
        let picture = try XCTUnwrap(Outgoing.photo(try XCTUnwrap(image().pngData()), hd: false))
        _ = try await c.sendFiles(chat: group.id, files: [picture], caption: "Lagoon")
        try await c.setDraft(chat: group.id, draft: "Reserved note")
        try await eventually { self.model.chat(group.id)?.draft == "Reserved note" }
        NSLog("QA_MATRIX_GROUP %@", title)
    }

    func testReadThree() async throws {
        let c = try await signedIn()
        try await verifyHarbor(c, count: 3)
    }

    func testUpgradeFour() async throws {
        let c = try await signedIn()
        try await verifyHarbor(c, count: 4)
    }

    func testLocalContact() async throws {
        let c = try await signedIn()
        let other = try await peer("qaappleb", c)
        try await eventually { self.model.chat(other)?.request == false }
        let chat = try XCTUnwrap(model.chat(other))
        XCTAssertTrue(chat.storyEligible)
        try await inspectThread(c, chat: other, tag: "south")
        try await localFeatures(c, tag: "south")
        try await networkBoundaries(c, tag: "south")
        try await noWrites(c, target: other, tag: "south")
        let rows = try await c.messages(chat: other, beforeMs: nil, limit: 50)
        XCTAssertEqual(rows.filter { $0.replyId != nil && $0.copyText.contains("سلام") }.count, 1)
        XCTAssertTrue(rows.contains { if case .viewOnce = $0.body { true } else { false } })
        XCTAssertTrue(rows.contains { if case .locationRequest = $0.body { true } else { false } })
    }

    func testLocalPixel() async throws {
        let c = try await signedIn()
        let p = try await peer("qapixel", c)
        let chat = try XCTUnwrap(model.chat(p))
        XCTAssertTrue(chat.storyEligible)
        try await inspectThread(c, chat: p, tag: "pixel")
        try await localFeatures(c, tag: "pixel")
        try await networkBoundaries(c, tag: "pixel")
        try await noWrites(c, target: p, tag: "pixel")
        try await c.setCloseFriends(peers: [p])
        let picked = try await c.closeFriends()
        XCTAssertTrue(picked == [p])
        try await c.setCloseFriends(peers: [])
        let cleared = try await c.closeFriends()
        XCTAssertTrue(cleared.isEmpty)
    }

    func testLocalDevice() async throws {
        let c = try await signedIn()
        try await localFeatures(c, tag: "local")
        let g = try XCTUnwrap(c.chatList().chats.first { $0.title == "Harbor Three" })
        try await ownPoll(c, chat: g.id, tag: "local")
        try await noWrites(c, target: g.id, tag: "local")
    }
}

extension AccountJourneys {
    /// An initial create returned HTTP 404. Inspect the persisted group before
    /// considering any retry, otherwise the server may receive two creations.
    func testInspectLateHarborFour() async throws {
        let c = try await signedIn()
        let matching = c.chatList().chats.filter { $0.title == "Harbor Four" }
        XCTAssertEqual(matching.count, 1)
        let g = try XCTUnwrap(matching.first?.id)
        let info = try await c.groupInfo(group: g)
        NSLog("QA_MATRIX_ROSTER members=%d pending=%d incomplete=%d",
              info.members.count, info.removalPending ? 1 : 0, info.missingDevices ? 1 : 0)
        guard info.members.count == 4 && info.myRole == .owner && !info.removalPending else {
            return XCTFail("Unexpected late group membership")
        }
        let rows = try await c.messages(chat: g, beforeMs: nil, limit: 50)
        guard !rows.contains(where: { $0.copyText == "Meet at noon" }) else {
            return XCTFail("Unexpected prior post")
        }
        try await c.setGroupInfo(group: g, title: nil, about: "Shared harbor")
        _ = try await c.sendText(chat: g, text: "Meet at noon", replyAuthor: nil, replyId: nil)
        let poll = try await c.sendPoll(chat: g, question: "Which pier?", options: ["One","Two"], multiple: false, correctOption: nil)
        try await c.vote(chat: g, author: try XCTUnwrap(model.me), id: poll, options: [0])
        try await c.setDraft(chat: g, draft: "Reserved note")
        try await eventually { self.model.chat(g)?.draft == "Reserved note" }
        try await Task.sleep(for: .seconds(2))
    }

    private func removeFrom(_ title: String, username: String) async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaapple")
        let who = try await peer(username, c)
        let g = try XCTUnwrap(c.chatList().chats.first { $0.title == title }?.id)
        let before = try await c.groupInfo(group: g)
        guard before.members.contains(where: { $0.account == who }) else { return XCTFail("Missing peer") }
        try await c.removeMembers(group: g, accounts: [who])
        try await eventually {
            let info = try await c.groupInfo(group: g)
            return !info.removalPending && !info.members.contains(where: { $0.account == who })
        }
        _ = try await c.sendText(chat: g, text: "After low tide", replyAuthor: nil, replyId: nil)
        try await Task.sleep(for: .seconds(2))
    }

    func testRemovePixelSouth() async throws { try await removeFrom("Harbor Four", username: "qapixelb") }
    func testRemovePhoneSouth() async throws { try await removeFrom("Harbor Three", username: "qaappleb") }
}

extension AccountJourneys {
    func testHarborDistribution() async throws {
        let c = try await signedIn()
        try await eventually { c.link() == .connected }
        let g = try XCTUnwrap(model.chats.first { $0.title == "Harbor Four" }?.id)
        let info = try await c.groupInfo(group: g)
        let reviews = try await c.groupKeyReviews()
        NSLog("QA_MATRIX_INITIAL pending=%d", info.invitationsPending ? 1 : 0)
        let targeted = reviews.filter { $0.title == info.title }
        let requests = try await c.joinRequests(group: g)
        let messages = try await c.messages(chat: g, beforeMs: nil, limit: 100)
        NSLog("QA_MATRIX_KEYS members=%d total=%d matching=%d outgoing=%d joins=%d sent=%d failed=%d",
              info.members.count, reviews.count, targeted.count, targeted.filter(\.outgoing).count,
              requests.count, messages.filter { $0.status == .sent }.count, messages.filter { $0.status == .failed }.count)
        XCTAssertEqual(info.members.count, 4)
        XCTAssertTrue(targeted.isEmpty && requests.isEmpty)
    }

    private func localReturn(_ c: SongbirdCore, tag: String) async throws {
        let contact = try await peer("qaappleb", c)
        let g = try XCTUnwrap(model.chats.first { $0.title == "Harbor Three" })
        let d = try await c.groupInfo(group: g.id)
        XCTAssertTrue(d.members.contains { $0.account == contact })
        XCTAssertTrue(d.myRole == .owner && d.about == "Shared harbor")
        try await localFeatures(c, tag: tag)
        try await inspectThread(c, chat: contact, tag: tag)
        try await networkBoundaries(c, tag: tag)
        try await noWrites(c, target: g.id, tag: tag)
        try await ownPoll(c, chat: g.id, tag: tag)
    }

    func testReturnedMatrix() async throws {
        let c = try await signedIn()
        try await eventually { c.link() == .connected }
        try await localReturn(c, tag: "returned")
    }

    func testDeniedMatrix() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(AVAudioApplication.shared.recordPermission == .denied &&
            PHPhotoLibrary.authorizationStatus(for: .addOnly) == .denied &&
            CLLocationManager().authorizationStatus == .denied)
        let sound = SoundRecorder()
        let allowed = await sound.allowed()
        XCTAssertFalse(allowed || sound.recording)
        try await localReturn(c, tag: "denied")
        XCTAssertFalse(PhotoLibrary.allowed)
    }

    func testBackgroundMatrix() async throws {
        let original = try await signedIn()
        let g = try XCTUnwrap(model.chats.first { $0.title == "Harbor Three" })
        let me = try XCTUnwrap(model.me)
        let generation = model.storeGeneration
        let contact = try await peer("qaappleb", original)
        try await original.setDraft(chat: contact, draft: "Pause 🌙")
        try await eventually { self.model.chat(contact)?.draft == "Pause 🌙" }
        let marker = UIApplication.shared.beginBackgroundTask(withName: "Observe local QA switch")
        defer { UIApplication.shared.endBackgroundTask(marker) }
        NSLog("QA_SWITCH_OUT")
        try await eventually { self.model.parked }
        XCTAssertFalse(model.ready)
        XCTAssertTrue(Shield.shared.away)
        model.openRequest = try XCTUnwrap(NoticeOpen(hex: contact.hex, owner: me))
        NSLog("QA_SWITCH_IN")
        try await eventually { self.model.ready && self.model.storeGeneration > generation }
        let c = try XCTUnwrap(model.core)
        XCTAssertTrue(c !== original && model.me == me)
        try await eventually { c.link() == .connected && self.model.openRequest == nil }
        XCTAssertFalse(Shield.shared.away)
        XCTAssertEqual(model.chat(contact)?.draft, "Pause 🌙")
        XCTAssertEqual(model.chat(g.id)?.draft, g.draft)
        try await localReturn(c, tag: "switch")
        try await c.setDraft(chat: contact, draft: "")
    }
}

extension AccountJourneys {
    private func preparePixelGroup(_ title: String) async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaapple")
        let p = try await peer("qapixelb", c)
        guard !c.chatList().chats.contains(where: { $0.title == title }) else {
            return XCTFail("Already created")
        }
        let g = try await c.createGroup(title: title, members: [p])
        let d = try await c.groupInfo(group: g)
        XCTAssertEqual(d.members.count, 2)
        _ = try await c.sendText(chat: g, text: "Meet at noon", replyAuthor: nil, replyId: nil)
        try await Task.sleep(for: .seconds(2))
    }

    func testHarborJetty() async throws { try await preparePixelGroup("Harbor Jetty") }
    func testHarborFerry() async throws { try await preparePixelGroup("Harbor Ferry") }
    func testRemoveFerry() async throws { try await removeFrom("Harbor Ferry", username: "qapixelb") }
    func testHarborPier() async throws { try await preparePixelGroup("Harbor Pier") }
    func testRemovePier() async throws { try await removeFrom("Harbor Pier", username: "qapixelb") }
    func testRemoveJetty() async throws { try await removeFrom("Harbor Jetty", username: "qapixelb") }
}

extension AccountJourneys {
    func testSendSlowPeer() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaapple")
        let who = try await peer("qaappleread", c)
        let id = try await c.sendText(chat: who, text: "Island aurora", replyAuthor: nil, replyId: nil)
        let me = try XCTUnwrap(model.me)
        try await eventually {
            guard let status = try await c.message(author: me, id: id)?.status else { return false }
            return [.sent, .delivered].contains(status)
        }
    }

    func testCheckSlowReceipt() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaapple")
        let who = try await peer("qaappleread", c)
        try await eventually {
            let list = try await c.messages(chat: who, beforeMs: nil, limit: 50)
            return list.contains { $0.copyText == "Island aurora" && $0.status == .delivered }
        }
        try await Task.sleep(for: .seconds(2))
        let list = try await c.messages(chat: who, beforeMs: nil, limit: 50)
        XCTAssertTrue(list.allSatisfy { $0.status == .delivered })
    }

    func testBlockBeforeRestart() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaapple")
        let p = try await peer("qaappleb", c)
        try await c.block(account: p)
        try await eventually { self.model.chat(p)?.blocked == true }
        XCTAssertFalse(model.chat(p)?.storyEligible ?? true)
    }

    func testBlockedMatrix() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaapple")
        try await eventually { c.link() == .connected }
        let p = try await peer("qaappleb", c)
        let blocked = try await c.blocked()
        XCTAssertTrue(blocked.contains(p))
        let row = try XCTUnwrap(model.chat(p))
        XCTAssertTrue(row.blocked && !row.storyEligible)
        try await inspectThread(c, chat: p, tag: "blocked")
        try await localFeatures(c, tag: "blocked")
        try await networkBoundaries(c, tag: "blocked")
        try await noWrites(c, target: p, tag: "blocked")
        let author = try XCTUnwrap(model.me)
        model.openRequest = try XCTUnwrap(NoticeOpen(hex: p.hex, owner: author))
        try await eventually { self.model.openRequest == nil }
        XCTAssertFalse(Nav.shared.paths[.chats]?.contains(.chat(p)) ?? false)
        XCTAssertTrue(model.chat(p)?.blocked == true)
        let frames = try await c.stories()
        XCTAssertFalse(frames.contains { $0.author == p })
    }

    func testRestoreContact() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaapple")
        let p = try await peer("qaappleb", c)
        try await c.unblock(account: p)
        try await eventually { self.model.chat(p)?.blocked == false }
        let blocked = try await c.blocked()
        XCTAssertFalse(blocked.contains(p))
    }

    private func verifyRemoved(_ c: SongbirdCore, group: Data, tag: String) async throws {
        try await eventually { c.link() == .connected }
        let before = try await c.messages(chat: group, beforeMs: nil, limit: 150)
        XCTAssertTrue(before.contains { $0.copyText == "Meet at noon" })
        XCTAssertFalse(before.contains { $0.copyText == "After low tide" })
        try await inspectThread(c, chat: group, tag: tag)
        try await localFeatures(c, tag: tag)
        try await networkBoundaries(c, tag: tag)
        try await noWrites(c, target: group, tag: tag)
        let original = try XCTUnwrap(before.first)
        await refused("post-removal reply") {
            _ = try await c.sendText(chat: group, text: "No longer a member", replyAuthor: original.author, replyId: original.id)
        }
        let after = try await c.messages(chat: group, beforeMs: nil, limit: 150)
        XCTAssertFalse(after.contains { $0.copyText == "No longer a member" || $0.copyText == "After low tide" })
        XCTAssertTrue(c.chatList().chats.contains { $0.id == group && !$0.storyEligible })
        NSLog("QA_MATRIX_REMOVED %@", tag)
    }

    func testInterruptGroup() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaappleb")
        let g = try await receivedGroup("Harbor Three", c)
        let info = try await c.groupInfo(group: g)
        XCTAssertTrue(info.members.count == 3 && info.myRole == .member)
        try await c.setDraft(chat: g, draft: "Last ferry")
        try await eventually { self.model.chat(g)?.draft == "Last ferry" }
        let marker = FileManager.default.temporaryDirectory.appendingPathComponent("qa-removal-ready")
        try XCTSkipUnless(!FileManager.default.fileExists(atPath: marker.path))
        try c.goOffline()
        try await eventually { c.link() == .off }
        NSLog("QA_REMOVAL_WAITING")
        try await eventually { FileManager.default.fileExists(atPath: marker.path) }
        try FileManager.default.removeItem(at: marker)
        try c.reconnect()
        try await eventually { c.link() == .connected }
        try await Task.sleep(for: .seconds(3))
        try await verifyRemoved(c, group: g, tag: "interrupted")
    }

    func testRemovedMatrix() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaappleb")
        let g = try XCTUnwrap(c.chatList().chats.first { $0.title == "Harbor Three" })
        try await verifyRemoved(c, group: g.id, tag: "removed")
    }
}

extension AccountJourneys {
    private func deniedAfterRemoval(_ label: String, _ perform: () async throws -> Void) async {
        do {
            try await perform()
            XCTFail("Accepted action after removal")
        } catch let failure as CoreFailure {
            switch failure {
            case .notCallable, .rejected, .explained:
                NSLog("QA_MATRIX_DENIED %@ explicit", label)
            case .failed:
                XCTFail("Generic failure for \(label)")
            default: XCTFail("Unexpected outcome after removal")
            }
        } catch { XCTFail("Unexpected error after removal") }
    }

    private func ended(_ call: CallInfo?) -> Bool {
        guard let call else { return true }
        if case .ended = call.stage { return call.participants.isEmpty }
        return false
    }

    func testRemovedActions() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaappleb")
        let g = try XCTUnwrap(model.chats.first { $0.title == "Harbor Three" })
        let before = try await c.messages(chat: g.id, beforeMs: nil, limit: 150)
        await deniedAfterRemoval("removed survey") {
            _ = try await c.sendPoll(chat: g.id, question: "Ferry", options: ["One","Two"], multiple: false, correctOption: nil)
        }
        await deniedAfterRemoval("removed location") { _ = try await c.requestLocation(chat: g.id) }
        let after = try await c.messages(chat: g.id, beforeMs: nil, limit: 150)
        XCTAssertEqual(before.map(\.id), after.map(\.id))
        await deniedAfterRemoval("removed voice call") { _ = try await c.startGroupCall(group: g.id, video: false) }
        try await eventually { self.ended(c.call()) && self.ended(self.model.call) }
        await deniedAfterRemoval("removed video call") { _ = try await c.startGroupCall(group: g.id, video: true) }
        try await eventually { self.ended(c.call()) && self.ended(self.model.call) }
    }
}

extension AccountJourneys {
    func testReadOnlyGroup() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaappleb")
        let row = try XCTUnwrap(model.chats.first { $0.title == "Harbor Three" })
        XCTAssertTrue(row.leftGroup && !row.canStartCall)
        XCTAssertEqual(row.draft, "Last ferry")
        await CallCenter.shared.place(chat: row.id, group: true, name: "Harbor Three", video: true)
        XCTAssertNil(CallCenter.shared.permission)
        XCTAssertNil(c.call())
        let old = try await c.messages(chat: row.id, beforeMs: nil, limit: 150)
        XCTAssertTrue(old.contains { $0.copyText == "Meet at noon" })
        XCTAssertFalse(old.contains { $0.copyText == "After low tide" })
    }

    func testRestoreMember() async throws { try await rejoin("qaappleb", title: "Harbor Three") }
    func testRestorePixel() async throws { try await rejoin("qapixelb", title: "Harbor Pier") }

    private func rejoin(_ username: String, title: String) async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaapple")
        let row = try XCTUnwrap(model.chats.first { $0.title == title })
        let p = try await peer(username, c)
        let before = try await c.groupInfo(group: row.id)
        try XCTSkipUnless(!before.members.contains { $0.account == p })
        try await c.addMembers(group: row.id, accounts: [p])
        let after = try await c.groupInfo(group: row.id)
        XCTAssertTrue(after.members.contains { $0.account == p })
        _ = try await c.sendText(chat: row.id, text: "Welcome back", replyAuthor: nil, replyId: nil)
        try await Task.sleep(for: .seconds(2))
    }

    func testRejoined() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaappleb")
        try await eventually { self.model.chats.contains { $0.title == "Harbor Three" && !$0.leftGroup } }
        let row = try XCTUnwrap(model.chats.first { $0.title == "Harbor Three" })
        XCTAssertTrue(row.canStartCall)
        XCTAssertEqual(row.draft, "Last ferry")
        try await eventually {
            try await c.messages(chat: row.id, beforeMs: nil, limit: 150).contains { $0.copyText == "Welcome back" }
        }
        let messages = try await c.messages(chat: row.id, beforeMs: nil, limit: 150)
        XCTAssertTrue(messages.contains { $0.copyText == "Meet at noon" })
        XCTAssertFalse(messages.contains { $0.copyText == "After low tide" })
    }
}

extension AccountJourneys {
    /// Observe the existing creation only. A second create could conceal
    /// duplicate rows or a remaining unacknowledged invitation.
    func testPendingInvitationRecovers() async throws {
        let c = try await signedIn()
        try XCTSkipUnless(c.profile().username == "qaapple")
        let matches = c.chatList().chats.filter { $0.title == "Harbor Four" }
        XCTAssertEqual(matches.count, 1)
        let group = try XCTUnwrap(matches.first?.id)
        try await eventually { c.link() == .connected }
        let before = try await c.groupInfo(group: group)
        NSLog("QA_RECOVERY_INITIAL pending=%d", before.invitationsPending ? 1 : 0)
        try await eventually {
            let g = try await c.groupInfo(group: group)
            return g.members.count == 4 && !g.invitationsPending
        }
        let final = try await c.groupInfo(group: group)
        XCTAssertFalse(final.invitationsPending || final.missingDevices || final.removalPending)
        XCTAssertEqual(c.chatList().chats.filter { $0.title == "Harbor Four" }.count, 1)
        _ = try await c.sendText(chat: group, text: "Harbor restored", replyAuthor: nil, replyId: nil)
        try await Task.sleep(for: .seconds(3))
    }
}

extension AccountJourneys {
    func testDeliveryNotices() async throws {
        _ = try await ready()
        XCTAssertNil(chatDeliveryNotice(.connected))
        XCTAssertNil(chatDeliveryNotice(.connecting))
        let lost = try XCTUnwrap(chatDeliveryNotice(.retrying))
        XCTAssertTrue(lost.text.contains("Reconnecting"))
        let refused = try XCTUnwrap(chatDeliveryNotice(.refused(code: 403)))
        XCTAssertTrue(refused.text.contains("403"))
        XCTAssertFalse(refused.text.contains("will go out"))
        XCTAssertTrue(try XCTUnwrap(chatDeliveryNotice(.off)).text.contains("paused"))
        let e = ChatFilter.all.empty(unread: false)
        let content = VStack(spacing: 4) {
            lost
            EmptyState(icon: e.icon, title: e.title, message: e.message, compact: true) {
                Button("Start a chat") {}.buttonStyle(.sb(.primary, .medium, fill: false))
            }
        }
        let size = UIHostingController(rootView: content).sizeThatFits(in: CGSize(width: 350, height: 900))
        XCTAssertGreaterThan(size.height, 120)
        XCTAssertLessThan(size.height, 300)
        try await snapshot("delivery-notices", content.padding(.horizontal, 16))
    }
}
