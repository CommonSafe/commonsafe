#if os(iOS)
import XCTest
import UIKit

final class OrdinaryRegistrationMobileSmoke: XCTestCase {
    private let publicCorpusKey = "commonsafe-corpus"
    private let filename = "CS82-ordinary-corpus-20270101-native.kdbx"

    func testOrdinaryCreateCancelDoesNotCollectPasswordBeforeFolder() throws {
        let app = XCUIApplication()
        continueAfterFailure = false
        app.launch()
        defer { app.terminate() }
        let create = app.buttons["Create new vault…"]
        XCTAssertTrue(create.waitForExistence(timeout: 5))
        create.tap()
        XCTAssertFalse(app.secureTextFields["newVaultPassword"].exists)
        let folderButton = app.buttons["Choose local folder…"]
        XCTAssertTrue(folderButton.waitForExistence(timeout: 5))
        folderButton.tap()
        // Navigate into the dedicated folder, but do not accept it. The remote
        // picker may open in a different state after a prior edit test.
        try OrdinaryMobilePicker.navigateFolder(app)
        try OrdinaryMobilePicker.cancel(app)
        XCTAssertTrue(create.waitForExistence(timeout: 10))
        XCTAssertFalse(app.secureTextFields["newVaultPassword"].exists)
    }

