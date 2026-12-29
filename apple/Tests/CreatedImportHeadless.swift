extension SyntheticSyncHeadless {
    @MainActor
    static func checkNativeImport() throws {
        checkImportDecisionObservation()
        let library = CreatedVaultLibrary(test: nil)!
        let testRoot = URL(
            fileURLWithPath: "/private/tmp/commonsafe-library-test." + library.testID()!.uuidString.lowercased()
        )
        defer { try? FileManager.default.removeItem(at: testRoot) }
        let password = "Fictional native import test master"
        let model = CreatedVaultModel(library: library)
        model.vaultLabel = "Fictional native import library"
        model.password = password
        model.confirmation = password
        model.create()
        model.title = "Committed import sentinel"
        model.add()
        precondition(model.save())
        let vaultID = model.pickedVault!
        let initial = model.latest!
        let initialBytes = try Data(contentsOf: initial)
        let originalSession = model.session!
        let entryID = model.entries[0].id
        precondition(originalSession.details(for: entryID) != nil)
        let rootGroup = model.hierarchy!.groups.first!.id

        func select(_ fixture: ImportFixture) {
            model.startImport()
            model.importSource = fixture
            model.importGroup = rootGroup
        }

        let parent = initial.deletingLastPathComponent()
        try checkImportSourceRefusals(
            model, select: select, rootGroup: rootGroup, initial: initial, originalEntry: (originalSession, entryID)
        )

        let (latest, headBytes) = try checkImportCompetingSave(
            model, select: select, library: library, vaultID: vaultID, password: password
        )

        checkChromeImportStage(model, select: select, password: password, latest: latest)

        checkChromeRecovery(library, vaultID: vaultID, password: password)
        let savedInitial = try Data(contentsOf: initial)
        let savedHead = try Data(contentsOf: latest)
        precondition(savedInitial == initialBytes && savedHead == headBytes)
        print("PASS native masked generic and browser fixture review, cancel, lock, source substitution and stale head")
        print("PASS native confirmed stage, occupied slot refusal, and byte-identical original with read-only reopen")

        try checkIndependentCSVImport(parent: parent, headBytes: headBytes)
    }

    @MainActor
    private static func checkChromeRecovery(_ library: CreatedVaultLibrary, vaultID: UUID, password: String) {
        let recovered = CreatedVaultModel(library: library)
        recovered.pickedVault = vaultID
        recovered.password = password
        recovered.openWorkspace(recovery: true)
        precondition(recovered.viewingRecovery && !recovered.canEdit)
        let imported = recovered.entries.first { $0.title == "Fictional Café" }!
        precondition(recovered.session?.password(for: imported.id) == " =0007 ")
        precondition(recovered.session?.details(for: imported.id)?.username == "0007")
        precondition(recovered.notes(for: imported) == "First, line\r\n第二行 \"quoted\"")
        precondition(recovered.entries.count == 4)
        let android = recovered.entries.first { $0.title == "Fictional Android" }!
        precondition(recovered.session?.details(for: android.id)?.url == "")
        recovered.lock()
    }

    @MainActor
    private static func checkImportSourceRefusals(
        _ model: CreatedVaultModel, select: (ImportFixture) -> Void, rootGroup: UUID, initial: URL,
        originalEntry: (VaultSession, UUID)
    ) throws {
        let (originalSession, entryID) = originalEntry
        select(.csv)
        model.importGroup = UUID()
        precondition(!model.beginImportReview())
        model.importGroup = rootGroup
        model.importMapping = [.title, .url, .username, .password, .password]
        precondition(!model.beginImportReview())
        model.importMapping = [.title, .url, .username, .notes, .password]
        precondition(model.beginImportReview())
        let mapped = model.importReview!
        precondition(mapped.rows.count == 1 && !mapped.rows[0].blocked)
        model.cancelImport()
        precondition(mapped.handle == nil && !model.stageImport(mapped))

        select(.malformed)
        precondition(!model.beginImportReview())
        select(.tsv)
        model.importMapping = [.title, .url, .username, .password, .notes]
        precondition(model.beginImportReview())
        let substituted = model.importReview!
        let parent = initial.deletingLastPathComponent()
        let files = try FileManager.default.contentsOfDirectory(at: parent, includingPropertiesForKeys: nil)
        let sources = files.filter { $0.lastPathComponent.hasPrefix("import-fixture-") }
        precondition(sources.count == 1)
        let source = sources[0]
        let sameBytes = try Data(contentsOf: source)
        try sameBytes.write(to: source, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: source.path)
        precondition(!model.validateImportReview(substituted) && substituted.handle == nil)
        try FileManager.default.removeItem(at: source)
        model.cancelImport()

        select(.firefox)
        precondition(model.beginImportReview())
        precondition(model.importReview?.rows.map(\.blocked) == [false, false, true])
        model.cancelImport()
        select(.apple)
        precondition(model.beginImportReview())
        precondition(model.importReview?.rows.map(\.blocked) == [false, true, false])
        let locked = model.importReview!
        model.lock()
        precondition(locked.handle == nil && model.importReview == nil && originalSession.details(for: entryID) == nil)
    }

    @MainActor
    private static func checkImportCompetingSave(
        _ model: CreatedVaultModel, select: (ImportFixture) -> Void, library: CreatedVaultLibrary, vaultID: UUID,
        password: String
    ) throws -> (URL, Data) {
        model.password = password
        model.openWorkspace()
        select(.chrome)
        model.importPreset = .apple
        precondition(!model.beginImportReview())
        model.importPreset = .detect
        precondition(model.beginImportReview())
        let stale = model.importReview!
        let competitor = CreatedVaultModel(library: library)
        competitor.pickedVault = vaultID
        competitor.password = password
        competitor.openWorkspace()
        competitor.title = "Committed competing edit"
        competitor.add()
        precondition(competitor.save())
        let latest = competitor.latest!
        let headBytes = try Data(contentsOf: latest)
        competitor.lock()
        precondition(!model.validateImportReview(stale) && stale.handle == nil)
        model.lock()
        return (latest, headBytes)
    }

    @MainActor
    private static func checkChromeImportStage(
        _ model: CreatedVaultModel, select: (ImportFixture) -> Void, password: String, latest: URL
    ) {
        model.password = password
        model.openWorkspace()
        select(.chrome)
        precondition(model.beginImportReview())
        let exact = model.importReview!
        precondition(exact.rows.count == 4 && exact.rows[0].literal && exact.rows[0].separate && exact.rows[3].blocked)
        precondition(!String(describing: exact.rows).contains("0007"))
        model.importDecisions.picks = [0, 1]
        precondition(!model.stageImport(exact))
        model.importDecisions.confirmed = true
        precondition(model.stageImport(exact))
        precondition(exact.handle == nil && model.importResult?.contains("Staged 2 entries and skipped 2") == true)
        precondition(model.entries.count == 2 && model.latest == latest)
        select(.chrome)
        precondition(model.beginImportReview())
        model.importDecisions.picks = [0]
        model.importDecisions.confirmed = true
        precondition(!model.stageImport(model.importReview!))
        model.cancelImport()
        model.lock()
    }

    @MainActor
    private static func checkIndependentCSVImport(parent: URL, headBytes: Data) throws {
        if let interpreter = ProcessInfo.processInfo.environment["COMMONSAFE_IMPORT_NATIVE_PYTHON"] {
            let candidate = try Data(contentsOf: parent.appendingPathComponent("recoverable-draft"))
            let process = Process()
            process.executableURL = URL(fileURLWithPath: interpreter)
            process.arguments = ["fixtures/native-import-review/check_staging.py"]
            let pipe = Pipe()
            process.standardInput = pipe
            try process.run()
            for bytes in [headBytes, candidate] {
                var size = UInt32(bytes.count).littleEndian
                try pipe.fileHandleForWriting.write(contentsOf: withUnsafeBytes(of: &size) { Data($0) })
                try pipe.fileHandleForWriting.write(contentsOf: bytes)
            }
            try pipe.fileHandleForWriting.close()
            process.waitUntilExit()
            precondition(process.terminationStatus == 0)
        }
    }
}

