import XCTest

/// Run with onboarding-tests.yml on a clean simulator using the pinned development backend.
/// Uses an incomplete code only and sends no registration request.
final class OnboardingTests: XCTestCase {
    @MainActor func testInviteAfterBackground() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let start = app.buttons["Get started"]
        XCTAssertTrue(start.waitForExistence(timeout: 10))
        start.tap()
        let field = app.textFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        // The system may introduce swipe typing in a second window on a fresh install.
        let keyboardIntro = app.otherElements["UIContinuousPathIntroductionView"]
        if keyboardIntro.exists { keyboardIntro.buttons["Continue"].firstMatch.tap() }
        field.typeText("ABCD")
        XCTAssertFalse(app.buttons["Continue"].firstMatch.isEnabled)
        XCUIDevice.shared.press(.home)
        // Let the two-second store handoff complete before reopening the app.
        sleep(4)
        app.activate()
        XCTAssertTrue(app.staticTexts["Enter your invite code"].waitForExistence(timeout: 5))
        XCTAssertEqual(field.value as? String, "ABCD")
        XCTAssertFalse(app.buttons["Continue"].firstMatch.isEnabled)
        app.buttons["Back"].tap()
        XCTAssertTrue(start.waitForExistence(timeout: 5))
    }
}
