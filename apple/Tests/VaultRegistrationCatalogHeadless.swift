import Foundation

@main
struct VaultRegistrationCatalogHeadless {
    private static let first = UUID(uuidString: "10000000-0000-4000-8000-000000000001")!
    private static let second = UUID(uuidString: "10000000-0000-4000-8000-000000000002")!
    private static let missing = UUID(uuidString: "10000000-0000-4000-8000-000000000003")!

    static func main() throws {
        if CommandLine.arguments.count == 3 && CommandLine.arguments[1] == "verify-relaunch" {
            try verifyRelaunch(URL(fileURLWithPath: CommandLine.arguments[2]))
            return
        }
        var catalog = VaultRegistrationCatalog()
        try catalog.register(id: first, name: " Garden ")
        try catalog.register(id: second, name: "Garden")
        precondition(catalog.entries.count == 2)
        precondition(catalog.registration(for: first)?.name == "Garden")
        precondition(catalog.registration(for: nil) == nil && catalog.registration(for: missing) == nil)
        try checkRejections(&catalog)
        try checkDecodedValidation(catalog)
        try checkCapacity()
        try checkPersistence(catalog)
        try checkExplicitSelectionBinding()
        try checkBoundSnapshotCommit()
        precondition(catalog.forget(first))
        precondition(!catalog.forget(first))
        precondition(catalog.registration(for: first) == nil)
        print("PASS registration identity, explicit selection, validation, removal, and fresh-process reload")
    }

    private static func checkExplicitSelectionBinding() throws {
        let file = VaultSourcePresentation(displayName: "Garden.kdbx", origin: .selectedFile)
        var flow = VaultRegistrationSelection()
        let request = VaultRegistrationIntent.register("Garden")
        flow.begin(request)
        precondition(flow.takePickerRequest() == request && flow.takePickerRequest() == nil)
        try expectFailure { _ = try flow.verifiedSnapshot(Data(), readOnly: true) }
        flow.didRead(Data([1]), source: file, request: request)
        try expectFailure { _ = try flow.verifiedSnapshot(Data(), readOnly: false) }
        flow.lock()
        precondition(flow.database == nil && flow.loaded == nil && flow.source == nil)
        try expectFailure { _ = try flow.verifiedSnapshot(Data(), readOnly: true) }
        flow.begin(request)
        flow.lock() // The system picker may deactivate the scene.
        let selection = try requireValue(flow.takePickerRequest())
        flow.didRead(Data([1]), source: file, request: selection)
        let snapshot = try requireValue(flow.verifiedSnapshot(Data(), readOnly: true))
        let duplicate = try flow.verifiedSnapshot(snapshot, readOnly: true)
        precondition(duplicate == nil)
        var catalog = try VaultRegistrationCatalog(encoded: snapshot)
        let entry = try requireValue(catalog.entries.first)
        precondition(entry.name == "Garden" && catalog.entries.count == 1)
        flow.lock()
        precondition(flow.database == nil && flow.loaded == nil && flow.source == nil)
        flow.begin(.reopen(entry.id))
        let reopen = try requireValue(flow.takePickerRequest())
        flow.didRead(Data([2]), source: file, request: reopen)
        let unchanged = try flow.verifiedSnapshot(snapshot, readOnly: true)
        precondition(unchanged == nil)
        precondition(catalog.forget(entry.id))
        try expectFailure { _ = try flow.verifiedSnapshot(catalog.encoded(), readOnly: true) }
        precondition(catalog.entries.isEmpty)
        print("PASS explicit selection, one-shot save, lock, read-only requirement and stale names")
    }

