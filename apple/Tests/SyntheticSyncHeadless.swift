// Compiled with the app's session and editor model definitions.
@main
struct SyntheticSyncHeadless {
    @MainActor
    static func main() async throws {
        let arguments = Array(CommandLine.arguments.dropFirst())
        switch arguments.count {
        case 0:
            try await checkAggregateFixtures()
        case 1:
            try await runNamedCheck(arguments[0])
        case 2:
            try runRestartOrExport(arguments[0], value: arguments[1])
        default:
            throw CocoaError(.featureUnsupported)
        }
    }

    @MainActor
    private static func runNamedCheck(_ name: String) async throws {
        let checks: [String: @MainActor () async throws -> Void] = [
            "--check-native-resource-lifetime": {
                checkNativeResourceLifetime()
                try checkCreatedCustomFields()
                try await checkCreatedAttachments()
            },
            "--check-created-vault": { try checkCreatedVault() },
            "--check-created-email-favorite": { try checkCreatedEmailAndFavorite() },
            "--check-created-organization": { try checkCreatedOrganization() },
            "--check-created-history-recycle": { try await checkCreatedHistoryAndRecycle() },
            "--check-created-icons": { try checkCreatedIcons() },
            "--check-created-library-relaunch": { try checkLibraryRelaunch() },
            "--check-password-policy": { try checkPasswordPolicy() },
            "--check-portable-restore": { try checkPortableBackup(restore: true) },
            "--check-portable-backup": { try checkPortableBackup() },
            "--check-recovery-adoption": { try checkRecoveryAdoption() },
            "--check-recovery-eligibility": { try checkRecoveryEligibility() },
            "--check-native-authenticator": { try checkNativeAuthenticator() },
            "--check-native-xlsx": { try checkNativeWorkbookImport() },
            "--check-native-multi-import": { try checkNativeMultiImport() },
            "--check-native-import": { try checkNativeImport() },
            "--check-native-merge": { try await checkNativeMerge() },
            "--check-vault-checkup": { try checkNativeVaultCheckup() },
            "--check-encrypted-recovery": { try checkEncryptedDraftRecovery() },
            "--check-dirty-close": { try checkDirtyClose() },
            "--check-multi-vault-lifecycle": { try await checkMultiVaultLifecycle() }
        ]
        guard let check = checks[name] else { throw CocoaError(.featureUnsupported) }
        try await check()
    }

    @MainActor
    private static func checkMultiVaultLifecycle() async throws {
        let fixture = try Data(contentsOf: URL(fileURLWithPath: "fixtures/interop.kdbx"))
        let left = try prepare("synthetic lifecycle one", fixture)
        let right = try prepare("synthetic lifecycle two", fixture)
        let leftSession = left.unlock(password: "commonsafe-test")!
        let rightSession = right.unlock(password: "commonsafe-test")!
        let one = leftSession.entriesByGroup(matching: "Interop")!.values.joined().first!
        let two = rightSession.entriesByGroup(matching: "Interop")!.values.joined().first!
        precondition(one.id == two.id && one.title == two.title && leftSession.handle != rightSession.handle)
        precondition(leftSession.password(for: one.id) == "synthetic lifecycle one")
        precondition(rightSession.password(for: one.id) == "synthetic lifecycle two")
        commonsafe_synthetic_lock(left.editor)
        precondition(leftSession.password(for: one.id) == nil)
        precondition(rightSession.password(for: one.id) == "synthetic lifecycle two")
        commonsafe_synthetic_lock(right.editor)
        precondition(rightSession.password(for: one.id) == nil)
        try await checkPrivateLibraryLifecycle()
        print("PASS independent synthetic vaults with identical entry IDs, lock and clean close")
    }

