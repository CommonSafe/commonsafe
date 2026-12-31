// Runs with the test-only native editor and ordinary read-only opener.
extension SyntheticSyncHeadless {
    @MainActor
    static func checkCreatedVault() throws {
        var cleanupStatus: UInt8 = 1
        precondition(commonsafe_created_vault_new_with_cleanup_status(nil, 0, &cleanupStatus) == nil)
        precondition(cleanupStatus == 0)

        let password = "synthetic-" + UUID().uuidString
        let title = "Created entry " + UUID().uuidString
        let model = CreatedVaultModel(temporaryFixtures: true)
        model.password = password
        model.confirmation = password
        model.create()
        precondition(model.status == "New vault created. Add an entry or save an encrypted copy.")
        let firstSession = model.session!
        precondition(firstSession.entriesByGroup(matching: "")!.isEmpty)
        precondition(model.save())
        let blankURL = model.latest!
        defer {
            model.lock()
            try? FileManager.default.removeItem(at: blankURL.deletingLastPathComponent())
        }
        let blank = try Data(contentsOf: blankURL)
        let previousFixture = try Data(contentsOf: URL(fileURLWithPath: "fixtures/interop.kdbx"))
        precondition(blank != previousFixture)
        model.title = title
        model.add()
        let entry = model.entries.first!
        model.choose(entry)
        model.field = .username
        model.replacement = "synthetic-user"
        model.apply()
        model.field = .password
        model.replacement = "synthetic-entry-secret"
        model.apply()
        precondition(model.save())
        let editedURL = model.latest!
        let edited = try Data(contentsOf: editedURL)
        let original = try Data(contentsOf: blankURL)
        precondition(original == blank && editedURL != blankURL)
        precondition(edited.range(of: Data("synthetic-entry-secret".utf8)) == nil)
        let ordinary = checkCreatedReadOnlyReopen(
            model, firstSession: firstSession, entry: entry, password: password, edited: edited
        )
        precondition(ordinary.entriesByGroup(matching: title)!.values.joined().first?.id == entry.id)
        try checkCreatedEditingResume(model, password: password, entry: entry, editedURL: editedURL, edited: edited)
        try checkCreatedWorkspaceRestart(model, password: password, entry: entry, editedURL: editedURL, edited: edited)
        print("PASS native private workspace-code reopen, caller password, edit and save")
        print(
            "PASS new encrypted KDBX, caller-chosen password, same-session add/edit, retained " +
            "snapshots and read-only reopen"
        )
    }

    @MainActor
    private static func checkCreatedReadOnlyReopen(
        _ model: CreatedVaultModel, firstSession: VaultSession,
        entry: EntrySummary, password: String, edited: Data
    ) -> VaultSession {
        model.lock()
        precondition(firstSession.password(for: entry.id) == nil)
        model.password = "incorrect-synthetic-password"
        model.reopen()
        precondition(model.session == nil)
        model.password = password
        model.reopen()
        let reopened = model.session!
        precondition(reopened.details(for: entry.id)?.username == "synthetic-user")
        precondition(reopened.password(for: entry.id) == "synthetic-entry-secret")
        precondition(commonsafe_can_edit(reopened.handle) == 0)
        model.title = "refused entry"
        model.add()
        precondition(model.entries.count == 1)
        precondition(!model.save())
        let ordinary = VaultSession(database: edited, password: password)!
        precondition(commonsafe_can_edit(ordinary.handle) == 0)
        return ordinary
    }

    @MainActor
    private static func checkCreatedEditingResume(
        _ model: CreatedVaultModel, password: String, entry: EntrySummary, editedURL: URL, edited: Data
    ) throws {
        model.lock()
        model.password = "incorrect-synthetic-password"
        model.resumeEditing()
        precondition(model.session == nil)
        model.password = password
        model.resumeEditing()
        let resumed = model.session!
        precondition(commonsafe_can_edit(resumed.handle) == 1)
        model.choose(model.entries.first!)
        model.field = .username
        model.replacement = "resumed-user"
        model.apply()
        precondition(model.save())
        let resumedBytes = try Data(contentsOf: model.latest!)
        let stillEdited = try Data(contentsOf: editedURL)
        precondition(stillEdited == edited)
        let resumedReadOnly = VaultSession(database: resumedBytes, password: password)!
        precondition(resumedReadOnly.details(for: entry.id)?.username == "resumed-user")
        precondition(commonsafe_can_edit(resumedReadOnly.handle) == 0)
    }

