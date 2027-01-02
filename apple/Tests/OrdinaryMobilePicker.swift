#if os(iOS)
import XCTest

enum OrdinaryMobilePicker {
    static func navigateFolder(_ app: XCUIApplication,
                               destination: String = "CS82-creation-destination") throws {
        let predicate = NSPredicate(
            format: "identifier == %@ OR identifier == %@ OR " +
                "(label BEGINSWITH %@ AND (label ENDSWITH %@ OR label ENDSWITH %@ OR label ENDSWITH %@))",
            destination, destination + ", Folder", destination + ", ", " items", " item", " Folder"
        )
        let folders = app.descendants(matching: .any).matching(predicate)
        let rootPrefix = "DOC.browsingRoot"
        let roots = app.descendants(matching: .any).matching(NSPredicate(
            format: "identifier BEGINSWITH %@", rootPrefix
        ))
        let targetRoot = roots.matching(NSPredicate(
            format: "identifier ENDSWITH %@", "Title: " + destination
        )).firstMatch
        let otherRoot = roots.matching(NSPredicate(
            format: "NOT (identifier ENDSWITH %@)", "Title: " + destination
        )).firstMatch
        let actionMenu = app.buttons[destination + ", Actions Menu"].firstMatch
        func arrived() -> Bool {
            // Resolve fresh predicates rather than enumerating and resolving remote
            // AX elements during a Files transition. Confirm the named browsing root,
            // never a decorative folder label in the parent grid.
            if targetRoot.exists && !otherRoot.exists { return true }
            if targetRoot.exists && actionMenu.exists { return true }
            return !roots.firstMatch.exists && actionMenu.exists
        }
        if arrived(), waitForFolder(arrived) { return }
        if visible(folders, timeout: 5) == nil { browseLocal(app) }
        if arrived(), waitForFolder(arrived) { return }
        guard let folder = visible(folders, timeout: 10) else {
            let cancel = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", "Cancel"))
            XCTFail("Fictional folder row unavailable: picker=\(cancel.firstMatch.exists), roots=\(roots.count)")
            throw CocoaError(.fileReadNoSuchFile)
        }
        folder.tap()
        if waitForFolder(arrived) { return }
        // Folder-selection presentations can initially select a row rather than enter it.
        // Only double-tap the same still-visible folder; never accept the parent by mistake.
        if let selected = visible(folders, timeout: 2) { selected.doubleTap() }
        guard waitForFolder(arrived) else {
            XCTFail("Native picker never entered the requested fictional folder.")
            throw CocoaError(.fileReadNoSuchFile)
        }
    }

