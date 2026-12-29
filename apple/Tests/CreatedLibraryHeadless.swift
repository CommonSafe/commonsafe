extension SyntheticSyncHeadless {
    @MainActor
    static func checkPrivateLibraryLifecycle() async throws {
        let library = CreatedVaultLibrary(test: nil)!
        let directory = URL(
            fileURLWithPath: "/private/tmp/commonsafe-library-test." + library.testID()!.uuidString.lowercased()
        )
        defer { try? FileManager.default.removeItem(at: directory) }
        let password = "Synthetic lifecycle library password"
        let fakeFile = directory.appendingPathComponent("never-read.txt")

        func create(_ label: String) -> CreatedVaultModel {
            let model = CreatedVaultModel(library: library)
            model.vaultLabel = label
            model.password = password
            model.confirmation = password
            model.create()
            model.title = "Identical display title"
            model.add()
            precondition(model.save())
            model.choose(model.entries[0])
            return model
        }

        var first: CreatedVaultModel? = create("Fixture one")
        let second = create("Fixture two")
        let firstSession = first!.session!
        let secondSession = second.session!
        let firstEntry = first!.entries[0]
        let secondEntry = second.entries[0]
        let firstFile = first!.latest!
        let secondFile = second.latest!
        let firstBytes = try Data(contentsOf: firstFile)
        let secondBytes = try Data(contentsOf: secondFile)
        precondition(firstFile != secondFile && firstEntry.id != secondEntry.id)

        await checkAttachmentRequestIsolation(first!, second: second, fakeFile: fakeFile)
        let latestSecond = second.latest!
        let latestSecondBytes = try Data(contentsOf: latestSecond)

        let switched = await checkLockedEditorSwitch(
            first!, initial: (firstSession, firstEntry),
            destination: LibraryEditor(model: second, session: secondSession, entry: secondEntry),
            password: password, fakeFile: fakeFile
        )

        // This instance has made no edits to its newly opened vault.
        first = nil
        precondition(switched.details(for: secondEntry.id) == nil)
        precondition(secondSession.details(for: secondEntry.id) != nil)
        second.lock()
        precondition(secondSession.details(for: secondEntry.id) == nil)
        let before = try Data(contentsOf: firstFile)
        let prior = try Data(contentsOf: secondFile)
        let current = try Data(contentsOf: latestSecond)
        precondition(before == firstBytes && prior == secondBytes && current == latestSecondBytes)
        precondition(library.rows()?.count == 2)
        print("PASS private library editor switch, stale attachment rejection, and clean close without file removal")
    }

    private struct LibraryEditor {
        let model: CreatedVaultModel
        let session: VaultSession
        let entry: EntrySummary
    }

    @MainActor
    private static func checkLockedEditorSwitch(
        _ first: CreatedVaultModel, initial: (session: VaultSession, entry: EntrySummary),
        destination: LibraryEditor,
        password: String, fakeFile: URL
    ) async -> VaultSession {
        let pending = first.beginAttachmentImport(first.attachments!, selection: nil)!
        first.lock()
        let rejectedAfterLock = await first.completeAttachmentImport(pending, url: fakeFile) { _ in
            preconditionFailure("Lock must revoke the pending request before any file read.")
        }
        precondition(!rejectedAfterLock && initial.session.details(for: initial.entry.id) == nil)
        precondition(destination.session.details(for: destination.entry.id) != nil)
        first.refreshLibrary()
        first.pickedVault = UUID(uuidString: destination.model.savedCode!)!
        first.password = password
        first.openWorkspace()
        first.choose(first.entries[0])
        let switched = first.session!
        precondition(switched.handle != initial.session.handle && switched.handle != destination.session.handle)
        precondition(first.selected?.id == destination.entry.id)
        let rejectedAfterSwitch = await first.completeAttachmentImport(pending, url: fakeFile) { _ in
            preconditionFailure("A prior request must not read through a reopened editor.")
        }
        precondition(!rejectedAfterSwitch && first.attachments?.items.isEmpty == true)
        return switched
    }

    @MainActor
    private static func checkAttachmentRequestIsolation(
        _ firstModel: CreatedVaultModel, second: CreatedVaultModel, fakeFile: URL
    ) async {
        let wrongVault = firstModel.beginAttachmentImport(firstModel.attachments!, selection: nil)!
        let rejectedInOtherVault = await second.completeAttachmentImport(wrongVault, url: fakeFile) { _ in
            preconditionFailure("A request from a different vault must not read a file.")
        }
        precondition(!rejectedInOtherVault)
        firstModel.cancelAttachmentImport(wrongVault)

        let staleRevision = second.beginAttachmentImport(second.attachments!, selection: nil)!
        let rejectedAfterRevision = await second.completeAttachmentImport(staleRevision, url: fakeFile) { _ in
            await second.toggleFavorite()
            return Data([1])
        }
        precondition(!rejectedAfterRevision && second.attachments?.items.isEmpty == true)
        precondition(second.save())
    }
}

