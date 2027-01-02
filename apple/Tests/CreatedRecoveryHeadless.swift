extension SyntheticSyncHeadless {
    @MainActor
    static func checkRecoveryEligibility() throws {
        let library = CreatedVaultLibrary(test: nil)!
        let directory = URL(
            fileURLWithPath: "/private/tmp/commonsafe-library-test." + library.testID()!.uuidString.lowercased()
        )
        defer { try? FileManager.default.removeItem(at: directory) }
        let password = "Fictional recovery eligibility passphrase"
        let model = CreatedVaultModel(library: library)
        model.vaultLabel = "Fictional eligibility test vault"
        model.password = password
        model.confirmation = password
        model.create()
        model.title = "Fictional saved entry"
        model.add()
        precondition(model.save())
        let vault = model.pickedVault!
        let base = model.latest!
        let saved = try Data(contentsOf: base)
        model.title = "Fictional draft entry"
        model.add()
        precondition(model.saveRecoverableDraft())
        precondition(!model.beginRecoveryReview()) // Live applied edits still differ from the committed head.
        let draft = base.deletingLastPathComponent().appendingPathComponent("recoverable-draft")
        let recovery = try Data(contentsOf: draft)
        model.lock()
        model.password = password
        model.openWorkspace()
        precondition(model.beginRecoveryReview())
        let identified = model.recoveryReview!
        precondition(identified.summary.current_count == 1 && identified.summary.draft_count == 2)
        precondition(!model.checkRecoveryEligibility(identified))
        model.confirmRecoveryReview = true
        precondition(model.checkRecoveryEligibility(identified) && identified.handle == nil)
        precondition(model.entries.map(\.title) == ["Fictional saved entry"])
        checkRecoveryCancellationAndStaleReview(model, library: library, vault: vault, password: password)
        model.lock()
        model.password = password
        model.openWorkspace()
        precondition(!model.beginRecoveryReview())
        model.lock()
        model.password = password
        model.openWorkspace(recovery: true)
        precondition(model.viewingRecovery && !model.canEdit && !model.beginRecoveryReview())
        precondition(model.entries.map(\.title).sorted() == ["Fictional draft entry", "Fictional saved entry"])
        model.lock()
        let savedAgain = try Data(contentsOf: base)
        let recoveryAgain = try Data(contentsOf: draft)
        precondition(savedAgain == saved && recoveryAgain == recovery)
        print("PASS native exact recovery review confirmation, cancellation, newer head and read-only reopening")
        print("PASS committed ciphertext and separate recovery record remained byte-identical")
        try checkIndependentRecoveryEligibility(saved: saved, recovery: recovery)
    }

    @MainActor
    private static func checkRecoveryCancellationAndStaleReview(
        _ model: CreatedVaultModel, library: CreatedVaultLibrary, vault: UUID, password: String
    ) {
        precondition(model.beginRecoveryReview())
        let cancelled = model.recoveryReview!
        model.cancelRecoveryReview()
        precondition(cancelled.handle == nil && !model.checkRecoveryEligibility(cancelled))
        precondition(model.beginRecoveryReview())
        let stale = model.recoveryReview!
        let other = CreatedVaultModel(library: library)
        other.pickedVault = vault
        other.password = password
        other.openWorkspace()
        other.title = "Fictional later saved entry"
        other.add()
        precondition(other.save())
        other.lock()
        precondition(!model.validateRecoveryReview(stale) && stale.handle == nil)
    }

    @MainActor
    private static func checkIndependentRecoveryEligibility(saved: Data, recovery: Data) throws {
        if let interpreter = ProcessInfo.processInfo.environment["COMMONSAFE_RECOVERY_REVIEW_PYTHON"] {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: interpreter)
            process.arguments = ["fixtures/recovery-review/check_review.py"]
            let pipe = Pipe()
            process.standardInput = pipe
            try process.run()
            for bytes in [saved, recovery] {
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
    static func checkRecoveryAdoption() throws {
        let library = CreatedVaultLibrary(test: nil)!
        let directory = URL(
            fileURLWithPath: "/private/tmp/commonsafe-library-test." + library.testID()!.uuidString.lowercased()
        )
        defer { try? FileManager.default.removeItem(at: directory) }
        let password = "Fictional recovery eligibility passphrase"
        let model = CreatedVaultModel(library: library)
        model.vaultLabel = "Fictional atomic recovery vault"
        model.password = password
        model.confirmation = password
        model.create()
        model.title = "Fictional saved entry"
        model.add()
        precondition(model.save())
        let selected = model.pickedVault!
        let old = model.latest!
        let original = try Data(contentsOf: old)
        model.title = "Fictional draft entry"
        model.add()
        precondition(model.saveRecoverableDraft())
        let retained = old.deletingLastPathComponent().appendingPathComponent("recoverable-draft")
        let draft = try Data(contentsOf: retained)
        model.lock()
        model.password = password
        model.openWorkspace()
        let originalSession = model.session!
        let entryID = model.entries[0].id
        checkExplicitRecoveryAdoption(model, originalSession: originalSession, entryID: entryID)

        let fresh = CreatedVaultModel(library: library)
        fresh.pickedVault = selected
        fresh.password = password
        fresh.openWorkspace()
        precondition(fresh.canEdit && fresh.status.contains("matches the retained draft"))
        precondition(fresh.entries.map(\.title).sorted() == ["Fictional draft entry", "Fictional saved entry"])
        let new = fresh.latest!
        let newBytes = try Data(contentsOf: new)
        let oldBytes = try Data(contentsOf: old)
        let retainedBytes = try Data(contentsOf: retained)
        precondition(new != old && oldBytes == original && retainedBytes == draft)
        precondition(newBytes == draft.dropFirst(200))
        precondition(!fresh.beginRecoveryReview())
        fresh.lock()
        fresh.password = password
        fresh.openWorkspace(recovery: true)
        precondition(fresh.viewingRecovery && !fresh.canEdit && fresh.entries.count == 2)
        fresh.lock()
        print("PASS native one-time explicit adoption, session revocation, and authenticated restart diagnosis")
        print("PASS previous committed ciphertext and separate recovery record retained byte-identical")

        try checkIndependentRecoveryAdoption(oldBytes: oldBytes, retainedBytes: retainedBytes, newBytes: newBytes)
    }

    @MainActor
    private static func checkExplicitRecoveryAdoption(
        _ model: CreatedVaultModel, originalSession: VaultSession, entryID: UUID
    ) {
        precondition(model.beginRecoveryReview())
        let review = model.recoveryReview!
        precondition(!model.adoptRecoveryDraft(review))
        model.confirmRecoveryReview = true
        precondition(model.checkRecoveryEligibility(review, prepareAdoption: true))
        precondition(!model.adoptRecoveryDraft(review))
        model.confirmRecoveryAdoption = true
        precondition(model.adoptRecoveryDraft(review))
        precondition(review.handle == nil && model.session == nil && model.latest == nil)
        precondition(originalSession.details(for: entryID) == nil)
        precondition(!model.adoptRecoveryDraft(review))
    }

    @MainActor
    private static func checkIndependentRecoveryAdoption(oldBytes: Data, retainedBytes: Data, newBytes: Data) throws {
        if let interpreter = ProcessInfo.processInfo.environment["COMMONSAFE_RECOVERY_REVIEW_PYTHON"] {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: interpreter)
            process.arguments = ["fixtures/recovery-review/check_review.py", "adopted"]
            let pipe = Pipe()
            process.standardInput = pipe
            let finished = DispatchSemaphore(value: 0)
            process.terminationHandler = { _ in finished.signal() }
            try process.run()
            for bytes in [oldBytes, retainedBytes, newBytes] {
                var size = UInt32(bytes.count).littleEndian
                try pipe.fileHandleForWriting.write(contentsOf: withUnsafeBytes(of: &size) { Data($0) })
                try pipe.fileHandleForWriting.write(contentsOf: bytes)
            }
            try pipe.fileHandleForWriting.close()
            guard finished.wait(timeout: .now() + .seconds(20)) == .success else {
                process.terminate()
                throw CocoaError(.fileReadUnknown)
            }
            precondition(process.terminationStatus == 0)
        }
    }
}

extension SyntheticSyncHeadless {
    @MainActor
    static func checkPortableBackup(restore: Bool = false) throws {
        let library = CreatedVaultLibrary(test: nil)!
        let directory = URL(
            fileURLWithPath: "/private/tmp/commonsafe-library-test." + library.testID()!.uuidString.lowercased()
        )
        defer { try? FileManager.default.removeItem(at: directory) }
        let password = UUID().uuidString
        let model = CreatedVaultModel(library: library)
        model.vaultLabel = "Fictional secure backup"
        model.password = password
        model.confirmation = password
        model.create()
        precondition(!model.beginBackupReview())
        model.title = "Fictional saved entry"
        model.add()
        precondition(model.save())
        let saved = model.latest!
        let original = try Data(contentsOf: saved)
        let space = saved.deletingLastPathComponent()
        let draftURL = space.appendingPathComponent("recoverable-draft")
        let target = space.appendingPathComponent("portable-backup.kdbx")
        model.title = "Fictional unsaved entry"
        precondition(!model.beginBackupReview())
        model.add()
        precondition(!model.beginBackupReview() && model.saveRecoverableDraft())
        let draft = try Data(contentsOf: draftURL)
        checkBackupReviewRevocationAndCopy(model, target: target, password: password)

        let copy = try Data(contentsOf: target)
        try checkPortableCopy(
            savedFile: BackupFile(url: saved, bytes: original), copy: copy,
            recoveryFile: BackupFile(url: draftURL, bytes: draft), password: password
        )
        let restoredBytes = try restore ? checkPortableRestore(
            model, password: password,
            savedFile: BackupFile(url: saved, bytes: original),
            backupFile: BackupFile(url: target, bytes: copy),
            recoveryFile: BackupFile(url: draftURL, bytes: draft)
        ) : nil
        model.lock()
        print(
            "PASS native exact backup copy, clean-session confirmation, cancellation, lock, no " +
            "overwrite and read-only reopen"
        )
        print("PASS native committed ciphertext and existing recovery draft stayed byte-identical")

        try checkIndependentPortableBackup(
            [original, copy, draft] + (restoredBytes.map { [$0] } ?? []),
            password: password, restore: restore
        )
    }

    @MainActor
    private static func checkBackupReviewRevocationAndCopy(_ model: CreatedVaultModel, target: URL, password: String) {
        model.lock()
        precondition(!model.beginBackupReview())
        model.password = password
        model.openWorkspace()
        precondition(model.beginBackupReview())
        let cancelled = model.backupReview!
        precondition(!model.copyBackup(cancelled) && !model.closeIfSaved())
        model.cancelBackupReview()
        precondition(cancelled.handle == nil && !model.copyBackup(cancelled))
        precondition(!FileManager.default.fileExists(atPath: target.path))
        precondition(model.beginBackupReview())
        let locked = model.backupReview!
        model.lock()
        precondition(locked.handle == nil && !model.copyBackup(locked))
        model.password = password
        model.openWorkspace()
        precondition(model.beginBackupReview())
        model.confirmBackup = true
        precondition(model.copyBackup(model.backupReview!))
        precondition(!model.beginBackupReview())
    }

    @MainActor
    private static func checkPortableCopy(
        savedFile: BackupFile, copy: Data, recoveryFile: BackupFile, password: String
    ) throws {
        let (saved, original) = (savedFile.url, savedFile.bytes)
        let (draftURL, draft) = (recoveryFile.url, recoveryFile.bytes)
        let originalAfter = try Data(contentsOf: saved)
        let draftAfter = try Data(contentsOf: draftURL)
        precondition(copy == original && originalAfter == original && draftAfter == draft)
        precondition(VaultSession(database: copy, password: "wrong fictional fixture key") == nil)
        let readonly = VaultSession(database: copy, password: password)!
        precondition(commonsafe_can_edit(readonly.handle) == 0)
        precondition(
            readonly.entriesByGroup(matching: "")?.values.flatMap { $0 }.map { $0.title } == ["Fictional saved entry"]
        )
    }
    private struct BackupFile {
        let url: URL
        let bytes: Data
    }

    @MainActor
    private static func checkPortableRestore(
        _ model: CreatedVaultModel, password: String, savedFile: BackupFile, backupFile: BackupFile,
        recoveryFile: BackupFile
    ) throws -> Data {
        let (saved, target, draftURL) = (savedFile.url, backupFile.url, recoveryFile.url)
        let (original, copy, draft) = (savedFile.bytes, backupFile.bytes, recoveryFile.bytes)
        let space = saved.deletingLastPathComponent()
        precondition(model.beginBackupReview(restoring: true))
        let cancelledRestore = model.backupReview!
        precondition(!model.copyBackup(cancelledRestore))
        model.cancelBackupReview()
        precondition(!model.copyBackup(cancelledRestore))
        precondition(model.beginBackupReview(restoring: true))
        let lockedRestore = model.backupReview!
        model.lock()
        precondition(!model.copyBackup(lockedRestore))
        model.password = password
        model.openWorkspace()
        precondition(model.beginBackupReview(restoring: true))
        let confirmedRestore = model.backupReview!
        model.confirmBackup = true
        precondition(model.copyBackup(confirmedRestore))
        precondition(confirmedRestore.handle == nil && !model.copyBackup(confirmedRestore))
        let restored = model.restoredBackup!
        precondition(restored.lastPathComponent == "restored.kdbx")
        let restoreRoot = restored.deletingLastPathComponent()
        precondition(
            restoreRoot != space && restoreRoot.deletingLastPathComponent() == space.deletingLastPathComponent()
        )
        let files = try FileManager.default.contentsOfDirectory(atPath: restoreRoot.path)
        precondition(files == ["restored.kdbx"])
        let bytes = try Data(contentsOf: restored)
        precondition(bytes == copy && VaultSession(database: bytes, password: "wrong fixture key") == nil)
        let reopened = VaultSession(database: bytes, password: password)!
        precondition(commonsafe_can_edit(reopened.handle) == 0)
        precondition(
            reopened.entriesByGroup(matching: "")?.values.flatMap { $0 }
                .map { $0.title } == ["Fictional saved entry"]
        )
        let after = try [saved, target, draftURL].map { try Data(contentsOf: $0) }
        precondition(after == [original, copy, draft])
        print(
            "PASS native one-time restore, lock and cancellation refusal, distinct read-only " +
            "workspace, no inherited draft"
        )
        return bytes
    }

    private static func checkIndependentPortableBackup(
        _ snapshots: [Data], password: String, restore: Bool
    ) throws {
        if let executable = ProcessInfo.processInfo.environment["COMMONSAFE_PORTABLE_BACKUP_PYTHON"] {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: executable)
            process.arguments = ["fixtures/recovery-review/check_portable_backup.py"] + (restore ? ["restore"] : [])
            let pipe = Pipe()
            let finished = DispatchSemaphore(value: 0)
            process.terminationHandler = { _ in finished.signal() }
            process.standardInput = pipe
            try process.run()
            // The per-test fictional key is sent only through this private pipe.
            for bytes in [Data(password.utf8)] + snapshots {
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
}
