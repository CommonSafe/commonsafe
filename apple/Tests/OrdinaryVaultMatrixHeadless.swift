import Foundation

// Native ordinary wrapper over the fixed, benign compatibility fixtures only.
@main
struct OrdinaryVaultMatrixHeadless {
    // Public compatibility-v1 fixture key from generate.py, required by the checked-in ciphertext.
    private static let publicCorpusKey = "commonsafe-corpus"
    // The checked-in interop sample has a documented public test key.
    private static let publicInteropKey = "commonsafe-test"

    static func main() throws {
        let directory = URL(fileURLWithPath: "fixtures/compatibility-v1", isDirectory: true)
        let profiles = ["4.0-aes-aes"] + ["aes", "chacha20", "twofish"].flatMap { cipher in
            ["aes", "argon2d", "argon2id"].map { "4.1-\(cipher)-\($0)" }
        }
        checkExactConfirmation()
        var current = true
        var notices: [OrdinaryLatePublicationNotice] = []
        let publication = OrdinaryPublicationScope(stillCurrent: { current }, recordLate: { notices.append($0) })
        precondition(publication.disposition(cancelled: false) == .register)
        precondition(publication.disposition(cancelled: true) == .unregistered)
        current = false
        precondition(publication.disposition(cancelled: false) == .late)
        precondition(publication.disposition(cancelled: true) == .late)
        publication.recordLate(.saved)
        publication.recordLate(.uncertain)
        precondition(notices == [.saved, .uncertain])
        print("PASS late publication remains acknowledged without registering into a locked or changed window")
        try checkCreation()
        try checkCreationPublication()
        try checkEditCopy()
        try checkAddEntryCopy()
        try checkNamedSelection(in: directory)
        try checkInteropRegistration()
        for profile in profiles { try check(profile, in: directory) }
        print("PASS native ordinary file-selection reader for ten benign KDBX profiles; all originals unchanged")
    }

    private static func checkExactConfirmation() {
        let prefix = UUID().uuidString
        let composed = prefix + "\u{00E9}"
        let decomposed = prefix + "e\u{0301}"
        precondition(composed == decomposed) // Swift's canonical equality is not key equality.
        precondition(!VaultFileCreation.confirmationMatches(composed, decomposed))
        precondition(VaultFileCreation.confirmationMatches(composed, composed))
        precondition(!VaultFileCreation.confirmationMatches("", ""))
        precondition(!VaultFileCreation.confirmationMatches(String(repeating: prefix, count: 128),
                                                            String(repeating: prefix, count: 128)))
        print("PASS vault creation confirmation compares bounded exact UTF-8 bytes")
    }

    private static func checkCreation() throws {
        precondition(VaultSession.prepareCreation(password: "") == nil)
        guard let create = VaultSession.prepareCreation(password: publicCorpusKey),
              let bytes = create(), let second = create(), bytes != second,
              let reader = VaultSession.prepareUnlock(password: publicCorpusKey)?(bytes),
              let groups = reader.entriesByGroup(matching: "") else { throw CocoaError(.fileWriteUnknown) }
        precondition(groups.isEmpty && commonsafe_can_edit(reader.handle) == 0)
        precondition(VaultSession.prepareUnlock(password: UUID().uuidString)?(bytes) == nil)
        commonsafe_lock(reader.handle)
        precondition(reader.entriesByGroup(matching: "") == nil)
        print("PASS ordinary native creation bridge, independent empty snapshots, read-only reopen and lock")
    }

