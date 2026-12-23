import XCTest

final class LocalInteractionTests: XCTestCase {
    @MainActor func testReturnFlow() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let returning = app.buttons["I already have an account"].firstMatch
        XCTAssertTrue(returning.waitForExistence(timeout: 10))
        XCTAssertTrue(returning.isHittable)
        returning.tap()
        let lost = app.buttons["I lost my recovery key"].firstMatch
        XCTAssertTrue(lost.waitForExistence(timeout: 5))
        XCTAssertTrue(lost.isHittable)
        lost.tap()
        let back = app.buttons["Back"].firstMatch
        XCTAssertTrue(back.waitForExistence(timeout: 4))
        back.tap()
        let restore = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Restore from a backup'")).firstMatch
        XCTAssertTrue(restore.waitForExistence(timeout: 4))
        restore.tap()
        let action = app.buttons["Restore"].firstMatch
        XCTAssertTrue(action.waitForExistence(timeout: 5))
        XCTAssertFalse(action.isEnabled)
        XCUIDevice.shared.press(.home)
        sleep(4)
        app.activate()
        XCTAssertTrue(action.waitForExistence(timeout: 5))
        XCTAssertFalse(action.isEnabled)
        back.tap()
        XCTAssertTrue(lost.waitForExistence(timeout: 5))
        back.tap()
        XCTAssertTrue(returning.waitForExistence(timeout: 5))
    }

    @MainActor func testStudioRoundTrip() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        func tap(_ name: String) throws {
            let controls = app.buttons.matching(NSPredicate(format: "label == %@", name))
            XCTAssertTrue(controls.firstMatch.waitForExistence(timeout: 7))
            try XCTUnwrap(controls.allElementsBoundByIndex.first { $0.isHittable }).tap()
        }
        try tap("Add story")
        let field = app.textFields.firstMatch
        let box = field.waitForExistence(timeout: 1) ? field : app.textViews.firstMatch
        XCTAssertTrue(box.waitForExistence(timeout: 5))
        box.tap()
        let intro = app.otherElements["UIContinuousPathIntroductionView"]
        if intro.exists { intro.buttons["Continue"].firstMatch.tap() }
        box.typeText("Sunset")
        try tap("Place text")
        try tap("Highlight")
        try tap("Audience")
        let search = app.textFields["Search people"].firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        search.tap()
        search.typeText("unlisted")
        XCUIDevice.shared.press(.home)
        sleep(5)
        app.activate()
        XCTAssertTrue(search.waitForExistence(timeout: 7))
        XCTAssertEqual(search.value as? String, "unlisted")
        try tap("Cancel")
        XCTAssertTrue(app.staticTexts["Sunset"].waitForExistence(timeout: 5))
        try tap("Preview story")
        try tap("Done")
        try tap("Close")
        try tap("Keep editing")
        XCTAssertTrue(app.staticTexts["Sunset"].exists)
        try tap("Close")
        try tap("Discard")
        XCTAssertTrue(app.buttons["Add story"].firstMatch.waitForExistence(timeout: 5))
        app.terminate()
        app.launch()
        try tap("Add story")
        XCTAssertFalse(app.staticTexts["Sunset"].exists)
        XCTAssertFalse(app.buttons["Review story"].firstMatch.isEnabled)
        try tap("Close")
    }
}