extension SyntheticSyncHeadless {
    @MainActor
    static func checkNativeWorkbookImport() throws {
        let library = CreatedVaultLibrary(test: nil)!
        let directory = URL(
            fileURLWithPath: "/private/tmp/commonsafe-library-test." + library.testID()!.uuidString.lowercased()
        )
        defer { try? FileManager.default.removeItem(at: directory) }
        let password = "Fictional XLSX native fixture only"

        for (format, sheetIndex, kind) in [
            (ImportFixture.deflatedWorkbook, UInt32(1), "family"),
            (.storedWorkbook, UInt32(2), "other")
        ] {
            let model = CreatedVaultModel(library: library)
            model.vaultLabel = "Fictional workbook test \(kind)"
            model.password = password
            model.confirmation = password
            model.create()
            model.title = "Fictional worksheet sentinel"
            model.add()
            precondition(model.save())
            let vaultID = model.pickedVault!
            let first = model.latest!
            let firstBytes = try Data(contentsOf: first)
            let group = model.hierarchy!.groups.first!.id
            let scope = first.deletingLastPathComponent()

            func inspect() {
                model.startImport()
                model.importSource = format
                model.importGroup = group
                precondition(model.inspectImportWorkbook())
                precondition(model.importWorkbook?.sheets.map(\.label) == ["Synthetic Family", "Synthetic Other"])
                precondition(model.selectImportWorksheet(sheetIndex))
                precondition(model.importSheetHeaders.contains("Recovery Code"))
                precondition(model.beginImportReview())
            }

            try checkWorkbookSourceRefusals(model, inspect: inspect, sheetIndex: sheetIndex, scope: scope)

            let (latest, latestBytes) = try checkWorkbookCompetingSave(
                model, inspect: inspect, library: library, vaultID: vaultID, password: password
            )

            checkWorkbookStage(model, inspect: inspect, password: password, kind: kind)

            checkWorkbookReopen(library, vaultID: vaultID, password: password, kind: kind)

            let firstAgain = try Data(contentsOf: first)
            let headAgain = try Data(contentsOf: latest)
            precondition(firstAgain == firstBytes && headAgain == latestBytes)
            let candidate = try Data(contentsOf: scope.appendingPathComponent("recoverable-draft"))
            try checkIndependentWorkbookDraft(kind: kind, original: latestBytes, draft: candidate)
            print("PASS native \(kind) XLSX selection, explicit row review, encrypted staging and retained original")
        }
        print("PASS native wrong worksheet, malformed package, cancellation, source replacement and changed head")
    }

