#if os(macOS)
import XCTest

final class OrdinaryCopyEditMacSmoke: XCTestCase {
    private let publicCorpusKey = "commonsafe-corpus"

    func testReadFirstEditCancelAndSaveSeparateCopy() throws {
        continueAfterFailure = false
        let corpus = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "4.1-aes-argon2id", withExtension: "kdbx"))
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("CS82-edit-" + UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: folder) }
        let source = folder.appendingPathComponent(corpus.lastPathComponent)
        try FileManager.default.copyItem(at: corpus, to: source)
        let original = try Data(contentsOf: source)
        let label = "CS82-edited-copy"
        let output = folder.appendingPathComponent(label + ".kdbx")
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        let choose = app.buttons["Choose vault…"]
        if !choose.waitForExistence(timeout: 3) { app.typeKey("n", modifierFlags: .command) }
        XCTAssertTrue(choose.waitForExistence(timeout: 5))
        try OrdinaryMacPicker.selectFile(app, choose: choose, fixture: source)
        try unlockEntry(app, title: "Café & 雪")
        try beginEdit(app, folder: folder)
        try replaceDraft(app, with: "Discarded change")
        app.buttons["Cancel"].click()
        XCTAssertTrue(app.staticTexts["Café & 雪"].waitForExistence(timeout: 5))
        XCTAssertFalse(FileManager.default.fileExists(atPath: output.path))
        try beginEdit(app, folder: folder)
        try saveDraft(app, label: label)
        XCTAssertTrue(app.staticTexts["Café & 雪"].waitForExistence(timeout: 5))
        XCTAssertEqual(try Data(contentsOf: source), original)
        let copy = try Data(contentsOf: output)
        XCTAssertNotEqual(copy, original)
        app.buttons["Lock vault"].click()
        try reopenCopy(app, label: label, output: output)
        XCTAssertEqual(try Data(contentsOf: source), original)
        XCTAssertEqual(try Data(contentsOf: output), copy)
    }

    func testWrongKeyAndLockDiscardOrdinaryDraft() throws {
        continueAfterFailure = false
        let corpus = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "4.1-aes-argon2id", withExtension: "kdbx"))
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("CS82-recovery-" + UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: folder) }
        let source = folder.appendingPathComponent(corpus.lastPathComponent)
        try FileManager.default.copyItem(at: corpus, to: source)
        let original = try Data(contentsOf: source)
        let label = "CS82-rejected-copy"
        let output = folder.appendingPathComponent(label + ".kdbx")
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        let choose = app.buttons["Choose vault…"]
        if !choose.waitForExistence(timeout: 3) { app.typeKey("n", modifierFlags: .command) }
        XCTAssertTrue(choose.waitForExistence(timeout: 5))
        try OrdinaryMacPicker.selectFile(app, choose: choose, fixture: source)
        try unlockEntry(app, title: "Café & 雪")
        try verifyRejectedSave(app, folder: folder, output: output, label: label)
        try verifyLockDiscardsDraft(app, folder: folder, output: output, source: source)
        XCTAssertEqual(try Data(contentsOf: source), original)
        XCTAssertFalse(FileManager.default.fileExists(atPath: output.path))
        app.buttons["Lock vault"].click()
    }

    private func unlockEntry(_ app: XCUIApplication, title: String) throws {
        let password = app.secureTextFields["masterPassword"]
        XCTAssertTrue(password.waitForExistence(timeout: 5))
        password.click()
        password.typeText(publicCorpusKey)
        app.buttons["Unlock vault"].click()
        let entry = app.buttons["entry-00000000-0000-0000-0000-00000000000B"]
        XCTAssertTrue(entry.waitForExistence(timeout: 10))
        entry.click()
        XCTAssertTrue(app.staticTexts[title].waitForExistence(timeout: 5))
    }

    private func beginEdit(_ app: XCUIApplication, folder: URL) throws {
        let edit = app.buttons["Edit a copy"]
        XCTAssertTrue(edit.waitForExistence(timeout: 5))
        edit.click()
        let choose = app.buttons["Choose copy folder…"]
        XCTAssertTrue(choose.waitForExistence(timeout: 5))
        choose.click()
        try OrdinaryMacPicker.selectFolder(app, folder: folder)
    }

    private func replaceDraft(_ app: XCUIApplication, with text: String) throws {
        let draft = app.textFields["copyEditValue"]
        XCTAssertTrue(draft.waitForExistence(timeout: 5))
        draft.click()
        draft.typeKey("a", modifierFlags: .command)
        draft.typeText(text)
        XCTAssertEqual(draft.value as? String, text)
    }

    private func verifyRejectedSave(_ app: XCUIApplication, folder: URL, output: URL, label: String) throws {
        try beginEdit(app, folder: folder)
        try submitDraft(app, label: label, password: UUID().uuidString)
        let notice = "Could not verify and save a separate copy. Check the password and supported vault format."
        XCTAssertTrue(app.staticTexts[notice].waitForExistence(timeout: 15))
        XCTAssertFalse(FileManager.default.fileExists(atPath: output.path))
        app.buttons["Back to read-only entry"].click()
        XCTAssertTrue(app.staticTexts["Café & 雪"].waitForExistence(timeout: 5))
    }

    private func verifyLockDiscardsDraft(_ app: XCUIApplication, folder: URL, output: URL, source: URL) throws {
        try beginEdit(app, folder: folder)
        try replaceDraft(app, with: "Locked unsaved draft")
        app.buttons["Lock vault"].click()
        let choose = app.buttons["Choose vault…"]
        XCTAssertTrue(choose.waitForExistence(timeout: 5))
        XCTAssertFalse(app.textFields["copyEditValue"].exists)
        XCTAssertFalse(app.secureTextFields["copyEditPassword"].exists)
        XCTAssertFalse(FileManager.default.fileExists(atPath: output.path))
        try OrdinaryMacPicker.selectFile(app, choose: choose, fixture: source)
        try unlockEntry(app, title: "Café & 雪")
    }

    private func submitDraft(_ app: XCUIApplication, label: String, password: String) throws {
        try replaceDraft(app, with: "Garden updated")
        let name = app.textFields["copyEditName"]
        name.click()
        name.typeText(label)
        let reauthentication = app.secureTextFields["copyEditPassword"]
        reauthentication.click()
        reauthentication.typeText(password)
        let save = app.buttons["Save separate copy"]
        XCTAssertTrue(save.isEnabled)
        save.click()
    }

    private func saveDraft(_ app: XCUIApplication, label: String) throws {
        try submitDraft(app, label: label, password: publicCorpusKey)
        let notice = "Separate copy saved. The original vault was not changed. Open the new copy by its name."
        XCTAssertTrue(app.staticTexts[notice].waitForExistence(timeout: 15))
        app.buttons["Back to read-only entry"].click()
    }

    private func reopenCopy(_ app: XCUIApplication, label: String, output: URL) throws {
        let saved = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Choose file for " + label))
            .firstMatch
        XCTAssertTrue(saved.waitForExistence(timeout: 10))
        try OrdinaryMacPicker.selectFile(app, choose: saved, fixture: output)
        try unlockEntry(app, title: "Garden updated")
        app.buttons["Lock vault"].click()
        let forget = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Forget " + label)).firstMatch
        XCTAssertTrue(forget.waitForExistence(timeout: 5))
        forget.click()
        XCTAssertFalse(saved.exists)
    }
}
#endif
