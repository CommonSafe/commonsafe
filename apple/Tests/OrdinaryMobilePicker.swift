#if os(iOS)
import XCTest

enum OrdinaryMobilePicker {
    static func navigateFolder(_ app: XCUIApplication,
                               destination: String = "CS82-creation-destination") throws {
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

    static func cancel(_ app: XCUIApplication) throws {
        let cancelLabel = NSPredicate(format: "label == %@", "Cancel")
        let nativeButtons = app.buttons.matching(cancelLabel)
        let allCancel = app.descendants(matching: .any).matching(cancelLabel)
        guard allCancel.firstMatch.waitForExistence(timeout: 10) else { throw CocoaError(.featureUnsupported) }
        // A large picker exposes a remote button; a compact sheet may expose only a host placeholder.
        if let button = nativeButtons.allElementsBoundByIndex.first(where: { $0.isHittable }) ??
            allCancel.allElementsBoundByIndex.first(where: { $0.isHittable }) {
            button.tap()
        } else {
            let header = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.09))
            let lower = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.75))
            header.press(forDuration: 0.1, thenDragTo: lower)
        }
    }

    static func finishFileSelection(_ app: XCUIApplication, filename: String) throws {
        let password = app.secureTextFields["masterPassword"]
        if !password.waitForExistence(timeout: 5) {
            // Some native picker runtimes require the selected row to be explicitly opened.
            let open = app.buttons["Open"].firstMatch
            if open.exists && open.isHittable {
                open.tap()
            } else {
                // Only retry a still-visible native file row. An application-side import error
                // must remain a failure; do not restart an import or bypass the chooser.
                let row = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@", filename)).firstMatch
                if row.exists && row.isHittable { row.tap() }
            }
        }
        let available = password.waitForExistence(timeout: 15)
        if !available {
            let pickerOpen = app.buttons["Browse"].firstMatch.exists || app.buttons["Open"].firstMatch.exists
            let unavailable = app.staticTexts["File unavailable. Choose the file again."].exists
            let inaccessible = app.staticTexts[
                "File missing, inaccessible or unsupported. Choose the file again."].exists
            XCTAssertTrue(available, "Picker result missing: pickerOpen=\(pickerOpen), " +
                          "unavailable=\(unavailable), inaccessible=\(inaccessible)")
        }
        XCTAssertTrue(app.staticTexts[filename].waitForExistence(timeout: 5))
    }

    static func chooseFile(_ app: XCUIApplication, choose: XCUIElement,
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
        try finishFileSelection(app, filename: filename)
    }

}
#endif