    @MainActor
    private static func checkWorkbookSourceRefusals(
        _ model: CreatedVaultModel, inspect: () -> Void, sheetIndex: UInt32, scope: URL
    ) throws {
        model.startImport()
        model.importSource = .malformedWorkbook
        precondition(!model.inspectImportWorkbook())
        inspect()
        let previousSheet = model.importReview!
        precondition(model.selectImportWorksheet(sheetIndex == 1 ? 2 : 1))
        precondition(previousSheet.handle == nil && !model.stageImport(previousSheet))
        precondition(!model.selectImportWorksheet(99) && !model.beginImportReview())
        precondition(model.selectImportWorksheet(sheetIndex) && model.beginImportReview())
        let substituted = model.importReview!
        let files = try FileManager.default.contentsOfDirectory(at: scope, includingPropertiesForKeys: nil)
            .filter { $0.lastPathComponent.hasPrefix("import-fixture-") }
        precondition(files.count == 1)
        let original = try Data(contentsOf: files[0])
        try original.write(to: files[0], options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: files[0].path)
        precondition(!model.validateImportReview(substituted) && substituted.handle == nil)
        try FileManager.default.removeItem(at: files[0])
        model.cancelImport()
    }

    @MainActor
    private static func checkWorkbookCompetingSave(
        _ model: CreatedVaultModel, inspect: () -> Void, library: CreatedVaultLibrary, vaultID: UUID, password: String
    ) throws -> (URL, Data) {
        inspect()
        let cancelled = model.importReview!
        model.cancelImport()
        precondition(cancelled.handle == nil && !model.stageImport(cancelled))
        inspect()
        let stale = model.importReview!
        let other = CreatedVaultModel(library: library)
        other.pickedVault = vaultID
        other.password = password
        other.openWorkspace()
        other.title = "Fictional workbook head change"
        other.add()
        precondition(other.save())
        let latest = other.latest!
        let latestBytes = try Data(contentsOf: latest)
        other.lock()
        precondition(!model.validateImportReview(stale) && stale.handle == nil)
        model.lock()
        return (latest, latestBytes)
    }

