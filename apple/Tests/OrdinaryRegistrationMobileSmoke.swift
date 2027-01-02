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
        let filename = label + ".kdbx"
        try OrdinaryMobilePicker.selectFileFromFolder(app, filename: filename, destination: "CS82-creation-destination")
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

    func testNewOrdinaryVaultAcceptsFirstEntryInSeparateCopy() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        let original = "CS83-empty-" + String(UUID().uuidString.prefix(8))
        let copy = "CS83-populated-" + String(UUID().uuidString.prefix(8))
        try chooseCreationFolder(app)
        try fillCreationForm(app, label: original)
        XCTAssertTrue(app.staticTexts["New local vault created. Choose its file by name to unlock."]
            .waitForExistence(timeout: 15))
        app.buttons["Back to vault chooser"].tap()
        try openCreatedVault(app, label: original)
        XCTAssertTrue(app.staticTexts["No entries"].waitForExistence(timeout: 10))
        try beginAddFolder(app)
        fillOrdinaryAdd(app, title: "First fictional entry", name: copy)
        let notice = "Separate copy saved. The original vault was not changed. Open the new copy by its name."
        XCTAssertTrue(app.staticTexts[notice].waitForExistence(timeout: 15))
        app.buttons["Back to read-only vault"].tap()
        XCTAssertTrue(app.staticTexts["No entries"].waitForExistence(timeout: 5))
        app.buttons["Lock vault"].tap()
        try openCreatedVault(app, label: copy)
        let added = app.staticTexts["First fictional entry"]
        XCTAssertTrue(added.waitForExistence(timeout: 10))
        added.tap()
        for value in ["fictional-user", "https://example.invalid"] {
            let predicate = NSPredicate(format: "label CONTAINS %@ OR value CONTAINS %@", value, value)
            XCTAssertTrue(app.descendants(matching: .any).matching(predicate).firstMatch.waitForExistence(timeout: 5))
        }
        app.buttons["Lock vault"].tap()
        try openCreatedVault(app, label: original)
        XCTAssertTrue(app.staticTexts["No entries"].waitForExistence(timeout: 10))
        app.buttons["Lock vault"].tap()
        for label in [original, copy] {
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Forget " + label)).firstMatch.tap()
        }
    }

    func testExistingOrdinaryVaultAddsEntryWithoutLosingExistingEntries() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        let copy = "CS83-extended-" + String(UUID().uuidString.prefix(8))
        let title = "New fictional corpus entry"
        try openCorpusForAdd(app)
        try beginAddFolder(app)
        fillOrdinaryAdd(app, title: title, name: copy)
        let notice = "Separate copy saved. The original vault was not changed. Open the new copy by its name."
        XCTAssertTrue(app.staticTexts[notice].waitForExistence(timeout: 15))
        app.buttons["Back to read-only vault"].tap()
        XCTAssertTrue(app.buttons["entry-00000000-0000-0000-0000-00000000000B"].waitForExistence(timeout: 10))
        app.buttons["Lock vault"].tap()
        try openCreatedVault(app, label: copy)
        for id in ["00000000-0000-0000-0000-00000000000B", "00000000-0000-0000-0000-00000000000C"] {
            XCTAssertTrue(app.buttons["entry-\(id)"].waitForExistence(timeout: 10))
        }
        let search = app.textFields["titleSearch"]
        search.tap()
        search.typeText(title)
        let added = app.staticTexts[title]
        XCTAssertTrue(added.waitForExistence(timeout: 10))
        added.tap()
        for value in ["fictional-user", "https://example.invalid"] {
            let predicate = NSPredicate(format: "label CONTAINS %@ OR value CONTAINS %@", value, value)
            XCTAssertTrue(app.descendants(matching: .any).matching(predicate).firstMatch.waitForExistence(timeout: 5))
        }
        app.buttons["Lock vault"].tap()
        let forget = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Forget " + copy)).firstMatch
        XCTAssertTrue(forget.waitForExistence(timeout: 5))
        forget.tap()
    }

    private func fillOrdinaryAdd(_ app: XCUIApplication, title titleText: String, name copy: String) {
        let title = app.textFields["addEntryTitle"]
        title.tap()
        title.typeText(titleText)
        let details = [("addEntryUsername", "fictional-user"), ("addEntryURL", "https://example.invalid")]
        for (identifier, value) in details {
            app.textFields[identifier].tap()
            app.textFields[identifier].typeText(value)
        }
        let entryPassword = app.secureTextFields["addEntryPassword"]
        entryPassword.tap()
        entryPassword.typeText(UUID().uuidString)
        let name = app.textFields["addEntryName"]
        name.tap()
        name.typeText(copy)
        let password = app.secureTextFields["addEntryMaster"]
        password.tap()
        password.typeText(publicCorpusKey + "\n")
        let save = app.buttons["Save separate copy"]
        XCTAssertTrue(save.waitForExistence(timeout: 5) && save.isEnabled)
        save.tap()
    }

    func testOrdinaryAddRejectsWrongKeyAndClearsCancelledOrLockedDraft() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        let refused = "CS83-rejected-" + String(UUID().uuidString.prefix(8))
        try openCorpusForAdd(app)
        try beginAddFolder(app)
        fillRejectedAdd(app, name: refused, key: UUID().uuidString)
        app.buttons["Cancel"].tap()
        XCTAssertTrue(app.buttons["Add entry to a copy"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.textFields["addEntryTitle"].exists)
        try beginAddFolder(app)
        fillRejectedAdd(app, name: refused, key: UUID().uuidString)
        app.buttons["Lock vault"].tap()
        XCTAssertFalse(app.textFields["addEntryTitle"].exists)
        XCTAssertFalse(app.secureTextFields["addEntryPassword"].exists)
        XCTAssertFalse(app.secureTextFields["addEntryMaster"].exists)
        try openCorpusForAdd(app)
        try beginAddFolder(app)
        fillRejectedAdd(app, name: refused, key: UUID().uuidString)
        let save = app.buttons["Save separate copy"]
        XCTAssertTrue(save.waitForExistence(timeout: 5) && save.isEnabled)
        save.tap()
        let rejected = "Could not verify and save a separate copy. Check the password and supported vault format."
        XCTAssertTrue(app.staticTexts[rejected].waitForExistence(timeout: 15))
        app.buttons["Back to read-only vault"].tap()
        XCTAssertTrue(app.buttons["entry-00000000-0000-0000-0000-00000000000B"].waitForExistence(timeout: 10))
        app.buttons["Lock vault"].tap()
        let saved = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Choose file for " + refused))
        XCTAssertFalse(saved.firstMatch.exists)
    }

    private func beginAddFolder(_ app: XCUIApplication) throws {
        let add = app.buttons["Add entry to a copy"]
        XCTAssertTrue(add.waitForExistence(timeout: 10))
        add.tap()
        XCTAssertFalse(app.textFields["addEntryTitle"].exists)
        app.buttons["Choose copy folder…"].tap()
        try OrdinaryMobilePicker.navigateFolder(app)
        let open = app.buttons["Open"].firstMatch
        XCTAssertTrue(open.waitForExistence(timeout: 10) && open.isHittable)
        open.tap()
        XCTAssertTrue(app.staticTexts["Copy folder: CS82-creation-destination"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.textFields["addEntryTitle"].waitForExistence(timeout: 10))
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

    private func fillRejectedAdd(_ app: XCUIApplication, name: String, key: String) {
        let title = app.textFields["addEntryTitle"]
        title.tap()
        title.typeText("Discarded fictional entry")
        let entryPassword = app.secureTextFields["addEntryPassword"]
        entryPassword.tap()
        entryPassword.typeText(UUID().uuidString)
        let copy = app.textFields["addEntryName"]
        copy.tap()
        copy.typeText(name)
        let password = app.secureTextFields["addEntryMaster"]
        password.tap()
        password.typeText(key + "\n")
    }

    private func openCreatedVault(_ app: XCUIApplication, label: String) throws {
        let saved = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Choose file for " + label))
            .firstMatch
        XCTAssertTrue(saved.waitForExistence(timeout: 10))
        saved.tap()
        try OrdinaryMobilePicker.selectFileFromFolder(app, filename: label + ".kdbx",
                                                       destination: "CS82-creation-destination")
        let password = app.secureTextFields["masterPassword"]
        XCTAssertTrue(password.waitForExistence(timeout: 10))
        password.tap()
        password.typeText(publicCorpusKey)
        app.buttons["Unlock vault"].tap()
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
