#if (os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR) || (DEBUG && COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY)
#if os(macOS)
import AppKit
#else
import UIKit
#endif
import SwiftUI
import UniformTypeIdentifiers

#if COMMONSAFE_SYNTHETIC_EDITOR

final class DisposableVault {
    fileprivate let editor: OpaquePointer

    init?(useDuplicates: Bool = false) {
        let handle = useDuplicates ? commonsafe_synthetic_create_duplicates() : commonsafe_synthetic_create()
        guard let editor = handle else { return nil }
        self.editor = editor
    }

    fileprivate init(recovered editor: OpaquePointer) { self.editor = editor }

    deinit { commonsafe_synthetic_close(editor) }

    func unlock(password: String) -> VaultSession? {
        var key = Array(password.utf8)
        defer { key.withUnsafeMutableBytes {
            if let base = $0.baseAddress { _ = memset_s(base, $0.count, 0, $0.count) }
        } }
        let handle = key.withUnsafeBufferPointer {
            commonsafe_synthetic_unlock(editor, $0.baseAddress, $0.count)
        }
        return handle == 0 ? nil : VaultSession(borrowing: handle)
    }

    func artifact(_ index: UInt32) -> URL? {
        var path: String?
        withUnsafeMutablePointer(to: &path) { output in
            commonsafe_synthetic_path(editor, index, output) { context, bytes, count in
                context?.assumingMemoryBound(to: String?.self).pointee = decodeUTF8(bytes, count)
            }
        }
        return path.map { URL(fileURLWithPath: $0) }
    }
}

enum ComparisonKind: UInt32 {
    case currentOnly = 1, comparisonOnly, sameChange, differentEdits
    case deletedInCurrentCopy, deletedInComparisonCopy

    var label: String {
        switch self {
        case .currentOnly: "Changed in current copy"
        case .comparisonOnly: "Changed in comparison copy"
        case .sameChange: "Same change in both copies"
        case .differentEdits: "Different edits"
        case .deletedInCurrentCopy: "Deleted in current copy and edited in comparison copy"
        case .deletedInComparisonCopy: "Edited in current copy and deleted in comparison copy"
        }
    }
}

struct ComparisonRow: Identifiable {
    let id = UUID()
    let title: String
    let kind: ComparisonKind
}

@MainActor
final class SyntheticEditorModel: ObservableObject {
    @Published var workspace: DisposableVault?
    @Published var session: VaultSession?
    @Published var password = ""
    @Published var groups: [String: [EntrySummary]] = [:]
    @Published var selection: EntrySummary?
    @Published var field: EditField = .password
    @Published var draft: String?
    @Published var revealed: String?
    @Published var applied = false
    @Published var saved = false
    @Published var conflict = false
    @Published var status = ""
    @Published var error = false
    @Published var confirmDeletion = false
    @Published var showCreatedVault = false
    @Published private(set) var comparisonCopy: DisposableVault?
    @Published private(set) var comparisonRows: [ComparisonRow] = []
    @Published private(set) var reviewReady = false
    @Published private(set) var recovered: DisposableVault?

    var canCompare: Bool {
        saved && session == nil && workspace !== comparisonCopy && comparisonCopy != nil
    }

    func message(_ text: String, error: Bool = false) {
        status = text
        self.error = error
    }

    func create(useDuplicates: Bool = false) {
        guard let next = DisposableVault(useDuplicates: useDuplicates) else {
            message("Could not create a disposable copy.", error: true)
            return
        }
        lock()
        workspace = next
        saved = false
        conflict = false
        message("Disposable copy created.")
    }

    func unlock() { open(workspace) }

    func open(_ source: DisposableVault?) {
        defer { password = "" }
        clearReview()
        guard let unlocked = source?.unlock(password: password),
              let entries = unlocked.entriesByGroup(matching: "") else {
            lock()
            message("Could not unlock. Check the sample password and whether the copy changed.", error: true)
            return
        }
        session = unlocked
        groups = entries
        message("")
    }

    func select(_ entry: EntrySummary) {
        selection = entry
        draft = nil
        revealed = nil
    }

    func generate(_ session: VaultSession) {
        var output: String?
        let result = withUnsafeMutablePointer(to: &output) { output in
            commonsafe_generate_password(session.handle, 24, output) { context, bytes, count in
                context?.assumingMemoryBound(to: String?.self).pointee = decodeUTF8(bytes, count)
            }
        }
        if result == 0, let output {
            draft = output
            message("Generated a password. Apply the edit to use it.")
        } else {
            message("Could not generate a password.", error: true)
        }
    }

    func apply(_ session: VaultSession, to entry: EntrySummary) {
        guard let draft else { return }
        var bytes = Array(draft.utf8)
        defer { bytes.withUnsafeMutableBytes {
            if let base = $0.baseAddress { _ = memset_s(base, $0.count, 0, $0.count) }
        } }
        let result = withUnsafeBytes(of: entry.id.uuid) { uuid in
            bytes.withUnsafeBufferPointer {
                commonsafe_edit_entry(session.handle, uuid.bindMemory(to: UInt8.self).baseAddress,
                                      field.rawValue, $0.baseAddress, $0.count)
            }
        }
        guard result == 0 else {
            message("Invalid replacement. Use up to 4,096 UTF-8 bytes and a nonblank title.", error: true)
            return
        }
        self.draft = nil
        applied = true
        if let updated = session.entriesByGroup(matching: "") {
            groups = updated
            selection = updated.values.joined().first { $0.id == entry.id }
        }
        message("Edit applied. Save and lock to write the encrypted copy.")
    }