    @MainActor
    private static func checkWorkbookStage(
        _ model: CreatedVaultModel, inspect: () -> Void, password: String, kind: String
    ) {
        model.password = password
        model.openWorkspace()
        inspect()
        let review = model.importReview!
        precondition(!String(describing: review.rows).contains("00043820"))
        if kind == "family" {
            let formula = review.rows.first { $0.id == 7 }!
            precondition(formula.blocked && formula.flags & (64 | 128 | 256) == (64 | 128 | 256))
            model.importDecisions.picks = [7]
            model.importDecisions.confirmed = true
            precondition(!model.stageImport(review))
            model.importDecisions.picks = [1, 2]
            precondition(model.missingImportDecisions(review) == 1)
            model.importDecisions.confirmed = true
            precondition(!model.stageImport(review))
            model.importDecisions.separateAcknowledged = [1]
        } else {
            let literal = review.rows.first { $0.id == 1 }!
            precondition(literal.literal && !literal.blocked && literal.flags & 512 != 0)
            model.importDecisions.picks = [1]
            model.importDecisions.confirmed = true
            precondition(!model.stageImport(review))
            model.importDecisions.literalAcknowledged = [1]
        }
        precondition(!model.importDecisions.confirmed && model.missingImportDecisions(review) == 0)
        model.importDecisions.confirmed = true
        precondition(model.stageImport(review) && review.handle == nil)
        precondition(model.entries.count == 2)
        model.lock()
    }

    @MainActor
    private static func checkWorkbookReopen(
        _ library: CreatedVaultLibrary, vaultID: UUID, password: String, kind: String
    ) {
        let recovered = CreatedVaultModel(library: library)
        recovered.pickedVault = vaultID
        recovered.password = password
        recovered.openWorkspace(recovery: true)
        precondition(recovered.viewingRecovery && !recovered.canEdit)
        if kind == "family" {
            let bank = recovered.entries.first { $0.title == "Fixture Bank" }!
            let mail = recovered.entries.first { $0.title == "Fixture Mail" }!
            precondition(recovered.session?.password(for: bank.id) == "00043820")
            precondition(recovered.notes(for: mail) == "line one\nline two, \"quoted\"")
            precondition(recovered.entries.count == 4)
        } else {
            let router = recovered.entries.first { $0.title == "Fixture Router" }!
            precondition(recovered.session?.password(for: router.id) == "=literal-password-000")
            precondition(recovered.entries.count == 3)
        }
        recovered.lock()
    }
    private static func checkIndependentWorkbookDraft(kind: String, original: Data, draft: Data) throws {
        guard let executable = ProcessInfo.processInfo.environment["COMMONSAFE_NATIVE_XLSX_PYTHON"] else { return }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: executable)
        process.arguments = ["fixtures/spreadsheet-import/xlsx-packages/check_native_staging.py", kind]
        let pipe = Pipe()
        let finished = DispatchSemaphore(value: 0)
        process.terminationHandler = { _ in finished.signal() }
        process.standardInput = pipe
        try process.run()
        for bytes in [original, draft] {
            var size = UInt32(bytes.count).littleEndian
            try pipe.fileHandleForWriting.write(contentsOf: withUnsafeBytes(of: &size) { Data($0) })
            try pipe.fileHandleForWriting.write(contentsOf: bytes)
        }
        try pipe.fileHandleForWriting.close()
        guard finished.wait(timeout: .now() + .seconds(30)) == .success else {
            process.terminate()
            throw CocoaError(.fileReadUnknown)
        }
        precondition(process.terminationStatus == 0)
    }
}
