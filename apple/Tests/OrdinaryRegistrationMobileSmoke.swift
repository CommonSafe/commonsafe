#if os(iOS)
import XCTest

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
        // Wait for the remote folder picker itself, rather than its early host overlay.
        let open = app.buttons["Open"].firstMatch
        XCTAssertTrue(open.waitForExistence(timeout: 10))
        let cancelLabel = NSPredicate(format: "label == %@", "Cancel")
        let nativeButtons = app.buttons.matching(cancelLabel)
        let allCancel = app.descendants(matching: .any).matching(cancelLabel)
        XCTAssertTrue(allCancel.firstMatch.waitForExistence(timeout: 5))
        // The iPad picker has a host accessibility placeholder and a separate actual remote button.
        // Prefer the hittable real button; iPhone may expose an ordinary native Other instead.
        if let pickerCancel = nativeButtons.allElementsBoundByIndex.first(where: { $0.isHittable }) ??
            allCancel.allElementsBoundByIndex.first(where: { $0.isHittable }) {
            pickerCancel.tap()
        } else {
            // The compact iPhone sheet can expose only a non-hittable host placeholder.
            // Dismiss the real sheet using its standard swipe-down gesture.
            let header = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.09))
            let lower = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.75))
            header.press(forDuration: 0.1, thenDragTo: lower)
        }
        XCTAssertTrue(create.waitForExistence(timeout: 10))
        XCTAssertFalse(app.secureTextFields["newVaultPassword"].exists)
    }

    func testOrdinaryCreateNewLocalFile() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        let label = "CS82-created-native-v1"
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
        XCTAssertTrue(app.staticTexts[filename].waitForExistence(timeout: 10))
        let password = app.secureTextFields["masterPassword"]
        XCTAssertTrue(password.waitForExistence(timeout: 5))
        password.tap()
        password.typeText(publicCorpusKey)
        app.buttons["Unlock vault"].tap()
        let lock = app.buttons["Lock vault"]
        XCTAssertTrue(lock.waitForExistence(timeout: 10))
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
    }

    private func fillCreationForm(_ app: XCUIApplication, label: String) throws {
        let name = app.textFields["newVaultName"]
        let password = app.secureTextFields["newVaultPassword"]
        let confirmation = app.secureTextFields["newVaultConfirmation"]
        XCTAssertTrue(name.waitForExistence(timeout: 10))
        name.tap()
        name.typeText(label)
        password.tap()
        password.typeText(publicCorpusKey)
        confirmation.tap()
        confirmation.typeText(String(publicCorpusKey.dropLast()))
        let submit = app.buttons["Create vault"]
        XCTAssertFalse(submit.isEnabled)
        confirmation.typeText(String(publicCorpusKey.suffix(1)) + "\n")
        XCTAssertTrue(submit.waitForExistence(timeout: 5) && submit.isEnabled)
        submit.tap()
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
        let cancel = app.navigationBars.buttons["Cancel"].firstMatch
        let pickerCancel = cancel.waitForExistence(timeout: 5) ? cancel : app.buttons["Cancel"].firstMatch
        guard pickerCancel.waitForExistence(timeout: 5), pickerCancel.isHittable else {
            throw CocoaError(.featureUnsupported)
        }
        pickerCancel.tap()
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
