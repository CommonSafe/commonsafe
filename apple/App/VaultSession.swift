import SwiftUI
import Darwin
import UniformTypeIdentifiers
#if os(macOS)
import AppKit
#endif

struct EntrySummary: Identifiable, Sendable {
    let id: UUID
    let title: String

    var displayTitle: String { title.isEmpty ? "(Untitled)" : title }
}

struct EntryDetails {
    let username: String
    let url: String
}

struct OneTimeCode: Equatable {
    let value: String
    let sampledAt: TimeInterval
    let expiry: UInt64

    func isCurrent(at time: TimeInterval) -> Bool {
        time >= sampledAt && time < TimeInterval(expiry)
    }

    func waitUntilExpired() async throws {
        var now = Date().timeIntervalSince1970
        while isCurrent(at: now) {
            try await Task.sleep(for: .seconds(min(0.15, TimeInterval(expiry) - now)))
            now = Date().timeIntervalSince1970
        }
    }
}

func decodeUTF8(_ bytes: UnsafePointer<UInt8>?, _ count: Int) -> String? {
    guard count >= 0 else { return nil }
    if count == 0 { return "" }
    guard let bytes else { return nil }
    return String(bytes: UnsafeBufferPointer(start: bytes, count: count), encoding: .utf8)
}

// A malformed callback invalidates the whole result, even if later rows decode.
struct ValidatedOutput<Value> {
    var value: Value
    private(set) var valid = true

    init(_ value: Value) { self.value = value }

    mutating func reject() { valid = false }

    var result: Value? { valid ? value : nil }
}

enum OrdinaryCopyField: UInt32, CaseIterable, Identifiable, Sendable {
    case title = 1, username, url, password
    var id: Self { self }
    var label: String {
        switch self {
        case .title: "Title"
        case .username: "Username"
        case .url: "URL"
        case .password: "Password"
        }
    }
}

private func receiveCiphertext(_ context: UnsafeMutableRawPointer?, _ bytes: UnsafePointer<UInt8>?, _ count: Int) {
    guard let context else { return }
    let output = context.assumingMemoryBound(to: ValidatedOutput<Data?>.self)
    guard let bytes, count > 0, count <= commonsafe_max_database_bytes(), output.pointee.value == nil else {
        output.pointee.reject()
        return
    }
    output.pointee.value = Data(bytes: bytes, count: count)
}

// The allocation is immutable after construction and the last owner wipes it.
private final class VaultUnlockKey: @unchecked Sendable {
    private let bytes: UnsafeMutablePointer<UInt8>
    let count: Int

    init?(_ password: String) {
        let utf8 = password.utf8
        count = utf8.count
        guard count <= 4096 else { return nil }
        bytes = .allocate(capacity: max(1, count))
        for (offset, byte) in utf8.enumerated() {
            bytes.advanced(by: offset).initialize(to: byte)
        }
    }

    func withBytes<Result>(_ call: (UnsafePointer<UInt8>) -> Result) -> Result {
        call(UnsafePointer(bytes))
    }

    deinit {
        if count > 0 { _ = memset_s(bytes, count, 0, count) }
        bytes.deallocate()
    }
}

struct OrdinaryEntryInput: Sendable {
    let title: String
    let username: String
    let url: String
    let password: String
}

private struct VaultAddEntryKeys: Sendable {
    let title: VaultUnlockKey
    let username: VaultUnlockKey
    let url: VaultUnlockKey
    let protectedValue: VaultUnlockKey

    init?(_ entry: OrdinaryEntryInput) {
        guard let title = VaultUnlockKey(entry.title), let username = VaultUnlockKey(entry.username),
              let url = VaultUnlockKey(entry.url),
              let protectedValue = VaultUnlockKey(entry.password) else { return nil }
        self.title = title
        self.username = username
        self.url = url
        self.protectedValue = protectedValue
    }

    func withInput<Result>(_ call: (UnsafePointer<commonsafe_ordinary_entry_draft>) -> Result) -> Result {
        title.withBytes { titleBytes in
            username.withBytes { userBytes in
                url.withBytes { urlBytes in
                    protectedValue.withBytes { passwordBytes in
                        var input = commonsafe_ordinary_entry_draft(
                            title: commonsafe_utf8_input(data: titleBytes, length: title.count),
                            username: commonsafe_utf8_input(data: userBytes, length: username.count),
                            url: commonsafe_utf8_input(data: urlBytes, length: url.count),
                            password: commonsafe_utf8_input(data: passwordBytes, length: protectedValue.count))
                        return withUnsafePointer(to: &input, call)
                    }
                }
            }
        }
    }
}

