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
        // Folder picker exposes Cancel as a native accessibility Other on iOS 26.
        let pickerCancel = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label == %@", "Cancel")).firstMatch
        XCTAssertTrue(pickerCancel.waitForExistence(timeout: 5))
        // In the remote native folder picker this accessibility Other has a visible frame
        // but no hittable point. Use its own center, not a screen coordinate.
        XCTAssertFalse(pickerCancel.frame.isEmpty)
        pickerCancel.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        XCTAssertTrue(create.waitForExistence(timeout: 5))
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
        try navigateCreationFolder(app)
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
        try navigateCreationFolder(app)
        let open = app.buttons["Open"].firstMatch
        XCTAssertTrue(open.waitForExistence(timeout: 5) && open.isHittable)
        open.tap()
    }

    private func navigateCreationFolder(_ app: XCUIApplication) throws {
        let destination = "CS82-creation-destination"
        let folder = app.cells.matching(NSPredicate(format: "identifier == %@ OR identifier == %@",
                                                   destination, destination + ", Folder")).firstMatch
        let title = app.staticTexts[destination].firstMatch
        if !folder.exists && title.exists { return }
        if !folder.waitForExistence(timeout: 3) {
            let browse = app.buttons["Browse"].firstMatch
            if browse.exists && browse.isHittable { browse.tap() }
            let local = app.descendants(matching: .any)
                .matching(NSPredicate(format: "label == %@ OR label == %@", "On My iPhone", "On My iPad"))
                .firstMatch
            if local.waitForExistence(timeout: 3), local.isHittable { local.tap() }
        }
        guard folder.waitForExistence(timeout: 10), folder.isHittable else {
            throw CocoaError(.fileReadNoSuchFile)
        }
        folder.tap()
        let entered = XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == false"), object: folder)
        XCTAssertEqual(XCTWaiter.wait(for: [entered], timeout: 5), .completed)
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
        try chooseDownloadedFixture(app, choose: register, filename: filename)
        try unlockAndLockCorpus(app)
        XCTAssertTrue(registered.waitForExistence(timeout: 5))
        app.terminate()
        app.launch()
        XCTAssertTrue(registered.waitForExistence(timeout: 10))
        XCTAssertFalse(app.descendants(matching: .any)["masterPassword"].firstMatch.exists)
        try chooseDownloadedFixture(app, choose: registered, filename: filename)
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

    private func chooseDownloadedFixture(_ app: XCUIApplication, choose: XCUIElement,
                                         filename: String) throws {
        guard choose.waitForExistence(timeout: 5), choose.isHittable else { throw CocoaError(.fileReadUnknown) }
        choose.tap()
        let stem = (filename as NSString).deletingPathExtension
        let predicate = NSPredicate(format: "label == %@ OR label BEGINSWITH %@", filename, stem)
        let file = app.descendants(matching: .any).matching(predicate).firstMatch
        if !file.waitForExistence(timeout: 5) {
            let browse = app.buttons["Browse"].firstMatch
            if browse.exists && browse.isHittable { browse.tap() }
            let localPredicate = NSPredicate(format: "label == %@ OR label == %@", "On My iPhone", "On My iPad")
            let local = app.descendants(matching: .any).matching(localPredicate).firstMatch
            if local.waitForExistence(timeout: 3), local.isHittable { local.tap() }
            if !file.waitForExistence(timeout: 5) {
                let downloads = app.descendants(matching: .any)["Downloads"].firstMatch
                if downloads.waitForExistence(timeout: 5), downloads.isHittable { downloads.tap() }
            }
        }
        guard file.waitForExistence(timeout: 10), file.isHittable else { throw CocoaError(.fileReadNoSuchFile) }
        file.tap()
        XCTAssertTrue(app.staticTexts[filename].waitForExistence(timeout: 10))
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
