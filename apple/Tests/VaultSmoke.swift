import XCTest
#if os(macOS)
import AppKit
#endif

final class VaultSmoke: XCTestCase {
    func testSampleBrowseSearchAndLock() {
        let app = XCUIApplication()
        app.launch()
        let sample = app.buttons["Open sample vault"]
        #if os(macOS)
        if !sample.waitForExistence(timeout: 3) {
            app.typeKey("n", modifierFlags: .command)
        }
        #endif
        guard sample.waitForExistence(timeout: 10) else {
            XCTFail(app.debugDescription)
            return
        }
        activate(sample)
        let password = app.descendants(matching: .any)["masterPassword"].firstMatch
        XCTAssertTrue(password.waitForExistence(timeout: 5), app.debugDescription)
        activate(password)
        password.typeText("wrong")
        activate(app.buttons["Unlock vault"])
        XCTAssertTrue(app.staticTexts["Could not unlock this vault."].waitForExistence(timeout: 5))
        activate(password)
        password.typeText("commonsafe-test")
        activate(app.buttons["Unlock vault"])
        let unlockedIndicator = sampleUnlockedIndicator(app)
        XCTAssertTrue(unlockedIndicator.waitForExistence(timeout: 10))
        let title = app.buttons["Interop"]
        let group = app.descendants(matching: .any)["groupBreadcrumb"].firstMatch
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        XCTAssertTrue(group.exists, app.debugDescription)
        XCTAssertTrue(
            [group.label, group.value as? String ?? ""].contains { $0.hasSuffix("Synthetic / Nested") },
            group.debugDescription
        )

        let search = app.textFields["titleSearch"]
        checkSearchResults(app, search: search, title: title, group: group)

        search.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 3))
        activate(app.buttons["Lock vault"])
        XCTAssertTrue(password.exists)
        XCTAssertFalse(unlockedIndicator.exists)
        XCTAssertFalse(search.exists)
        XCTAssertFalse(title.exists)
        XCTAssertFalse(group.exists)

        activate(password)
        password.typeText("commonsafe-test")
        activate(app.buttons["Unlock vault"])
        XCTAssertTrue(title.waitForExistence(timeout: 10))
        XCTAssertTrue(group.exists)
        #if os(iOS)
        verifySampleManager(app, search: search, password: password)
        #endif
    }

    private func sampleUnlockedIndicator(_ app: XCUIApplication) -> XCUIElement {
        #if os(macOS)
        app.buttons["desktopVaultSelector"]
        #else
        app.staticTexts["Vault unlocked"]
        #endif
    }

    func testDuplicateDetailsRevealConcealAndLock() {
        let app = XCUIApplication()
        app.launchArguments = ["--duplicates-fixture"]
        app.launch()
        let fixture = app.buttons["Open duplicate fixture"]
        #if os(macOS)
        if !fixture.waitForExistence(timeout: 3) {
            app.typeKey("n", modifierFlags: .command)
        }
        #endif
        guard fixture.waitForExistence(timeout: 10) else {
            XCTFail("Duplicate fixture control is missing")
            return
        }
        activate(fixture)
        unlock(app)

        let entries = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "entry-"))
        guard entries.count == 2 else {
            XCTFail("Expected two entry buttons, found \(entries.count)")
            return
        }
        let first = entries.element(boundBy: 0).identifier
        let second = entries.element(boundBy: 1).identifier
        XCTAssertNotEqual(first, second)
        XCTAssertEqual(app.buttons[first].label, "Shared login")
        XCTAssertEqual(app.buttons[second].label, "Shared login")
        checkPasswordConcealment(app, first: first, second: second)
        let reveal = app.buttons["Reveal password"]
        let conceal = app.buttons["Conceal password"]
        let back = app.buttons["Back to entries"]
        let secondSecret = text("synthetic-second", in: app)
        let hidden = text("Hidden", in: app)

        activate(app.buttons["Lock vault"])
        XCTAssertTrue(app.descendants(matching: .any)["masterPassword"].firstMatch.exists)
        XCTAssertFalse(back.exists)
        XCTAssertFalse(conceal.exists)
        XCTAssertFalse(secondSecret.exists)
        XCTAssertFalse(text("second-user", in: app).exists)
        unlock(app)
        activate(app.buttons[second])
        XCTAssertTrue(hidden.exists)
        XCTAssertTrue(reveal.exists)
        XCTAssertFalse(secondSecret.exists)
    }

    func testTwoFactorCodeClearsOnSelectionAndLock() {
        let app = XCUIApplication()
        app.launchArguments = ["--totp-fixture"]
        app.launch()
        let fixture = app.buttons["Open code fixture"]
        #if os(macOS)
        if !fixture.waitForExistence(timeout: 3) {
            app.typeKey("n", modifierFlags: .command)
        }
        #endif
        guard fixture.waitForExistence(timeout: 10) else {
            XCTFail("Code fixture control is missing")
            return
        }
        activate(fixture)
        unlock(app)

        let configured = app.buttons["Authenticator"]
        let show = app.buttons["Show two-factor code"]
        let code = app.descendants(matching: .any)["oneTimeCode"].firstMatch
        activate(configured)
        XCTAssertFalse(code.exists)
        activate(show)
        if !code.exists, show.exists { activate(show) }
        XCTAssertTrue(code.exists)
        // iOS combines the LabeledContent title and code into one accessibility label.
        XCTAssertTrue([code.label, code.value as? String ?? ""].contains {
            $0.range(of: #"^(?:Two-factor code, )?[0-9]{8}$"#, options: .regularExpression) != nil
        }, "Expected an eight-digit two-factor code")

        activate(app.buttons["Back to entries"])
        XCTAssertFalse(code.exists)
        activate(app.buttons["Without authenticator"])
        activate(show)
        XCTAssertTrue(app.staticTexts["This entry has no two-factor code."].exists)
        XCTAssertFalse(code.exists)

        activate(app.buttons["Back to entries"])
        activate(configured)
        activate(show)
        if !code.exists, show.exists { activate(show) }
        XCTAssertTrue(code.exists)
        activate(app.buttons["Lock vault"])
        XCTAssertFalse(code.exists)
        unlock(app)
        activate(configured)
        XCTAssertFalse(code.exists)
        XCTAssertTrue(show.exists)
    }

    func testInactivityLocksAndConceals() {
        let app = XCUIApplication()
        app.launchArguments = ["--short-idle-timeout"]
        openSample(app)
        activate(app.buttons["Interop"])
        activate(app.buttons["Reveal password"])
        XCTAssertTrue(app.buttons["Conceal password"].exists)

        XCTAssertTrue(vaultPasswordField(in: app).waitForExistence(timeout: 15))
        XCTAssertFalse(app.buttons["Copy password"].exists)
        XCTAssertFalse(app.buttons["Conceal password"].exists)
        unlock(app)
        activate(app.buttons["Interop"])
        XCTAssertTrue(text("Hidden", in: app).exists)
    }

    #if os(macOS)
    func testClipboardExpiresOnlyOurCopy() {
        let app = XCUIApplication()
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }
        app.launchEnvironment["COMMONSAFE_TEST_PASTEBOARD"] = pasteboard.name.rawValue
        app.launchArguments = ["--duplicates-fixture", "--short-clipboard-expiry"]
        app.launch()
        let fixture = app.buttons["Open duplicate fixture"]
        if !fixture.waitForExistence(timeout: 3) {
            app.typeKey("n", modifierFlags: .command)
        }
        guard fixture.waitForExistence(timeout: 10) else {
            XCTFail("Duplicate fixture control is missing")
            return
        }
        activate(fixture)
        unlock(app)
        let entries = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "entry-"))
        activate(entries.element(boundBy: 1))
        let copy = app.buttons["Copy password"]
        // XCTest can report a clipped SwiftUI button as hittable on macOS.
        let details = app.scrollViews.firstMatch
        if !details.frame.contains(copy.frame) {
            details.scroll(byDeltaX: 0, deltaY: -details.frame.height)
        }
        activate(copy)
        let copied = text("Password copied.", in: app)
        guard copied.waitForExistence(timeout: 3) else {
            XCTFail(
                "Copy did not report success. App state: \(app.state). " +
                "Vault locked: \(vaultPasswordField(in: app).exists)."
            )
            return
        }
        XCTAssertTrue(text("Hidden", in: app).exists)
        XCTAssertFalse(text("synthetic-second", in: app).exists)
        guard pasteboard.string(forType: .string) == "synthetic-second" else {
            XCTFail("The selected entry's password was missing or incorrect on the private pasteboard.")
            return
        }

        checkPrivatePasteboardExpiry(pasteboard, copy: copy, app: app)
    }
    #else
    func testBackgroundLocksAndConceals() {
        let app = XCUIApplication()
        #if targetEnvironment(simulator)
        app.launchArguments = ["--private-test-pasteboard"]
        #endif
        openSample(app)
        activate(app.buttons["Interop"])
        activate(app.buttons["Copy password"])
        XCTAssertTrue(text("Password copied.", in: app).exists)
        XCTAssertTrue(text("Hidden", in: app).exists)
        activate(app.buttons["Reveal password"])
        XCTAssertTrue(app.buttons["Conceal password"].exists)

        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(vaultPasswordField(in: app).waitForExistence(timeout: 10))
        XCTAssertFalse(app.buttons["Copy password"].exists)
        XCTAssertFalse(app.buttons["Conceal password"].exists)
        unlock(app)
        activate(app.buttons["Interop"])
        XCTAssertTrue(text("Hidden", in: app).exists)
    }
    #endif
}