    @MainActor
    private static func runRestartOrExport(_ command: String, value: String) throws {
        switch command {
        case "--export-created-vault":
            try exportCreatedVault(to: URL(fileURLWithPath: value))
        case "--reopen-recovery-library":
            guard let id = UUID(uuidString: value) else { throw CocoaError(.fileReadCorruptFile) }
            try checkRecoveredLibrary(id)
        case "--resume-test-library":
            guard let id = UUID(uuidString: value) else { throw CocoaError(.fileReadCorruptFile) }
            try resumeTestLibrary(id)
        default:
            throw CocoaError(.featureUnsupported)
        }
    }

    @MainActor
    private static func checkAggregateFixtures() async throws {
        let fixture = try Data(contentsOf: URL(fileURLWithPath: "fixtures/interop.kdbx"))
        let first = try prepare("synthetic-sync-alpha", fixture)
        let second = try prepare("synthetic-sync-beta", fixture)

        // Each state query reopens the private on-disk records.
        precondition(commonsafe_synthetic_sync_state(first.editor) == 1)
        precondition(commonsafe_synthetic_sync_state(second.editor) == 1)
        precondition(commonsafe_synthetic_sync_observe_peer(first.editor, second.editor) == 2)
        precondition(commonsafe_synthetic_sync_observe_peer(second.editor, first.editor) == 2)
        precondition(commonsafe_synthetic_sync_state(first.editor) == 2)
        precondition(commonsafe_synthetic_sync_state(second.editor) == 2)

        try checkSaved(first, fixture, "synthetic-sync-alpha")
        try checkSaved(second, fixture, "synthetic-sync-beta")
        try recoverReorderedSiblings(first, second, fixture)
        try reviewAndRecover(fixture)
        try mergeDisjointEntries()
        try checkCreatedVault()
        try checkCreatedEmailAndFavorite()
        try checkCreatedOrganization()
        try checkCreatedCustomFields()
        try await checkCreatedAttachments()
        try await checkCreatedHistoryAndRecycle()
        try checkCreatedIcons()
        try checkLibraryRelaunch()
        try checkDirtyClose()
        try await checkPrivateLibraryLifecycle()
        try checkEncryptedDraftRecovery()
        #if COMMONSAFE_SYNC_LIFECYCLE_FIXTURE
        try checkOfflineFirstLifecycle(fixture)
        #endif
        print("PASS separate merged KDBX reopens both disjoint edits and preserves originals")
        print(
            "PASS locked synthetic comparison and explicit recovery preserve overlapping edits and delete-versus-edit"
        )
        print(
            "PASS two native synthetic edits, recovery reopen, retained sibling conflicts, and read-only saved copies"
        )
    }

}