    private static func checkCreationPublication() throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("commonsafe-create-" + UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: directory) }
        guard let create = VaultSession.prepareCreation(password: publicCorpusKey),
              let initial = create(), let different = create() else { throw CocoaError(.fileWriteUnknown) }
        let file = try VaultFileCreation.publish(initial, named: "Garden", in: directory)
        precondition(file.lastPathComponent == "Garden.kdbx")
        let saved = try Data(contentsOf: file)
        precondition(saved == initial)
        do {
            _ = try VaultFileCreation.publish(different, named: "Garden", in: directory)
            preconditionFailure("Existing file was replaced")
        } catch VaultFileCreation.Failure.collision {
            let savedAfterCollision = try Data(contentsOf: file)
            precondition(savedAfterCollision == initial)
        }
        do {
            _ = try VaultFileCreation.publish(different, named: "Other", in: directory, cancelled: { true })
            preconditionFailure("Cancelled publication succeeded")
        } catch VaultFileCreation.Failure.cancelled {
            precondition(!FileManager.default.fileExists(atPath: directory.appendingPathComponent("Other.kdbx").path))
        }
        // Cancel only after ciphertext staging has begun; cleanup must remove the exact staged file.
        var checks = 0
        do {
            _ = try VaultFileCreation.publish(different, named: "Interrupted", in: directory, cancelled: {
                checks += 1
                return checks >= 3
            })
            preconditionFailure("Interrupted staging published a file")
        } catch VaultFileCreation.Failure.cancelled {
            precondition(checks >= 3)
        }
        let contents = try FileManager.default.contentsOfDirectory(atPath: directory.path)
        precondition(contents == ["Garden.kdbx"])
        let retry = try VaultFileCreation.publish(different, named: "Interrupted", in: directory)
        let retryBytes = try Data(contentsOf: retry)
        precondition(retryBytes == different)
        let exactOriginal = try Data(contentsOf: file)
        precondition(exactOriginal == initial)
        let reopened = try readVaultFile(file)
        guard let reader = VaultSession.prepareUnlock(password: publicCorpusKey)?(reopened),
              let groups = reader.entriesByGroup(matching: "") else { throw CocoaError(.fileReadCorruptFile) }
        precondition(groups.isEmpty && commonsafe_can_edit(reader.handle) == 0)
        try checkLateCreationPublication(in: directory, ciphertext: different)
        print("PASS new local file publication, no replacement, cancellation, clean directory and reopen")
    }

    private static func checkEditCopy() throws {
        let original = URL(fileURLWithPath: "fixtures/compatibility-v1/4.1-aes-argon2id.kdbx")
        let bytes = try Data(contentsOf: original)
        let entryID = UUID(uuidString: "00000000-0000-0000-0000-00000000000B")!
        guard let reader = VaultSession.prepareUnlock(password: publicCorpusKey)?(bytes),
              let prepare = reader.prepareCopyEdit(source: bytes, id: entryID, field: .title,
                                                  value: "Garden copy", password: publicCorpusKey),
              let copy = prepare(),
              let reopened = VaultSession.prepareUnlock(password: publicCorpusKey)?(copy),
              let changed = reopened.entriesByGroup(matching: "Garden copy"),
              let unchanged = reader.entriesByGroup(matching: "Café & 雪") else {
            throw CocoaError(.fileWriteUnknown)
        }
        precondition(changed.values.flatMap { $0 }.map(\.id) == [entryID])
        precondition(unchanged.values.flatMap { $0 }.contains { $0.id == entryID })
        precondition(commonsafe_can_edit(reader.handle) == 0 && commonsafe_can_edit(reopened.handle) == 0)
        let sourceAfter = try Data(contentsOf: original)
        precondition(sourceAfter == bytes)
        let wrong = reader.prepareCopyEdit(source: bytes, id: entryID, field: .title,
                                           value: "Wrong key", password: UUID().uuidString)
        precondition(wrong?() == nil)
        let mismatched = reader.prepareCopyEdit(source: copy, id: entryID, field: .title,
                                                value: "Wrong source", password: publicCorpusKey)
        precondition(mismatched?() == nil)
        precondition(prepare() != nil) // Retry the valid exact source after refusal.
        commonsafe_lock(reader.handle)
        precondition(prepare() == nil)
        print("PASS ordinary exact-source native edit-copy bridge and lock refusal")
    }

    private static func checkAddEntryCopy() throws {
        let draft = OrdinaryEntryInput(title: "First fictional entry", username: "fictional-user",
                                       url: "", password: UUID().uuidString)
        guard let empty = VaultSession.prepareCreation(password: publicCorpusKey)?(),
              let reader = VaultSession.prepareUnlock(password: publicCorpusKey)?(empty),
              let operation = reader.prepareAddEntryCopy(source: empty, entry: draft, password: publicCorpusKey),
              let copy = operation(),
              let reopened = VaultSession.prepareUnlock(password: publicCorpusKey)?(copy),
              let groups = reopened.entriesByGroup(matching: draft.title),
              let entry = groups.values.flatMap({ $0 }).first else { throw CocoaError(.fileWriteUnknown) }
        precondition(reader.entriesByGroup(matching: "")?.isEmpty == true)
        precondition(entry.title == draft.title && reopened.details(for: entry.id)?.username == draft.username)
        precondition(commonsafe_can_edit(reader.handle) == 0 && commonsafe_can_edit(reopened.handle) == 0)
        let wrong = reader.prepareAddEntryCopy(source: empty, entry: draft, password: UUID().uuidString)
        precondition(wrong?() == nil)
        commonsafe_lock(reader.handle)
        precondition(operation() == nil)
        print("PASS native ordinary Add Entry bridge, new empty source, read-only reopen, lock refusal")
    }

    private static func checkInteropRegistration() throws {
        let url = URL(fileURLWithPath: "fixtures/interop.kdbx")
        let original = try Data(contentsOf: url)
        var flow = VaultRegistrationSelection()
        flow.begin(.register("CS82-fictional-interop"))
        guard let request = flow.takePickerRequest() else { throw CocoaError(.fileReadUnknown) }
        let source = VaultSourcePresentation(displayName: url.lastPathComponent, origin: .selectedFile)
        flow.didRead(try readVaultFile(url), source: source, request: request)
        guard let bytes = flow.database,
              let reader = VaultSession.prepareUnlock(password: publicInteropKey)?(bytes),
              let groups = reader.entriesByGroup(matching: "") else { throw CocoaError(.fileReadCorruptFile) }
        // The authored interop sample has a write-capable core session. Named ordinary
        // registration must reject it rather than silently changing the read-only contract.
        precondition(commonsafe_can_edit(reader.handle) != 0)
        precondition(!groups.isEmpty)
        do {
            _ = try flow.verifiedSnapshot(Data(), readOnly: false)
            preconditionFailure("Write-capable sample was incorrectly registered")
        } catch VaultRegistrationCatalog.Failure.registrationUnavailable {
            // Expected: no metadata commit.
        }
        commonsafe_lock(reader.handle)
        flow.lock()
        precondition(flow.database == nil && flow.source == nil)
        let after = try Data(contentsOf: url)
        precondition(after == original)
        print("PASS write-capable authored interop fixture rejected by ordinary registration")
    }

    private static func checkNamedSelection(in directory: URL) throws {
        let url = directory.appendingPathComponent("4.1-aes-argon2id.kdbx")
        let original = try Data(contentsOf: url)
        let source = VaultSourcePresentation(displayName: url.lastPathComponent, origin: .selectedFile)
        var flow = VaultRegistrationSelection()
        flow.begin(.register("Garden"))
        guard let request = flow.takePickerRequest() else { throw CocoaError(.fileReadUnknown) }
        flow.didRead(try readVaultFile(url), source: source, request: request)
        guard let selected = flow.database else { throw CocoaError(.fileReadUnknown) }
        let rejected = VaultSession.prepareUnlock(password: UUID().uuidString)
        precondition(rejected != nil && rejected?(selected) == nil)
        guard let session = VaultSession.prepareUnlock(password: publicCorpusKey)?(selected),
              let snapshot = try flow.verifiedSnapshot(Data(), readOnly: commonsafe_can_edit(session.handle) == 0)
        else { throw CocoaError(.fileReadCorruptFile) }
        commonsafe_lock(session.handle)
        flow.lock()
        precondition(flow.database == nil && session.entriesByGroup(matching: "") == nil)
        var catalog = try VaultRegistrationCatalog(encoded: snapshot)
        guard let entry = catalog.entries.first else { throw CocoaError(.fileReadCorruptFile) }
        flow.begin(.reopen(entry.id))
        _ = flow.takePickerRequest()
        let missing = directory.appendingPathComponent("missing-fictional-sample.kdbx")
        precondition((try? readVaultFile(missing)) == nil && flow.database == nil)
        flow.begin(.reopen(entry.id))
        guard let reopen = flow.takePickerRequest() else { throw CocoaError(.fileReadUnknown) }
        flow.didRead(try readVaultFile(url), source: source, request: reopen)
        guard let reselected = flow.database,
              let reader = VaultSession.prepareUnlock(password: publicCorpusKey)?(reselected)
        else { throw CocoaError(.fileReadCorruptFile) }
        let change = try flow.verifiedSnapshot(snapshot, readOnly: commonsafe_can_edit(reader.handle) == 0)
        precondition(change == nil && reader.entriesByGroup(matching: "") != nil)
        commonsafe_lock(reader.handle)
        flow.lock()
        precondition(catalog.forget(entry.id) && catalog.entries.isEmpty)
        let after = try Data(contentsOf: url)
        precondition(after == original)
        print("PASS named read-only unlock, lock, missing file, explicit reopen and metadata-only Forget")
    }

    private static func check(_ profile: String, in directory: URL) throws {
        let url = directory.appendingPathComponent(profile + ".kdbx")
        let original = try Data(contentsOf: url)
        let selected = try readVaultFile(url)
        precondition(selected == original, profile)
        guard let session = VaultSession(database: selected, password: Self.publicCorpusKey),
              let groups = session.entriesByGroup(matching: "cAFÉ & 雪") else {
            throw CocoaError(.fileReadCorruptFile)
        }
        precondition(commonsafe_can_edit(session.handle) == 0, profile)
        let matches = groups.values.flatMap { $0 }
        let first = UUID(uuidString: "00000000-0000-0000-0000-00000000000b")!
        let second = UUID(uuidString: "00000000-0000-0000-0000-00000000000c")!
        precondition(matches.count == 2 && Set(matches.map(\.id)) == [first, second], profile)
        precondition(matches.allSatisfy { $0.title == "Café & 雪" }, profile)
        let firstDetails = session.details(for: first)
        let secondDetails = session.details(for: second)
        var fixtureURL = URLComponents()
        fixtureURL.scheme = "https"
        fixtureURL.host = "fixture.example"
        fixtureURL.path = "/"
        fixtureURL.queryItems = [URLQueryItem(name: "a", value: "1"), URLQueryItem(name: "b", value: "2")]
        precondition(firstDetails?.username == " first <user> " && firstDetails?.url == fixtureURL.string, profile)
        precondition(secondDetails?.username == "" && secondDetails?.url == "", profile)
        let unchanged = try Data(contentsOf: url)
        precondition(unchanged == original, profile)
        print("PASS \(profile): native read-only browse, stable entry selection and unchanged file")
    }
}

private func checkLateCreationPublication(in directory: URL, ciphertext: Data) throws {
    var generation = UUID()
    let originalGeneration = generation
    var lateNotice: OrdinaryLatePublicationNotice?
    let scope = OrdinaryPublicationScope(stillCurrent: { generation == originalGeneration },
                                         recordLate: { lateNotice = $0 })
    let lateFile = try VaultFileCreation.publish(ciphertext, named: "Late", in: directory)
    generation = UUID() // Model lock after exclusive publication but before completion is delivered.
    precondition(scope.disposition(cancelled: true) == .late)
    scope.recordLate(.saved)
    let lateBytes = try Data(contentsOf: lateFile)
    precondition(lateBytes == ciphertext && lateNotice == .saved)
    print("PASS encrypted publication surviving late lock is acknowledged without a registration grant")
}
