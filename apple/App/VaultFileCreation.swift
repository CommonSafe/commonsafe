import Darwin
import Foundation

// Only generic publication outcomes cross a lock boundary: never names, paths or keys.
enum OrdinaryLatePublicationNotice: Equatable {
    case saved, uncertain

    var text: String {
        switch self {
        case .saved: "A new encrypted file was saved. Choose it explicitly to add its name."
        case .uncertain: "A file save could not be confirmed. Check the chosen folder before trying again."
        }
    }
}

enum OrdinaryPublicationDisposition: Equatable { case register, unregistered, late }

struct OrdinaryPublicationScope {
    let stillCurrent: () -> Bool
    let recordLate: (OrdinaryLatePublicationNotice) -> Void

    func disposition(cancelled: Bool) -> OrdinaryPublicationDisposition {
        guard stillCurrent() else { return .late }
        return cancelled ? .unregistered : .register
    }
}

// Local, explicitly selected directories only. A fresh verified ciphertext is staged and published
// with exclusive rename; a collision, cancellation or staging failure never replaces a file.
enum VaultFileCreation {
    enum Failure: Error {
        case unavailable, invalidName, invalidSnapshot, cancelled, collision, staging, uncertain
    }

    static func validName(_ name: String) -> Bool {
        VaultRegistrationCatalog.normalized(name) == name && !name.hasPrefix(".") && name.utf8.count <= 200
    }

    // KDBX uses the exact UTF-8 key bytes, not Swift's canonical string equality.
    static func confirmationMatches(_ password: String, _ confirmation: String) -> Bool {
        (1...4096).contains(password.utf8.count) && password.utf8.elementsEqual(confirmation.utf8)
    }

    static func publish(_ snapshot: Data, named name: String, in directory: URL,
                        cancelled: () -> Bool = { Task.isCancelled }) throws -> URL {
        guard validName(name) else { throw Failure.invalidName }
        guard !snapshot.isEmpty, snapshot.count <= commonsafe_max_database_bytes() else {
            throw Failure.invalidSnapshot
        }
        if cancelled() { throw Failure.cancelled }
        let granted = directory.startAccessingSecurityScopedResource()
        defer { if granted { directory.stopAccessingSecurityScopedResource() } }
        let parent = try openSelectedDirectory(directory)
        defer { _ = close(parent) }
        let filename = name + ".kdbx"
        try stageAndPublish(snapshot, parent: parent, filename: filename, cancelled: cancelled)
        return directory.appendingPathComponent(filename, isDirectory: false)
    }

    private static func openSelectedDirectory(_ directory: URL) throws -> Int32 {
        guard directory.isFileURL,
              try directory.resourceValues(forKeys: [.volumeIsLocalKey]).volumeIsLocal == true else {
            throw Failure.unavailable
        }
        let parent = open(directory.path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
        guard parent >= 0 else { throw Failure.unavailable }
        var parentInfo = stat()
        guard fstat(parent, &parentInfo) == 0, parentInfo.st_uid == geteuid(),
              parentInfo.st_mode & 0o022 == 0 else {
            _ = close(parent)
            throw Failure.unavailable
        }
        return parent
    }

    private static func stageAndPublish(_ snapshot: Data, parent: Int32, filename: String,
                                        cancelled: () -> Bool) throws {
        let stage = ".commonsafe-creation-" + UUID().uuidString
        let descriptor = openat(parent, stage, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard descriptor >= 0 else { throw Failure.staging }
        defer { _ = close(descriptor) }
        var info = stat()
        guard fstat(descriptor, &info) == 0 else { throw Failure.uncertain }
        do {
            try writeAll(snapshot, descriptor: descriptor, cancelled: cancelled)
            guard fsync(descriptor) == 0, exactFile(parent, name: stage, info: info) else { throw Failure.staging }
            if cancelled() { throw Failure.cancelled }
            guard renameatx_np(parent, stage, parent, filename, UInt32(RENAME_EXCL)) == 0 else {
                throw errno == EEXIST ? Failure.collision : Failure.staging
            }
        } catch {
            guard exactFile(parent, name: stage, info: info), unlinkat(parent, stage, 0) == 0,
                  fsync(parent) == 0 else { throw Failure.uncertain }
            throw error
        }
        // The destination may already be published on a durability failure. No automatic retry.
        guard exactFile(parent, name: filename, info: info), fsync(parent) == 0 else { throw Failure.uncertain }
    }

    private static func exactFile(_ parent: Int32, name: String, info: stat) -> Bool {
        var actual = stat()
        return fstatat(parent, name, &actual, AT_SYMLINK_NOFOLLOW) == 0 &&
            actual.st_dev == info.st_dev && actual.st_ino == info.st_ino &&
            actual.st_mode & S_IFMT == S_IFREG && actual.st_nlink == 1
    }

    private static func writeAll(_ snapshot: Data, descriptor: Int32, cancelled: () -> Bool) throws {
        try snapshot.withUnsafeBytes { bytes in
            guard let base = bytes.baseAddress else { throw Failure.invalidSnapshot }
            var offset = 0
            while offset < bytes.count {
                if cancelled() { throw Failure.cancelled }
                let written = write(descriptor, base.advanced(by: offset), bytes.count - offset)
                if written < 0 && errno == EINTR { continue }
                guard written > 0 else { throw Failure.staging }
                offset += written
            }
        }
    }
}