extension SyntheticSyncHeadless {
    #if COMMONSAFE_SYNC_LIFECYCLE_FIXTURE
    @MainActor
    private static func checkOfflineFirstLifecycle(_ fixture: Data) throws {
        let model = SyntheticEditorModel()
        let local = try saveBranch(model, password: "fixture pending local")
        let peer = try prepare("fixture independently verified sibling", fixture)
        precondition(commonsafe_synthetic_sync_stage(local.editor) == 1)
        let candidate = try Data(contentsOf: local.artifact(0)!)
        let sibling = try Data(contentsOf: peer.artifact(0)!)
        model.password = "commonsafe-test"
        model.unlock()
        precondition(model.session != nil)
        func check(_ event: FixtureSyncTrigger, _ mode: UInt32, _ now: UInt64, _ version: UInt64,
                   _ state: Int32, _ metadata: UInt32, _ media: UInt32, _ peers: UInt32 = 0) {
            let result = model.fixtureSync(event, mode: mode, now: now, version: version, peer: peer)!
            precondition(result.state == state && result.metadata_reads == metadata &&
                         result.media_reads == media && result.retained_peers == peers)
        }
        check(.open, 0, 0, 1, 4, 2, 1)
        check(.resume, 0, 1, 1, 2, 1, 0)
        check(.activeTick, 0, 2, 1, 1, 0, 0)
        check(.activeTick, 0, 46, 1, 2, 1, 0)
        check(.reconnect, 3, 47, 2, 13, 2, 1)
        check(.reconnect, 12, 48, 2, 14, 1, 1)
        check(.reconnect, 9, 49, 2, 15, 2, 1)
        check(.reconnect, 6, 54, 2, 3, 1, 0)
        check(.reconnect, 0, 55, 1, 1, 0, 0)
        check(.reconnect, 5, 64, 2, 8, 1, 0)
        check(.activeTick, 0, 105, 1, 1, 0, 0)
        check(.resume, 7, 106, 2, 9, 1, 0)
        check(.reconnect, 8, 107, 2, 10, 1, 0)
        check(.reconnect, 13, 108, 2, 12, 1, 0)
        check(.reconnect, 14, 109, 2, 12, 0, 0)
        check(.reconnect, 15, 110, 2, 8, 0, 0)
        check(.reconnect, 11, 111, 2, 11, 1, 1)
        check(.reconnect, 2, 112, 2, 6, 2, 1, 1)
        check(.activeTick, 2, 157, 2, 2, 1, 0, 1)
        check(.reconnect, 1, 158, 3, 6, 2, 1, 1)
        // Same version with a different digest must stop before media.
        check(.reconnect, 12, 159, 3, 15, 1, 0, 1)
        check(.reconnect, 16, 164, 4, 14, 1, 0, 1)
        check(.reconnect, 17, 165, 4, 14, 1, 0, 1)
        check(.reconnect, 18, 166, 4, 14, 1, 0, 1)
        check(.reconnect, 19, 167, 4, 14, 1, 0, 1)
        check(.reconnect, 20, 168, 4, 8, 1, 0, 1)
        check(.reconnect, 21, 169, 4, 15, 2, 1, 1)
        check(.reconnect, 22, 179, 4, 11, 2, 1, 1)
        // A changed version with the same bytes must be checked again.
        check(.reconnect, 1, 180, 4, 6, 2, 1, 1)
        check(.resume, 1, 181, 4, 2, 1, 0, 1)

        model.lockOnDeactivate()
        check(.activeTick, 0, 200, 1, 11, 0, 0)
        model.password = "commonsafe-test"
        model.unlock()
        check(.open, 4, 201, 4, 7, 1, 0, 1)
        let reopened = model.session!
        let entry = model.groups.values.joined().first!
        precondition(commonsafe_can_edit(reopened.handle) == 0)
        precondition(reopened.password(for: entry.id) == "fixture pending local")
        model.lock()

        precondition(commonsafe_synthetic_sync_state(local.editor) == 2)
        let retained = try [local.artifact(0)!, local.artifact(1)!, peer.artifact(0)!].map { try Data(contentsOf: $0) }
        precondition(retained == [candidate, fixture, sibling])
        print("PASS native exact-file JSON metadata, lifecycle, conflict and offline encrypted reopen")
    }
    #endif

    @MainActor
    private static func recoverReorderedSiblings(
        _ first: DisposableVault, _ second: DisposableVault, _ fixture: Data
    ) throws {
        let third = try prepare("synthetic-sync-gamma", fixture)
        let originalBytes = try [first, second, third].map { try Data(contentsOf: $0.artifact(0)!) }

        for (local, peers) in [(third, [first, second, first]), (second, [third, first, third])] {
            for peer in peers {
                precondition(commonsafe_synthetic_sync_observe_peer(local.editor, peer.editor) == 2)
            }
            precondition(commonsafe_synthetic_sync_state(local.editor) == 2)
            for peer in peers.prefix(2) {
                precondition(commonsafe_synthetic_sync_recover(local.editor, peer.editor, 3) == nil)
                guard let result = commonsafe_synthetic_sync_recover(local.editor, peer.editor, 2) else {
                    throw CocoaError(.fileReadCorruptFile)
                }
                let recovered = DisposableVault(recovered: result)
                let expected = peer === first ? "synthetic-sync-alpha"
                    : peer === second ? "synthetic-sync-beta" : "synthetic-sync-gamma"
                let recoveredBytes = try Data(contentsOf: recovered.artifact(0)!)
                let peerBytes = try Data(contentsOf: peer.artifact(0)!)
                precondition(recoveredBytes == peerBytes)
                try checkSaved(recovered, fixture, expected)
            }
        }
        let after = try [first, second, third].map { try Data(contentsOf: $0.artifact(0)!) }
        precondition(after == originalBytes)
        print("PASS repeated and reordered synthetic siblings remain separately recoverable")
    }