private extension VaultSmoke {
    #if os(iOS)
    func verifySampleManager(_ app: XCUIApplication, search: XCUIElement, password: XCUIElement) {
        XCTAssertFalse(app.buttons["Add entry to a copy"].exists)
        let vault = app.buttons["Active vault"]
        XCTAssertEqual(vault.value as? String, "interop.kdbx")
        activate(vault)
        let manage = app.buttons["Lock and manage vaults"]
        XCTAssertTrue(manage.waitForExistence(timeout: 5))
        XCTAssertFalse(search.exists)
        activate(manage)
        XCTAssertTrue(password.waitForExistence(timeout: 5))
        XCTAssertFalse(vault.exists)
        XCTAssertFalse(app.staticTexts["Vault unlocked"].exists)
    }
    #endif

    func checkSearchResults(_ app: XCUIApplication, search: XCUIElement, title: XCUIElement, group: XCUIElement) {
        XCTAssertTrue(search.exists)
        activate(search)
        search.typeText("tErO")
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        XCTAssertTrue(group.exists)
        search.typeText("xyz")
        XCTAssertTrue(app.staticTexts["No matching titles"].waitForExistence(timeout: 5))
        XCTAssertFalse(title.exists)
        XCTAssertFalse(group.exists)

        search.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: "tErOxyz".count))
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        XCTAssertTrue(group.exists)
        search.typeText("xyz")
        XCTAssertTrue(app.staticTexts["No matching titles"].waitForExistence(timeout: 5))
    }

    func checkPasswordConcealment(_ app: XCUIApplication, first: String, second: String) {
        let reveal = app.buttons["Reveal password"]
        let conceal = app.buttons["Conceal password"]
        let back = app.buttons["Back to entries"]
        let firstSecret = text("synthetic-first", in: app)
        let secondSecret = text("synthetic-second", in: app)
        let hidden = text("Hidden", in: app)

        activate(app.buttons[first])
        XCTAssertTrue(text("first-user", in: app).exists)
        XCTAssertTrue(text("https://first.example", in: app).exists)
        XCTAssertTrue(hidden.exists)
        XCTAssertFalse(firstSecret.exists)
        XCTAssertFalse(secondSecret.exists)
        activate(reveal)
        XCTAssertTrue(firstSecret.exists)
        XCTAssertFalse(secondSecret.exists)
        activate(conceal)
        XCTAssertTrue(hidden.exists)
        XCTAssertFalse(firstSecret.exists)
        XCTAssertTrue(reveal.exists)

        // Leave the first entry while its password is visible.
        activate(reveal)
        XCTAssertTrue(firstSecret.exists)
        activate(back)
        XCTAssertFalse(firstSecret.exists)
        activate(app.buttons[second])
        XCTAssertTrue(text("second-user", in: app).exists)
        XCTAssertTrue(text("https://second.example", in: app).exists)
        XCTAssertTrue(hidden.exists)
        XCTAssertFalse(firstSecret.exists)
        XCTAssertFalse(secondSecret.exists)
        activate(reveal)
        XCTAssertTrue(secondSecret.exists)
        XCTAssertFalse(firstSecret.exists)
    }

    #if os(macOS)
    func checkPrivatePasteboardExpiry(_ pasteboard: NSPasteboard, copy: XCUIElement, app: XCUIApplication) {
        let copyChangeCount = pasteboard.changeCount
        let expired = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            pasteboard.changeCount != copyChangeCount && pasteboard.string(forType: .string) == nil
        }, object: nil)
        guard XCTWaiter.wait(for: [expired], timeout: 12) == .completed else {
            XCTFail("The app's copy did not expire on the private pasteboard.")
            return
        }

        guard copy.exists else {
            XCTFail(
                "Copy became unavailable during expiry. App state: \(app.state). " +
                "Vault locked: \(vaultPasswordField(in: app).exists)."
            )
            return
        }
        activate(copy)
        guard pasteboard.string(forType: .string) == "synthetic-second" else {
            XCTFail("The second copy did not reach the private pasteboard.")
            return
        }
        // A newer write can contain the very same text.
        pasteboard.clearContents()
        XCTAssertTrue(pasteboard.setString("synthetic-second", forType: .string))
        let replacementLost = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            pasteboard.string(forType: .string) != "synthetic-second"
        }, object: nil)
        replacementLost.isInverted = true
        XCTAssertEqual(XCTWaiter.wait(for: [replacementLost], timeout: 10), .completed)
    }
    #endif

    func openSample(_ app: XCUIApplication) {
        app.launch()
        let sample = app.buttons["Open sample vault"]
        #if os(macOS)
        if !sample.waitForExistence(timeout: 3) {
            app.typeKey("n", modifierFlags: .command)
        }
        #endif
        XCTAssertTrue(sample.waitForExistence(timeout: 10))
        activate(sample)
        unlock(app)
    }

    func vaultPasswordField(in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any)["masterPassword"].firstMatch
    }

    func unlock(_ app: XCUIApplication) {
        let password = vaultPasswordField(in: app)
        activate(password)
        password.typeText("commonsafe-test")
        activate(app.buttons["Unlock vault"])
        XCTAssertTrue(app.staticTexts["Vault unlocked"].waitForExistence(timeout: 10))
        let entries = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "entry-"))
        XCTAssertTrue(entries.firstMatch.waitForExistence(timeout: 5))
    }

    func text(_ content: String, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any).matching(
            NSPredicate(format: "label ENDSWITH %@ OR value == %@", content, content)
        ).firstMatch
    }

    func activate(_ control: XCUIElement) {
        #if os(macOS)
        control.click()
        #else
        control.tap()
        #endif
    }
}
