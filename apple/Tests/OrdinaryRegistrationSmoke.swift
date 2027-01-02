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
        try OrdinaryMacPicker.selectFile(app, choose: register, fixture: fixture)
        try unlockSelectedFixture(app)
        XCTAssertTrue(registrationButton(app, label: String(label)).waitForExistence(timeout: 5))
        app.terminate()
        app.launch()
        let saved = registrationButton(app, label: String(label))
        if !saved.waitForExistence(timeout: 3) { app.typeKey("n", modifierFlags: .command) }
        XCTAssertTrue(saved.waitForExistence(timeout: 10))
        XCTAssertFalse(app.descendants(matching: .any)["masterPassword"].firstMatch.exists)
        try OrdinaryMacPicker.selectFile(app, choose: saved, fixture: fixture)
        try unlockSelectedFixture(app, switchVault: true)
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
        try OrdinaryMacPicker.selectFile(app, choose: saved, fixture: fixture)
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

    func testNewOrdinaryVaultRejectsCancelledLockedAndWrongKeyAdd() throws {
        try withEmptyOrdinaryVault { app, fixture in
            try beginAdd(app, folder: fixture.directory)
            app.textFields["addEntryTitle"].click()
            app.textFields["addEntryTitle"].typeText("Discarded")
            app.buttons["Cancel"].click()
            XCTAssertTrue(app.staticTexts["No entries"].waitForExistence(timeout: 5))
            XCTAssertFalse(FileManager.default.fileExists(atPath: fixture.copy.path))
            try beginAdd(app, folder: fixture.directory)
            app.textFields["addEntryTitle"].click()
            app.textFields["addEntryTitle"].typeText("Locked")
            app.buttons["Lock vault"].click()
            XCTAssertFalse(app.textFields["addEntryTitle"].exists)
            XCTAssertFalse(FileManager.default.fileExists(atPath: fixture.copy.path))
            try openOrdinary(app, label: fixture.originalName, file: fixture.original)
            try beginAdd(app, folder: fixture.directory)
            try fillAdd(app, name: fixture.copyName, key: UUID().uuidString)
            let rejected = "Could not verify and save a separate copy. Check the password and supported vault format."
            XCTAssertTrue(app.staticTexts[rejected].waitForExistence(timeout: 15))
            XCTAssertFalse(FileManager.default.fileExists(atPath: fixture.copy.path))
            app.buttons["Back to read-only vault"].click()
            XCTAssertTrue(app.staticTexts["No entries"].waitForExistence(timeout: 10))
            XCTAssertEqual(try Data(contentsOf: fixture.original), fixture.source)
            XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: fixture.directory.path).count, 1)
            app.buttons["Lock vault"].click()
            let forget = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@",
                                                          "Forget " + fixture.originalName)).firstMatch
            forget.click()
        }
    }

    func testNewOrdinaryVaultAcceptsFirstEntryAndRejectsCollision() throws {
        try withEmptyOrdinaryVault { app, fixture in
            try beginAdd(app, folder: fixture.directory)
            try fillAdd(app, name: fixture.copyName, key: publicCorpusKey)
            let notice = "Separate copy saved. The original vault was not changed. Open the new copy by its name."
            XCTAssertTrue(app.staticTexts[notice].waitForExistence(timeout: 15))
            let encrypted = try Data(contentsOf: fixture.copy)
            XCTAssertEqual(try Data(contentsOf: fixture.original), fixture.source)
            app.buttons["Back to read-only vault"].click()
            XCTAssertTrue(app.staticTexts["No entries"].waitForExistence(timeout: 5))
            try beginAdd(app, folder: fixture.directory)
            try fillAdd(app, name: fixture.copyName, key: publicCorpusKey)
            let collision = "A file with that name exists. The original and existing file were not changed."
            XCTAssertTrue(app.staticTexts[collision].waitForExistence(timeout: 15))
            XCTAssertEqual(try Data(contentsOf: fixture.copy), encrypted)
            app.buttons["Lock vault"].click()
            try openOrdinary(app, label: fixture.copyName, file: fixture.copy)
            try selectOnlyOrdinaryEntry(app, title: "First fictional entry")
            app.buttons["Lock vault"].click()
            try openOrdinary(app, label: fixture.originalName, file: fixture.original)
            XCTAssertTrue(app.staticTexts["No entries"].waitForExistence(timeout: 10))
            app.buttons["Lock vault"].click()
            for label in [fixture.originalName, fixture.copyName] {
                app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Forget " + label)).firstMatch.click()
            }
            XCTAssertEqual(try Data(contentsOf: fixture.original), fixture.source)
            XCTAssertEqual(try Data(contentsOf: fixture.copy), encrypted)
            XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: fixture.directory.path).count, 2)
        }
    }

    func testExistingOrdinaryVaultAddsEntryWithoutLosingExistingEntries() throws {
        continueAfterFailure = false
        let corpus = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "4.1-aes-argon2id", withExtension: "kdbx"))
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: folder) }
        let source = folder.appendingPathComponent(corpus.lastPathComponent)
        try FileManager.default.copyItem(at: corpus, to: source)
        let before = try Data(contentsOf: source)
        let name = "CS83-extended-" + String(UUID().uuidString.prefix(8))
        let copy = folder.appendingPathComponent(name + ".kdbx")
        let title = "New fictional corpus entry"
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        let choose = app.buttons["Choose vault…"]
        if !choose.waitForExistence(timeout: 3) { app.typeKey("n", modifierFlags: .command) }
        try OrdinaryMacPicker.selectFile(app, choose: choose, fixture: source)
        let password = app.secureTextFields["masterPassword"]
        XCTAssertTrue(password.waitForExistence(timeout: 10))
        password.click()
        password.typeText(publicCorpusKey)
        app.buttons["Unlock vault"].click()
        XCTAssertTrue(app.buttons["entry-00000000-0000-0000-0000-00000000000B"].waitForExistence(timeout: 10))
        try beginAdd(app, folder: folder)
        try fillAdd(app, name: name, key: publicCorpusKey, title: title)
        let notice = "Separate copy saved. The original vault was not changed. Open the new copy by its name."
        XCTAssertTrue(app.staticTexts[notice].waitForExistence(timeout: 15))
        app.buttons["Back to read-only vault"].click()
        XCTAssertTrue(app.buttons["entry-00000000-0000-0000-0000-00000000000B"].waitForExistence(timeout: 10))
        app.buttons["Lock vault"].click()
        try openOrdinary(app, label: name, file: copy)
        for id in ["00000000-0000-0000-0000-00000000000B", "00000000-0000-0000-0000-00000000000C"] {
            XCTAssertTrue(app.buttons["entry-\(id)"].waitForExistence(timeout: 10))
        }
        let search = app.textFields["titleSearch"]
        search.click()
        search.typeText(title)
        XCTAssertEqual(search.value as? String, title)
        try selectOnlyOrdinaryEntry(app, title: title)
        for value in ["fictional-user", try fictionalURL()] {
            XCTAssertTrue(app.staticTexts[value].waitForExistence(timeout: 5))
        }
        app.buttons["Lock vault"].click()
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Forget " + name)).firstMatch.click()
        XCTAssertEqual(try Data(contentsOf: source), before)
        XCTAssertEqual(try Data(contentsOf: corpus), before)
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: folder.path).count, 2)
    }
}

