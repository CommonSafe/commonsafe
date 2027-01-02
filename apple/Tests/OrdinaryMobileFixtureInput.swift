#if os(iOS)
import UIKit
import XCTest

enum OrdinaryMobileFixtureInput {
    static func enter(_ value: String, field: XCUIElement, in app: XCUIApplication) throws {
        guard value == "commonsafe-corpus" || UUID(uuidString: value) != nil else {
            XCTFail("Only public fictional fixture input is supported")
            throw CocoaError(.featureUnsupported)
        }
        guard field.waitForExistence(timeout: 10), field.isHittable else {
            throw CocoaError(.featureUnsupported)
        }
        field.coordinate(withNormalizedOffset: CGVector(dx: 0.75, dy: 0.5)).tap()
        // Hosted Xcode 26.2 drops all but one character when typing in the
        // creation SecureField. The ordinary native Paste menu was qualified
        // independently on both disposable hosted devices.
        let environment = ProcessInfo.processInfo.environment
        if environment["COMMONSAFE_HOSTED_FIXTURE_PASTE"] == "1" {
            let hostedNames = ["CommonSafe Test Hosted iPhone", "CommonSafe Test Hosted iPad"]
            guard let deviceName = environment["SIMULATOR_DEVICE_NAME"], hostedNames.contains(deviceName) else {
                XCTFail("Fixture Paste is restricted to a named disposable hosted simulator")
                throw CocoaError(.featureUnsupported)
            }
            try paste(value, field: field, in: app)
        } else {
            field.typeText(value)
        }
    }

    private static func paste(_ value: String, field: XCUIElement, in app: XCUIApplication) throws {
        // This method is used only on a named disposable hosted simulator,
        // with a public fictional corpus key or generated UUID. No app input hook or permission change.
        let pasteboard = UIPasteboard.general
        pasteboard.string = value
        defer { pasteboard.items = [] }
        field.press(forDuration: 1)
        let menuItem = app.menuItems["Paste"].firstMatch
        let button = app.buttons["Paste"].firstMatch
        if menuItem.waitForExistence(timeout: 3), menuItem.isHittable {
            menuItem.tap()
        } else if button.waitForExistence(timeout: 3), button.isHittable {
            button.tap()
        } else {
            XCTFail("Native Paste menu unavailable on the disposable hosted simulator")
            throw CocoaError(.featureUnsupported)
        }
    }
}
#endif
