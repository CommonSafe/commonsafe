#if os(iOS)
import XCTest

final class OrdinaryVisualReviewMobileSmoke: XCTestCase {
    private let publicCorpusKey = "commonsafe-corpus"
    private let filename = "CS82-ordinary-corpus-20270101-native.kdbx"

    // Private visual-review probe: uses the unchanged ordinary fixture path.
    // Standard XCTest screenshots only; no capture or runtime protection changes.
    func testVisualReviewOrdinaryEntries() throws {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        try openCorpusForAdd(app)
        let entry = app.buttons["entry-00000000-0000-0000-0000-00000000000B"]
        XCTAssertTrue(app.staticTexts["All entries"].waitForExistence(timeout: 5))
        XCTAssertTrue(entry.isHittable)
        visualSnapshot("ordinary-entries")
        app.buttons["Groups"].tap()
        XCTAssertTrue(app.buttons["Compatibility / Équipe / 深い"].waitForExistence(timeout: 5))
        visualSnapshot("groups-drawer")
        app.buttons["Close"].tap()
        XCTAssertTrue(entry.waitForExistence(timeout: 5) && entry.isHittable)
        entry.tap()
        XCTAssertTrue(app.buttons["Edit a copy"].waitForExistence(timeout: 5))
        visualSnapshot("ordinary-read-detail")
        app.buttons["Back to entries"].tap()
        XCTAssertTrue(entry.waitForExistence(timeout: 5) && entry.isSelected)
        visualSnapshot("ordinary-entries-return")
        app.buttons["Lock vault"].tap()
    }

    private func visualSnapshot(_ name: String) {
        let screenshot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        screenshot.name = name
        screenshot.lifetime = .keepAlways
        add(screenshot)
    }

    private func openCorpusForAdd(_ app: XCUIApplication) throws {
        try OrdinaryMobilePicker.chooseFile(app, choose: app.buttons["Choose vault…"], filename: filename)
        let password = app.secureTextFields["masterPassword"]
        XCTAssertTrue(password.waitForExistence(timeout: 10))
        password.tap()
        password.typeText(publicCorpusKey)
        app.buttons["Unlock vault"].tap()
        XCTAssertTrue(app.buttons["entry-00000000-0000-0000-0000-00000000000B"].waitForExistence(timeout: 10))
    }
}
#endif