    func testOrdinaryCreateNewLocalFile() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        let label = "CS82-created-" + String(UUID().uuidString.prefix(8))
        try chooseCreationFolder(app)
        try fillCreationForm(app, label: label)
        let success = app.staticTexts["New local vault created. Choose its file by name to unlock."]
        XCTAssertTrue(success.waitForExistence(timeout: 15))
        app.buttons["Back to vault chooser"].tap()
        let predicate = NSPredicate(format: "label BEGINSWITH %@", "Choose file for " + label)
        let saved = app.buttons.matching(predicate).firstMatch
        XCTAssertTrue(saved.waitForExistence(timeout: 5))
        try chooseCreationFolder(app)
        try fillCreationForm(app, label: label)
        XCTAssertTrue(app.staticTexts["A vault with that filename already exists. It was not changed."]
            .waitForExistence(timeout: 15))
        app.buttons["Back to vault chooser"].tap()
        app.terminate()
        app.launch()
        XCTAssertTrue(saved.waitForExistence(timeout: 10))
        saved.tap()
        try OrdinaryMobilePicker.navigateFolder(app)
        let filename = label + ".kdbx"
        let fixture = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label BEGINSWITH %@", filename)).firstMatch
        XCTAssertTrue(fixture.waitForExistence(timeout: 10) && fixture.isHittable)
        fixture.tap()
        try OrdinaryMobilePicker.finishFileSelection(app, filename: filename)
        let password = app.secureTextFields["masterPassword"]
        XCTAssertTrue(password.waitForExistence(timeout: 5))
        try enterCreationKey(password, in: app)
        app.buttons["Unlock vault"].tap()
        let lock = app.buttons["Lock vault"]
        let unlocked = lock.waitForExistence(timeout: 15)
        let rejected = app.staticTexts["Could not unlock this vault."].exists
        XCTAssertTrue(unlocked, "Created vault reopen did not unlock. Authentication rejected: \(rejected).")
        XCTAssertFalse(app.buttons["Edit"].exists)
        lock.tap()
        let forget = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Forget " + label)).firstMatch
        XCTAssertTrue(forget.waitForExistence(timeout: 5))
        forget.tap()
        XCTAssertFalse(saved.exists)
    }

    private func chooseCreationFolder(_ app: XCUIApplication) throws {
        let create = app.buttons["Create new vault…"]
        XCTAssertTrue(create.waitForExistence(timeout: 5))
        create.tap()
        let folderButton = app.buttons["Choose local folder…"]
        XCTAssertTrue(folderButton.waitForExistence(timeout: 5))
        XCTAssertFalse(app.secureTextFields["newVaultPassword"].exists)
        folderButton.tap()
        try OrdinaryMobilePicker.navigateFolder(app)
        let open = app.buttons["Open"].firstMatch
        XCTAssertTrue(open.waitForExistence(timeout: 5) && open.isHittable)
        open.tap()
        XCTAssertTrue(app.staticTexts["Folder: CS82-creation-destination"].waitForExistence(timeout: 10),
                      "The native picker must select the requested creation folder, not its parent.")
    }

    private func fillCreationForm(_ app: XCUIApplication, label: String) throws {
        let name = app.textFields["newVaultName"]
        let password = app.secureTextFields["newVaultPassword"]
        let confirmation = app.secureTextFields["newVaultConfirmation"]
        XCTAssertTrue(name.waitForExistence(timeout: 10))
        name.tap()
        name.typeText(label + "\n")
        XCTAssertEqual(name.value as? String, label)
        try enterCreationKey(password, in: app)
        try enterCreationKey(confirmation, in: app)
        let submit = app.buttons["Create vault"]
        XCTAssertTrue(submit.waitForExistence(timeout: 15))
        let ready = XCTNSPredicateExpectation(predicate: NSPredicate(format: "enabled == true"), object: submit)
        let outcome = XCTWaiter.wait(for: [ready], timeout: 10)
        let mismatch = app.descendants(matching: .any)["creationPasswordMismatch"].firstMatch.exists
        XCTAssertEqual(outcome, .completed,
                       "Creation validation did not enable the button. Mismatch visible: \(mismatch).")
        if !submit.isHittable { app.swipeUp() }
        XCTAssertTrue(submit.isHittable)
        submit.tap()
    }

    private func enterCreationKey(_ field: XCUIElement, in app: XCUIApplication) throws {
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
            try pastePublicCorpusKey(field, in: app)
        } else {
            field.typeText(publicCorpusKey)
        }
    }

    private func pastePublicCorpusKey(_ field: XCUIElement, in app: XCUIApplication) throws {
        // This method is used only on a named disposable hosted simulator,
        // with a public fictional fixture key. No app input hook or permission change.
        let pasteboard = UIPasteboard.general
        pasteboard.string = publicCorpusKey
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

    func testOrdinaryCreationRejectsMismatchedConfirmation() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        let label = "CS82-rejected-" + String(UUID().uuidString.prefix(8))
        try chooseCreationFolder(app)
        let name = app.textFields["newVaultName"]
        XCTAssertTrue(name.waitForExistence(timeout: 10))
        name.tap()
        name.typeText(label)
        XCTAssertEqual(name.value as? String, label)
        let password = app.secureTextFields["newVaultPassword"]
        try enterCreationKey(password, in: app)
        let confirmation = app.secureTextFields["newVaultConfirmation"]
        confirmation.tap()
        // One distinct character is sufficient. The hosted runtime masks secure values
        // differently from the local simulator, so judge the actual validation state.
        confirmation.typeText("x\n")
        XCTAssertTrue(app.descendants(matching: .any)["creationPasswordMismatch"].firstMatch
            .waitForExistence(timeout: 15))
        let submit = app.buttons["Create vault"]
        XCTAssertTrue(submit.waitForExistence(timeout: 10))
        let disabled = XCTNSPredicateExpectation(predicate: NSPredicate(format: "enabled == false"), object: submit)
        XCTAssertEqual(XCTWaiter.wait(for: [disabled], timeout: 5), .completed)
        app.buttons["Cancel"].tap()
        XCTAssertTrue(app.buttons["Create new vault…"].waitForExistence(timeout: 10))
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Choose file for " + label))
            .firstMatch.exists)
    }

    func testOrdinaryRegistrationCancelReselectAndForget() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        let label = "CS82-ordinary-" + UUID().uuidString.prefix(12)
        let name = app.textFields["vaultDisplayName"]
        let register = app.buttons["Add existing vault…"]
        try prepareName(name, register: register, label: String(label))
        register.tap()
        try OrdinaryMobilePicker.cancel(app)
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        let predicate = NSPredicate(format: "label BEGINSWITH %@", "Choose file for " + label)
        let registered = app.buttons.matching(predicate).firstMatch
        XCTAssertFalse(registered.exists)
        try prepareName(name, register: register, label: String(label))
        try OrdinaryMobilePicker.chooseFile(app, choose: register, filename: filename)
        try unlockAndLockCorpus(app)
        XCTAssertTrue(registered.waitForExistence(timeout: 5))
        app.terminate()
        app.launch()
        XCTAssertTrue(registered.waitForExistence(timeout: 10))
        XCTAssertFalse(app.descendants(matching: .any)["masterPassword"].firstMatch.exists)
        try OrdinaryMobilePicker.chooseFile(app, choose: registered, filename: filename)
        try unlockAndLockCorpus(app)
        let forget = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Forget " + label)).firstMatch
        XCTAssertTrue(forget.waitForExistence(timeout: 5))
        forget.tap()
        XCTAssertFalse(registered.exists)
    }

    private func prepareName(_ name: XCUIElement, register: XCUIElement, label: String) throws {
        guard name.waitForExistence(timeout: 10), name.isHittable else { throw CocoaError(.featureUnsupported) }
        name.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5)).tap()
        name.typeText(label + "\n")
        XCTAssertEqual(name.value as? String, label)
        XCTAssertTrue(register.isEnabled && register.isHittable)
    }

    private func unlockAndLockCorpus(_ app: XCUIApplication) throws {
        let password = app.descendants(matching: .any)["masterPassword"].firstMatch
        guard password.waitForExistence(timeout: 10) else { throw CocoaError(.fileReadUnknown) }
        XCTAssertFalse(app.staticTexts["Sample password: commonsafe-test"].exists)
        password.tap()
        password.typeText(publicCorpusKey)
        app.buttons["Unlock vault"].tap()
        XCTAssertTrue(app.buttons["entry-00000000-0000-0000-0000-00000000000B"].waitForExistence(timeout: 10))
        app.buttons["Lock vault"].tap()
        XCTAssertTrue(app.textFields["vaultDisplayName"].waitForExistence(timeout: 5))
        XCTAssertFalse(password.exists)
    }
}
#endif
