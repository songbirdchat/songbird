import SongbirdCore
import SwiftUI
import XCTest
@testable import Songbird

// A private file in the disposable simulator replaces camera transport only.
// Pairing, account state, delivery and the app lock are the shipping implementations.
extension AccountJourneys {
    private var lab: URL { URL.applicationSupportDirectory.appendingPathComponent("qa-linked") }
    private var linkedName: String { model.profile.username == "qaapplelinkedb" ? "qaapplelinkedb" : "qaapplelinkedc" }

    func testLinkedPair() async throws {
        let core = try await ready()
        try XCTSkipUnless(core.account() == nil)
        let path = FileManager.default.temporaryDirectory.appendingPathComponent("qa-link")
        defer { try? FileManager.default.removeItem(at: path) }
        let code = try await core.linkCode()
        try code.write(to: path, atomically: true, encoding: .utf8)
        NSLog("QA_LINK_PENDING")
        guard case .linked = try await core.acceptLink() else { return XCTFail("Pairing failed") }
        Onboarding().finish(welcome: "Ready")
        UserDefaults.standard.synchronize()
        try core.syncNow()
        try await eventually { core.profile().username == self.linkedName && core.link() == .connected }
        XCTAssertFalse(try core.isMainDevice())
        let devices = try await core.devices()
        XCTAssertTrue(devices.count == 2 && devices.contains { $0.current && !$0.primary })
        let other = try await peer(linkedName + "peer", core)
        try await eventually {
            let entries = try await core.messages(chat: other, beforeMs: nil, limit: 50)
            return entries.count == 2 && self.model.chat(other)?.request == false
        }
        try FileManager.default.createDirectory(at: lab, withIntermediateDirectories: true)
        try other.write(to: lab.appendingPathComponent("peer"), options: .atomic)
        try Data((Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "").utf8)
            .write(to: lab.appendingPathComponent("build"))
        NSLog("QA_LINK_SYNCED")
    }

    private func linkedAccount() async throws -> (SongbirdCore, Data) {
        let core = try await ready()
        try await eventually { self.model.onboarded && core.profile().username == self.linkedName }
        try XCTSkipUnless(core.profile().username == linkedName && core.account() != nil)
        XCTAssertFalse(try core.isMainDevice())
        let other = try Data(contentsOf: lab.appendingPathComponent("peer"))
        try await eventually { self.model.chat(other) != nil }
        return (core, other)
    }

    func testLinkedPrepare() async throws {
        let (core, other) = try await linkedAccount()
        try await eventually { self.model.chat(other)?.preview == "Ready to leave" }
        var s = core.settings()
        s.hideNotificationContent = true
        s.blockScreenshots = true
        s.hideInSwitcher = true
        s.chatWallpaper = 2
        s.theme = .dark
        s.readReceipts = false
        s.typingIndicators = false
        s.nudges = false
        s.autoDocsCellular = false
        try await core.setSettings(settings: s)
        try core.setPinned(chat: other, pinned: true)
        try await core.setDraft(chat: other, draft: "Driftwood 🐦")
        try await core.setTimer(chat: other, secs: 86400)
        let group = try await core.createGroup(title: "Island", members: [other])
        try await core.setGroupInfo(group: group, title: "Lagoon", about: "Marshes")
        let channel = try await core.createChannel(title: "Bulletin")
        try group.write(to: lab.appendingPathComponent("group"))
        try channel.write(to: lab.appendingPathComponent("channel"))
        try await core.setCloseFriends(peers: [other])
        let prior = try await core.closeFriends()
        XCTAssertTrue(prior == [other])
        var crop = StoryCrop()
        crop.preset = 1
        crop.flipped = true
        crop.degrees = 7
        let photo = try XCTUnwrap(crop.render(image()).jpegData(compressionQuality: 0.8))
        _ = try await core.postStory(peers: [other], text: "", palette: 0, font: 0, mime: "image/jpeg", bytes: photo)
        try photo.write(to: lab.appendingPathComponent("post"))
        let gif = try animation()
        let shelf = model.gifShelf
        shelf.load()
        try await eventually { shelf.ready }
        let entry = GifShelf.Entry(gif: GifInfo(id: "linkedSample", width: 240, height: 160, still: "", gif: ""), data: gif)
        if !shelf.saved("linkedSample") { shelf.toggle(entry) }
        shelf.used(entry)
        shelf.used(entry)
        try await eventually { shelf.saved("linkedSample") && shelf.entries("recent").count == 1 }
        shelf.clearRecent()
        try await eventually { shelf.entries("recent").isEmpty }
        _ = try await core.createCallLink(name: "Lagoon lobby", video: true, lobby: true)
        let code = String(Int.random(in: 100000...999999))
        try code.write(to: lab.appendingPathComponent("lock"), atomically: true, encoding: .utf8)
        try await core.setAppPasscode(code: code)
        try await core.setLocked(chat: other, locked: true)
        try await eventually { self.model.chat(other)?.locked == true }
        try await Task.sleep(for: .seconds(2))
    }

