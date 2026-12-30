#if os(iOS) && DEBUG && COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY
import XCTest

final class CreatedVaultMobileSmoke: XCTestCase {
    @MainActor
    func testPrivateLibraryRestartsAndLocksOnBackground() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        let label = "Synthetic \(UUID().uuidString.prefix(8))"
        let passwordText = "Sandbox-only 42!"
        app.launch()
        press(app.buttons["Open test vault library"], in: app)

        enter(passwordText, in: app.secureTextFields["createdVaultPassword"], app: app)
        enter(label, in: app.textFields["createdVaultName"], app: app)
        enter(passwordText, in: app.secureTextFields["createdVaultConfirmation"], app: app)
        press(app.buttons["Create empty vault"], in: app)
        enter("Retain after restart", in: app.textFields["createdVaultNewTitle"], app: app)
        press(app.buttons["Add entry"], in: app)
        enter("Remove after restart", in: app.textFields["createdVaultNewTitle"], app: app)
        press(app.buttons["Add entry"], in: app)
        save(in: app)

        app.terminate()
        app.launch()
        open(label, passwordText: passwordText, in: app)
        press(app.buttons["Remove after restart"], in: app)
        press(app.buttons["Move to Recycle Bin…"], in: app)
        press(app.buttons["Move to Recycle Bin"].firstMatch, in: app)
        save(in: app)
        XCTAssertTrue(app.buttons["Retain after restart"].exists)
        XCTAssertFalse(app.buttons["Remove after restart"].exists)

        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(app.secureTextFields["createdVaultPassword"].waitForExistence(timeout: 8))
        XCTAssertFalse(app.buttons["Retain after restart"].exists)

