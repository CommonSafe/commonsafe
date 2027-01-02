import XCTest

final class StudyTests: XCTestCase {
    func testDefaultKeyboardTraits() { exercise(explicit: false) }
    func testExplicitKeyboardTraits() { exercise(explicit: true) }

    private func exercise(explicit: Bool) {
        let app = XCUIApplication()
        if explicit { app.launchArguments = ["--explicit-keyboard-traits"] }
        app.launch()
        defer { app.terminate() }
        let name = app.textFields["studyName"]
        XCTAssertTrue(name.waitForExistence(timeout: 10))
        name.tap()
        name.typeText("Fictional sample\n")
        for identifier in ["studyFirst", "studySecond"] {
            let field = app.secureTextFields[identifier]
            XCTAssertTrue(field.waitForExistence(timeout: 10))
            field.coordinate(withNormalizedOffset: CGVector(dx: 0.75, dy: 0.5)).tap()
            field.typeText("commonsafe-corpus")
        }
        let submit = app.buttons["Check synthetic input"]
        XCTAssertTrue(submit.waitForExistence(timeout: 10))
        if !submit.isHittable { app.swipeUp() }
        submit.tap()
        let result = app.staticTexts["studyResult"]
        XCTAssertTrue(result.waitForExistence(timeout: 10))
        XCTAssertEqual(result.label, "Both exact", "Synthetic keyboard diagnostic only")
    }
}
