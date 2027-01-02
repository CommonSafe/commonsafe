#if os(macOS)
import XCTest

final class OrdinaryRegistrationSmoke: XCTestCase {
    // Documented public key for the fixed ordinary compatibility corpus.
    private let publicCorpusKey = "commonsafe-corpus"
    func testNamedRegistrationRequiresExplicitReselectionAfterRelaunch() throws {
        continueAfterFailure = false
        let original = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "4.1-aes-argon2id", withExtension: "kdbx"))
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: directory) }
        let fixture = directory.appendingPathComponent(original.lastPathComponent)
        try FileManager.default.copyItem(at: original, to: fixture)
        let before = try Data(contentsOf: fixture)
        let label = "CS82-fictional-" + UUID().uuidString.prefix(12)
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        let name = app.textFields["vaultDisplayName"]
        if !name.waitForExistence(timeout: 3) { app.typeKey("n", modifierFlags: .command) }
        let register = app.buttons["Add existing vault…"]
        try prepareName(name, register: register, label: String(label))
        try cancelSelection(app, choose: register)
        XCTAssertFalse(registrationButton(app, label: String(label)).exists)
        try prepareName(name, register: register, label: String(label))
        try selectFixture(app, choose: register, fixture: fixture)
        try unlockSelectedFixture(app)
        XCTAssertTrue(registrationButton(app, label: String(label)).waitForExistence(timeout: 5))
        app.terminate()
        app.launch()
        let saved = registrationButton(app, label: String(label))
        if !saved.waitForExistence(timeout: 3) { app.typeKey("n", modifierFlags: .command) }
        XCTAssertTrue(saved.waitForExistence(timeout: 10))
        XCTAssertFalse(app.descendants(matching: .any)["masterPassword"].firstMatch.exists)
        try selectFixture(app, choose: saved, fixture: fixture)
        try unlockSelectedFixture(app)
        let forget = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Forget " + label)).firstMatch
        XCTAssertTrue(forget.waitForExistence(timeout: 5))
        forget.click()
        XCTAssertFalse(saved.exists)
        XCTAssertEqual(try Data(contentsOf: fixture), before)
        XCTAssertEqual(try Data(contentsOf: original), before)
    }

    func testOrdinaryCreateNewFileDoesNotReplaceExistingVault() throws {
        continueAfterFailure = false
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("CS82-create-" + UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: directory) }
        let label = "CS82-new-" + UUID().uuidString.prefix(12)
        let filename = String(label) + ".kdbx"
        let fixture = directory.appendingPathComponent(filename)
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        try createVault(app, folder: directory, label: String(label))
        XCTAssertTrue(app.staticTexts["New local vault created. Choose its file by name to unlock."]
            .waitForExistence(timeout: 15))
        let original = try Data(contentsOf: fixture)
        XCTAssertEqual(Array(original.prefix(12)), [3, 217, 162, 154, 103, 251, 75, 181, 1, 0, 4, 0])
        app.buttons["Back to vault chooser"].click()
        let saved = registrationButton(app, label: String(label))
        XCTAssertTrue(saved.waitForExistence(timeout: 5))
        try createVault(app, folder: directory, label: String(label))
        XCTAssertTrue(app.staticTexts["A vault with that filename already exists. It was not changed."]
            .waitForExistence(timeout: 15))
        XCTAssertEqual(try Data(contentsOf: fixture), original)
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: directory.path), [filename])
        app.buttons["Back to vault chooser"].click()
        app.terminate()
        app.launch()
        if !saved.waitForExistence(timeout: 3) { app.typeKey("n", modifierFlags: .command) }
        XCTAssertTrue(saved.waitForExistence(timeout: 10))
        try selectFixture(app, choose: saved, fixture: fixture)
        let password = app.secureTextFields["masterPassword"]
        XCTAssertTrue(password.waitForExistence(timeout: 10))
        password.click()
        password.typeText(publicCorpusKey)
        app.buttons["Unlock vault"].click()
        let lock = app.buttons["Lock vault"]
        XCTAssertTrue(lock.waitForExistence(timeout: 10))
        XCTAssertFalse(app.buttons["Edit"].exists)
        lock.click()
        let forget = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Forget " + label)).firstMatch
        XCTAssertTrue(forget.waitForExistence(timeout: 5))
        forget.click()
        XCTAssertFalse(saved.exists)
        XCTAssertEqual(try Data(contentsOf: fixture), original)
    }

    private func createVault(_ app: XCUIApplication, folder: URL, label: String) throws {
        let create = app.buttons["Create new vault…"]
        if !create.waitForExistence(timeout: 3) { app.typeKey("n", modifierFlags: .command) }
        XCTAssertTrue(create.waitForExistence(timeout: 5))
        create.click()
        let folderButton = app.buttons["Choose local folder…"]
        XCTAssertTrue(folderButton.waitForExistence(timeout: 5))
        folderButton.click()
        let panel = try filePanel(in: app)
        let open = panel.buttons["Open"].firstMatch
        guard open.waitForExistence(timeout: 5) else { throw CocoaError(.featureUnsupported) }
        app.typeKey("g", modifierFlags: [.command, .shift])
        app.typeText(folder.path)
        app.typeKey(XCUIKeyboardKey.return.rawValue, modifierFlags: [])
        XCTAssertTrue(matchingLabel(folder.lastPathComponent, in: panel).waitForExistence(timeout: 5))
        XCTAssertTrue(open.isEnabled)
        open.click()
        let name = app.textFields["newVaultName"]
        let password = app.secureTextFields["newVaultPassword"]
        let confirmation = app.secureTextFields["newVaultConfirmation"]
        XCTAssertTrue(name.waitForExistence(timeout: 10))
        name.click()
        name.typeText(label)
        password.click()
        password.typeText(publicCorpusKey)
        confirmation.click()
        confirmation.typeText("wrong")
        let submit = app.buttons["Create vault"]
        XCTAssertFalse(submit.isEnabled)
        confirmation.typeKey("a", modifierFlags: .command)
        confirmation.typeText(publicCorpusKey)
        XCTAssertTrue(submit.isEnabled)
        submit.click()
    }

    private func prepareName(_ name: XCUIElement, register: XCUIElement, label: String) throws {
        guard name.waitForExistence(timeout: 10) else { throw CocoaError(.featureUnsupported) }
        name.click()
        name.typeKey("a", modifierFlags: .command)
        name.typeText(label)
        XCTAssertTrue(register.isEnabled)
    }

    private func registrationButton(_ app: XCUIApplication, label: String) -> XCUIElement {
        let predicate = NSPredicate(format: "label BEGINSWITH %@", "Choose file for " + label)
        return app.buttons.matching(predicate).firstMatch
    }

    private func unlockSelectedFixture(_ app: XCUIApplication) throws {
        let password = app.descendants(matching: .any)["masterPassword"].firstMatch
        guard password.waitForExistence(timeout: 10) else { throw CocoaError(.fileReadUnknown) }
        XCTAssertFalse(app.staticTexts["Sample password: commonsafe-test"].exists)
        password.click()
        password.typeText(publicCorpusKey)
        app.buttons["Unlock vault"].click()
        if !app.buttons["entry-00000000-0000-0000-0000-00000000000B"].waitForExistence(timeout: 10) {
            // Fixed fictional acceptance only: report presence of known static states,
            // not window hierarchies, selected paths, or field contents.
            let knownErrors = ["Could not unlock this vault.",
                               "Could not open this saved name read-only. Choose the file again.",
                               "The master password exceeds the supported size.",
                               "File unavailable. Choose the file again."]
            for message in knownErrors where app.staticTexts[message].exists {
                print("Ordinary registration state: \(message)")
            }
            print("Ordinary registration state: unlock field=\(password.exists) " +
                  "lock=\(app.buttons["Lock vault"].exists) chooser=\(app.textFields["vaultDisplayName"].exists)")
            XCTFail("Expected the named ordinary fixture to unlock and show its known entry")
        }
        app.buttons["Lock vault"].click()
        XCTAssertTrue(app.textFields["vaultDisplayName"].waitForExistence(timeout: 5))
        XCTAssertFalse(password.exists)
    }

    private func cancelSelection(_ app: XCUIApplication, choose: XCUIElement) throws {
        choose.click()
        let panel = try filePanel(in: app)
        let cancel = panel.buttons["Cancel"].firstMatch
        guard cancel.isHittable else { throw CocoaError(.featureUnsupported) }
        cancel.click()
        XCTAssertTrue(choose.waitForExistence(timeout: 5))
        XCTAssertFalse(app.descendants(matching: .any)["masterPassword"].firstMatch.exists)
    }

    private func selectFixture(_ app: XCUIApplication, choose: XCUIElement, fixture: URL) throws {
        choose.click()
        let panel = try filePanel(in: app)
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

    private func filePanel(in app: XCUIApplication) throws -> XCUIElement {
        // On hosted macOS, searching the entire app can match the file panel's Touch Bar button instead.
        let sheet = app.sheets.firstMatch
        if sheet.waitForExistence(timeout: 5), sheet.buttons["Cancel"].exists { return sheet }
        let window = app.windows.containing(.button, identifier: "Cancel").firstMatch
        guard window.waitForExistence(timeout: 5) else { throw CocoaError(.featureUnsupported) }
        return window
    }

    private func matchingLabel(_ text: String, in parent: XCUIElement) -> XCUIElement {
        let predicate = NSPredicate(format: "label == %@ OR value == %@", text, text)
        return parent.descendants(matching: .any).matching(predicate).firstMatch
    }
}
#endif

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
        let cancel = app.navigationBars.buttons["Cancel"].firstMatch
        let pickerCancel = cancel.waitForExistence(timeout: 5) ? cancel : app.buttons["Cancel"].firstMatch
        XCTAssertTrue(pickerCancel.waitForExistence(timeout: 5) && pickerCancel.isHittable)
        pickerCancel.tap()
        XCTAssertTrue(create.waitForExistence(timeout: 5))
        XCTAssertFalse(app.secureTextFields["newVaultPassword"].exists)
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
