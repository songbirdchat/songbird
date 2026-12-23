import XCTest

final class StoryAudienceTests: XCTestCase {
    @MainActor func testManageExistingStory() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let mine = app.buttons["Your story"]
        try XCTSkipUnless(mine.waitForExistence(timeout: 6), "Requires an active post on this device")
        mine.tap()
        app.buttons["Viewers"].tap()
        app.navigationBars.buttons["Done"].firstMatch.tap()
        app.buttons["Delete"].tap()
        app.alerts.buttons["Cancel"].tap()
        let add = app.buttons.matching(NSPredicate(format: "label == 'Add more'"))
        try XCTUnwrap(add.allElementsBoundByIndex.first { $0.isHittable }).tap()
        XCTAssertTrue(app.staticTexts["New story"].waitForExistence(timeout: 4))
        try XCTUnwrap(app.buttons.matching(NSPredicate(format: "label == 'Close'"))
            .allElementsBoundByIndex.first { $0.isHittable }).tap()
        XCTAssertTrue(mine.waitForExistence(timeout: 5))
    }

    @MainActor func testSelectionSurvivesInterruptions() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()

        func tap(_ prefix: String) {
            let item = app.buttons.matching(NSPredicate(format: "label BEGINSWITH[c] %@", prefix)).firstMatch
            XCTAssertTrue(item.waitForExistence(timeout: 8), "Missing button \(prefix)")
            item.tap()
        }

        let create = app.buttons["Add more"].waitForExistence(timeout: 3) ? "Add more" : "Add story"
        tap(create)
        let field = app.textFields.firstMatch
        let box = field.waitForExistence(timeout: 1) ? field : app.textViews.firstMatch
        XCTAssertTrue(box.waitForExistence(timeout: 4))
        box.tap()
        box.typeText("Sunset")
        tap("Place text")
        tap("Highlight")
        tap("Audience")
        tap("Team")
        let search = app.textFields["Search people"].firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 4))
        search.tap()
        search.typeText("keepquery")
        XCUIDevice.shared.press(.home)
        // Cross the ten-second refresh boundary.
        sleep(12)
        app.activate()
        XCTAssertTrue(app.buttons["Clear selection"].waitForExistence(timeout: 5))
        XCTAssertEqual(search.value as? String, "keepquery")
        tap("Done")
        tap("1 selected")
        tap("Clear selection")
        tap("Cancel")
        XCTAssertTrue(app.buttons["1 selected"].waitForExistence(timeout: 4))
        XCTAssertTrue(app.staticTexts["Sunset"].exists)
        tap("Preview story")
        tap("Done")
        tap("Review story")
        app.alerts.buttons["Cancel"].tap()
        tap("Close")
        tap("Keep editing")
        XCTAssertTrue(app.staticTexts["Sunset"].exists)
        tap("Close")
        tap("Discard")
        XCTAssertTrue(app.buttons[create].firstMatch.waitForExistence(timeout: 5))
    }
}