// Shared workflow operations used by the test cases above.
extension OrdinaryRegistrationSmoke {
    private func fictionalURL(scheme: String = "https", host: String = "example.invalid") throws -> String {
        var components = URLComponents()
        components.scheme = scheme
        components.host = host
        return try XCTUnwrap(components.string)
    }

    private struct EmptyAddFixture {
        let directory: URL
        let originalName: String
        let copyName: String
        let original: URL
        let copy: URL
        let source: Data
    }

    private func withEmptyOrdinaryVault(_ exercise: (XCUIApplication, EmptyAddFixture) throws -> Void) throws {
        continueAfterFailure = false
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("CS83-add-" + UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: directory) }
        let originalName = "CS83-empty-" + String(UUID().uuidString.prefix(8))
        let copyName = "CS83-populated-" + String(UUID().uuidString.prefix(8))
        let original = directory.appendingPathComponent(originalName + ".kdbx")
        let copy = directory.appendingPathComponent(copyName + ".kdbx")
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        try createVault(app, folder: directory, label: originalName)
        XCTAssertTrue(app.staticTexts["New local vault created. Choose its file by name to unlock."]
            .waitForExistence(timeout: 15))
        let source = try Data(contentsOf: original)
        app.buttons["Back to vault chooser"].click()
        try openOrdinary(app, label: originalName, file: original)
        XCTAssertTrue(app.staticTexts["No entries"].waitForExistence(timeout: 10))
        let fixture = EmptyAddFixture(directory: directory, originalName: originalName, copyName: copyName,
                                      original: original, copy: copy, source: source)
        try exercise(app, fixture)
    }

    private func selectOnlyOrdinaryEntry(_ app: XCUIApplication, title: String) throws {
        // The desktop row is an accessible Button, not necessarily a separate StaticText.
        let entries = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "entry-"))
        let onlyEntry = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            entries.count == 1
        }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [onlyEntry], timeout: 10), .completed)
        let entry = entries.firstMatch
        XCTAssertTrue(entry.isHittable)
        entry.click()
        XCTAssertTrue(app.staticTexts[title].waitForExistence(timeout: 10))
    }

    private func openOrdinary(_ app: XCUIApplication, label: String, file: URL) throws {
        try OrdinaryMacPicker.selectFile(app, choose: registrationButton(app, label: label), fixture: file)
        let password = app.secureTextFields["masterPassword"]
        XCTAssertTrue(password.waitForExistence(timeout: 10))
        password.click()
        password.typeText(publicCorpusKey)
        app.buttons["Unlock vault"].click()
        XCTAssertTrue(app.buttons["Lock vault"].waitForExistence(timeout: 10))
    }

    private func beginAdd(_ app: XCUIApplication, folder: URL) throws {
        let add = app.buttons["Add entry to a copy"]
        XCTAssertTrue(add.waitForExistence(timeout: 5))
        add.click()
        XCTAssertFalse(app.textFields["addEntryTitle"].exists)
        app.buttons["Choose copy folder…"].click()
        try OrdinaryMacPicker.selectFolder(app, folder: folder)
        XCTAssertTrue(app.textFields["addEntryTitle"].waitForExistence(timeout: 5))
    }

    private func fillAdd(_ app: XCUIApplication, name: String, key: String,
                         title: String = "First fictional entry") throws {
        let fields = [("addEntryTitle", title), ("addEntryUsername", "fictional-user"),
                      ("addEntryURL", try fictionalURL()), ("addEntryName", name)]
        for (identifier, value) in fields {
            app.textFields[identifier].click()
            app.textFields[identifier].typeText(value)
            XCTAssertEqual(app.textFields[identifier].value as? String, value)
        }
        app.secureTextFields["addEntryPassword"].click()
        app.secureTextFields["addEntryPassword"].typeText(UUID().uuidString)
        app.secureTextFields["addEntryMaster"].click()
        app.secureTextFields["addEntryMaster"].typeText(key)
        let save = app.buttons["Save separate copy"]
        XCTAssertTrue(save.isEnabled)
        save.click()
    }

    private func createVault(_ app: XCUIApplication, folder: URL, label: String) throws {
        let create = app.buttons["Create new vault…"]
        if !create.waitForExistence(timeout: 3) { app.typeKey("n", modifierFlags: .command) }
        XCTAssertTrue(create.waitForExistence(timeout: 5))
        create.click()
        let folderButton = app.buttons["Choose local folder…"]
        XCTAssertTrue(folderButton.waitForExistence(timeout: 5))
        folderButton.click()
        try OrdinaryMacPicker.selectFolder(app, folder: folder)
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

    private func unlockSelectedFixture(_ app: XCUIApplication, switchVault: Bool = false) throws {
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
        if switchVault {
            let selector = app.buttons["desktopVaultSelector"]
            XCTAssertTrue(selector.waitForExistence(timeout: 5) && selector.isHittable)
            XCTAssertTrue(app.buttons["Lock vault"].exists)
            selector.click()
        } else {
            app.buttons["Lock vault"].click()
        }
        XCTAssertTrue(app.textFields["vaultDisplayName"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["entry-00000000-0000-0000-0000-00000000000B"].exists)
        XCTAssertFalse(password.exists)
    }

    private func cancelSelection(_ app: XCUIApplication, choose: XCUIElement) throws {
        choose.click()
        let panel = try OrdinaryMacPicker.panel(in: app)
        let cancel = panel.buttons["Cancel"].firstMatch
        guard cancel.isHittable else { throw CocoaError(.featureUnsupported) }
        cancel.click()
        XCTAssertTrue(choose.waitForExistence(timeout: 5))
        XCTAssertFalse(app.descendants(matching: .any)["masterPassword"].firstMatch.exists)
    }
}
#endif
