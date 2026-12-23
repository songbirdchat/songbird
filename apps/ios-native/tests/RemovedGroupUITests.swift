import XCTest

extension LocalInteractionTests {
    /// Run on the southern phone after testInterruptGroup, then testRemovedMatrix.
    @MainActor func testDepartedConversation() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let row = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Harbor Three'")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20))
        if !row.isHittable { app.swipeUp() }
        row.tap()
        let explanation = app.staticTexts["You’re no longer a member of this group."].firstMatch
        XCTAssertTrue(explanation.waitForExistence(timeout: 10))
        XCTAssertFalse(app.textViews["Message"].firstMatch.exists)
        XCTAssertFalse(app.buttons["Voice call"].firstMatch.exists)
        XCTAssertFalse(app.buttons["Video call"].firstMatch.exists)
        XCTAssertTrue(app.buttons["More options"].firstMatch.waitForExistence(timeout: 4))
        let image = XCTAttachment(screenshot: app.screenshot())
        image.name = "departed"
        image.lifetime = .keepAlways
        add(image)
        app.buttons["More options"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Search"].firstMatch.waitForExistence(timeout: 4))
        XCTAssertFalse(app.buttons["Video call"].firstMatch.exists)
        XCTAssertFalse(app.buttons["Disappearing messages"].firstMatch.exists)
    }
}

extension LocalInteractionTests {
    /// Run after testRestoreMember and testRejoined on the same pair.
    @MainActor func testJoinedAgain() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let row = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Harbor Three'")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20))
        if !row.isHittable { app.swipeUp() }
        row.tap()
        let field = app.textViews["Message"].firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        XCTAssertEqual(field.value as? String, "Last ferry")
        XCTAssertTrue(app.buttons["Voice call"].firstMatch.exists)
        XCTAssertFalse(app.staticTexts["You’re no longer a member of this group."].firstMatch.exists)
        let image = XCTAttachment(screenshot: app.screenshot())
        image.name = "rejoined"
        image.lifetime = .keepAlways
        add(image)
    }
}
