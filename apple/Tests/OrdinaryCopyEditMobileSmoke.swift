#if os(iOS)
import UIKit
import XCTest

final class OrdinaryCopyEditMobileSmoke: XCTestCase {
    private let publicCorpusKey = "commonsafe-corpus"
    private let filename = "CS82-ordinary-corpus-20270101-native.kdbx"
    private let label = "CS82-edited-copy-" + String(UUID().uuidString.prefix(8))

    func testOrdinaryReadFirstEditCancelAndSaveSeparateCopy() throws {
        continueAfterFailure = false
        if UIDevice.current.userInterfaceIdiom == .pad { XCUIDevice.shared.orientation = .portrait }
        let app = XCUIApplication()
        app.launch()
        defer { app.terminate() }
        let choose = app.buttons["Choose vault…"]
        if UIDevice.current.userInterfaceIdiom == .phone {
            // Exercise an explicit native cancel and reselection before editing. The first
            // Files presentation on fresh hosted simulators has intermittently failed to
            // deliver a grid selection; use the already qualified cancellation workflow.
            XCTAssertTrue(choose.waitForExistence(timeout: 10) && choose.isHittable)
            choose.tap()
            try OrdinaryMobilePicker.cancel(app)
            let dismissed = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
                choose.exists && choose.isHittable
            }, object: nil)
            XCTAssertEqual(XCTWaiter.wait(for: [dismissed], timeout: 10), .completed)
            XCTAssertFalse(app.secureTextFields["masterPassword"].exists)
            XCTAssertFalse(app.staticTexts[filename].exists)
        }
        try OrdinaryMobilePicker.chooseFile(app, choose: choose, filename: filename)
        try unlockEntry(app, title: "Café & 雪")
        verifyCompactNavigation(app)
        try beginEditCopy(app)
        let draft = app.textFields["copyEditValue"]
        XCTAssertTrue(draft.waitForExistence(timeout: 5))
        draft.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5)).tap()
        draft.typeText(" discarded")
        if UIDevice.current.userInterfaceIdiom == .pad { try checkDraftRotation(app, draft: draft) }
        XCTAssertFalse(app.buttons["Groups"].exists)
        XCTAssertFalse(app.buttons["Add entry to a copy"].exists)
        XCTAssertTrue(app.buttons["Lock vault"].isEnabled)
        app.buttons["Cancel"].tap()
        XCTAssertFalse(draft.exists)
        XCTAssertTrue(app.staticTexts["Café & 雪"].waitForExistence(timeout: 5))
        try beginEditCopy(app)
        try saveDraft(app)
        XCTAssertTrue(app.staticTexts["Café & 雪"].waitForExistence(timeout: 5))
        app.buttons["Lock vault"].tap()
        try reopenSavedCopy(app)
    }

    private func verifyCompactNavigation(_ app: XCUIApplication) {
        let add = app.buttons["Add entry to a copy"]
        let back = app.buttons["Back to entries"]
        let search = app.textFields["titleSearch"]
        let entry = app.buttons["entry-00000000-0000-0000-0000-00000000000B"]
        XCTAssertFalse(add.exists)
        XCTAssertFalse(search.exists)
        XCTAssertFalse(app.buttons["Groups"].exists)
        XCTAssertFalse(app.buttons["Choose copy folder…"].exists)
        back.tap()
        XCTAssertTrue(add.waitForExistence(timeout: 5) && add.isHittable)
        app.buttons["Active vault"].tap()
        XCTAssertTrue(app.buttons["Lock and manage vaults"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts[filename].exists)
        XCTAssertFalse(search.exists)
        XCTAssertFalse(add.exists)
        app.buttons["Close"].tap()
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        XCTAssertEqual(search.label, "Search titles")
        search.tap()
        search.typeText("Caf")
        XCTAssertTrue(app.staticTexts["Search results"].waitForExistence(timeout: 5))
        XCTAssertTrue(entry.waitForExistence(timeout: 5))
        app.buttons["Groups"].tap()
        let group = app.buttons["Compatibility / Équipe / 深い"]
        XCTAssertTrue(group.waitForExistence(timeout: 5))
        XCTAssertFalse(app.keyboards.firstMatch.exists)
        XCTAssertFalse(search.exists)
        XCTAssertFalse(add.exists)
        group.tap()
        XCTAssertTrue(search.waitForExistence(timeout: 5), "Search must return after selecting the group.")
        XCTAssertFalse(group.exists)
        XCTAssertEqual(search.value as? String, "Caf")
        XCTAssertTrue(entry.waitForExistence(timeout: 5))
        entry.tap()
        XCTAssertTrue(app.buttons["Edit a copy"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.textFields["copyEditValue"].exists)
        if UIDevice.current.userInterfaceIdiom == .pad { checkReadRotation(app, entry: entry, search: search) }
        back.tap()
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        XCTAssertEqual(search.value as? String, "Caf")
        XCTAssertTrue(entry.isSelected)
        app.buttons["Clear search"].tap()
        XCTAssertTrue(app.staticTexts["All entries"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Clear search"].exists)
        XCTAssertTrue(entry.waitForExistence(timeout: 5))
        entry.tap()
    }

    private func checkReadRotation(_ app: XCUIApplication, entry: XCUIElement, search: XCUIElement) {
        let edit = app.buttons["Edit a copy"]
        XCUIDevice.shared.orientation = .landscapeLeft
        XCTAssertTrue(search.waitForExistence(timeout: 10))
        XCTAssertEqual(search.value as? String, "Caf")
        XCTAssertTrue(entry.isSelected && entry.isHittable)
        XCTAssertTrue(edit.isHittable)
        XCTAssertLessThan(entry.frame.maxX, edit.frame.minX)
        XCTAssertTrue((305...405).contains(entry.frame.width))
        app.buttons["Groups"].tap()
        let group = app.buttons["Compatibility / Équipe / 深い"]
        XCTAssertTrue(group.waitForExistence(timeout: 5) && group.isSelected)
        XCTAssertFalse(search.exists || edit.exists)
        app.buttons["Close"].tap()
        XCTAssertTrue(edit.waitForExistence(timeout: 5))
        XCTAssertTrue(entry.isSelected)
        XCUIDevice.shared.orientation = .portrait
        XCTAssertTrue(search.waitForNonExistence(timeout: 10))
        XCTAssertFalse(entry.exists)
        XCTAssertTrue(edit.isHittable)
    }

    private func checkDraftRotation(_ app: XCUIApplication, draft: XCUIElement) throws {
        let original = try XCTUnwrap(draft.value as? String)
        XCTAssertTrue(original.contains("discarded"))
        let entry = app.buttons["entry-00000000-0000-0000-0000-00000000000B"]
        let notice = app.staticTexts["Save or cancel before navigating."]
        XCUIDevice.shared.orientation = .landscapeRight
        XCTAssertTrue(notice.waitForExistence(timeout: 10))
        XCTAssertTrue(entry.exists && entry.isSelected && !entry.isEnabled)
        XCTAssertFalse(app.buttons["Groups"].exists || app.buttons["Active vault"].exists)
        XCTAssertFalse(app.textFields["titleSearch"].exists || app.buttons["Add entry to a copy"].exists)
        XCTAssertTrue(app.buttons["Lock vault"].isEnabled)
        XCTAssertEqual(draft.value as? String, original)
        XCUIDevice.shared.orientation = .portrait
        XCTAssertTrue(notice.waitForNonExistence(timeout: 10))
        XCTAssertFalse(entry.exists)
        XCTAssertEqual(draft.value as? String, original)
    }

    private func unlockEntry(_ app: XCUIApplication, title: String) throws {
        let vaultPassword = app.secureTextFields["masterPassword"]
        XCTAssertTrue(vaultPassword.waitForExistence(timeout: 5))
        vaultPassword.tap()
        vaultPassword.typeText(publicCorpusKey)
        app.buttons["Unlock vault"].tap()
        let selected = app.buttons["entry-00000000-0000-0000-0000-00000000000B"]
        XCTAssertTrue(selected.waitForExistence(timeout: 10))
        selected.tap()
        XCTAssertTrue(app.staticTexts[title].waitForExistence(timeout: 5))
    }

    private func beginEditCopy(_ app: XCUIApplication) throws {
        let edit = app.buttons["Edit a copy"]
        XCTAssertTrue(edit.waitForExistence(timeout: 5))
        edit.tap()
        let choose = app.buttons["Choose copy folder…"]
        XCTAssertTrue(choose.waitForExistence(timeout: 5))
        choose.tap()
        try OrdinaryMobilePicker.navigateFolder(app, destination: "CS82-edit-destination")
        let open = app.buttons["Open"].firstMatch
        XCTAssertTrue(open.waitForExistence(timeout: 5) && open.isHittable)
        open.tap()
        XCTAssertTrue(app.staticTexts["Copy folder: CS82-edit-destination"].waitForExistence(timeout: 10),
                      "The native picker must select the requested copy folder, not its parent.")
    }

    private func saveDraft(_ app: XCUIApplication) throws {
        let draft = app.textFields["copyEditValue"]
        XCTAssertTrue(draft.waitForExistence(timeout: 5))
        draft.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5)).tap()
        draft.typeText(" updated")
        XCTAssertEqual(draft.value as? String, "Café & 雪 updated")
        let name = app.textFields["copyEditName"]
        name.tap()
        name.typeText(label)
        let reauthenticate = app.secureTextFields["copyEditPassword"]
        reauthenticate.tap()
        reauthenticate.typeText(publicCorpusKey + "\n")
        let save = app.buttons["Save separate copy"]
        XCTAssertTrue(save.waitForExistence(timeout: 5) && save.isEnabled)
        save.tap()
        let notice = "Separate copy saved. The original vault was not changed. Open the new copy by its name."
        XCTAssertTrue(app.staticTexts[notice].waitForExistence(timeout: 15))
        app.buttons["Back to read-only entry"].tap()
    }

    private func reopenSavedCopy(_ app: XCUIApplication) throws {
        let registration = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Choose file for " + label))
            .firstMatch
        XCTAssertTrue(registration.waitForExistence(timeout: 10))
        registration.tap()
        try OrdinaryMobilePicker.selectFileFromFolder(app, filename: label + ".kdbx",
                                                       destination: "CS82-edit-destination")
        try unlockEntry(app, title: "Café & 雪 updated")
        app.buttons["Lock vault"].tap()
        let forget = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Forget " + label)).firstMatch
        XCTAssertTrue(forget.waitForExistence(timeout: 5))
        forget.tap()
        XCTAssertFalse(registration.exists)
    }
}
#endif