    @MainActor
    private static func reviewAndRecover(_ fixture: Data) throws {
        let model = SyntheticEditorModel()
        let first = try saveBranch(model, password: "comparison-a")
        let firstBytes = try Data(contentsOf: first.artifact(0)!)
        model.keepForComparison()
        precondition(!model.recover(preferComparisonCopy: true))
        let second = try saveBranch(model, password: "comparison-b")
        let secondBytes = try Data(contentsOf: second.artifact(0)!)
        precondition(commonsafe_synthetic_sync_recover(second.editor, first.editor, 2) == nil)
        model.password = "commonsafe-test"
        model.open(model.comparisonCopy)
        let preview = model.session!
        let previewEntry = preview.entriesByGroup(matching: "Interop")!.values.joined().first!
        precondition(commonsafe_can_edit(preview.handle) == 0)
        let deniedDeletion = withUnsafeBytes(of: previewEntry.id.uuid) { uuid in
            commonsafe_synthetic_delete_entry(first.editor, uuid.bindMemory(to: UInt8.self).baseAddress)
        }
        precondition(deniedDeletion == 1)
        precondition(preview.password(for: previewEntry.id) == "comparison-a")
        model.lock()
        precondition(preview.password(for: previewEntry.id) == nil)
        model.compareSavedCopies()
        precondition(model.comparisonRows.map(\.kind) == [.differentEdits])
        precondition(model.comparisonRows.map(\.title) == ["Interop"])
        precondition(!model.mergeDisjointCopies())
        precondition(model.recover(preferComparisonCopy: true))
        let recovered = model.recovered!
        let recoveredBytes = try Data(contentsOf: recovered.artifact(0)!)
        precondition(recoveredBytes == firstBytes)
        try checkSaved(recovered, fixture, "comparison-a")
        try checkSaved(first, fixture, "comparison-a")
        try checkSaved(second, fixture, "comparison-b")

        model.lockOnDeactivate()
        precondition(model.comparisonRows.isEmpty)
        precondition(!model.recover(preferComparisonCopy: false))
        let deleted = try saveBranch(model, password: nil)
        let deletedBytes = try Data(contentsOf: deleted.artifact(0)!)
        model.compareSavedCopies()
        precondition(model.comparisonRows.map(\.kind) == [.deletedInCurrentCopy])
        precondition(!model.mergeDisjointCopies())
        precondition(model.recover(preferComparisonCopy: false))
        let recoveredDeletion = model.recovered!
        let recoveredDeletionBytes = try Data(contentsOf: recoveredDeletion.artifact(0)!)
        precondition(recoveredDeletionBytes == deletedBytes)
        let reopened = recoveredDeletion.unlock(password: "commonsafe-test")!
        precondition(commonsafe_can_edit(reopened.handle) == 0)
        precondition(reopened.entriesByGroup(matching: "Interop")!.isEmpty)
        let originals = try [first, second, deleted].map { try Data(contentsOf: $0.artifact(0)!) }
        precondition(originals == [firstBytes, secondBytes, deletedBytes])
    }