extension SyntheticSyncHeadless {
    @MainActor
    static func checkDirtyClose() throws {
        let library = CreatedVaultLibrary(test: nil)!
        let directory = URL(
            fileURLWithPath: "/private/tmp/commonsafe-library-test." + library.testID()!.uuidString.lowercased()
        )
        defer { try? FileManager.default.removeItem(at: directory) }
        let password = "Synthetic dirty close password"
        let model = CreatedVaultModel(library: library)
        model.vaultLabel = "Fixture with unsaved edits"
        model.password = password
        model.confirmation = password
        model.create()
        precondition(model.session != nil && !model.closeIfSaved())
        model.title = "Saved entry"
        model.add()
        precondition(model.save())
        let first = model.latest!
        let original = try Data(contentsOf: first)
        let id = model.pickedVault!
        let entry = model.entries[0]
        checkPendingNotesPreventClose(model, entry: entry)

        let oldSession = model.session!
        precondition(model.save())
        let saved = model.latest!
        let savedBytes = try Data(contentsOf: saved)
        precondition(first != saved && savedBytes != original)
        precondition(model.closeIfSaved())
        precondition(model.session == nil && oldSession.details(for: entry.id) == nil)
        model.password = password
        model.pickedVault = id
        model.openWorkspace()
        precondition(model.notes(for: model.entries[0]) == "Synthetic pending notes")

        let (latest, latestBytes) = try checkDirtyCloseConflict(model, library: library, id: id,
                                                               password: password, entry: entry)

        let restored = CreatedVaultModel(library: library)
        restored.pickedVault = id
        restored.password = password
        restored.openWorkspace()
        precondition(restored.notes(for: entry) == "Synthetic pending notes")
        precondition(restored.entries.contains { $0.title == "Competing saved entry" })
        precondition(restored.closeIfSaved())
        let oldBytes = try Data(contentsOf: first)
        let previousBytes = try Data(contentsOf: saved)
        let headBytes = try Data(contentsOf: latest)
        precondition(oldBytes == original && previousBytes == savedBytes && headBytes == latestBytes)
        print("PASS dirty Back keeps pending input and applied edits, even after a stale save")
        print("PASS successful save permits clean close, and security lock revokes unresolved drafts")
    }

    @MainActor
    private static func checkPendingNotesPreventClose(_ model: CreatedVaultModel, entry: EntrySummary) {
        model.choose(entry)
        model.field = .notes
        model.replacement = "Synthetic pending notes"
        precondition(!model.closeIfSaved() && model.replacement == "Synthetic pending notes")
        model.apply()
        precondition(!model.closeIfSaved() && model.notes(for: entry) == "Synthetic pending notes")

    }

    @MainActor
    private static func checkDirtyCloseConflict(
        _ model: CreatedVaultModel, library: CreatedVaultLibrary, id: UUID,
        password: String, entry: EntrySummary
    ) throws -> (URL, Data) {
        let competitor = CreatedVaultModel(library: library)
        competitor.pickedVault = id
        competitor.password = password
        competitor.openWorkspace()
        competitor.title = "Competing saved entry"
        competitor.add()
        precondition(competitor.save())
        let latest = competitor.latest!
        let latestBytes = try Data(contentsOf: latest)
        competitor.lock()

        model.choose(model.entries[0])
        model.field = .notes
        model.replacement = "Synthetic unresolved notes"
        model.apply()
        precondition(!model.save())
        precondition(!model.closeIfSaved())
        precondition(model.notes(for: entry) == "Synthetic unresolved notes")
        let conflictedSession = model.session!
        model.replacement = "Synthetic unapplied input"
        model.lock()
        precondition(model.session == nil && model.replacement.isEmpty && model.notes(for: entry) == nil)
        precondition(conflictedSession.details(for: entry.id) == nil)
        precondition(model.status.contains("Unsaved changes were discarded."))
        model.lock()
        precondition(model.status.contains("Unsaved changes were discarded."))
        precondition(model.closeIfSaved())

        return (latest, latestBytes)
    }
}