    @MainActor
    private static func checkCreatedWorkspaceRestart(
        _ model: CreatedVaultModel, password: String, entry: EntrySummary, editedURL: URL, edited: Data
    ) throws {
        let code = model.savedCode!
        model.lock()
        let restarted = CreatedVaultModel(temporaryFixtures: true)
        restarted.workspaceCode = code
        restarted.password = "wrong-synthetic-password"
        restarted.openWorkspace()
        precondition(restarted.session == nil)
        restarted.password = password
        restarted.openWorkspace()
        let verifiedWorkspace = restarted.session!
        precondition(commonsafe_can_edit(verifiedWorkspace.handle) == 1)
        precondition(verifiedWorkspace.details(for: entry.id)?.username == "resumed-user")
        restarted.title = "Entry from reopened workspace"
        restarted.add()
        precondition(restarted.entries.count == 2)
        precondition(restarted.save())
        restarted.lock()
        let preserved = try Data(contentsOf: editedURL)
        precondition(preserved == edited)
    }

    @MainActor
    static func exportCreatedVault(to destination: URL) throws {
        let model = CreatedVaultModel(temporaryFixtures: true)
        let password = "CommonSafe Reader Check 2026!"
        model.password = password
        model.confirmation = password
        model.create()
        precondition(model.session != nil)
        model.title = "CommonSafe disposable reader check"
        model.add()
        model.choose(model.entries.first!)
        model.field = .username
        model.replacement = "synthetic-reader"
        model.apply()
        model.field = .password
        model.replacement = "Fixture entry only - 2026"
        model.apply()
        precondition(model.save())
        let source = model.latest!
        defer {
            model.lock()
            try? FileManager.default.removeItem(at: source.deletingLastPathComponent())
        }
        try FileManager.default.copyItem(at: source, to: destination)
        let bytes = try Data(contentsOf: destination)
        let reopened = VaultSession(database: bytes, password: password)!
        let entry = reopened.entriesByGroup(matching: "CommonSafe disposable reader check")!.values.joined().first!
        precondition(reopened.details(for: entry.id)?.username == "synthetic-reader")
        precondition(reopened.password(for: entry.id) == "Fixture entry only - 2026")
        precondition(commonsafe_can_edit(reopened.handle) == 0)
        print("PASS exported new disposable KDBX for independent reader check")
    }

    @MainActor
    static func checkLibraryRelaunch() throws {
        let library = CreatedVaultLibrary(test: nil)!
        let id = library.testID()!
        let directory = URL(fileURLWithPath: "/private/tmp/commonsafe-library-test." + id.uuidString.lowercased())
        defer { try? FileManager.default.removeItem(at: directory) }

        let model = CreatedVaultModel(library: library)
        precondition(model.libraryRows.isEmpty)
        model.vaultLabel = "Disposable native library"
        model.password = "Synthetic library test password"
        model.confirmation = model.password
        model.create()
        precondition(model.session != nil)
        precondition(library.rows()!.isEmpty)
        model.title = "Before relaunch"
        model.add()
        model.title = "Delete after relaunch"
        model.add()
        model.choose(model.entries[1])
        model.field = .notes
        model.replacement = "Disposable note to clear after relaunch"
        model.apply()
        let entry = model.entries.first!
        model.choose(entry)
        model.field = .notes
        model.replacement = "First line\nSecond line •"
        model.apply()
        precondition(model.notes(for: entry) == "First line\nSecond line •")
        checkInitialLibraryCodeLifecycle(model, entry: entry)
        precondition(model.save())
        let first = model.latest!
        let original = try Data(contentsOf: first)
        let previous = model.session!
        model.lock()
        precondition(previous.entriesByGroup(matching: "") == nil)
        precondition(model.notes(for: entry) == nil && model.replacement.isEmpty && model.oneTimeCode == nil)
        precondition(previous.oneTimeCode(for: entry.id, at: 59).1 == nil)
        let supportRoot = directory.appendingPathComponent(
            "Library/Application Support/CommonSafe Synthetic Vault Library"
        )
        precondition(first.deletingLastPathComponent().deletingLastPathComponent() == supportRoot)
        precondition(model.libraryRows.map(\.label) == ["Disposable native library"])

        try verifyLocalLibraryRelaunch(command: "--resume-test-library", id: id)
        let unchanged = try Data(contentsOf: first)
        precondition(unchanged == original)
        print(
            "PASS native named library restart, field edits and TOTP lifecycle, stale session, " +
            "add/delete and encrypted backup"
        )
    }

    @MainActor
    private static func checkInitialLibraryCodeLifecycle(_ model: CreatedVaultModel, entry: EntrySummary) {
        model.field = .totp
        model.replacement = "otpauth://totp/Synthetic?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&digits=8"
        model.apply()
        model.showCode(at: 59)
        precondition(model.oneTimeCode?.value == "94287082")
        precondition(model.oneTimeCode?.isCurrent(at: 59.5) == true)
        precondition(model.oneTimeCode?.isCurrent(at: 60) == false)
        let sampled = model.oneTimeCode!
        model.expireCode(sampled, sessionHandle: model.session!.handle, entryID: entry.id)
        precondition(model.oneTimeCode == nil)
        model.showCode(at: 59)
    }