extension LocalInteractionTests {
    @MainActor func testLandscapeLock() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let title = app.staticTexts["Songbird is locked"].firstMatch
        XCTAssertTrue(title.waitForExistence(timeout: 10))
        XCTAssertFalse(app.buttons["Add story"].exists)
        let device = XCUIDevice.shared
        device.orientation = .landscapeLeft
        defer { device.orientation = .portrait }
        sleep(2)
        XCTAssertGreaterThan(app.frame.width, app.frame.height)
        let zero = app.buttons["0"].firstMatch
        XCTAssertTrue(zero.waitForExistence(timeout: 3))
        if !zero.isHittable { app.swipeUp() }
        XCTAssertTrue(zero.isHittable)
        zero.tap()
        let clear = app.buttons["Delete"].firstMatch
        XCTAssertTrue(clear.waitForExistence(timeout: 3))
        let screenshot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        screenshot.name = "lock-landscape"
        screenshot.lifetime = .keepAlways
        add(screenshot)
        // The overlay window can give XCTest invalid activation points in
        // landscape. Hit the visible key relative to the zero key instead.
        let center = zero.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        center.withOffset(CGVector(dx: clear.frame.midX - zero.frame.midX, dy: 0)).tap()
        XCTAssertTrue(clear.waitForNonExistence(timeout: 3))
        device.orientation = .portrait
        XCTAssertTrue(title.waitForExistence(timeout: 3))
        XCTAssertFalse(app.buttons["Add story"].exists)
    }
}

extension LocalInteractionTests {
    @MainActor func testServerBackup() throws {
        try backUp(leaveApp: false)
    }

    @MainActor func testServerBackupOnReturn() throws {
        try backUp(leaveApp: true)
    }

    @MainActor func testEncryptedFileBackup() throws {
        let app = openBackups()
        let server = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Songbird servers'")).firstMatch
        XCTAssertTrue(server.waitForExistence(timeout: 5))
        server.tap()
        let folder = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Encrypted file'")).firstMatch
        XCTAssertTrue(folder.waitForExistence(timeout: 5))
        folder.tap()
        let save = app.buttons["Save"].firstMatch
        XCTAssertTrue(save.isEnabled)
        save.tap()
        let changed = app.descendants(matching: .any).matching(NSPredicate(
            format: "label CONTAINS 'Backing up to Encrypted file'")).firstMatch
        XCTAssertTrue(changed.waitForExistence(timeout: 8))
        sleep(2)
        XCTAssertTrue(app.buttons["Back up now"].firstMatch.waitForExistence(timeout: 15))
        XCTAssertFalse(app.buttons["Try again"].exists)
        XCTAssertFalse(app.buttons["Sign in again"].exists)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "backup-file"
        shot.lifetime = .keepAlways
        add(shot)
    }

    @MainActor private func openBackups() -> XCUIApplication {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let you = app.tabBars.buttons["You"].firstMatch
        XCTAssertTrue(you.waitForExistence(timeout: 12))
        you.tap()
        let backups = app.buttons["Backups"].firstMatch
        if !backups.waitForExistence(timeout: 3) || !backups.isHittable { app.swipeUp() }
        XCTAssertTrue(backups.isHittable)
        backups.tap()
        XCTAssertTrue(app.navigationBars["Backups"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Back up now"].firstMatch.waitForExistence(timeout: 15))
        return app
    }

    @MainActor private func backUp(leaveApp: Bool) throws {
        let app = openBackups()
        let action = app.buttons["Back up now"].firstMatch
        let title = app.navigationBars["Backups"]
        XCTAssertTrue(action.isEnabled)
        action.tap()
        if leaveApp {
            XCUIDevice.shared.press(.home)
            sleep(4)
            app.activate()
        }
        let signIn = app.buttons["Sign in again"].firstMatch
        let retry = app.buttons["Try again"].firstMatch
        let finished = app.descendants(matching: .any).matching(NSPredicate(
            format: "label CONTAINS 'Last backup'")).firstMatch
        let end = Date().addingTimeInterval(30)
        repeat {
            sleep(1)
            if signIn.exists || retry.exists || (action.exists && action.isEnabled && finished.exists) { break }
        } while Date() < end
        XCTAssertTrue(title.exists)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = leaveApp ? "backup-return" : "backup-foreground"
        shot.lifetime = .keepAlways
        add(shot)
        XCTAssertFalse(signIn.exists)
        XCTAssertFalse(retry.exists)
        XCTAssertTrue(finished.exists)
        XCTAssertTrue(action.isEnabled)
    }
}