extension SyntheticSyncHeadless {
    @MainActor
    static func checkEncryptedDraftRecovery() throws {
        let library = CreatedVaultLibrary(test: nil)!
        let id = library.testID()!
        let directory = URL(fileURLWithPath: "/private/tmp/commonsafe-library-test." + id.uuidString.lowercased())
        defer { try? FileManager.default.removeItem(at: directory) }
        let model = CreatedVaultModel(library: library)
        model.vaultLabel = "Synthetic encrypted draft"
        model.password = "Synthetic recoverable vault password"
        model.confirmation = model.password
        model.create()
        model.title = "Original entry"
        model.add()
        precondition(!model.saveRecoverableDraft())
        precondition(model.save())
        let original = model.latest!
        let originalBytes = try Data(contentsOf: original)
        model.title = "Draft entry"
        precondition(!model.saveRecoverableDraft())
        model.add()
        let handle = model.session!
        precondition(model.saveRecoverableDraft())
        precondition(model.latest == original && model.closeIfSaved())
        precondition(handle.entriesByGroup(matching: "") == nil && model.replacement.isEmpty)

        try verifyLocalLibraryRelaunch(command: "--reopen-recovery-library", id: id)
        let unchanged = try Data(contentsOf: original)
        precondition(unchanged == originalBytes)
        model.password = "Synthetic recoverable vault password"
        model.openWorkspace(recovery: true)
        let recovery = model.session!
        precondition(model.viewingRecovery && !model.discardRecoverableDraft(session: handle.handle))
        precondition(model.discardRecoverableDraft(session: recovery.handle))
        precondition(model.session == nil && recovery.entriesByGroup(matching: "") == nil)
        model.password = "Synthetic recoverable vault password"
        model.openWorkspace(recovery: true)
        precondition(model.session == nil)
        model.password = "Synthetic recoverable vault password"
        model.openWorkspace()
        precondition(model.entries.map(\.title) == ["Original entry"] && model.canEdit)
        model.lock()
        let afterDiscard = try Data(contentsOf: original)
        precondition(afterDiscard == originalBytes)
        print("PASS save and confirmed discard of an exact recovery session preserve committed ciphertext")
    }

    @MainActor
    private static func verifyLocalLibraryRelaunch(command: String, id: UUID) throws {
        let child = Process()
        child.executableURL = URL(fileURLWithPath: CommandLine.arguments[0])
        child.arguments = [command, id.uuidString]
        let finished = DispatchSemaphore(value: 0)
        child.terminationHandler = { _ in finished.signal() }
        try child.run()
        guard finished.wait(timeout: .now() + .seconds(25)) == .success else {
            child.terminate()
            throw CocoaError(.fileReadUnknown)
        }
        precondition(child.terminationStatus == 0)
    }

    @MainActor
    static func checkRecoveredLibrary(_ id: UUID) throws {
        let library = CreatedVaultLibrary(test: id)!
        let model = CreatedVaultModel(library: library)
        precondition(model.libraryRows.count == 1)
        model.password = "Synthetic wrong recoverable password"
        model.openWorkspace(recovery: true)
        precondition(model.session == nil)
        model.password = "Synthetic recoverable vault password"
        model.openWorkspace()
        precondition(model.entries.map(\.title) == ["Original entry"] && model.canEdit)
        model.lock()
        model.password = "Synthetic recoverable vault password"
        model.openWorkspace(recovery: true)
        precondition(model.entries.map(\.title) == ["Draft entry", "Original entry"] && !model.canEdit)
        precondition(!model.save() && !model.saveRecoverableDraft())
        let old = model.session!
        model.lock()
        precondition(old.entriesByGroup(matching: "") == nil)
        print("PASS fresh Mac process opens only the explicitly selected draft and keeps it read-only")
    }
}
