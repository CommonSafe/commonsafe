import Foundation

// A stable row ID distinguishes identical display names. It has no association with any file.
// This value neither stores a file path or bookmark nor grants or resolves access to any file.
struct VaultRegistration: Codable, Equatable, Identifiable {
    let id: UUID
    let name: String
}

struct VaultRegistrationCatalog {
    enum Failure: Error {
        case invalidName, duplicateIdentity, capacityExceeded, invalidSnapshot, unsupportedVersion
        case registrationUnavailable
    }

    private struct Snapshot: Codable {
        let version: Int
        let entries: [VaultRegistration]
    }

    private static let formatVersion = 1
    private static let maximumEntries = 256
    private static let maximumSnapshotBytes = 1_048_576
    private(set) var entries: [VaultRegistration] = []

    var isFull: Bool { entries.count >= Self.maximumEntries }

    init() {}

    static func read(_ data: Data) throws -> Self {
        data.isEmpty ? Self() : try Self(encoded: data)
    }

    init(encoded: Data) throws {
        guard encoded.count <= Self.maximumSnapshotBytes,
              let snapshot = try? JSONDecoder().decode(Snapshot.self, from: encoded) else {
            throw Failure.invalidSnapshot
        }
        guard snapshot.version == Self.formatVersion else { throw Failure.unsupportedVersion }
        guard snapshot.entries.count <= Self.maximumEntries else { throw Failure.capacityExceeded }
        for entry in snapshot.entries {
            guard entry.name == Self.normalized(entry.name) else { throw Failure.invalidSnapshot }
            try register(id: entry.id, name: entry.name)
        }
    }

    mutating func register(id: UUID, name: String) throws {
        guard let label = Self.normalized(name) else { throw Failure.invalidName }
        guard entries.count < Self.maximumEntries else { throw Failure.capacityExceeded }
        guard !entries.contains(where: { $0.id == id }) else {
            throw Failure.duplicateIdentity
        }
        entries.append(VaultRegistration(id: id, name: label))
    }

    func registration(for id: UUID?) -> VaultRegistration? {
        guard let id else { return nil }
        return entries.first { $0.id == id }
    }

    // Forgetting a registration removes metadata only; this model has no file access.
    mutating func forget(_ id: UUID) -> Bool {
        guard let index = entries.firstIndex(where: { $0.id == id }) else { return false }
        entries.remove(at: index)
        return true
    }

    func encoded() throws -> Data {
        let snapshot = Snapshot(version: Self.formatVersion, entries: entries)
        let data = try JSONEncoder().encode(snapshot)
        guard data.count <= Self.maximumSnapshotBytes else { throw Failure.invalidSnapshot }
        return data
    }

    static func normalized(_ name: String) -> String? {
        guard name.utf8.count <= 512, !name.contains("/"), !name.contains("\\"),
              !name.contains(":"), name.rangeOfCharacter(from: .newlines) == nil else { return nil }
        let label = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !label.isEmpty, label.count <= 128,
              label.rangeOfCharacter(from: .controlCharacters) == nil else { return nil }
        return label
    }
}

// A name describes a user's choice. Only the native picker can supply a file.
enum VaultRegistrationIntent: Equatable {
    case once
    case register(String)
    case reopen(UUID)

    func name(in snapshot: Data) -> String? {
        switch self {
        case .once: nil
        case .register(let name): name
        case .reopen(let id): try? VaultRegistrationCatalog.read(snapshot).registration(for: id)?.name
        }
    }
}

struct VaultRegistrationSelection {
    private var pickerRequest: VaultRegistrationIntent?
    private(set) var loaded: VaultRegistrationIntent?
    private(set) var database: Data?
    private(set) var source: VaultSourcePresentation?

    var isNamed: Bool { loaded != nil && loaded != .once }

    mutating func begin(_ intent: VaultRegistrationIntent) {
        self = Self()
        pickerRequest = intent
    }

    mutating func takePickerRequest() -> VaultRegistrationIntent? {
        defer { pickerRequest = nil }
        return pickerRequest
    }

    mutating func didRead(_ bytes: Data, source: VaultSourcePresentation, request: VaultRegistrationIntent) {
        self = Self()
        database = bytes
        self.source = source
        loaded = source.origin == .selectedFile ? request : .once
    }

    mutating func lock() {
        // A native picker may itself deactivate the scene. Its request is not a loaded file.
        if isNamed { self = Self() }
    }

    // Only called after normal authentication. Never grant a named session on a stale row.
    mutating func verifiedSnapshot(_ snapshot: Data, readOnly: Bool) throws -> Data? {
        guard let loaded, database != nil else { throw VaultRegistrationCatalog.Failure.registrationUnavailable }
        guard loaded != .once else { return nil }
        guard readOnly else { throw VaultRegistrationCatalog.Failure.registrationUnavailable }
        var catalog = try VaultRegistrationCatalog.read(snapshot)
        switch loaded {
        case .register(let name):
            let id = UUID()
            try catalog.register(id: id, name: name)
            let encoded = try catalog.encoded()
            self.loaded = .reopen(id)
            return encoded
        case .reopen(let id):
            guard catalog.registration(for: id) != nil else {
                throw VaultRegistrationCatalog.Failure.registrationUnavailable
            }
            return nil
        case .once: return nil
        }
    }
}