    private func validateLinked(_ core: SongbirdCore, _ other: Data, upgraded: Bool) async throws {
        let s = core.settings()
        XCTAssertTrue(s.hideInSwitcher && s.blockScreenshots && s.hideNotificationContent)
        XCTAssertTrue(s.theme == .dark && s.chatWallpaper == 2)
        XCTAssertFalse(s.readReceipts || s.typingIndicators || s.nudges || s.autoDocsCellular)
        let chat = try XCTUnwrap(model.chat(other))
        XCTAssertFalse(chat.request || chat.blocked)
        XCTAssertTrue(chat.pinned && chat.draft == "Driftwood 🐦")
        XCTAssertTrue(chat.timerSecs == 86400)
        let rows = try await core.messages(chat: other, beforeMs: nil, limit: 50)
        XCTAssertTrue(Set(rows.map(\.id)).count == rows.count)
        let words = rows.compactMap { row -> String? in
            if case let .text(text, _, _, _, _, _) = row.body, !row.mine { return text }
            return nil
        }
        XCTAssertTrue(words.contains(String(repeating: "مرحبا שלום 🐦", count: 12)))
        let batch = words.filter { $0.hasPrefix("Handoff ") }
        XCTAssertTrue(batch == (upgraded ? (1...4).map { "Handoff \($0)" } : []))
        XCTAssertTrue(rows.contains { if case .sticker = $0.body { return true }; return false })
        XCTAssertTrue(rows.contains {
            if case .poll("Pick one", let options, _, false, _, false) = $0.body { return options.count == 2 }
            return false
        })
        XCTAssertTrue(rows.contains {
            if case .location("Marker", "Test address", 40.125, -30.5, 0, _, _, _, false) = $0.body { return true }
            return false
        })
        XCTAssertTrue(rows.contains {
            if case .file("notes.bin", 2048, "application/octet-stream") = $0.body { return true }
            return false
        })
        let group = try await core.groupInfo(group: Data(contentsOf: lab.appendingPathComponent("group")))
        XCTAssertTrue(group.title == "Lagoon" && group.about == "Marshes" && group.myRole == .owner)
        let channel = try await core.groupInfo(group: Data(contentsOf: lab.appendingPathComponent("channel")))
        XCTAssertTrue(channel.channel && channel.myRole == .owner)
        let friends = try await core.closeFriends()
        // A locked conversation is deliberately excluded from the audience.
        XCTAssertTrue(friends.isEmpty)
        let frames = try await core.stories()
        let frame = try XCTUnwrap(frames.first { $0.author == model.me })
        let bytes = try await core.storyMedia(author: frame.author, id: frame.id)
        XCTAssertTrue(try bytes == Data(contentsOf: lab.appendingPathComponent("post")))
        let viewers = try await core.storyActivity(id: frame.id)
        XCTAssertTrue(viewers.isEmpty)
        let shelf = model.gifShelf
        shelf.load()
        try await eventually { shelf.ready }
        XCTAssertTrue(shelf.saved("linkedSample") && shelf.entries("recent").isEmpty)
        XCTAssertTrue(core.call() == nil && core.liveElsewhere() == nil)
        let calls = try await core.callLinks()
        XCTAssertTrue(calls.contains { $0.name == "Lagoon lobby" && $0.video && $0.lobby })
        let original = try await core.backupSettings()
        var local = original
        local.place = .folder
        local.folder = lab.appendingPathComponent("snapshots").path
        local.on = false
        local.second = nil
        try FileManager.default.createDirectory(atPath: local.folder, withIntermediateDirectories: true)
        try await core.setBackupSettings(settings: local)
        let backup = try await core.backUpNow()
        XCTAssertTrue(backup.records > 0 && backup.plaintext > 0)
        try await core.setBackupSettings(settings: original)
        do {
            try await core.setChildRules(rules: core.defaultChildRules())
            XCTFail("No child has agreed to supervision")
        } catch CoreFailure.explained(let reason) {
            XCTAssertTrue(reason.contains("linking"))
        }
        let child = try await core.supervisedChild()
        XCTAssertTrue(child == nil)
        let log = core.supportLog()
        XCTAssertFalse(log.contains(linkedName) || log.contains("First flight") || log.contains("Driftwood"))
        do {
            try await core.setPin(pin: String(Int.random(in: 100000...999999)))
            XCTFail("Companion must not set the main phone's PIN")
        } catch CoreFailure.explained(let reason) {
            XCTAssertTrue(reason.contains("main phone"))
        }
        let account = try XCTUnwrap(core.account())
        do {
            _ = try await core.registerWithUsername(invite: nil, username: linkedName)
            XCTFail("An existing account must not re-register")
        } catch CoreFailure.alreadyRegistered {}
        XCTAssertTrue(core.account() == account)
        for _ in 0..<2 {
            do {
                try await core.joinFamily(link: "invalid-local-invite")
                XCTFail("Invalid family invitation accepted")
            } catch CoreFailure.rejected {}
        }
        let seated = try await core.hasSeat()
        XCTAssertFalse(seated)
        XCTAssertTrue(core.plan().standing == .good && core.plan().linkedDevices >= 1)
        // The API is reachable even while delivery is parked. The backup
        // must apply changes it pulled and keep them across the upgrade.
        XCTAssertTrue(core.profile().about == "After handoff")
    }

