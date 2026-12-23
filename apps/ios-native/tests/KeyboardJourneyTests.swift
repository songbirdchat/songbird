import XCTest

/// A clean disposable account, one synthetic message request from Sage
/// and a thread ending in "Morning light · 25" after accepting the request.
extension LocalInteractionTests {
    @MainActor func testKeyboardAcceptRequest() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let request = app.buttons["1 request"].firstMatch
        XCTAssertTrue(request.waitForExistence(timeout: 20))
        if !request.isHittable { app.swipeUp() }
        request.tap()
        let accept = app.buttons["Accept"].firstMatch
        XCTAssertTrue(accept.waitForExistence(timeout: 5))
        let peer = app.descendants(matching: .any).matching(NSPredicate(
            format: "label CONTAINS[c] 'qaringa' OR label CONTAINS[c] 'Sage'")).firstMatch
        XCTAssertTrue(peer.waitForExistence(timeout: 5))
        accept.tap()
        XCTAssertTrue(accept.waitForNonExistence(timeout: 8))
    }

    @MainActor private func openKeyboardChat() -> XCUIApplication {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let row = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Morning light'")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20))
        if !row.isHittable { app.swipeUp() }
        row.tap()
        XCTAssertTrue(app.textViews["Message"].firstMatch.waitForExistence(timeout: 10))
        return app
    }

    @MainActor private func openKeyboard(_ app: XCUIApplication) {
        let composer = app.textViews["Message"].firstMatch
        composer.tap()
        let intro = app.otherElements["UIContinuousPathIntroductionView"]
        if intro.exists { intro.buttons["Continue"].firstMatch.tap() }
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        XCTAssertLessThanOrEqual(composer.frame.maxY, app.keyboards.firstMatch.frame.minY + 1)
    }

    @MainActor func testKeyboardBottom() throws {
        let app = openKeyboardChat()
        let newest = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'Morning light · 25'")).firstMatch
        let composer = app.textViews["Message"].firstMatch
        XCTAssertTrue(newest.waitForExistence(timeout: 5))
        XCTAssertLessThan(newest.frame.maxY, composer.frame.minY)
        openKeyboard(app)
        XCTAssertLessThan(newest.frame.maxY, composer.frame.minY)
        composer.tap()
        XCTAssertLessThan(newest.frame.maxY, composer.frame.minY)
        XCUIDevice.shared.press(.home)
        sleep(4)
        app.activate()
        XCTAssertTrue(composer.waitForExistence(timeout: 8))
        openKeyboard(app)
        XCTAssertLessThan(newest.frame.maxY, composer.frame.minY)
    }

    /// Full initial window. Seed a separate synthetic chat ending in
    /// "Morning light · 80", wrapping every fourth line. Do not touch the
    /// message list before tapping Message. Even a small drag masks this bug.
    @MainActor func testKeyboardLongFirstFocus() throws {
        let app = openKeyboardChat()
        let composer = app.textViews["Message"].firstMatch
        let latest = app.staticTexts.matching(NSPredicate(
            format: "label CONTAINS 'Morning light · 80'")).firstMatch
        XCTAssertTrue(latest.waitForExistence(timeout: 5))
        let top = composer.frame.minY
        let gap = top - latest.frame.maxY
        XCTAssertGreaterThan(gap, 0)
        openKeyboard(app)
        XCTAssertLessThan(composer.frame.minY, top)
        XCTAssertTrue(latest.isHittable)
        XCTAssertEqual(composer.frame.minY - latest.frame.maxY, gap, accuracy: 4)
        XCTAssertFalse(app.buttons["Jump to latest"].exists)
    }

    @MainActor func testKeyboardNearBottom() throws {
        let app = openKeyboardChat()
        let composer = app.textViews["Message"].firstMatch
        let newest = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'Morning light · 25'")).firstMatch
        XCTAssertTrue(newest.waitForExistence(timeout: 5))
        let start = app.coordinate(withNormalizedOffset: .init(dx: 0.62, dy: 0.42))
        let end = start.withOffset(.init(dx: 0, dy: 26))
        let before = newest.frame.maxY
        start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.2)
        let drift = newest.frame.maxY - before
        XCTAssertGreaterThan(drift, 1)
        XCTAssertLessThan(drift, 32)
        openKeyboard(app)
        XCTAssertLessThan(newest.frame.maxY, composer.frame.minY)
    }

    /// Reproduce the gap between the near-end and oldest-message journeys.
    /// The text above Message should travel with it, even when the last bubble
    /// is offscreen. Following the newest message would also fail this check.
    @MainActor func testKeyboardMidHistory() throws {
        let app = openKeyboardChat()
        let composer = app.textViews["Message"].firstMatch
        let jump = app.buttons["Jump to latest"].firstMatch
        let drag = app.coordinate(withNormalizedOffset: .init(dx: 0.62, dy: 0.38))
        drag.press(forDuration: 0.05, thenDragTo: drag.withOffset(.init(dx: 0, dy: 152)),
                   withVelocity: .slow, thenHoldForDuration: 0.25)
        XCTAssertTrue(jump.waitForExistence(timeout: 4))
        let top = composer.frame.minY
        let labels = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Morning light · '"))
        let candidates = labels.allElementsBoundByIndex.filter {
            (24...140).contains(top - $0.frame.maxY) && $0.isHittable
        }
        let label = try XCTUnwrap(candidates.max { $0.frame.maxY < $1.frame.maxY }?.label)
        let anchor = app.staticTexts[label].firstMatch
        let gap = top - anchor.frame.maxY
        openKeyboard(app)
        XCTAssertTrue(jump.isHittable)
        XCTAssertTrue(anchor.isHittable)
        XCTAssertGreaterThan(top - composer.frame.minY, 140)
        XCTAssertEqual(composer.frame.minY - anchor.frame.maxY, gap, accuracy: 4)
    }

    @MainActor func testKeyboardReadingHistory() throws {
        let app = openKeyboardChat()
        let start = app.coordinate(withNormalizedOffset: .init(dx: 0.62, dy: 0.30))
        let end = app.coordinate(withNormalizedOffset: .init(dx: 0.62, dy: 0.82))
        start.press(forDuration: 0.06, thenDragTo: end)
        let jump = app.buttons["Jump to latest"].firstMatch
        XCTAssertTrue(jump.waitForExistence(timeout: 4))
        let first = app.staticTexts["Morning light · 1"].firstMatch
        XCTAssertTrue(first.waitForExistence(timeout: 4))
        let top = first.frame.minY
        openKeyboard(app)
        XCTAssertEqual(first.frame.minY, top, accuracy: 3)
        XCTAssertTrue(jump.exists)
        XCTAssertTrue(jump.isHittable)
        jump.tap()
        XCTAssertTrue(jump.waitForNonExistence(timeout: 5))
        let newest = app.staticTexts["Morning light · 25"].firstMatch
        XCTAssertTrue(newest.waitForExistence(timeout: 4))
        XCTAssertLessThan(newest.frame.maxY, app.textViews["Message"].firstMatch.frame.minY)
    }

    @MainActor func testKeyboardReopen() throws {
        let app = openKeyboardChat()
        openKeyboard(app)
        let keyboard = app.keyboards.firstMatch
        let drag = app.coordinate(withNormalizedOffset: .init(dx: 0.6, dy: 0.45))
        drag.press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: .init(dx: 0.6, dy: 0.95)))
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 4))
        let jump = app.buttons["Jump to latest"].firstMatch
        if jump.exists { jump.tap() }
        openKeyboard(app)
        let latest = app.staticTexts["Morning light · 25"].firstMatch
        XCTAssertTrue(latest.waitForExistence(timeout: 5))
        XCTAssertLessThan(latest.frame.maxY, app.textViews["Message"].firstMatch.frame.minY)
    }
}

extension LocalInteractionTests {
    @MainActor func testKeyboardIncoming() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let row = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Evening light · 25'")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20))
        XCTAssertTrue(row.label.contains("unread"))
        row.tap()
        let newest = app.staticTexts["Evening light · 25"].firstMatch
        XCTAssertTrue(newest.waitForExistence(timeout: 5))
        let start = app.coordinate(withNormalizedOffset: .init(dx: 0.62, dy: 0.30))
        start.press(forDuration: 0.06, thenDragTo: app.coordinate(withNormalizedOffset: .init(dx: 0.62, dy: 0.82)))
        XCTAssertTrue(app.buttons["Jump to latest"].firstMatch.waitForExistence(timeout: 5))
        openKeyboard(app)
        let unread = app.buttons["Jump to latest, 1 new"].firstMatch
        XCTAssertTrue(unread.waitForExistence(timeout: 20))
        sleep(4)
        XCTAssertTrue(unread.isHittable)
        unread.tap()
        let latest = app.staticTexts["Evening light · 27"].firstMatch
        XCTAssertTrue(latest.waitForExistence(timeout: 15))
        XCTAssertLessThan(latest.frame.maxY, app.textViews["Message"].firstMatch.frame.minY)
    }
}
