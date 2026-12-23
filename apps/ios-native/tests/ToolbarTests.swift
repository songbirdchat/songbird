import XCTest

/// A signed-in, unlocked disposable simulator account on the Chats tab.
final class ToolbarTests: XCTestCase {
    @MainActor func testChatsAndSpacesActions() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let newChat = app.buttons["New chat"].firstMatch
        XCTAssertTrue(newChat.waitForExistence(timeout: 20))
        XCTAssertTrue(app.buttons["More options"].firstMatch.exists)
        newChat.tap()
        let cancel = app.buttons["Cancel"].firstMatch
        XCTAssertTrue(cancel.waitForExistence(timeout: 5))
        cancel.tap()
        app.tabBars.buttons["Spaces"].firstMatch.tap()
        let create = app.buttons["New space"].firstMatch
        XCTAssertTrue(create.waitForExistence(timeout: 5))
        create.tap()
        XCTAssertTrue(cancel.waitForExistence(timeout: 5))
        cancel.tap()
        app.tabBars.buttons["Chats"].firstMatch.tap()
        XCTAssertTrue(newChat.waitForExistence(timeout: 5))
    }
}

/// Seed a disposable account with a short direct chat whose latest line contains
/// "Finch". A row can exist in the accessibility tree while hidden below the composer.
final class ConversationLayoutTests: XCTestCase {
    @MainActor func testShortConversationOpensAboveComposer() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        XCTAssertTrue(app.buttons["New chat"].firstMatch.waitForExistence(timeout: 20))
        let marker = NSPredicate(format: "label CONTAINS[c] 'Finch'")
        let chat = app.buttons.matching(marker).firstMatch
        try XCTSkipUnless(chat.waitForExistence(timeout: 5), "Seed a short conversation ending in Finch")
        chat.tap()
        let composer = app.textViews["Message"].firstMatch
        XCTAssertTrue(composer.waitForExistence(timeout: 10))
        let line = app.descendants(matching: .any).matching(marker).firstMatch
        XCTAssertTrue(line.waitForExistence(timeout: 10))
        XCTAssertGreaterThan(line.frame.minY, 0)
        XCTAssertLessThan(line.frame.midY, composer.frame.minY)
    }
}