final class VaultSession: Sendable {
    let handle: UInt64
    private let ownsHandle: Bool

    #if (os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR) || (DEBUG && COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY)
    init(borrowing handle: UInt64) {
        self.handle = handle
        self.ownsHandle = false
    }
    #endif

    convenience init?(database: Data, password: String) {
        guard let key = VaultUnlockKey(password) else { return nil }
        self.init(database: database, key: key)
    }

    static func prepareUnlock(password: String) -> (@Sendable (Data) -> VaultSession?)? {
        guard let key = VaultUnlockKey(password) else { return nil }
        return { database in VaultSession(database: database, key: key) }
    }

    // The prepared operation owns a bounded, wipe-on-release key, never an unlocked session.
    static func prepareCreation(password: String) -> (@Sendable () -> Data?)? {
        guard let key = VaultUnlockKey(password), key.count > 0 else { return nil }
        return {
            guard !Task.isCancelled else { return nil }
            var snapshot = ValidatedOutput<Data?>(nil)
            let status = key.withBytes { bytes in
                withUnsafeMutablePointer(to: &snapshot) { output in
                    commonsafe_create_empty(bytes, key.count, nil, { _ in Task.isCancelled ? 1 : 0 },
                                            output, receiveCiphertext)
                }
            }
            return status == 0 && !Task.isCancelled ? snapshot.result ?? nil : nil
        }
    }

    // Reauthentication is scoped to one selected read-only source and one field.
    func prepareCopyEdit(source: Data, id: UUID, field: OrdinaryCopyField,
                         value: String, password: String) -> (@Sendable () -> Data?)? {
        guard let key = VaultUnlockKey(password), key.count > 0, let edit = VaultUnlockKey(value) else { return nil }
        return { [self] in
            guard !Task.isCancelled else { return nil }
            var snapshot = ValidatedOutput<Data?>(nil)
            let status = withUnsafeMutablePointer(to: &snapshot) { output in
                source.withUnsafeBytes { database in
                    key.withBytes { password in
                        edit.withBytes { value in
                            withUnsafeBytes(of: id.uuid) { identifier in
                                commonsafe_edit_copy(handle, database.bindMemory(to: UInt8.self).baseAddress,
                                                     database.count, password, key.count,
                                                     identifier.bindMemory(to: UInt8.self).baseAddress,
                                                     field.rawValue, value, edit.count,
                                                     nil, { _ in Task.isCancelled ? 1 : 0 }, output, receiveCiphertext)
                            }
                        }
                    }
                }
            }
            return status == 0 && !Task.isCancelled ? snapshot.result ?? nil : nil
        }
    }

    // Each borrowed field is bounded and wiped by its last owner, including the entry password.
    func prepareAddEntryCopy(source: Data, entry: OrdinaryEntryInput,
                             password: String) -> (@Sendable () -> Data?)? {
        guard let key = VaultUnlockKey(password), key.count > 0,
              let fields = VaultAddEntryKeys(entry) else { return nil }
        return { [self] in
            guard !Task.isCancelled else { return nil }
            var snapshot = ValidatedOutput<Data?>(nil)
            let status = withUnsafeMutablePointer(to: &snapshot) { output in
                source.withUnsafeBytes { database in
                    key.withBytes { master in
                        fields.withInput { input in
                            commonsafe_add_entry_copy(handle, database.bindMemory(to: UInt8.self).baseAddress,
                                                      database.count, master, key.count, input,
                                                      nil, { _ in Task.isCancelled ? 1 : 0 }, output, receiveCiphertext)
                        }
                    }
                }
            }
            return status == 0 && !Task.isCancelled ? snapshot.result ?? nil : nil
        }
    }

    private init?(database: Data, key: VaultUnlockKey) {
        guard !Task.isCancelled else { return nil }
        var result: UInt64 = 0
        let status = database.withUnsafeBytes { data in
            key.withBytes { bytes in
                commonsafe_open_cancellable(data.bindMemory(to: UInt8.self).baseAddress, data.count,
                                            bytes, key.count, nil, { _ in Task.isCancelled ? 1 : 0 },
                                            &result)
            }
        }
        guard status == 0 else { return nil }
        if Task.isCancelled {
            commonsafe_lock(result)
            return nil
        }
        handle = result
        ownsHandle = true
    }

