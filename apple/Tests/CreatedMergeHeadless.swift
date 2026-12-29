extension SyntheticSyncHeadless {
    @MainActor
    static func checkNativeMerge() async throws {
        let library = CreatedVaultLibrary(test: nil)!
        let temporary = URL(
            fileURLWithPath: "/private/tmp/commonsafe-library-test." + library.testID()!.uuidString.lowercased()
        )
        defer { try? FileManager.default.removeItem(at: temporary) }
        let password = "Fictional native merge test master"
        let model = CreatedVaultModel(library: library)
        model.vaultLabel = "Fictional merge library"
        model.password = password
        model.confirmation = password
        model.create()
        await seedMergeEntries(model)
        let vaultID = model.pickedVault!
        let base = model.latest!
        let bytes = try Data(contentsOf: base)
        let allIDs = model.entries.map(\.id)
        let ids = Array(allIDs.prefix(4))
        let original = model.session!
        checkMaskedMergeReview(model, entries: allIDs, ids: ids)
        let duplicates = checkMergeRevocation(model, original: original, ids: ids)
        model.password = password
        model.openWorkspace()
        let competitor = CreatedVaultModel(library: library)
        competitor.pickedVault = vaultID
        competitor.password = password
        competitor.openWorkspace()
        let (newBase, newBytes) = try checkStaleMerge(model, competitor: competitor, ids: ids)
        model.password = password
        model.openWorkspace()
        checkStagingMerge(model, ids: ids, duplicates: duplicates, newBase: newBase)

        let reopened = CreatedVaultModel(library: library)
        reopened.pickedVault = vaultID
        checkMergedDraft(reopened, password: password, entries: allIDs, ids: ids)
        let originalBytes = try Data(contentsOf: base)
        let headBytes = try Data(contentsOf: newBase)
        precondition(originalBytes == bytes && headBytes == newBytes)
        reopened.lock()
        print("PASS masked side-by-side fields, independent conceal/reveal, lock, reselection and safe text preview")
        print(
            "PASS separate encrypted merge draft reopens read-only and both committed ciphertexts " +
            "remain byte-identical"
        )
        try checkIndependentCompareReopen(saved: headBytes, headPath: newBase)
    }

    @MainActor
    private static func seedMergeEntries(_ model: CreatedVaultModel) async {
        let attachmentFolders = ["first", "second", "third"]
        for number in 0..<4 {
            model.title = "Fictional entry \(number)"
            model.add()
            model.choose(model.entries.first { $0.title == "Fictional entry \(number)" }!)
            for (field, value) in [
                (EditField.username, number == 3 ? "Separate fixture account" : "Fixture login"),
                (.url, "https://merge-fixture.invalid/"),
                (.password, "Fictional distinct credential \(number)"),
                (.notes, "Fictional separate notes \(number)")
            ] {
                model.field = field
                model.replacement = value
                model.apply()
            }
            if number < attachmentFolders.count {
                let folder = "fixtures/compare-review/\(attachmentFolders[number])/"
                for name in number == 0 ? ["evidence.txt", "inactive.html"] : ["evidence.txt"] {
                    let request = model.beginAttachmentImport(model.attachments!, selection: nil)!
                    let attached = await model.completeAttachmentImport(
                        request, url: URL(fileURLWithPath: folder + name)
                    )
                    precondition(attached)
                }
            }
            if number == 1 {
                model.field = .totp
                model.replacement = "otpauth://totp/Fictional?secret=JBSWY3DPEHPK3PXP"
                model.apply()
                model.customNameDraft = "Fixture reference"
                model.customValueDraft = "Fictional protected reference"
                precondition(model.applyCustomField(model.customFields!, selection: nil))
            }
        }
        for number in 4..<8 {
            model.title = "Fictional extra \(number)"
            model.add()
        }
        precondition(model.save())
    }

    @MainActor
    private static func checkMaskedMergeReview(_ model: CreatedVaultModel, entries allIDs: [UUID], ids: [UUID]) {
        let passwordRow = MergeRowKey(kind: 0, name: "Password")
        let left = MergeCellKey(row: passwordRow, source: ids[0])
        let right = MergeCellKey(row: passwordRow, source: ids[1])
        let otp = MergeCellKey(row: MergeRowKey(kind: 0, name: "otp"), source: ids[1])
        let opaque = MergeCellKey(row: MergeRowKey(kind: 1, name: "inactive.html"), source: ids[0])
        let preview = MergeCellKey(row: MergeRowKey(kind: 1, name: "evidence.txt"), source: ids[0])
        let reference = MergeCellKey(row: MergeRowKey(kind: 0, name: "Fixture reference"), source: ids[1])
        for id in allIDs { model.toggleMergeCandidate(id) }
        model.mergeSurvivor = ids[0]
        precondition(model.beginMergeReview())
        precondition(model.mergeReview?.entries.count == 8)
        model.cancelMerge()
        for id in ids.prefix(2) { model.toggleMergeCandidate(id) }
        model.mergeSurvivor = ids[0]
        precondition(model.beginMergeReview())
        let cancelled = model.mergeReview!
        precondition(cancelled.conflicts.contains { $0.kind == 1 })
        precondition(cancelled.comparison.cells[passwordRow]?[ids[0]]?.metadata == "")
        precondition(cancelled.comparison.cells[MergeRowKey(kind: 2, name: "Location")]?[ids[0]] != nil)
        precondition(cancelled.comparison.cells[MergeRowKey(kind: 2, name: "Modified")]?[ids[0]] != nil)
        precondition(model.mergeRevealed.isEmpty)
        precondition(model.toggleMergeValue(cancelled, cell: left))
        precondition(
            model.mergeRevealed[left] == "Fictional distinct credential 0" && model.mergeRevealed[right] == nil
        )
        precondition(model.toggleMergeValue(cancelled, cell: right))
        precondition(model.toggleMergeValue(cancelled, cell: left))
        precondition(
            model.mergeRevealed[left] == nil && model.mergeRevealed[right] == "Fictional distinct credential 1"
        )
        precondition(!model.toggleMergeValue(cancelled, cell: otp))
        precondition(!model.toggleMergeValue(cancelled, cell: opaque))
        precondition(
            model.toggleMergeValue(cancelled, cell: preview) &&
            model.mergeRevealed[preview]?.contains("<literal>") == true
        )
        precondition(
            model.toggleMergeValue(cancelled, cell: reference) &&
            model.mergeRevealed[reference] == "Fictional protected reference"
        )
        precondition(!model.toggleMergeValue(cancelled, cell: MergeCellKey(row: passwordRow, source: ids[2])))
        precondition(!model.closeIfSaved())
        precondition(!model.stageMerge(cancelled))
        model.cancelMerge()
        precondition(cancelled.handle == nil && model.mergeRevealed.isEmpty)
        precondition(!model.toggleMergeValue(cancelled, cell: right))
        model.confirmMerge = true
        precondition(!model.stageMerge(cancelled))
    }

    @MainActor
    private static func checkMergeRevocation(
        _ model: CreatedVaultModel, original: VaultSession, ids: [UUID]
    ) -> [UUID] {
        model.runCheckup(now: 100)
        let duplicates = model.checkup!.duplicateGroups[0]
        precondition(duplicates.count == 3)
        let row = MergeRowKey(kind: 0, name: "Password")
        let left = MergeCellKey(row: row, source: ids[0])
        let right = MergeCellKey(row: row, source: ids[1])
        model.useCheckupCandidates(duplicates)
        model.mergeSurvivor = duplicates[0]
        precondition(model.beginMergeReview() && model.mergeReview?.entries == duplicates)
        let reselected = model.mergeReview!
        precondition(model.toggleMergeValue(reselected, cell: left))
        model.mergeSurvivor = duplicates.first { $0 != reselected.survivor }
        precondition(model.mergeRevealed.isEmpty && reselected.handle == nil)
        precondition(model.beginMergeReview())
        let toLock = model.mergeReview!
        precondition(model.toggleMergeValue(toLock, cell: right))
        model.lock()
        precondition(toLock.handle == nil && model.mergeRevealed.isEmpty)
        model.confirmMerge = true
        precondition(!model.stageMerge(toLock))
        precondition(model.mergeReview == nil && model.mergeCandidates.isEmpty && model.mergedNotes.isEmpty)
        precondition(original.entriesByGroup(matching: "") == nil)
        return duplicates
    }

    @MainActor
    private static func checkStaleMerge(_ model: CreatedVaultModel, competitor: CreatedVaultModel,
                                        ids: [UUID]) throws -> (URL, Data) {
        let row = MergeRowKey(kind: 0, name: "Password")
        let left = MergeCellKey(row: row, source: ids[0])
        let right = MergeCellKey(row: row, source: ids[1])
        for id in ids.prefix(2) { model.toggleMergeCandidate(id) }
        model.mergeSurvivor = ids[0]
        precondition(model.beginMergeReview())
        let expired = model.mergeReview!
        precondition(model.toggleMergeValue(expired, cell: left))
        competitor.title = "Committed concurrently"
        competitor.add()
        precondition(competitor.save())
        let newBase = competitor.latest!
        let newBytes = try Data(contentsOf: newBase)
        competitor.lock()
        precondition(!model.toggleMergeValue(expired, cell: right))
        precondition(model.mergeReview == nil && model.mergeRevealed.isEmpty)
        model.confirmMerge = true
        precondition(!model.stageMerge(expired))
        model.lock()
        return (newBase, newBytes)
    }

    @MainActor
    private static func checkStagingMerge(_ model: CreatedVaultModel, ids: [UUID], duplicates: [UUID], newBase: URL) {
        let preview = MergeCellKey(row: MergeRowKey(kind: 1, name: "evidence.txt"), source: ids[0])
        model.runCheckup(now: 100)
        let savedDuplicateGroups = model.checkup!.duplicateGroups
        precondition(savedDuplicateGroups == [duplicates])
        let savedEntryIDs = Set(model.entries.map { $0.id })
        for id in ids { model.toggleMergeCandidate(id) }
        model.mergeSurvivor = ids[0]
        precondition(model.beginMergeReview())
        let review = model.mergeReview!
        precondition(review.entries.count == 4 && Set(review.conflicts.map(\.kind)) == [1, 2, 3])
        precondition(!String(describing: review.conflicts).contains("Fictional distinct credential"))
        let comparisons = review.comparison.cells[preview.row]!
        precondition(comparisons[ids[0]]?.equalityGroup == comparisons[ids[2]]?.equalityGroup)
        precondition(comparisons[ids[0]]?.equalityGroup != comparisons[ids[1]]?.equalityGroup)
        precondition(model.unresolvedMergeCount(review) == review.conflicts.count)
        model.confirmMerge = true
        precondition(!model.stageMerge(review))
        for row in review.conflicts where row.kind != 2 {
            model.mergeChoices[row.id] = row.kind == 1 ? ids[1] : ids[0]
        }
        model.mergedNotes = "Fictional reviewed notes\nSecond line"
        precondition(!model.confirmMerge && !model.stageMerge(review))
        precondition(model.unresolvedMergeCount(review) == 1)
        model.mergeNotesReviewed = true
        precondition(model.unresolvedMergeCount(review) == 0)
        model.confirmMerge = true
        precondition(model.stageMerge(review))
        precondition(model.status.hasPrefix("Staged a separate encrypted merge draft."))
        precondition(model.status.contains("saved vault and its duplicate findings are unchanged"))
        precondition(model.latest == newBase && model.checkup?.duplicateGroups == savedDuplicateGroups)
        precondition(Set(model.entries.map { $0.id }) == savedEntryIDs && !model.viewingRecovery)
        model.confirmMerge = true
        precondition(review.handle == nil && !model.stageMerge(review))
        model.runCheckup(now: 100)
        precondition(model.checkup?.duplicateGroups == savedDuplicateGroups)
        model.useCheckupCandidates(duplicates)
        precondition(model.mergeCandidates == duplicates)
        model.cancelMerge()
        precondition(model.closeIfSaved())
        print("PASS staged-only wording and unchanged saved duplicate IDs, with no adoption or retry")
        print("PASS native two-, three-, four- and eight-entry reviews, cancellation, lock and stale committed head")
    }

    @MainActor
    private static func checkMergedDraft(_ reopened: CreatedVaultModel, password: String,
                                         entries allIDs: [UUID], ids: [UUID]) {
        reopened.password = "Fictional wrong password"
        reopened.openWorkspace(recovery: true)
        precondition(reopened.session == nil)
        reopened.password = password
        reopened.openWorkspace(recovery: true)
        precondition(reopened.viewingRecovery && !reopened.canEdit && !reopened.canRunCheckup)
        precondition(
            Set(reopened.entries.map(\.id)) == Set(allIDs.dropFirst(4)).union([
                ids[0], modelEntryID(in: reopened, title: "Committed concurrently")
            ])
        )
        precondition(reopened.session!.password(for: ids[0]) == "Fictional distinct credential 1")
        precondition(
            reopened.notes(for: reopened.entries.first { $0.id == ids[0] }!) == "Fictional reviewed notes\nSecond line"
        )
        precondition(ids.dropFirst().allSatisfy { reopened.session!.details(for: $0) == nil })
        reopened.lock()
        reopened.password = password
        reopened.openWorkspace()
        precondition(Set(ids).isSubset(of: Set(reopened.entries.map(\.id))))
    }

    private static func checkIndependentCompareReopen(saved: Data, headPath: URL) throws {
        guard let interpreter = ProcessInfo.processInfo.environment["COMMONSAFE_COMPARE_REVIEW_PYTHON"] else { return }
        let draft = try Data(
            contentsOf: headPath.deletingLastPathComponent().appendingPathComponent("recoverable-draft")
        )
        let process = Process()
        process.executableURL = URL(fileURLWithPath: interpreter)
        process.arguments = ["fixtures/compare-review/check_candidate.py"]
        let pipe = Pipe()
        let finished = DispatchSemaphore(value: 0)
        process.terminationHandler = { _ in finished.signal() }
        process.standardInput = pipe
        try process.run()
        for data in [saved, draft] {
            var size = UInt32(data.count).littleEndian
            try pipe.fileHandleForWriting.write(contentsOf: withUnsafeBytes(of: &size) { Data($0) })
            try pipe.fileHandleForWriting.write(contentsOf: data)
        }
        try pipe.fileHandleForWriting.close()
        guard finished.wait(timeout: .now() + .seconds(20)) == .success else {
            process.terminate()
            throw CocoaError(.fileReadUnknown)
        }
        precondition(process.terminationStatus == 0)
    }

    @MainActor
    private static func modelEntryID(in model: CreatedVaultModel, title: String) -> UUID {
        model.entries.first { $0.title == title }!.id
    }
}
