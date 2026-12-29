extension SyntheticSyncHeadless {
    @MainActor
    static func checkNativeAuthenticator() throws {
        let library = CreatedVaultLibrary(test: nil)!
        let directory = URL(
            fileURLWithPath: "/private/tmp/commonsafe-library-test." + library.testID()!.uuidString.lowercased()
        )
        defer { try? FileManager.default.removeItem(at: directory) }
        let password = "Fictional Authenticator fixture password only"
        let model = CreatedVaultModel(library: library)
        model.vaultLabel = "Fictional Authenticator native"
        model.password = password
        model.confirmation = password
        model.create()
        model.title = "Fictional Café: 0008/a?b"
        model.add()
        let root = model.hierarchy!.groups.first!.id
        model.groupSelection = root
        model.groupName = "Fictional imported codes"
        precondition(model.createGroup(model.hierarchy!))
        let destination = model.groupSelection!
        precondition(destination != root && model.save())
        let first = model.latest!
        let before = try Data(contentsOf: first)

        checkAuthenticatorAssembly(model, root: root, destination: destination)

        let (head, saved) = try checkAuthenticatorRevocation(
            model, library: library, destination: destination, password: password
        )

        model.password = password
        model.openWorkspace()
        beginAuthenticatorImport(model, destination: destination)
        precondition(model.acceptAuthenticatorPart(2) && model.acceptAuthenticatorPart(1))
        precondition(model.beginImportReview())
        let review = model.importReview!
        precondition(review.rows.count == 4 && review.rows.first!.separate)
        model.importDecisions.picks = Set(review.rows.map { $0.id })
        model.importDecisions.confirmed = true
        precondition(!model.stageImport(review))
        model.importDecisions.separateAcknowledged = Set(review.rows.filter { $0.separate }.map { $0.id })
        precondition(model.missingImportDecisions(review) == 0 && !model.importDecisions.confirmed)
        model.importDecisions.confirmed = true
        precondition(model.stageImport(review) && review.handle == nil)
        precondition(model.entries.count == 1)
        model.lock()
        model.password = password
        model.openWorkspace(recovery: true)
        precondition(model.viewingRecovery && !model.canEdit && model.entries.count == 5)
        model.lock()
        let firstAfter = try Data(contentsOf: first)
        let headAfter = try Data(contentsOf: head)
        precondition(before == firstAfter && saved == headAfter)

        try checkIndependentAuthenticatorDraft(head: head, saved: saved)
        print("PASS native Authenticator multipart progress, refusal, protected staging, and read-only reopen")
    }

    @MainActor
    private static func checkAuthenticatorAssembly(_ model: CreatedVaultModel, root: UUID, destination: UUID) {
        beginAuthenticatorImport(model, destination: destination)
        precondition(!model.acceptAuthenticatorPart(4) && model.authenticatorImport == nil)
        precondition(model.acceptAuthenticatorPart(2))
        precondition(model.authenticatorProgress.received == 2 && !model.authenticatorReady)
        precondition(!model.beginImportReview())
        precondition(model.acceptAuthenticatorPart(2) && model.authenticatorProgress.duplicate == 1)
        for bad: UInt32 in [3, 4, 5] {
            precondition(!model.acceptAuthenticatorPart(bad))
            precondition(model.authenticatorImport == nil)
            precondition(model.acceptAuthenticatorPart(2))
        }
        model.importGroup = root
        precondition(model.authenticatorImport == nil && !model.authenticatorReady)
        model.cancelImport()
        beginAuthenticatorImport(model, destination: destination)
        precondition(model.acceptAuthenticatorPart(1))
        model.cancelImport()
        precondition(model.authenticatorImport == nil && !model.authenticatorReady)
    }

    @MainActor
    private static func checkAuthenticatorRevocation(
        _ model: CreatedVaultModel, library: CreatedVaultLibrary, destination: UUID, password: String
    ) throws -> (head: URL, bytes: Data) {
        beginAuthenticatorImport(model, destination: destination)
        precondition(model.acceptAuthenticatorPart(2) && model.acceptAuthenticatorPart(1))
        precondition(model.beginImportReview())
        let abandoned = model.importReview!
        model.lock()
        precondition(abandoned.handle == nil && !model.stageImport(abandoned))
        model.password = password
        model.openWorkspace()
        beginAuthenticatorImport(model, destination: destination)
        precondition(model.acceptAuthenticatorPart(2) && model.acceptAuthenticatorPart(1))
        precondition(model.beginImportReview())
        let stale = model.importReview!
        let other = CreatedVaultModel(library: library)
        other.pickedVault = model.pickedVault
        other.password = password
        other.openWorkspace()
        precondition(other.save())
        let head = other.latest!
        let saved = try Data(contentsOf: head)
        other.lock()
        precondition(!model.validateImportReview(stale) && stale.handle == nil)
        model.lock()
        return (head, saved)
    }

    @MainActor
    private static func beginAuthenticatorImport(_ model: CreatedVaultModel, destination: UUID) {
        model.startImport()
        model.importSource = .authenticator
        model.importGroup = destination
    }

    private static func checkIndependentAuthenticatorDraft(head: URL, saved: Data) throws {
        if let executable = ProcessInfo.processInfo.environment["COMMONSAFE_NATIVE_AUTH_PYTHON"] {
            let draft = try Data(
                contentsOf: head.deletingLastPathComponent().appendingPathComponent("recoverable-draft")
            )
            precondition(draft.count > 200)
            let process = Process()
            process.executableURL = URL(fileURLWithPath: executable)
            process.arguments = ["fixtures/authenticator-migration/check_staging.py", "native"]
            let pipe = Pipe()
            let finished = DispatchSemaphore(value: 0)
            process.terminationHandler = { _ in finished.signal() }
            process.standardInput = pipe
            try process.run()
            for bytes in [saved, Data(draft.dropFirst(200))] {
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

extension SyntheticSyncHeadless {
    @MainActor
    static func checkNativeMultiImport() throws {
        typealias Outcome = CreatedBatchImport.Outcome
        let states: [Outcome] = [.notAttempted, .staged, .refused, .uncertain, .skipped]
        precondition(states.map { Outcome(reportCode: $0.rawValue) } == states)
        precondition(Set(states.map { $0.detail }).count == states.count)
        precondition(Outcome(reportCode: UInt32.max) == .uncertain)
        precondition(Outcome.uncertain.detail.contains("uncertain"))
        precondition(Outcome.staged.detail.contains("Separate encrypted draft"))

        let library = CreatedVaultLibrary(test: nil)!
        let directory = URL(
            fileURLWithPath: "/private/tmp/commonsafe-library-test." + library.testID()!.uuidString.lowercased()
        )
        defer { try? FileManager.default.removeItem(at: directory) }
        let password = "Fictional multi-route import fixture"
        let destinations = makeBatchDestinations(library, password: password)
        checkBatchDestinationRevocation(destinations, library: library, password: password)

        let originalURLs = destinations.map { $0.model.latest! }
        let originals = try originalURLs.map { try Data(contentsOf: $0) }
        let workspaces = originalURLs.map { $0.deletingLastPathComponent() }
        let substituted = CreatedBatchImport(destinations: destinations, fixture: 1)!
        let sourceFiles = try FileManager.default.contentsOfDirectory(at: workspaces[0],
            includingPropertiesForKeys: nil)
            .filter { $0.lastPathComponent.hasPrefix("import-fixture-") }
        precondition(sourceFiles.count == 1)
        let source = sourceFiles[0]
        let sourceBytes = try Data(contentsOf: source)
        try sourceBytes.write(to: source, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: source.path)
        precondition(!substituted.validate() && substituted.summary == nil)

        let draftURLs = workspaces.map { $0.appendingPathComponent("recoverable-draft") }
        let firstDraft = try checkPartialBatchRecovery(destinations, draftURLs: draftURLs, password: password)

        let after = try originalURLs.map { try Data(contentsOf: $0) }
        let drafts = try draftURLs.map { try Data(contentsOf: $0) }
        precondition(after == originals && drafts[0] == firstDraft)
        for destination in destinations {
            let model = destination.model
            precondition(model.entries.count == 1)
            model.lock()
            model.password = password
            model.openWorkspace(recovery: true)
            precondition(model.viewingRecovery && !model.canEdit && model.entries.count == 2)
            model.lock()
        }
        try checkIndependentBatchDrafts(originals: originals, drafts: drafts)
        print(
            "PASS Mac native typed outcomes, dismiss and one-shot recovery isolation, " +
            "stale/locked refusal and exact independent drafts"
        )
    }

    @MainActor
    private static func makeBatchDestinations(
        _ library: CreatedVaultLibrary, password: String
    ) -> [CreatedBatchImport.Destination] {
        let groupNames = ["Chosen mail", "Chosen school", "Chosen devices"]
        var destinations: [CreatedBatchImport.Destination] = []
        for index in groupNames.indices {
            let model = CreatedVaultModel(library: library)
            model.vaultLabel = "Fictional route " + String(index + 1)
            model.password = password
            model.confirmation = password
            model.create()
            model.title = "Fictional retained entry"
            model.add()
            model.groupSelection = model.hierarchy!.groups.first!.id
            model.groupName = groupNames[index]
            precondition(model.createGroup(model.hierarchy!))
            let group = model.groupSelection!
            precondition(model.save())
            destinations.append(.init(model: model, group: group))
        }
        return destinations
    }

    @MainActor
    private static func checkBatchDestinationRevocation(
        _ destinations: [CreatedBatchImport.Destination], library: CreatedVaultLibrary, password: String
    ) {
        precondition(
            CreatedBatchImport(destinations: [destinations[0], destinations[0], destinations[2]], fixture: 1) == nil
        )
        let initial = CreatedBatchImport(destinations: destinations, fixture: 1)!
        precondition(initial.counts.eligible == 4 && initial.counts.skipped == 4 && initial.counts.blocked == 1)
        precondition(!String(describing: initial.rows).contains("000009"))
        let stale = destinations[1].model
        let competing = CreatedVaultModel(library: library)
        competing.pickedVault = stale.pickedVault
        competing.password = password
        competing.openWorkspace()
        precondition(competing.save())
        competing.lock()
        precondition(!initial.validate() && initial.rows.isEmpty && initial.summary == nil)
        stale.lock()
        stale.password = password
        stale.openWorkspace()

        let locked = CreatedBatchImport(destinations: destinations, fixture: 1)!
        let last = destinations[2].model
        last.lock()
        precondition(!locked.validate() && locked.summary == nil)
        last.password = password
        last.openWorkspace()
    }

    @MainActor
    private static func checkPartialBatchRecovery(
        _ destinations: [CreatedBatchImport.Destination], draftURLs: [URL], password: String
    ) throws -> Data {
        func completeChoices(_ batch: CreatedBatchImport) {
            batch.selected = [0, 3, 4]
            batch.separate = [0]
            batch.literal = [3]
            precondition(batch.canConfirm)
            batch.confirmed = true
        }

        let partial = CreatedBatchImport(destinations: destinations, fixture: 1)!
        partial.selected = [2]
        precondition(!partial.canConfirm)
        partial.selected = [0, 3, 4]
        precondition(!partial.canConfirm)
        completeChoices(partial)
        precondition(
            !partial.stage(stopAfterFirst: true) && partial.summary?.outcomes == [.staged, .notAttempted, .notAttempted]
        )
        precondition(FileManager.default.fileExists(atPath: draftURLs[0].path))
        precondition(!FileManager.default.fileExists(atPath: draftURLs[1].path))
        precondition(!FileManager.default.fileExists(atPath: draftURLs[2].path))
        let firstDraft = try Data(contentsOf: draftURLs[0])
        precondition(
            partial.summary?.note == "Saved vaults are unchanged. Review any draft separately in its destination vault."
        )
        precondition(!partial.stage())
        partial.dismiss()
        precondition(partial.summary == nil && !partial.stage())

        try checkBatchDraftIsolation(destinations, firstURL: draftURLs[0], firstDraft: firstDraft, password: password)

        let occupied = CreatedBatchImport(destinations: destinations, fixture: 2)!
        completeChoices(occupied)
        precondition(!occupied.stage() && occupied.summary?.outcomes == [.refused, .notAttempted, .notAttempted])
        precondition(!FileManager.default.fileExists(atPath: draftURLs[1].path))
        let remaining = CreatedBatchImport(destinations: destinations, fixture: 2)!
        remaining.selected = [3, 4]
        remaining.literal = [3]
        remaining.confirmed = true
        precondition(remaining.stage() && remaining.summary?.outcomes == [.skipped, .staged, .staged])
        return firstDraft
    }

    @MainActor
    private static func checkBatchDraftIsolation(
        _ destinations: [CreatedBatchImport.Destination], firstURL: URL, firstDraft: Data, password: String
    ) throws {
        // The summaries convey no recovery authority. Opening recovery in a
        // different destination cannot select the first destination's draft.
        let unattempted = destinations[1].model
        unattempted.lock()
        unattempted.password = password
        unattempted.openWorkspace(recovery: true)
        precondition(unattempted.session == nil && !unattempted.viewingRecovery)
        unattempted.password = password
        unattempted.openWorkspace()
        let firstDestination = destinations[0].model
        firstDestination.lock()
        firstDestination.password = password
        firstDestination.openWorkspace(recovery: true)
        precondition(
            firstDestination.viewingRecovery && !firstDestination.canEdit && firstDestination.entries.count == 2
        )
        firstDestination.lock()
        firstDestination.password = password
        firstDestination.openWorkspace()
        let retainedDraft = try Data(contentsOf: firstURL)
        precondition(retainedDraft == firstDraft)
    }

    private static func checkIndependentBatchDrafts(originals: [Data], drafts: [Data]) throws {
        if let executable = ProcessInfo.processInfo.environment["COMMONSAFE_MULTI_IMPORT_PYTHON"] {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: executable)
            process.arguments = ["fixtures/native-multi-import/check_staging.py"]
            let pipe = Pipe()
            let finished = DispatchSemaphore(value: 0)
            process.terminationHandler = { _ in finished.signal() }
            process.standardInput = pipe
            try process.run()
            for (original, draft) in zip(originals, drafts) {
                for bytes in [original, draft] {
                    var size = UInt32(bytes.count).littleEndian
                    try pipe.fileHandleForWriting.write(contentsOf: withUnsafeBytes(of: &size) { Data($0) })
                    try pipe.fileHandleForWriting.write(contentsOf: bytes)
                }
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