    @MainActor
    private static func mergeDisjointEntries() throws {
        let model = SyntheticEditorModel()
        let base = try Data(contentsOf: URL(fileURLWithPath: "fixtures/duplicates.kdbx"))
        let branchA = try saveDuplicateBranch(model, index: 0, password: "merge-local")
        let beforeA = try Data(contentsOf: branchA.artifact(0)!)
        model.keepForComparison()
        let branchB = try saveDuplicateBranch(model, index: 1, password: "merge-comparison")
        let beforeB = try Data(contentsOf: branchB.artifact(0)!)
        precondition(!model.mergeDisjointCopies())
        model.compareSavedCopies()
        precondition(Set(model.comparisonRows.map(\.kind)) == [.currentOnly, .comparisonOnly])
        precondition(model.mergeDisjointCopies())
        let merged = model.recovered!
        let mergedBytes = try Data(contentsOf: merged.artifact(0)!)
        let mergedBase = try Data(contentsOf: merged.artifact(1)!)
        precondition(mergedBase == base)
        precondition(mergedBytes != beforeA && mergedBytes != beforeB)
        let verified = merged.unlock(password: "commonsafe-test")!
        defer { commonsafe_synthetic_lock(merged.editor) }
        precondition(commonsafe_can_edit(verified.handle) == 0)
        let entries = sortedEntries(verified)
        precondition(verified.password(for: entries[0].id) == "merge-local")
        precondition(verified.password(for: entries[1].id) == "merge-comparison")
        let originals = try [branchA, branchB].map { try Data(contentsOf: $0.artifact(0)!) }
        precondition(originals == [beforeA, beforeB])
    }

    private static func sortedEntries(_ session: VaultSession) -> [EntrySummary] {
        session.entriesByGroup(matching: "")!.values.joined().sorted { $0.id.uuidString < $1.id.uuidString }
    }

    @MainActor
    private static func saveDuplicateBranch(_ model: SyntheticEditorModel, index: Int,
                                            password: String) throws -> DisposableVault {
        model.create(useDuplicates: true)
        model.password = "commonsafe-test"
        model.unlock()
        let session = model.session!
        let entries = sortedEntries(session)
        precondition(entries.count == 2)
        model.select(entries[index])
        model.draft = password
        model.apply(session, to: entries[index])
        precondition(model.applied)
        model.save()
        precondition(model.saved && model.session == nil)
        return model.workspace!
    }

    @MainActor
    private static func saveBranch(_ model: SyntheticEditorModel, password: String?) throws -> DisposableVault {
        model.create()
        model.password = "commonsafe-test"
        model.unlock()
        let session = model.session!
        let entry = model.groups.values.joined().first { $0.title == "Interop" }!
        model.select(entry)
        if let password {
            model.draft = password
            model.apply(session, to: entry)
        } else {
            model.delete(session, entry)
        }
        precondition(model.applied)
        model.save()
        precondition(model.saved && model.session == nil)
        return model.workspace!
    }

    @MainActor
    private static func prepare(_ password: String, _ fixture: Data) throws -> DisposableVault {
        let model = SyntheticEditorModel()
        model.create()
        let workspace = model.workspace!
        precondition(commonsafe_synthetic_sync_stage(workspace.editor) == 0)
        let original = workspace.artifact(0)!
        model.password = "commonsafe-test"
        model.unlock()
        let session = model.session!
        let entry = model.groups.values.joined().first { $0.title == "Interop" }!
        model.select(entry)
        model.draft = password
        model.apply(session, to: entry)
        precondition(model.applied)
        model.save()
        precondition(model.saved && model.session == nil)
        let originalAfterSave = try Data(contentsOf: original)
        precondition(originalAfterSave == fixture)
        precondition(commonsafe_synthetic_sync_stage(workspace.editor) == 1)
        precondition(commonsafe_synthetic_sync_stage(workspace.editor) == 1)
        return workspace
    }

    @MainActor
    private static func checkSaved(_ workspace: DisposableVault, _ fixture: Data, _ password: String) throws {
        let recovery = try Data(contentsOf: workspace.artifact(1)!)
        precondition(recovery == fixture)
        let reopened = workspace.unlock(password: "commonsafe-test")!
        defer { commonsafe_synthetic_lock(workspace.editor) }
        let entry = reopened.entriesByGroup(matching: "Interop")!.values.joined().first!
        precondition(commonsafe_can_edit(reopened.handle) == 0)
        precondition(reopened.password(for: entry.id) == password)
    }
}