    private static func waitForFolder(_ arrived: @escaping () -> Bool) -> Bool {
        // A remote Files presentation may temporarily expose the outgoing folder root.
        // Require the same observed destination for successive evaluations before Open.
        var observedSince: ContinuousClock.Instant?
        let entered = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            guard arrived() else { observedSince = nil; return false }
            let now = ContinuousClock.now
            if let observedSince { return now - observedSince >= .milliseconds(1500) }
            observedSince = now
            return false
        }, object: nil)
        return XCTWaiter.wait(for: [entered], timeout: 6) == .completed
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

    private static func visible(_ query: XCUIElementQuery, timeout: TimeInterval) -> XCUIElement? {
        guard query.firstMatch.waitForExistence(timeout: timeout) else { return nil }
        return query.allElementsBoundByIndex.first(where: { $0.isHittable })
    }

    private static func browseLocal(_ app: XCUIApplication) {
        let cancel = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", "Cancel"))
        _ = cancel.firstMatch.waitForExistence(timeout: 10)
        let browse = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", "Browse"))
        visible(browse, timeout: 3)?.tap()
        let local = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label == %@ OR label == %@", "On My iPhone", "On My iPad"))
        visible(local, timeout: 5)?.tap()
    }

    private static func fileRows(_ app: XCUIApplication, filename: String) -> XCUIElementQuery {
        let stem = (filename as NSString).deletingPathExtension
        let predicate = NSPredicate(format: "label == %@ OR label BEGINSWITH %@ OR label == %@",
                                    filename, filename + ",", stem)
        // A search token can share the naked filename stem but is not a file.
        // Select the actual Files cell, never its search token or decorative label.
        return app.descendants(matching: .cell).matching(predicate)
    }

    private static func availableFile(_ files: XCUIElementQuery, timeout: TimeInterval) -> XCUIElement? {
        guard files.firstMatch.waitForExistence(timeout: timeout) else { return nil }
        // XCTest scrolls the exact native cell into view on tap. An offscreen file is not missing.
        return files.allElementsBoundByIndex.first(where: { $0.isHittable }) ?? files.firstMatch
    }

    private static func searchForFile(_ app: XCUIApplication, filename: String, commitSearch: Bool = false) throws {
        // Files can virtualize a crowded grid or retain an old provider listing.
        // Search for the unique fictional filename through the actual native picker.
        let search = app.searchFields["Search"].firstMatch
        if !search.exists {
            // Compact iPad Files presents the search icon as a button first.
            let revealSearch = app.buttons["Search"].firstMatch
            if revealSearch.waitForExistence(timeout: 5), revealSearch.isHittable { revealSearch.tap() }
        }
        guard search.waitForExistence(timeout: 5), search.isHittable else {
            XCTFail("Native Files search could not be opened.")
            throw CocoaError(.fileReadNoSuchFile)
        }
        search.tap()
        let stem = (filename as NSString).deletingPathExtension
        search.typeText(stem)
        // The compact iPad picker offers the typed filename as a search token.
        // Select that exact token when offered; then wait for the real file row.
        let suggestion = app.buttons.matching(NSPredicate(
            format: "label BEGINSWITH %@ AND label CONTAINS %@", "Name Contains", stem
        )).firstMatch
        if suggestion.waitForExistence(timeout: 3), suggestion.isHittable {
            suggestion.tap()
        } else if commitSearch {
            // Without a suggested token, submit the native search before selecting its result.
            search.typeText("\n")
        }
    }

    static func selectFileFromFolder(_ app: XCUIApplication, filename: String, destination: String) throws {
        let files = fileRows(app, filename: filename)
        if availableFile(files, timeout: 3) == nil { try navigateFolder(app, destination: destination) }
        if availableFile(files, timeout: 5) == nil {
            try searchForFile(app, filename: filename)
        }
        guard let file = availableFile(files, timeout: 10) else {
            XCTFail("Expected fictional ciphertext row was not visible in the requested folder.")
            throw CocoaError(.fileReadNoSuchFile)
        }
        file.tap()
        try finishFileSelection(app, filename: filename)
    }

    static func chooseFileBySearch(_ app: XCUIApplication, choose: XCUIElement, filename: String) throws {
        guard choose.waitForExistence(timeout: 5), choose.isHittable else {
            throw CocoaError(.fileReadUnknown)
        }
        choose.tap()
        // Initial Files-grid taps occasionally fail to deliver a selection on fresh hosted
        // simulators. Use the ordinary native search route and the exact file cell instead.
        browseLocal(app)
        try searchForFile(app, filename: filename, commitSearch: true)
        guard let file = availableFile(fileRows(app, filename: filename), timeout: 15) else {
            XCTFail("Expected fictional native search result not available")
            throw CocoaError(.fileReadNoSuchFile)
        }
        file.tap()
        try finishFileSelection(app, filename: filename)
    }

    static func chooseFile(_ app: XCUIApplication, choose: XCUIElement,
                           filename: String) throws {
        guard choose.waitForExistence(timeout: 5), choose.isHittable else { throw CocoaError(.fileReadUnknown) }
        choose.tap()
        let files = fileRows(app, filename: filename)
        if let file = availableFile(files, timeout: 5) {
            file.tap()
            try finishFileSelection(app, filename: filename)
            return
        }
        browseLocal(app)
        if availableFile(files, timeout: 5) == nil {
            let downloads = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", "Downloads"))
            visible(downloads, timeout: 5)?.tap()
        }
        guard let file = availableFile(files, timeout: 10) else {
            let chooserAvailable = choose.exists && choose.isEnabled
            let cancel = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", "Cancel"))
            let pickerVisible = cancel.firstMatch.exists
            XCTFail("Fictional file row unavailable: chooser=\(chooserAvailable), picker=\(pickerVisible)")
            throw CocoaError(.fileReadNoSuchFile)
        }
        file.tap()
        try finishFileSelection(app, filename: filename)
    }

}
#endif