    func delete(_ session: VaultSession, _ entry: EntrySummary) {
        guard let workspace, !saved, draft == nil, self.session === session else { return }
        let result = withUnsafeBytes(of: entry.id.uuid) { uuid in
            commonsafe_synthetic_delete_entry(workspace.editor, uuid.bindMemory(to: UInt8.self).baseAddress)
        }
        guard result == 0 else {
            message("Could not delete the synthetic entry.", error: true)
            return
        }
        selection = nil
        applied = true
        groups = session.entriesByGroup(matching: "") ?? [:]
        message("Entry deleted in this copy. Save and lock to write the encrypted copy.")
    }

    func keepForComparison() {
        guard saved, session == nil, let workspace else { return }
        comparisonCopy = workspace
        clearReview()
        message("Comparison copy set aside. Create another copy to review the two versions.")
    }

    func compareSavedCopies() {
        clearReview()
        guard canCompare, let workspace, let comparisonCopy else { return }
        var rows = ValidatedOutput([ComparisonRow]())
        let status = withUnsafeMutablePointer(to: &rows) {
            commonsafe_synthetic_sync_compare(workspace.editor, comparisonCopy.editor,
                                              $0) { context, code, bytes, count in
                guard let context else { return }
                let output = context.assumingMemoryBound(to: ValidatedOutput<[ComparisonRow]>.self)
                guard let kind = ComparisonKind(rawValue: code), let title = decodeUTF8(bytes, count) else {
                    output.pointee.reject()
                    return
                }
                output.pointee.value.append(ComparisonRow(title: title, kind: kind))
            }
        }
        guard status == 0, let decodedRows = rows.result else {
            message("Could not verify both saved copies for comparison.", error: true)
            return
        }
        comparisonRows = decodedRows
        reviewReady = true
        message("Both encrypted versions are retained. Choose a copy or merge eligible edits.")
    }

    var canMergeDisjointCopies: Bool {
        let changes = Set(comparisonRows.map(\.kind))
        return reviewReady && changes == [.currentOnly, .comparisonOnly]
    }

    @discardableResult
    func recover(preferComparisonCopy: Bool) -> Bool {
        recover(choice: preferComparisonCopy ? 2 : 1)
    }

    @discardableResult
    func mergeDisjointCopies() -> Bool {
        guard canMergeDisjointCopies else { return false }
        return recover(choice: 3)
    }

    private func recover(choice: UInt32) -> Bool {
        guard reviewReady, canCompare, let workspace, let comparisonCopy else { return false }
        guard let editor = commonsafe_synthetic_sync_recover(workspace.editor, comparisonCopy.editor, choice) else {
            message(choice == 3 ? "These copies need manual review. Both originals are available."
                                : "Could not create a verified recovery copy.", error: true)
            return false
        }
        recovered = DisposableVault(recovered: editor)
        clearReview()
        message(choice == 3 ? "Saved a separate merged copy read-only. Both originals are available."
                            : "Recovered a separate read-only copy. Both originals are available.")
        return true
    }

    private func clearReview() {
        comparisonRows = []
        reviewReady = false
    }

    func save() {
        guard let workspace, applied, draft == nil else { return }
        switch commonsafe_synthetic_save(workspace.editor) {
        case 0:
            saved = true
            lock()
            message("Saved a separate encrypted copy and locked. The original and recovery copy are available.")
        case 2:
            conflict = true
            lock()
            message(
                "The working copy changed. Your candidate and the original recovery copy are available.", error: true
            )
        case 3:
            saved = true
            lock()
            message(
                "The separate copy is visible, but the folder sync failed. " +
                "Verify the saved and recovery copies.", error: true
            )
        default:
            message("Could not save a separate copy. You can retry or discard and lock.", error: true)
        }
    }

    func lockOnDeactivate() {
        if session != nil {
            let discarded = applied || draft != nil
            lock()
            message(discarded ? "Unsaved changes discarded when the app lost focus." : "Vault locked.")
        } else {
            password = ""
            clearReview()
        }
    }

    func lock() {
        if let workspace { commonsafe_synthetic_lock(workspace.editor) }
        if let comparisonCopy, comparisonCopy !== workspace { commonsafe_synthetic_lock(comparisonCopy.editor) }
        if let recovered { commonsafe_synthetic_lock(recovered.editor) }
        clearReview()
        session = nil
        groups = [:]
        selection = nil
        draft = nil
        revealed = nil
        confirmDeletion = false
        applied = false
        password = ""
    }
}

#if COMMONSAFE_SYNC_LIFECYCLE_FIXTURE
private enum FixtureSyncTrigger: UInt32 {
    case open, resume, reconnect, activeTick
}

private extension SyntheticEditorModel {
    func fixtureSync(_ trigger: FixtureSyncTrigger, mode: UInt32, now: UInt64, version: UInt64,
                     peer: DisposableVault? = nil) -> CommonsafeFixtureReadResult? {
        guard let workspace else { return nil }
        var result = CommonsafeFixtureReadResult()
        let success = commonsafe_synthetic_read_fixture(workspace.editor, peer?.editor,
            session?.handle ?? 0, trigger.rawValue, mode, now, version, &result)
        return success == 1 ? result : nil
    }
}
#endif
#endif
#endif
