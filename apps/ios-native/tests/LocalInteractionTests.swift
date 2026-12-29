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
    /// Needs a chat, and the microphone allowed. The finger's release has to end the recording:
    /// the bar that takes the composer's place must not take the finger with it.
    @MainActor func testHoldToRecordEndsWithTheFinger() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let row = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Morning light' OR label BEGINSWITH 'Mira'")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20))
        row.tap()
        let record = app.buttons["Record voice message"].firstMatch
        XCTAssertTrue(record.waitForExistence(timeout: 10))
        record.press(forDuration: 2)
        XCTAssertTrue(record.waitForExistence(timeout: 4))
        XCTAssertFalse(app.staticTexts["Slide up to lock"].exists)

        record.tap()
        let delete = app.buttons["Delete recording"].firstMatch
        XCTAssertTrue(delete.waitForExistence(timeout: 4))
        XCTAssertTrue(app.buttons["Send voice message"].firstMatch.isHittable)
        delete.tap()
        XCTAssertTrue(record.waitForExistence(timeout: 4))
    }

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

// Run only with the disposable Morning light chat and a simulator library
// containing synthetic media. No Send taps in these journeys.
extension LocalInteractionTests {
    @MainActor func testViewOnceVideoWaitsForSend() {
        checkViewOnceReview(video: true)
    }

    @MainActor func testViewOncePhotoCanCloseEditorAndReview() {
        checkViewOnceReview(video: false)
    }

    @MainActor private func checkViewOnceReview(video: Bool) {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let row = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Morning light'")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 12))
        row.tap()
        func tap(_ name: String) {
            let item = app.buttons[name].firstMatch
            XCTAssertTrue(item.waitForExistence(timeout: 6), name)
            item.tap()
        }
        tap("Attach")
        tap("View once")
        let asset = app.images.matching(NSPredicate(format: "label BEGINSWITH %@", video ? "Video," : "Photo,")).firstMatch
        XCTAssertTrue(asset.waitForExistence(timeout: 8))
        asset.tap()
        let send = app.buttons["photo-review-send"].firstMatch
        XCTAssertTrue(send.waitForExistence(timeout: 15))
        XCTAssertTrue(send.isHittable)
        XCTAssertFalse(app.textFields["Add a caption"].exists)
        if !video {
            tap("Crop")
            tap("photo-editor-cancel")
        }
        let cancel = app.buttons["photo-review-cancel"].firstMatch
        XCTAssertTrue(cancel.waitForExistence(timeout: 5))
        // Test a tap at the visible center, including after Photos and Crop
        // have both presented. XCTest may otherwise try to scroll to the X.
        let center = CGVector(dx: cancel.frame.midX, dy: cancel.frame.midY)
        app.coordinate(withNormalizedOffset: .zero).withOffset(center).tap()
        XCTAssertTrue(send.waitForNonExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Attach"].firstMatch.waitForExistence(timeout: 5))
    }
}

// Use the disposable Morning light chat with location authorized but no simulated GPS fix.
extension LocalInteractionTests {
    @MainActor func testLocationDialogWithoutFix() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let row = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Morning light'")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        row.tap()
        let attach = app.buttons["Attach"].firstMatch
        XCTAssertTrue(attach.waitForExistence(timeout: 5))
        attach.tap()
        let location = app.buttons["Location"].firstMatch
        XCTAssertTrue(location.waitForExistence(timeout: 5))
        location.tap()
        let map = app.staticTexts["© OpenStreetMap contributors"].firstMatch
        XCTAssertTrue(map.waitForExistence(timeout: 3))
        let choose = app.buttons["Choose on map"].firstMatch
        XCTAssertTrue(choose.isHittable)
        choose.tap()
        let zoom = app.buttons["Zoom in"].firstMatch
        XCTAssertTrue(zoom.waitForExistence(timeout: 3))
        zoom.tap()
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Send this location'")).firstMatch.exists)
    }
}