    private static func checkBoundSnapshotCommit() throws {
        var flow = VaultRegistrationSelection()
        let file = VaultSourcePresentation(displayName: "Garden.kdbx", origin: .selectedFile)
        flow.didRead(Data([1]), source: file, request: .register("Library"))
        let corrupt = Data("unreadable metadata".utf8)
        try expectFailure { _ = try flow.verifiedSnapshot(corrupt, readOnly: true) }
        flow.begin(.once)
        precondition(flow.database == nil && !flow.isNamed)
        let sample = VaultSourcePresentation(displayName: "interop.kdbx", origin: .bundledSample)
        flow.didRead(Data([2]), source: sample, request: .register("Never save this"))
        let result = try flow.verifiedSnapshot(Data(), readOnly: false)
        precondition(result == nil && !flow.isNamed)
        flow.lock()
        precondition(flow.source?.showsSampleHint == true)
        print("PASS unreadable snapshot, no stale registration and isolated bundled sample")
    }

    private static func checkRejections(_ catalog: inout VaultRegistrationCatalog) throws {
        let before = catalog.entries
        try expectFailure { try catalog.register(id: missing, name: "   ") }
        let invalidPath = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("Garden").path
        for invalid in [invalidPath, "folder\\file", "file:Garden", "a\nb", "a\u{0}b"] {
            try expectFailure { try catalog.register(id: missing, name: invalid) }
        }
        let longName = String(repeating: "a", count: 129)
        try expectFailure { try catalog.register(id: missing, name: longName) }
        try expectFailure { try catalog.register(id: first, name: "Duplicate ID") }
        precondition(catalog.entries == before)
        try expectFailure { _ = try VaultRegistrationCatalog(encoded: Data("{\"version\":2,\"entries\":[]}".utf8)) }
    }

    private static func checkDecodedValidation(_ catalog: VaultRegistrationCatalog) throws {
        let data = try catalog.encoded()
        let snapshot = try JSONSerialization.jsonObject(with: data) as? [String: Any]
        var invalid = try requireValue(snapshot)
        let entries = try requireValue(invalid["entries"] as? [[String: Any]])
        precondition(Set(invalid.keys) == ["version", "entries"])
        precondition(entries.allSatisfy { Set($0.keys) == ["id", "name"] })
        invalid["entries"] = entries + [entries[0]]
        let duplicate = try JSONSerialization.data(withJSONObject: invalid)
        try expectFailure { _ = try VaultRegistrationCatalog(encoded: duplicate) }
        let oversized = Data(repeating: 0, count: 1_048_577)
        try expectFailure { _ = try VaultRegistrationCatalog(encoded: oversized) }
        try expectFailure { _ = try VaultRegistrationCatalog(encoded: Data("not JSON".utf8)) }
    }

    private static func checkCapacity() throws {
        var catalog = VaultRegistrationCatalog()
        for _ in 0..<256 {
            try catalog.register(id: UUID(), name: "Fixture")
        }
        try expectFailure { try catalog.register(id: UUID(), name: "Overflow") }
        let restored = try VaultRegistrationCatalog(encoded: catalog.encoded())
        precondition(restored.entries == catalog.entries)
    }

    private static func requireValue<T>(_ value: T?) throws -> T {
        guard let value else { throw CocoaError(.fileReadCorruptFile) }
        return value
    }

    private static func checkPersistence(_ catalog: VaultRegistrationCatalog) throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: directory) }
        let file = directory.appendingPathComponent("fictional-catalog.json")
        try catalog.encoded().write(to: file, options: .atomic)
        let child = Process()
        child.executableURL = URL(fileURLWithPath: CommandLine.arguments[0])
        child.arguments = ["verify-relaunch", file.path]
        try child.run()
        child.waitUntilExit()
        guard child.terminationStatus == 0 else { throw CocoaError(.fileReadUnknown) }
    }

    private static func verifyRelaunch(_ file: URL) throws {
        let catalog = try VaultRegistrationCatalog(encoded: Data(contentsOf: file))
        precondition(catalog.entries.count == 2)
        precondition(catalog.registration(for: first)?.name == "Garden")
        precondition(catalog.registration(for: second)?.name == "Garden")
        precondition(catalog.registration(for: nil) == nil && catalog.registration(for: missing) == nil)
    }

    private static func expectFailure(_ operation: () throws -> Void) throws {
        do {
            try operation()
            preconditionFailure("Invalid catalog operation unexpectedly succeeded")
        } catch is VaultRegistrationCatalog.Failure {
            return
        }
    }
}