        app.terminate()
        app.launch()
        open(label, passwordText: passwordText, in: app)
        XCTAssertTrue(app.buttons["Retain after restart"].waitForExistence(timeout: 8))
        XCTAssertFalse(app.buttons["Remove after restart"].exists)
    }

    @MainActor
    func testOrdinaryNotesSurviveTwoRestarts() {
        continueAfterFailure = false
        let app = XCUIApplication()
        let label = "Notes only \(UUID().uuidString.prefix(8))"
        let password = "Sandbox-only 42!"
        let original = "Fictional first note\nSecond line"
        let revised = "Fictional revised note\nAnother line"

        app.launch()
        press(app.buttons["Open test vault library"], in: app)
        enter(password, in: app.secureTextFields["createdVaultPassword"], app: app)
        enter(label, in: app.textFields["createdVaultName"], app: app)
        enter(password, in: app.secureTextFields["createdVaultConfirmation"], app: app)
        press(app.buttons["Create empty vault"], in: app)
        for title in ["Fictional notes entry", "Untouched fictional entry"] {
            enter(title, in: app.textFields["createdVaultNewTitle"], app: app)
            press(app.buttons["Add entry"], in: app)
        }
        press(app.buttons["Fictional notes entry"], in: app)
        applyNotes(original, in: app)
        save(in: app)

        app.terminate()
        app.launch()
        open(label, passwordText: password, in: app)
        press(app.buttons["Fictional notes entry"], in: app)
        assertNotes(original, in: app)
        applyNotes(revised, in: app)
        save(in: app)

        app.terminate()
        app.launch()
        open(label, passwordText: password, in: app)
        press(app.buttons["Fictional notes entry"], in: app)
        assertNotes(revised, in: app)
        press(app.buttons["Untouched fictional entry"], in: app)
        XCTAssertFalse(app.staticTexts["createdVaultNotesValue"].exists)
    }

    @MainActor
    private func applyNotes(_ text: String, in app: XCUIApplication) {
        chooseField("Notes", in: app)
        enter(text, in: app.descendants(matching: .any)["createdVaultNotesInput"].firstMatch, app: app)
        press(app.buttons["Apply edit"], in: app)
        assertNotes(text, in: app)
    }

    @MainActor
    func testDirtyBackPreservesOrdinaryPendingAndAppliedNotes() {
        continueAfterFailure = false
        let app = XCUIApplication()
        let label = "Dirty notes \(UUID().uuidString.prefix(8))"
        let password = "Sandbox-only 42!"
        let notes = "Fictional pending note"

        app.launch()
        press(app.buttons["Open test vault library"], in: app)
        enter(password, in: app.secureTextFields["createdVaultPassword"], app: app)
        enter(label, in: app.textFields["createdVaultName"], app: app)
        enter(password, in: app.secureTextFields["createdVaultConfirmation"], app: app)
        press(app.buttons["Create empty vault"], in: app)
        enter("Fictional notes entry", in: app.textFields["createdVaultNewTitle"], app: app)
        press(app.buttons["Add entry"], in: app)
        save(in: app)

        press(app.buttons["Fictional notes entry"], in: app)
        chooseField("Notes", in: app)
        let input = app.descendants(matching: .any)["createdVaultNotesInput"].firstMatch
        enter(notes, in: input, app: app)
        press(app.buttons["Back to vault chooser"], in: app)
        XCTAssertTrue(app.staticTexts["Apply or clear your pending inputs before returning to the vault chooser."]
            .waitForExistence(timeout: 8))
        XCTAssertEqual(input.value as? String, notes)
        press(app.buttons["Apply edit"], in: app)
        assertNotes(notes, in: app)

        press(app.buttons["Back to vault chooser"], in: app)
        XCTAssertTrue(app.staticTexts["Save an encrypted copy before returning to the vault chooser."]
            .waitForExistence(timeout: 8))
        assertNotes(notes, in: app)
        save(in: app)
        press(app.buttons["Back to vault chooser"], in: app)
        XCTAssertTrue(app.buttons["Open test vault library"].waitForExistence(timeout: 8))

        open(label, passwordText: password, in: app)
        press(app.buttons["Fictional notes entry"], in: app)
        assertNotes(notes, in: app)
    }

    @MainActor
    func testNotesAndTwoFactorAfterRestart() {
        continueAfterFailure = false
        let app = XCUIApplication()
        let label = "Notes TOTP \(UUID().uuidString.prefix(8))"
        let password = "Sandbox-only 42!"
        let notes = "First test line\nSecond test line"
        let setup = "otpauth://totp/Synthetic?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&period=12"

        app.launch()
        press(app.buttons["Open test vault library"], in: app)
        enter(password, in: app.secureTextFields["createdVaultPassword"], app: app)
        enter(label, in: app.textFields["createdVaultName"], app: app)
        enter(password, in: app.secureTextFields["createdVaultConfirmation"], app: app)
        press(app.buttons["Create empty vault"], in: app)
        for title in ["First test entry", "Other test entry"] {
            enter(title, in: app.textFields["createdVaultNewTitle"], app: app)
            press(app.buttons["Add entry"], in: app)
        }
        press(app.buttons["First test entry"], in: app)
        chooseField("Notes", in: app)
        enter(notes, in: app.descendants(matching: .any)["createdVaultNotesInput"].firstMatch, app: app)
        press(app.buttons["Apply edit"], in: app)
        assertNotes(notes, in: app)
        chooseField("Two-factor setup URI", in: app)
        enter(setup, in: app.secureTextFields["createdVaultOTPInput"], app: app)
        press(app.buttons["Apply edit"], in: app)
        save(in: app)

        app.terminate()
        app.launch()
        open(label, passwordText: password, in: app)
        press(app.buttons["First test entry"], in: app)
        assertNotes(notes, in: app)
        chooseField("Two-factor setup URI", in: app)
        enter("otpauth://totp/Synthetic?secret=MZ", in: app.secureTextFields["createdVaultOTPInput"], app: app)
        press(app.buttons["Apply edit"], in: app)
        XCTAssertTrue(app.staticTexts["Use a valid otpauth TOTP setup URI."].waitForExistence(timeout: 8))
        let code = app.staticTexts["createdVaultCode"]
        showCode(in: app)
        XCTAssertTrue(code.waitForNonExistence(timeout: 15))

        checkCodeRevocationAndRemoval(in: app, code: code, password: password)

        app.terminate()
        app.launch()
        open(label, passwordText: password, in: app)
        press(app.buttons["First test entry"], in: app)
        assertNotes(notes, in: app)
        press(app.buttons["Show two-factor code"], in: app)
        XCTAssertTrue(app.staticTexts["This entry has no two-factor setup."].waitForExistence(timeout: 8))
        XCTAssertFalse(code.exists)
    }

    @MainActor
    private func checkCodeRevocationAndRemoval(in app: XCUIApplication, code: XCUIElement, password: String) {
        showCode(in: app)
        press(app.buttons["Other test entry"], in: app)
        XCTAssertFalse(code.exists)
        press(app.buttons["First test entry"], in: app)
        showCode(in: app)
        press(app.buttons["Lock and discard unsaved edits"], in: app)
        XCTAssertFalse(code.exists)
        enter(password, in: app.secureTextFields["createdVaultPassword"], app: app)
        press(app.buttons["Open selected vault for editing"], in: app)
        press(app.buttons["First test entry"], in: app)
        showCode(in: app)
        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(app.secureTextFields["createdVaultPassword"].waitForExistence(timeout: 8))
        XCTAssertFalse(code.exists)
        enter(password, in: app.secureTextFields["createdVaultPassword"], app: app)
        press(app.buttons["Open selected vault for editing"], in: app)
        press(app.buttons["First test entry"], in: app)
        chooseField("Two-factor setup URI", in: app)
        press(app.buttons["Remove two-factor setup"], in: app)
        save(in: app)
    }

    @MainActor
    private func chooseField(_ field: String, in app: XCUIApplication) {
        let picker = app.buttons["createdVaultField"]
        press(picker, in: app)
        let option = field == "Notes" ? 5 : 6
        press(app.buttons["createdVaultField-\(option)"], in: app)
        let chosen = NSPredicate(format: "value == %@", field)
        XCTAssertTrue(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: chosen, object: picker)],
                                      timeout: 5) == .completed)
    }

    @MainActor
    private func assertNotes(_ notes: String, in app: XCUIApplication) {
        let value = app.staticTexts["createdVaultNotesValue"]
        XCTAssertTrue(value.waitForExistence(timeout: 8))
        let label = value.label
        let prefix = "Notes, "
        let reportedNotes = label.hasPrefix(prefix) ? String(label.dropFirst(prefix.count)) : label
        XCTAssertEqual(reportedNotes.split(whereSeparator: \.isWhitespace),
                       notes.split(whereSeparator: \.isWhitespace))
    }

    @MainActor
    private func showCode(in app: XCUIApplication) {
        let code = app.staticTexts["createdVaultCode"]
        let show = app.buttons["Show two-factor code"]
        // An initial tap can land immediately before the real wall-clock boundary.
        for _ in 0..<2 {
            if show.exists { press(show, in: app) }
            if code.waitForExistence(timeout: 3) { return }
        }
        XCTFail("The selected test entry did not display a code")
    }

    @MainActor
    private func open(_ label: String, passwordText: String, in app: XCUIApplication) {
        press(app.buttons["Open test vault library"], in: app)
        press(app.buttons["createdVaultPicker"], in: app)
        press(app.buttons[label], in: app)
        enter(passwordText, in: app.secureTextFields["createdVaultPassword"], app: app)
        press(app.buttons["Open selected vault for editing"], in: app)
    }

    @MainActor
    private func save(in app: XCUIApplication) {
        press(app.buttons["Save encrypted copy"], in: app)
        XCTAssertTrue(app.staticTexts["Saved an encrypted copy. Previous copies are available in the same folder."]
            .waitForExistence(timeout: 12))
    }

    @MainActor
    private func enter(_ text: String, in field: XCUIElement, app: XCUIApplication) {
        press(field, in: app)
        field.typeText(text)
        if app.keyboards.firstMatch.exists {
            app.swipeUp(velocity: .slow)
        }
    }

    @MainActor
    private func press(_ element: XCUIElement, in app: XCUIApplication) {
        if !element.exists { XCTAssertTrue(element.waitForExistence(timeout: 8)) }
        for _ in 0..<2 where !element.isHittable { app.swipeUp() }
        for _ in 0..<3 where !element.isHittable { app.swipeDown() }
        XCTAssertTrue(element.isHittable)
        element.tap()
    }
}
#endif
