#if (os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR) || (DEBUG && COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY)
import Darwin
import Foundation

@MainActor
final class CreatedAttachmentImports {
    nonisolated static let maxBytes = 128 * 1024

    nonisolated static let loadFile: @Sendable (URL) async -> Data? = { url in
        await Task.detached { try? CreatedAttachmentFile.read(url) }.value
    }

    struct LoadedFile {
        let inventory: CreatedAttachments
        let name: Data
        let bytes: Data
        let replacing: Bool
        let isProtected: Bool
    }

    enum Intake {
        case invalidName
        case invalidFile
        case loaded(LoadedFile)
    }

    private struct Request {
        let id = UUID()
        let inventory: CreatedAttachments
        let selection: Data?
    }

    private var pending: Request?
    private var reading = false
    var hasPendingRequest: Bool { pending != nil }

    func begin(
        _ inventory: CreatedAttachments, selection: Data?, validate: (CreatedAttachments, Data?) -> Bool
    ) -> UUID? {
        guard !reading, pending == nil, validate(inventory, selection) else { return nil }
        let request = Request(inventory: inventory, selection: selection)
        pending = request
        return request.id
    }

    func invalidate() { pending = nil }

    func cancel(_ id: UUID) {
        if pending?.id == id { invalidate() }
    }

    func complete(
        _ id: UUID, url: URL, load: @Sendable (URL) async -> Data?,
        validate: (CreatedAttachments, Data?) -> Bool, finish: (Intake) -> Bool
    ) async -> Bool {
        guard !reading, let request = pending, request.id == id else { return false }
        defer {
            reading = false
            cancel(id)
        }
        guard validate(request.inventory, request.selection) else { return false }
        let name = request.selection ?? Data(url.lastPathComponent.utf8)
        guard (1...255).contains(name.count) else { return finish(.invalidName) }

        reading = true
        let bytes = await load(url)
        // Invalidation retires the request immediately, but the read remains
        // in flight until it settles, even if another session has opened.
        guard pending?.id == id, validate(request.inventory, request.selection) else { return false }
        guard let bytes, bytes.count <= Self.maxBytes else { return finish(.invalidFile) }
        let isProtected = request.inventory.items.first { $0.id == request.selection }?.protected ?? true
        return finish(.loaded(LoadedFile(
            inventory: request.inventory, name: name, bytes: bytes,
            replacing: request.selection != nil, isProtected: isProtected
        )))
    }
}

private enum CreatedAttachmentFile {
    static func read(_ url: URL) throws -> Data {
        let maxBytes = CreatedAttachmentImports.maxBytes
        guard url.isFileURL else { throw CocoaError(.fileReadUnsupportedScheme) }
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let descriptor = try url.withUnsafeFileSystemRepresentation { path in
            guard let path else { throw CocoaError(.fileReadInvalidFileName) }
            let descriptor = open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW)
            guard descriptor >= 0 else { throw CocoaError(.fileReadUnknown) }
            return descriptor
        }
        let file = FileHandle(fileDescriptor: descriptor, closeOnDealloc: true)
        defer { try? file.close() }
        var metadata = stat()
        guard fstat(descriptor, &metadata) == 0,
              metadata.st_mode & mode_t(S_IFMT) == mode_t(S_IFREG),
              metadata.st_size >= 0, metadata.st_size <= maxBytes else {
            throw CocoaError(.fileReadTooLarge)
        }
        var bytes = Data()
        while let part = try file.read(upToCount: min(64 * 1024, maxBytes - bytes.count + 1)), !part.isEmpty {
            guard part.count <= maxBytes - bytes.count else { throw CocoaError(.fileReadTooLarge) }
            bytes.append(part)
        }
        return bytes
    }
}
#endif