    @MainActor
    static func resumeTestLibrary(_ id: UUID) throws {
        let library = CreatedVaultLibrary(test: id)!
        let model = CreatedVaultModel(library: library)
        precondition(model.libraryRows.map(\.label) == ["Disposable native library"])
        model.pickedVault = model.libraryRows.first!.id
        model.password = "Incorrect synthetic password"
        model.openWorkspace()
        precondition(model.session == nil)
        model.password = "Synthetic library test password"
        model.openWorkspace()
        precondition(model.canEdit && model.entries.map(\.title) == ["Before relaunch", "Delete after relaunch"])
        let entry = model.entries[0]
        checkRestoredLibraryCodes(model, entry: entry)
        // Use the second entry for clearing/invalid notes so the first can
        // exercise TOTP removal at the exact eight-version budget.
        let disposable = model.entries[1]
        model.choose(disposable)
        model.field = .password
        model.replacement = "Unapplied synthetic value"
        model.field = .notes
        precondition(model.replacement.isEmpty)
        model.apply()
        precondition(model.notes(for: disposable) == "")
        model.replacement = "Invalid\rline"
        model.apply()
        precondition(model.notes(for: disposable) == "")
        model.choose(entry)
        let edits: [(EditField, String)] = [
            (.notes, "Updated notes\nSecond line"),
            (.username, "synthetic-name"),
            (.url, "https://example.invalid"),
            (.password, "Synthetic entry password")
        ]
        for (field, value) in edits {
            model.field = field
            model.replacement = value
            model.apply()
            precondition(model.replacement.isEmpty)
        }
        model.choose(model.entries[1])
        precondition(model.recycleSelectedEntry(model.entryTarget!))
        precondition(model.entries.map(\.title) == ["Before relaunch"])
        model.title = "After relaunch"
        model.add()
        precondition(model.save())
        let bytes = try Data(contentsOf: model.latest!)
        try verifyResumedLibraryChanges(model, entry: entry, bytes: bytes)
        let ordinary = VaultSession(database: bytes, password: "Synthetic library test password")!
        precondition(commonsafe_can_edit(ordinary.handle) == 0)
        precondition(ordinary.entriesByGroup(matching: "")!.values.joined().map(\.title).sorted() ==
                     ["After relaunch", "Before relaunch"])
    }

    @MainActor
    private static func checkRestoredLibraryCodes(_ model: CreatedVaultModel, entry: EntrySummary) {
        precondition(model.notes(for: entry) == "First line\nSecond line •")
        model.choose(entry)
        model.showCode(at: 59)
        precondition(model.oneTimeCode?.value == "94287082")
        model.choose(model.entries[1])
        precondition(model.oneTimeCode == nil)
        model.choose(entry)
        model.field = .totp
        model.replacement = "otpauth://totp/Synthetic?secret=invalid&digits=99"
        model.apply()
        precondition(model.replacement.isEmpty)
        model.showCode(at: 59)
        precondition(model.oneTimeCode?.value == "94287082")
        model.replacement = "otpauth://totp/Synthetic?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZA" +
            "&algorithm=SHA256&digits=8"
        model.apply()
        precondition(model.oneTimeCode == nil && model.replacement.isEmpty)
        model.showCode(at: 59)
        precondition(model.oneTimeCode?.value == "46119246")
    }

    @MainActor
    private static func verifyResumedLibraryChanges(
        _ model: CreatedVaultModel, entry: EntrySummary, bytes: Data
    ) throws {
        model.lock()
        model.password = "Synthetic library test password"
        model.openWorkspace()
        let savedEntry = model.entries.first { $0.id == entry.id }!
        precondition(model.notes(for: savedEntry) == "Updated notes\nSecond line")
        precondition(model.session?.details(for: savedEntry.id)?.username == "synthetic-name")
        precondition(model.session?.details(for: savedEntry.id)?.url == "https://example.invalid")
        precondition(model.session?.password(for: savedEntry.id) == "Synthetic entry password")
        model.choose(savedEntry)
        model.showCode(at: 59)
        precondition(model.oneTimeCode?.value == "46119246")
        let prior = model.latest!
        model.removeTotp()
        model.showCode(at: 59)
        precondition(model.oneTimeCode == nil)
        precondition(model.save())
        let retained = try Data(contentsOf: prior)
        precondition(retained == bytes)
        model.lock()
        model.password = "Synthetic library test password"
        model.openWorkspace()
        model.choose(model.entries.first { $0.id == entry.id }!)
        model.showCode(at: 59)
        precondition(model.oneTimeCode == nil && model.status == "This entry has no two-factor setup.")
    }
}