    func testLinkedOffline() async throws { try await exerciseLinked(upgraded: false) }
    func testLinkedUpgrade() async throws { try await exerciseLinked(upgraded: true) }

    func testLinkedOfflineAgain() async throws {
        try await exerciseLinked(upgraded: true, reconnect: false)
    }

    private func exerciseLinked(upgraded: Bool, reconnect: Bool = true) async throws {
        let (core, other) = try await linkedAccount()
        let initial = try String(contentsOf: lab.appendingPathComponent("build"), encoding: .utf8)
        let current = try XCTUnwrap(Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String)
        XCTAssertTrue(upgraded ? current.compare(initial, options: .numeric) == .orderedDescending : initial == current)
        NSLog("QA_LINK_LOADED")
        let shield = Shield.shared
        try await eventually { shield.locked && !shield.checking }
        try core.goOffline()
        try await eventually { core.link() == .off }
        if upgraded && reconnect {
            NSLog("QA_LINK_RECONNECTING")
            try core.reconnect()
            try await eventually { core.link() == .connected }
            try core.syncNow()
            NSLog("QA_LINK_CONNECTED")
            do {
                try await eventually { self.model.chat(other)?.preview == "Handoff 4" && core.profile().about == "After handoff" }
            } catch {
                XCTAssertTrue(self.model.chat(other)?.preview == "Handoff 4", "missing final preview")
                XCTAssertTrue(core.profile().about == "After handoff", "missing profile change")
                throw error
            }
        } else if !upgraded {
            XCTAssertTrue(core.profile().about == "Before handoff")
            NSLog("QA_LINK_OFFLINE")
            let queued = FileManager.default.temporaryDirectory.appendingPathComponent("qa-queued")
            try await eventually { FileManager.default.fileExists(atPath: queued.path) }
        }
        let chat = try XCTUnwrap(model.chat(other))
        XCTAssertTrue(chat.locked)
        let notice = try XCTUnwrap(NoticeOpen(hex: other.hex, owner: model.me))
        model.openRequest = notice
        try await Task.sleep(for: .seconds(1))
        XCTAssertTrue(shield.showing && model.openRequest == notice)
        XCTAssertTrue(Nav.shared.paths[.chats]?.isEmpty ?? true)
        XCTAssertTrue(model.chat(other)?.unread == chat.unread)
        try await validateLinked(core, other, upgraded: upgraded)
        XCTAssertTrue(core.link() == (upgraded && reconnect ? .connected : .off))
        let code = try String(contentsOf: lab.appendingPathComponent("lock"), encoding: .utf8)
        guard case .opened = try await core.checkAppPasscode(code: code) else { return XCTFail("Lock did not open") }
        shield.unlock()
        try await eventually { self.model.openRequest == nil }
        XCTAssertTrue(Nav.shared.paths[.chats] == [.locked])
        XCTAssertTrue(model.chat(other)?.locked == true && model.chat(other)?.unread == chat.unread)
    }
}

