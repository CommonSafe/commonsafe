#if os(macOS)
import XCTest

enum OrdinaryMacPicker {
    static func selectFolder(_ app: XCUIApplication, folder: URL) throws {
        let panel = try panel(in: app)
        let open = panel.buttons["Open"].firstMatch
        guard open.waitForExistence(timeout: 5) else { throw CocoaError(.featureUnsupported) }
        app.typeKey("g", modifierFlags: [.command, .shift])
        app.typeText(folder.path)
        app.typeKey(XCUIKeyboardKey.return.rawValue, modifierFlags: [])
        XCTAssertTrue(matchingLabel(folder.lastPathComponent, in: panel).waitForExistence(timeout: 5))
        XCTAssertTrue(open.isEnabled)
        open.click()
    }

    static func selectFile(_ app: XCUIApplication, choose: XCUIElement, fixture: URL) throws {
        choose.click()
        let panel = try panel(in: app)
        let open = panel.buttons["Open"].firstMatch
        guard open.waitForExistence(timeout: 5) else { throw CocoaError(.featureUnsupported) }
        let directory = fixture.deletingLastPathComponent()
        app.typeKey("g", modifierFlags: [.command, .shift])
        app.typeText(directory.path)
        app.typeKey(XCUIKeyboardKey.return.rawValue, modifierFlags: [])
        let folder = matchingLabel(directory.lastPathComponent, in: panel)
        let file = matchingLabel(fixture.lastPathComponent, in: panel)
        guard folder.waitForExistence(timeout: 5), file.waitForExistence(timeout: 5), file.isHittable else {
            throw CocoaError(.fileReadNoSuchFile)
        }
        file.click()
        guard open.waitForExistence(timeout: 5), open.isEnabled else { throw CocoaError(.fileReadUnknown) }
        open.click()
    }

    static func panel(in app: XCUIApplication) throws -> XCUIElement {
        // On hosted macOS, searching the entire app can match the file panel's Touch Bar button instead.
        let sheet = app.sheets.firstMatch
        if sheet.waitForExistence(timeout: 5), sheet.buttons["Cancel"].exists { return sheet }
        let window = app.windows.containing(.button, identifier: "Cancel").firstMatch
        guard window.waitForExistence(timeout: 5) else { throw CocoaError(.featureUnsupported) }
        return window
    }

    private static func matchingLabel(_ text: String, in parent: XCUIElement) -> XCUIElement {
        let predicate = NSPredicate(format: "label == %@ OR value == %@", text, text)
        return parent.descendants(matching: .any).matching(predicate).firstMatch
    }
}
#endif