    func entriesByGroup(matching query: String) -> [String: [EntrySummary]]? {
        guard query.utf8.count <= 256, !Task.isCancelled else { return nil }
        let bytes = Array(query.utf8)
        var groups = ValidatedOutput([String: [EntrySummary]]())
        let status = bytes.withUnsafeBufferPointer { query in
            withUnsafeMutablePointer(to: &groups) { groups in
                commonsafe_visit_entries_cancellable(
                    handle, query.baseAddress, query.count, groups,
                    { context, id, path, pathLength, title, titleLength in
                    guard let context else { return }
                    let output = context.assumingMemoryBound(to: ValidatedOutput<[String: [EntrySummary]]>.self)
                    guard let id, let name = decodeUTF8(title, titleLength),
                          let group = decodeUTF8(path, pathLength) else {
                        output.pointee.reject()
                        return
                    }
                    let uuid = UUID(uuid: UnsafeRawPointer(id).loadUnaligned(as: uuid_t.self))
                    output.pointee.value[group, default: []].append(EntrySummary(id: uuid, title: name))
                }, nil, { _ in Task.isCancelled ? 1 : 0 })
            }
        }
        return status == 0 ? groups.result : nil
    }

    func details(for id: UUID) -> EntryDetails? {
        var details: EntryDetails?
        let status = withUnsafeBytes(of: id.uuid) { uuid in
            withUnsafeMutablePointer(to: &details) { output in
                commonsafe_details(handle, uuid.bindMemory(to: UInt8.self).baseAddress,
                                   output) { context, username, usernameLength, url, urlLength in
                    guard let context else { return }
                    let output = context.assumingMemoryBound(to: EntryDetails?.self)
                    guard let user = decodeUTF8(username, usernameLength),
                          let website = decodeUTF8(url, urlLength) else {
                        output.pointee = nil
                        return
                    }
                    output.pointee = EntryDetails(username: user, url: website)
                }
            }
        }
        return status == 0 ? details : nil
    }

    func password(for id: UUID) -> String? {
        var password: String?
        let status = withUnsafeBytes(of: id.uuid) { uuid in
            withUnsafeMutablePointer(to: &password) { output in
                commonsafe_reveal(handle, uuid.bindMemory(to: UInt8.self).baseAddress,
                                  output) { context, password, length in
                    context?.assumingMemoryBound(to: String?.self).pointee = decodeUTF8(password, length)
                }
            }
        }
        return status == 0 ? password : nil
    }

    func oneTimeCode(for id: UUID, at time: TimeInterval) -> (Int32, OneTimeCode?) {
        guard time >= 0, time < 253_402_300_800 else { return (1, nil) }
        var code: (String, UInt64)?
        let status = withUnsafeBytes(of: id.uuid) { uuid in
            withUnsafeMutablePointer(to: &code) { output in
                commonsafe_totp(handle, uuid.bindMemory(to: UInt8.self).baseAddress,
                                UInt64(time), output) { context, digits, length, expiry in
                    context?.assumingMemoryBound(to: (String, UInt64)?.self).pointee =
                        decodeUTF8(digits, length).map { ($0, expiry) }
                }
            }
        }
        guard status == 0, let (digits, expiry) = code else { return (status == 0 ? 1 : status, nil) }
        return (status, OneTimeCode(value: digits, sampledAt: time, expiry: expiry))
    }

    deinit { if ownsHandle { commonsafe_lock(handle) } }
}

func readVaultFile(_ url: URL) throws -> Data {
    let scoped = url.startAccessingSecurityScopedResource()
    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
    let descriptor = try url.withUnsafeFileSystemRepresentation { path in
        guard let path else { throw CocoaError(.fileReadInvalidFileName) }
        let descriptor = open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC)
        guard descriptor >= 0 else { throw CocoaError(.fileReadUnknown) }
        return descriptor
    }
    let file = FileHandle(fileDescriptor: descriptor, closeOnDealloc: true)
    var metadata = stat()
    let limit = commonsafe_max_database_bytes()
    guard fstat(descriptor, &metadata) == 0,
          metadata.st_mode & mode_t(S_IFMT) == mode_t(S_IFREG),
          metadata.st_size > 0, metadata.st_size <= limit else {
        throw CocoaError(.fileReadUnsupportedScheme)
    }
    var data = Data()
    while true {
        try Task.checkCancellation()
        let length = min(64 * 1024, limit - data.count + 1)
        guard let part = try file.read(upToCount: length), !part.isEmpty else { break }
        guard part.count <= limit - data.count else { throw CocoaError(.fileReadTooLarge) }
        data.append(part)
    }
    guard !data.isEmpty else { throw CocoaError(.fileReadCorruptFile) }
    return data
}

let vaultLockAllNotification = Notification.Name("org.commonsafe.lock-all")
