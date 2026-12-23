import CoreImage
import UIKit
import XCTest
@testable import Songbird

final class SettingsTests: XCTestCase {
    @MainActor func testSearchDestinations() throws {
        let nav = Nav.shared
        let paths = nav.paths
        let tab = nav.tab
        defer {
            nav.paths = paths
            nav.tab = tab
        }

        let examples: [(String, SettingsPage)] = [
            ("my qr code", .myQRCode),
            ("passkey", .accountSecurity),
            ("only send sealed", .privacy),
            ("message requests", .messageRequests),
            ("who can add me to groups", .groupsAdd),
            ("typing indicators", .privacy),
            ("chat backup", .backups),
            ("  BACKUP   chat  ", .backups),
            ("my stickers", .myStickers),
            ("make sticker pack", .myStickers),
            ("restore from a backup", .restore),
            ("read receipts", .privacy),
            ("theme", .appearance),
            ("wallpaper", .chats),
        ]
        for (query, expected) in examples {
            nav.tab = .chats
            nav.paths = [:]
            let entry = try XCTUnwrap(SettingsIndex.entries.first { $0.matches(query) }, query)
            entry.open()
            entry.open()
            XCTAssertEqual(nav.tab, .you, query)
            XCTAssertEqual(nav.paths[.you], [.settings(expected)], query)
            XCTAssertNil(nav.paths[.chats], query)
        }
        XCTAssertFalse(SettingsIndex.entries.contains { $0.matches("unlisted xyz") })
    }

    @MainActor func testAllSearchLinksOpenOnceOnYou() {
        let nav = Nav.shared
        let paths = nav.paths
        let tab = nav.tab
        defer {
            nav.paths = paths
            nav.tab = tab
        }

        for entry in SettingsIndex.entries {
            nav.tab = .calls
            nav.paths = [.calls: [.newCall]]
            entry.open()
            entry.open()
            XCTAssertEqual(nav.tab, .you, entry.title)
            XCTAssertEqual(nav.paths[.you]?.count, 1, entry.title)
            XCTAssertEqual(nav.paths[.calls], [.newCall], entry.title)
        }
    }

    @MainActor func testUsernameCodeRoundTrip() throws {
        let detector = try XCTUnwrap(CIDetector(ofType: CIDetectorTypeQRCode, context: nil))
        for text in ["https://example.invalid/#Aa", "https://example.invalid/#BB"] {
            let code = try XCTUnwrap(QRCode.image(Data(text.utf8))?.cgImage)
            let marks = detector.features(in: CIImage(cgImage: code))
            XCTAssertEqual((marks.first as? CIQRCodeFeature)?.messageString, text)
        }
    }

    @MainActor func testIconPickerMatchesInstalledAssets() throws {
        let icons = try XCTUnwrap(Bundle.main.infoDictionary?["CFBundleIcons"] as? [String: Any])
        let alternates = try XCTUnwrap(icons["CFBundleAlternateIcons"] as? [String: Any])
        XCTAssertEqual(Set(alternates.keys), Set(AppIconPicker.icons.compactMap(\.alternate)))
        XCTAssertNil(AppIconPicker.icons.first?.alternate)
        for (index, icon) in AppIconPicker.icons.enumerated() {
            XCTAssertEqual(AppIconPicker.index(of: icon.alternate), index)
            XCTAssertNotNil(UIImage(named: "IconPreview" + icon.name), icon.name)
        }
    }

    @MainActor func testListAndSearchPreserveOtherTabs() {
        let nav = Nav()
        let id = Data(repeating: 1, count: 16)
        nav.paths = [.you: [.lists], .chats: [.requests]]
        nav.tab = .you
        let name = "أصدقاء 🕊️"
        nav.show(list: name)
        XCTAssertEqual(nav.chatsFilter, .list(name))
        XCTAssertEqual(nav.tab, .chats)
        XCTAssertEqual(nav.paths[.chats], [])
        nav.push(.chat(id))
        nav.push(.chatInfo(id))
        nav.search(chat: id)
        XCTAssertEqual(nav.paths[.chats], [.chat(id)])
        XCTAssertFalse(nav.takeSearch(for: Data()))
        XCTAssertTrue(nav.takeSearch(for: id))
        XCTAssertFalse(nav.takeSearch(for: id))
        XCTAssertEqual(nav.paths[.you], [.lists])
    }

    @MainActor func testEveryHomeRowHasOneDestination() {
        let titles = SettingsIndex.entries.map(\.title)
        XCTAssertEqual(titles.count, Set(titles).count)
        for group in SettingsIndex.groups {
            for title in group {
                XCTAssertNotNil(SettingsIndex.entry(title), title)
            }
        }
    }
}
