import XCTest
import UIKit

final class StudyTests: XCTestCase {
    private let fixture = "commonsafe-corpus"

    func testSoftwareKeyboardTaps() { exercise(paste: false) }
    func testNativePasteMenu() { exercise(paste: true) }

    private func exercise(paste: Bool) {
        let app = XCUIApplication()
        app.launchArguments = ["--explicit-keyboard-traits"]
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
            if paste {
                // This branch is run only on a disposable hosted device. Never use a real key.
                UIPasteboard.general.string = fixture
                field.press(forDuration: 1)
                let item = app.menuItems["Paste"].firstMatch
                let button = app.buttons["Paste"].firstMatch
                if item.waitForExistence(timeout: 3), item.isHittable {
                    item.tap()
                } else if button.waitForExistence(timeout: 3), button.isHittable {
                    button.tap()
                } else {
                    UIPasteboard.general.items = []
                    XCTFail("Native Paste menu unavailable")
                    return
                }
                UIPasteboard.general.items = []
            } else {
                guard typeOnSoftwareKeyboard(app) else { return }
            }
        }
        let submit = app.buttons["Check synthetic input"]
        XCTAssertTrue(submit.waitForExistence(timeout: 10))
        if !submit.isHittable { app.swipeUp() }
        submit.tap()
        let result = app.staticTexts["studyResult"]
        XCTAssertTrue(result.waitForExistence(timeout: 10))
        XCTAssertEqual(result.label, "Both exact", "Synthetic keyboard diagnostic only")
    }

    private func typeOnSoftwareKeyboard(_ app: XCUIApplication) -> Bool {
        let keyboard = app.keyboards.firstMatch
        guard keyboard.waitForExistence(timeout: 5) else {
            XCTFail("Native software keyboard unavailable")
            return false
        }
        for character in fixture {
            let label = String(character)
            if character == "-" {
                guard tapKey(["more, numbers", "123", "Numbers"], on: keyboard) else {
                    XCTFail("Native numbers keyboard unavailable")
                    return false
                }
                guard tapKey([label], on: keyboard) else {
                    XCTFail("Native punctuation key unavailable")
                    return false
                }
                guard tapKey(["more, letters", "ABC", "Letters"], on: keyboard) else {
                    XCTFail("Native letters keyboard unavailable")
                    return false
                }
            } else if !tapKey([label], on: keyboard) {
                XCTFail("Native letter key unavailable")
                return false
            }
        }
        return true
    }

    private func tapKey(_ labels: [String], on keyboard: XCUIElement) -> Bool {
        let candidates = keyboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label IN %@", labels))
        guard candidates.firstMatch.waitForExistence(timeout: 5),
              let key = candidates.allElementsBoundByIndex.first(where: { $0.isHittable }) else {
            return false
        }
        key.tap()
        return true
    }
}