// Private transport only replaces the camera. Use the disposable simulator.
extension AccountJourneys {
    func testOwnStorySetup() async throws {
        let c = try await signedIn()
        XCTAssertTrue(try c.isMainDevice())
        let other = try await peer("qaapplelinkedpeer", c)
        _ = try await c.sendText(chat: other, text: "Before pairing", replyAuthor: nil, replyId: nil)
        try await eventually { try await c.messages(chat: other, beforeMs: nil, limit: 50).count >= 2 }
        let count = try await c.postStory(peers: [other], text: "Sunrise", palette: 2, font: 1, mime: "image/jpeg", bytes: try XCTUnwrap(image().jpegData(compressionQuality: 0.8)))
        XCTAssertEqual(count, 1)
    }

    func testApproveCompanion() async throws {
        let c = try await signedIn()
        XCTAssertTrue(try c.isMainDevice())
        let path = FileManager.default.temporaryDirectory.appendingPathComponent("qa-authorize")
        NSLog("QA_AUTH_READY")
        try await eventually { FileManager.default.fileExists(atPath: path.path) }
        let code = try String(contentsOf: path, encoding: .utf8).trimmingCharacters(in: .whitespacesAndNewlines)
        try FileManager.default.removeItem(at: path)
        _ = try await c.linkDevice(code: code)
        try await Task.sleep(for: .seconds(13))
        let devices = try await c.devices()
        XCTAssertGreaterThanOrEqual(devices.count, 2)
    }

    func testPostToLinkedDevices() async throws {
        let c = try await signedIn()
        let other = try await peer("qaapplelinkedpeer", c)
        let count = try await c.postStory(peers: [other], text: "Moonrise", palette: 1, font: 0, mime: "", bytes: Data())
        XCTAssertEqual(count, 1)
        _ = try await c.sendText(chat: other, text: "After pairing", replyAuthor: nil, replyId: nil)
        try await Task.sleep(for: .seconds(2))
    }

    func testTabletChanges() async throws {
        let c = try await signedIn()
        try await eventually {
            let posts = try await c.stories()
            return posts.contains { $0.text == "Tablet sunset" } && posts.contains { $0.text == "Sunrise" } && !posts.contains { $0.text == "Moonrise" }
        }
        let other = try await peer("qaapplelinkedpeer", c)
        try await eventually { self.model.chat(other)?.preview == "From tablet" }
    }
}
