#if (os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR) || (DEBUG && COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY)
#if os(macOS)
import AppKit
#else
import UIKit
#endif
import SwiftUI
import UniformTypeIdentifiers

final class CreatedVaultLibrary {
    fileprivate let handle: OpaquePointer

    @MainActor
    init?() {
        #if os(iOS)
        guard UIApplication.shared.isProtectedDataAvailable,
              let support = try? FileManager.default.url(
                for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true
              ),
              let handle = CreatedVault.withBytes(support.path, {
                  commonsafe_created_library_open_mobile($0, $1)
              }) else { return nil }
        #else
        guard let handle = commonsafe_created_library_open() else { return nil }
        #endif
        self.handle = handle
    }

    #if os(macOS)
    init?(test id: UUID? = nil) {
        let handle: OpaquePointer?
        if let id {
            handle = withUnsafeBytes(of: id.uuid) {
                commonsafe_created_library_open_test($0.bindMemory(to: UInt8.self).baseAddress)
            }
        } else {
            handle = commonsafe_created_library_new_test()
        }
        guard let handle else { return nil }
        self.handle = handle
    }

    func testID() -> UUID? {
        var id: UUID?
        withUnsafeMutablePointer(to: &id) { output in
            commonsafe_created_library_test_id(handle, output) { context, bytes, count in
                context?.assumingMemoryBound(to: UUID?.self).pointee =
                    decodeUTF8(bytes, count).flatMap(UUID.init(uuidString:))
            }
        }
        return id
    }
    #endif

    deinit { commonsafe_created_library_close(handle) }

    func rows() -> [CreatedLibraryRow]? {
        var rows = ValidatedOutput([CreatedLibraryRow]())
        let status = withUnsafeMutablePointer(to: &rows) { output in
            commonsafe_created_library_list(handle, output) { context, id, bytes, count in
                guard let context else { return }
                let output = context.assumingMemoryBound(to: ValidatedOutput<[CreatedLibraryRow]>.self)
                guard let id, let label = decodeUTF8(bytes, count) else {
                    output.pointee.reject()
                    return
                }
                let uuid = UUID(uuid: UnsafeRawPointer(id).loadUnaligned(as: uuid_t.self))
                output.pointee.value.append(CreatedLibraryRow(id: uuid, label: label))
            }
        }
        return status == 0 ? rows.result : nil
    }
}

private final class CreatedVault {
    let editor: OpaquePointer

    #if os(macOS)
    init?(password: String, cleanupFailed: inout Bool) {
        var cleanupStatus: UInt8 = 0
        let handle = Self.withBytes(password) {
            commonsafe_created_vault_new_with_cleanup_status($0, $1, &cleanupStatus)
        }
        cleanupFailed = cleanupStatus == 1
        guard let editor = handle else { return nil }
        self.editor = editor
    }

    init?(code: String, password: String) {
        let handle = Self.withBytes(code) { code, codeLength in
            Self.withBytes(password) { password, passwordLength in
                commonsafe_created_vault_open_owned(code, codeLength, password, passwordLength)
            }
        }
        guard let handle else { return nil }
        editor = handle
    }

    #endif

    init?(library: CreatedVaultLibrary, label: String, password: String) {
        let handle = Self.withBytes(label) { label, labelLength in
            Self.withBytes(password) { password, passwordLength in
                commonsafe_created_library_new_vault(library.handle, label, labelLength, password, passwordLength)
            }
        }
        guard let handle else { return nil }
        editor = handle
    }

    init?(library: CreatedVaultLibrary, id: UUID, password: String) {
        let handle = withUnsafeBytes(of: id.uuid) { id in
            Self.withBytes(password) { password, length in
                commonsafe_created_library_open_vault(library.handle, id.bindMemory(to: UInt8.self).baseAddress,
                                                     password, length)
            }
        }
        guard let handle else { return nil }
        editor = handle
    }

    deinit { commonsafe_created_vault_close(editor) }

    func code() -> String? {
        var result: String?
        withUnsafeMutablePointer(to: &result) { output in
            commonsafe_created_vault_code(editor, output) { context, bytes, count in
                context?.assumingMemoryBound(to: String?.self).pointee = decodeUTF8(bytes, count)
            }
        }
        return result
    }

    static func withBytes<T>(_ text: String, _ call: (UnsafePointer<UInt8>?, Int) -> T) -> T {
        var bytes = Array(text.utf8)
        defer { bytes.withUnsafeMutableBytes {
            if let base = $0.baseAddress { _ = memset_s(base, $0.count, 0, $0.count) }
        } }
        return bytes.withUnsafeBufferPointer { call($0.baseAddress, $0.count) }
    }

    #if os(macOS)
    func latest() -> URL? {
        var path: String?
        withUnsafeMutablePointer(to: &path) { output in
            commonsafe_created_vault_path(editor, output) { context, bytes, count in
                context?.assumingMemoryBound(to: String?.self).pointee = decodeUTF8(bytes, count)
            }
        }
        return path.map { URL(fileURLWithPath: $0) }
    }
    #endif
}

#if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
struct CreatedPasswordPolicy {
    var length = 24
    var uppercase = true
    var lowercase = true
    var digits = true
    var symbols = true
    var omitAmbiguous = false
    var permittedSymbols = ""

    var flags: UInt32 {
        (uppercase ? 1 : 0) | (lowercase ? 2 : 0) | (digits ? 4 : 0)
            | (symbols ? 8 : 0) | (omitAmbiguous ? 16 : 0)
    }
}

final class CreatedBackupReview {
    let restoring: Bool
    fileprivate private(set) var handle: UnsafeMutableRawPointer?

    fileprivate init(_ handle: UnsafeMutableRawPointer, restoring: Bool) {
        self.handle = handle
        self.restoring = restoring
    }

    fileprivate func close() {
        if let handle {
            if restoring {
                commonsafe_synthetic_restore_close(handle)
            } else {
                commonsafe_synthetic_backup_close(handle)
            }
        }
        handle = nil
    }

    deinit { close() }
}

final class CreatedRecoveryReview {
    let id = UUID()
    let summary: CommonsafeRecoveryReviewSummary
    fileprivate private(set) var handle: UnsafeMutableRawPointer?

    fileprivate init(handle: UnsafeMutableRawPointer, summary: CommonsafeRecoveryReviewSummary) {
        self.handle = handle
        self.summary = summary
    }

    fileprivate func close() {
        if let handle { commonsafe_synthetic_recovery_review_close(handle) }
        handle = nil
    }

    deinit { close() }
}

final class CreatedAuthenticatorImport {
    let id = UUID()
    fileprivate let handle: UnsafeMutableRawPointer

    fileprivate init(_ handle: UnsafeMutableRawPointer) { self.handle = handle }
    deinit { commonsafe_synthetic_auth_close(handle) }
}

final class CreatedImportReview {
    let id = UUID()
    let rows: [ImportPreviewRow]
    let authenticating: Bool
    fileprivate private(set) var handle: UnsafeMutableRawPointer?

    fileprivate init(handle: UnsafeMutableRawPointer, rows: [ImportPreviewRow], authenticating: Bool = false) {
        self.handle = handle
        self.authenticating = authenticating
        self.rows = rows
    }

    fileprivate func close() {
        if !authenticating, let handle { commonsafe_synthetic_import_close(handle) }
        handle = nil
    }

    deinit { close() }
}

final class CreatedWorkbookImport {
    let sheets: [ImportSheetName]
    fileprivate private(set) var handle: UnsafeMutableRawPointer?

    fileprivate init(handle: UnsafeMutableRawPointer, sheets: [ImportSheetName]) {
        self.handle = handle
        self.sheets = sheets
    }

    fileprivate func close() {
        if let handle { commonsafe_synthetic_workbook_close(handle) }
        handle = nil
    }

    deinit { close() }
}

final class CreatedMergeReview {
    let id = UUID()
    fileprivate private(set) var handle: UnsafeMutableRawPointer?
    let entries: [UUID]
    let survivor: UUID
    fileprivate let conflictList: MergeConflictList
    var conflicts: [MergeConflict] { conflictList.items }
    let comparison: MergeComparison

    fileprivate init(handle: UnsafeMutableRawPointer, entries: [UUID], survivor: UUID, conflicts: MergeConflictList,
                     comparison: MergeComparison) {
        self.handle = handle
        self.entries = entries
        self.survivor = survivor
        self.conflictList = conflicts
        self.comparison = comparison
    }

    fileprivate func close() {
        if let handle { commonsafe_synthetic_merge_close(handle) }
        handle = nil
    }

    deinit { close() }
}

#endif

@MainActor
final class CreatedVaultModel: ObservableObject {
    private var vault: CreatedVault?
    private var hasUnsavedChanges = false {
        didSet {
            #if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
            checkup = nil
            clearMergeReview()
            resetWorkbookImport()
            cancelRecoveryReview()
            cancelBackupReview()
            #endif
        }
    }
    #if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
    @Published private(set) var checkup: CreatedCheckup?
    @Published private(set) var mergeReview: CreatedMergeReview?
    @Published private(set) var mergeCandidates: [UUID] = []
    @Published var mergeSurvivor: UUID? {
        didSet { if oldValue != mergeSurvivor && mergeReview != nil { clearMergeReview() } }
    }
    @Published var mergeChoices: [UInt32: UUID] = [:] {
        didSet { if oldValue != mergeChoices { confirmMerge = false } }
    }
    @Published var mergedNotes = "" {
        didSet {
            mergeNotesReviewed = false
            confirmMerge = false
        }
    }
    @Published var mergeNotesReviewed = false { didSet { confirmMerge = false } }
    @Published private(set) var mergeRevealed: [MergeCellKey: String] = [:]
    @Published var confirmMerge = false
    @Published var importDecisions = CreatedImportDecisions()
    @Published private(set) var importReview: CreatedImportReview?
    @Published private(set) var importResult: String?
    @Published var importingFixture = false
    @Published var importSource = ImportFixture.csv { didSet { resetWorkbookImport() } }
    @Published private(set) var importWorkbook: CreatedWorkbookImport?
    @Published private(set) var importWorksheet: UInt32?
    @Published private(set) var importSheetHeaders: [String] = []
    @Published var importSheetMapping: [ImportColumn] = [] { didSet { resetImportReview() } }
    @Published var importPreset = ImportPreset.detect { didSet { resetImportReview() } }
    @Published var importGroup: UUID? {
        didSet {
            if oldValue != importGroup {
                resetImportReview()
                resetAuthenticatorImport()
            }
        }
    }
    @Published private(set) var authenticatorImport: CreatedAuthenticatorImport?
    @Published private(set) var authenticatorProgress = CommonsafeAuthProgress()
    var authenticatorReady: Bool {
        let count = authenticatorProgress.count
        return (1...8).contains(count) && authenticatorProgress.received == (1 << count) - 1
    }
    @Published var importMapping: [ImportColumn] = [.title, .url, .username, .password, .notes] {
        didSet { resetImportReview() }
    }
    @Published var passwordPolicy = CreatedPasswordPolicy()
    @Published private(set) var backupReview: CreatedBackupReview?
    @Published var confirmBackup = false
    private(set) var restoredBackup: URL?
    @Published private(set) var recoveryReview: CreatedRecoveryReview?
    @Published var confirmRecoveryReview = false
    @Published private(set) var recoveryReadyToCommit = false
    @Published var confirmRecoveryAdoption = false
    var canRunCheckup: Bool { library?.testID() != nil && canEdit }
    #endif
    #if os(macOS)
    @Published private(set) var viewingRecovery = false
    #endif
    private let library: CreatedVaultLibrary?
    private let temporaryFixtures: Bool
    @Published private(set) var libraryRows: [CreatedLibraryRow] = []
    @Published var pickedVault: UUID?
    @Published var vaultLabel = ""
    @Published private(set) var session: VaultSession?
    @Published private(set) var entries: [EntrySummary] = []
    @Published private(set) var latest: URL?
    @Published private(set) var oneTimeCode: OneTimeCode?
    @Published private(set) var selected: EntrySummary?
    @Published private(set) var entryFields: CommonsafeEntryFieldState?
    @Published private(set) var revealedEmail: String?
    @Published var emailDraft = ""
    @Published private(set) var customFields: CreatedCustomFields?
    @Published var customSelection: Data? {
        didSet { if oldValue != customSelection { clearCustomDraft() } }
    }
    @Published private(set) var revealedCustomValue: String?
    @Published var customNameDraft = ""
    @Published var customValueDraft = ""
    @Published var protectNewCustomField = true
    @Published private(set) var attachments: CreatedAttachments?
    @Published var attachmentSelection: Data? {
        didSet { if oldValue != attachmentSelection { attachmentImports.invalidate() } }
    }
    private let attachmentImports = CreatedAttachmentImports()
    @Published private(set) var iconSelection: CreatedIconSelection?
    @Published var iconDraft: CreatedIconChoice?
    @Published private(set) var history: CreatedHistory?
    @Published var historySelection: Int?
    @Published private(set) var recycleBin: CreatedRecycleBin?
    @Published var recycledSelection: UUID?
    private var recoveryScope = UUID()
    @Published private(set) var hierarchy: CreatedHierarchy?
    @Published private(set) var classification: CreatedClassification?
    @Published var groupSelection: UUID? {
        didSet { if oldValue != groupSelection { groupName = "" } }
    }
    @Published var groupName = ""
    @Published var moveDestination: UUID?
    @Published var tagsDraft = ""
    @Published var expiryEdit = CreatedExpiryEdit.keep
    @Published var expiryDate = Date()
    @Published var expirySecond = 0
    @Published private(set) var status = ""
    @Published var password = ""
    @Published var confirmation = ""
    @Published var workspaceCode = ""
    @Published private(set) var savedCode: String?
    @Published var title = ""
    @Published var field = EditField.password {
        didSet { if oldValue != field { replacement = "" } }
    }
    @Published var replacement = ""

    init(library: CreatedVaultLibrary? = nil, temporaryFixtures: Bool = false) {
        self.temporaryFixtures = temporaryFixtures
        self.library = temporaryFixtures ? nil : (library ?? CreatedVaultLibrary())
        if !temporaryFixtures {
            refreshLibrary()
        }
    }

    #if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
    @discardableResult
    func applyGeneratedPassword(_ expected: CreatedEntryTarget, policy: CreatedPasswordPolicy) -> Bool {
        guard canRunCheckup, entryTarget == expected, field == .password, replacement.isEmpty,
              mergeReview == nil, !importingFixture, recoveryReview == nil, backupReview == nil,
              let vault, let state = readEntryFields(), state.revision == expected.revision,
              !Task.isCancelled else { return false }
        let symbols = Array(policy.permittedSymbols.utf8.prefix(33))
        let result = withUnsafeBytes(of: expected.entry.uuid) { id in
            symbols.withUnsafeBufferPointer { allowed in
                commonsafe_synthetic_password_policy_apply(vault.editor, expected.session,
                    id.bindMemory(to: UInt8.self).baseAddress, expected.revision, policy.length, policy.flags,
                    allowed.isEmpty ? nil : allowed.baseAddress, allowed.count,
                    nil, { _ in Task.isCancelled ? 1 : 0 })
            }
        }
        guard result == 0 else {
            status = "Could not apply the generated password. Check the password options and selected entry."
            return false
        }
        hasUnsavedChanges = true
        refresh()
        status = "Generated password applied to the unsaved edit. Save an encrypted copy to keep it."
        return true
    }

    @discardableResult
    func beginBackupReview(restoring: Bool = false) -> Bool {
        cancelBackupReview()
        guard canRunCheckup, !hasUnsavedChanges, !hasUnappliedInput, !importingFixture,
              mergeReview == nil, recoveryReview == nil, let vault, let session, !Task.isCancelled
        else { return false }
        let candidate = restoring ? commonsafe_synthetic_restore_begin(vault.editor, session.handle)
            : commonsafe_synthetic_backup_begin(vault.editor, session.handle)
        guard let handle = candidate else {
            status = restoring ? "No backup matches this verified saved generation."
                : "The saved generation could not be verified or its backup location is occupied."
            return false
        }
        backupReview = CreatedBackupReview(handle, restoring: restoring)
        status = ""
        return true
    }

    func cancelBackupReview() {
        backupReview?.close()
        backupReview = nil
        confirmBackup = false
    }

    @discardableResult
    func copyBackup(_ review: CreatedBackupReview) -> Bool {
        guard backupReview === review, confirmBackup, !hasUnsavedChanges, !hasUnappliedInput,
              let vault, let handle = review.handle, !Task.isCancelled else { return false }
        if review.restoring {
            restoredBackup = nil
            var path: String?
            let result = withUnsafeMutablePointer(to: &path) { output in
                commonsafe_synthetic_restore_copy(vault.editor, handle, 1, output,
                    { _ in Task.isCancelled ? 1 : 0 },
                    { context, bytes, length in
                        context?.assumingMemoryBound(to: String?.self).pointee = decodeUTF8(bytes, length)
                    })
            }
            cancelBackupReview()
            if result == 0, let path {
                restoredBackup = URL(fileURLWithPath: path)
                status = "Restored a separate KDBX copy for read-only opening in the private test workspace."
                return true
            }
            status = result == 2 ? "A separate restored file may exist. Completion was not verified."
                : "Could not restore this backup. Review the saved generation again."
            return false
        }
        let result = commonsafe_synthetic_backup_copy(vault.editor, handle, 1)
        cancelBackupReview()
        switch result {
        case 0:
            status = "Verified portable-backup.kdbx in this test vault’s private workspace."
        case 2:
            status = "A backup may exist. Its completion was not verified. No retry was made."
        default:
            status = "Could not create the backup. Review the current saved vault again."
        }
        return result == 0
    }

    @discardableResult
    func beginRecoveryReview() -> Bool {
        cancelRecoveryReview()
        guard canRunCheckup, !hasUnsavedChanges, !hasUnappliedInput, !importingFixture,
              mergeReview == nil, let vault, let session else { return false }
        var summary = CommonsafeRecoveryReviewSummary()
        guard let handle = commonsafe_synthetic_recovery_review_begin(vault.editor, session.handle, &summary) else {
            status = "No verified draft matches this saved vault. You can still try opening an older draft read-only."
            return false
        }
        hideCode()
        clearEmail()
        clearCustomDraft()
        recoveryReview = CreatedRecoveryReview(handle: handle, summary: summary)
        status = ""
        return true
    }

    func cancelRecoveryReview() {
        recoveryReview?.close()
        recoveryReview = nil
        confirmRecoveryReview = false
        recoveryReadyToCommit = false
        confirmRecoveryAdoption = false
    }

    @discardableResult
    func validateRecoveryReview(_ expected: CreatedRecoveryReview) -> Bool {
        guard recoveryReview === expected else { return false }
        guard !hasUnsavedChanges, let vault, let handle = expected.handle,
              commonsafe_synthetic_recovery_review_current(vault.editor, handle) == 1 else {
            cancelRecoveryReview()
            status = "The saved vault or draft changed. Open a fresh review."
            return false
        }
        return true
    }

    @discardableResult
    func checkRecoveryEligibility(_ expected: CreatedRecoveryReview, prepareAdoption: Bool = false) -> Bool {
        guard confirmRecoveryReview, !recoveryReadyToCommit, !hasUnappliedInput, validateRecoveryReview(expected),
              let vault, let handle = expected.handle else { return false }
        let result = commonsafe_synthetic_recovery_review_confirm(vault.editor, handle, 1)
        if result == 0, prepareAdoption {
            recoveryReadyToCommit = true
            confirmRecoveryReview = false
        } else {
            cancelRecoveryReview()
        }
        status = result == 0
            ? "Draft verified against this saved vault. Both copies remain available."
            : "Could not verify this draft against the saved vault."
        return result == 0
    }

    @discardableResult
    func adoptRecoveryDraft(_ expected: CreatedRecoveryReview) -> Bool {
        guard recoveryReadyToCommit, confirmRecoveryAdoption, !hasUnappliedInput,
              validateRecoveryReview(expected), let vault, let handle = expected.handle else { return false }
        let result = commonsafe_synthetic_recovery_review_adopt(vault.editor, handle, 1)
        if result == 0 || result == 2 {
            lock()
            latest = nil
            status = result == 0
                ? "Saved the draft as a new generation. Reopen the test vault to continue."
                : "Commit durability is uncertain. Reopen the test vault to check the saved generation."
        } else {
            cancelRecoveryReview()
            status = "The draft could not be committed. Reopen the saved vault and review the draft again."
        }
        return result == 0
    }

    private func resetImportReview() {
        importReview?.close()
        importReview = nil
        importDecisions = CreatedImportDecisions()
    }

    private func resetWorkbookImport() {
        resetImportReview()
        resetAuthenticatorImport()
        importWorkbook?.close()
        importWorkbook = nil
        importWorksheet = nil
        importSheetHeaders = []
        importSheetMapping = []
    }

    private func resetAuthenticatorImport() {
        authenticatorImport = nil
        authenticatorProgress = CommonsafeAuthProgress()
    }

    @discardableResult
    func acceptAuthenticatorPart(_ part: UInt32) -> Bool {
        guard importingFixture, importSource == .authenticator, importReview == nil, canRunCheckup,
              !hasUnsavedChanges, !hasUnappliedInput, !Task.isCancelled,
              let vault, let session, let importGroup else { return false }
        if authenticatorImport == nil {
            let opened = withUnsafeBytes(of: importGroup.uuid) { id in
                commonsafe_synthetic_auth_open(vault.editor, session.handle,
                    id.bindMemory(to: UInt8.self).baseAddress)
            }
            guard let opened else { return false }
            authenticatorImport = CreatedAuthenticatorImport(opened)
        }
        guard let intake = authenticatorImport else { return false }
        var progress = CommonsafeAuthProgress()
        let result = commonsafe_synthetic_auth_part(vault.editor, intake.handle, part, &progress)
        guard result == 0 else {
            resetWorkbookImport()
            switch result {
            case 2: status = "That part belongs to another batch or conflicts with a received part. Start again."
            case 3: status = "That fixture part is malformed. Start again."
            default: status = "The fixture or saved destination changed. Start again."
            }
            return false
        }
        authenticatorProgress = progress
        status = progress.duplicate == 1 ? "That part was already received." : ""
        return true
    }

    func validateAuthenticatorImport() -> Bool {
        guard let intake = authenticatorImport else { return false }
        guard let vault, commonsafe_synthetic_auth_current(vault.editor, intake.handle) == 1 else {
            resetWorkbookImport()
            status = "The saved destination changed. Start the fixture again."
            return false
        }
        return true
    }

    @discardableResult
    func inspectImportWorkbook() -> Bool {
        resetWorkbookImport()
        guard importingFixture, importSource.isWorkbook, canRunCheckup,
              !hasUnsavedChanges, !hasUnappliedInput, let vault, let session else { return false }
        guard let handle = commonsafe_synthetic_workbook_open(
            vault.editor, session.handle, importSource.rawValue
        ) else {
            status = "This workbook fixture could not be verified."
            return false
        }
        guard let names = importWorkbookNames(handle, editor: vault.editor, sheet: nil), !names.isEmpty else {
            commonsafe_synthetic_workbook_close(handle)
            status = "The workbook or saved vault changed during inspection."
            return false
        }
        importWorkbook = CreatedWorkbookImport(handle: handle, sheets: names)
        status = ""
        return true
    }

    private func importWorkbookNames(_ handle: UnsafeMutableRawPointer, editor: OpaquePointer,
                                     sheet: ImportSheetName?) -> [ImportSheetName]? {
        var names = ValidatedOutput([ImportSheetName]())
        let exact = sheet?.exact ?? Data()
        let result = withUnsafeMutablePointer(to: &names) { context in
            exact.withUnsafeBytes { bytes in
                commonsafe_synthetic_workbook_visit(editor, handle, sheet?.id ?? 0,
                    bytes.bindMemory(to: UInt8.self).baseAddress, exact.count,
                    context) { context, index, bytes, count in
                        guard let context else { return }
                        let output = context.assumingMemoryBound(to: ValidatedOutput<[ImportSheetName]>.self)
                        guard let bytes, count >= 0,
                              let sheet = ImportSheetName(id: index, exact: Data(bytes: bytes, count: count)) else {
                            output.pointee.reject()
                            return
                        }
                        output.pointee.value.append(sheet)
                    }
            }
        }
        return result == 0 ? names.result : nil
    }

    @discardableResult
    func selectImportWorksheet(_ index: UInt32?) -> Bool {
        resetImportReview()
        importWorksheet = nil
        importSheetHeaders = []
        importSheetMapping = []
        guard let index else { return true }
        guard let vault, let book = importWorkbook, let handle = book.handle,
              let sheet = book.sheets.first(where: { $0.id == index }),
              let headers = importWorkbookNames(handle, editor: vault.editor, sheet: sheet) else {
            status = "Choose a worksheet from the verified workbook."
            return false
        }
        importWorksheet = index
        importSheetHeaders = headers.map(\.label)
        let known: [String: ImportColumn] = [
            "Account Name": .title, "Website": .url, "Login": .username, "Secret": .password,
            "Notes": .notes, "Recovery Code": .recoveryCode, "Other Info": .otherInfo
        ]
        importSheetMapping = importSheetHeaders.map { known[$0] ?? .ignore }
        status = ""
        return true
    }

    func batchImportBinding(group: UUID) -> CommonsafeBatchBinding? {
        guard canRunCheckup, !hasUnsavedChanges, !hasUnappliedInput, let vault, let session,
              hierarchy?.groups.contains(where: { $0.id == group }) == true else { return nil }
        var binding = CommonsafeBatchBinding()
        binding.editor = vault.editor
        binding.session = session.handle
        binding.group = group.uuid
        return binding
    }

    func startImport() {
        guard canRunCheckup, mergeReview == nil, recoveryReview == nil,
              !hasUnappliedInput, !hasUnsavedChanges else {
            status = "Save the test vault and clear pending inputs before opening an import fixture."
            return
        }
        hideCode()
        clearEmail()
        clearCustomDraft()
        importingFixture = true
    }

    func cancelImport() {
        resetWorkbookImport()
        importingFixture = false
        importResult = nil
    }

    @discardableResult
    func beginImportReview() -> Bool {
        resetImportReview()
        importResult = nil
        guard importingFixture, canRunCheckup, mergeReview == nil, !hasUnsavedChanges,
              !hasUnappliedInput, let vault, let session, let importGroup else {
            status = "Open a saved test vault and choose its destination group."
            return false
        }
        guard let handle = openImportSource(vault: vault, session: session, group: importGroup) else { return false }
        var rows: [ImportPreviewRow] = []
        let auth = importSource == .authenticator
        let visit: @convention(c) (UnsafeMutableRawPointer?, UInt32, UInt32) -> Void = { context, index, flags in
            context?.assumingMemoryBound(to: [ImportPreviewRow].self).pointee.append(
                ImportPreviewRow(id: index, flags: flags)
            )
        }
        let result = withUnsafeMutablePointer(to: &rows) { context in
            auth ? commonsafe_synthetic_auth_visit(vault.editor, handle, context, visit)
                : commonsafe_synthetic_import_visit(vault.editor, handle, context, visit)
        }
        guard result == 0 else {
            if auth { resetAuthenticatorImport() } else { commonsafe_synthetic_import_close(handle) }
            status = "Could not review this fixture. Check that each required column is mapped once."
            return false
        }
        hideCode()
        clearEmail()
        clearCustomDraft()
        importReview = CreatedImportReview(handle: handle, rows: rows, authenticating: auth)
        status = ""
        return true
    }

    private func openImportSource(vault: CreatedVault, session: VaultSession,
                                  group: UUID) -> UnsafeMutableRawPointer? {
        if importSource == .authenticator {
            guard authenticatorReady, validateAuthenticatorImport() else {
                status = "Receive every part and verify the saved destination."
                return nil
            }
            return checkedImportHandle(authenticatorImport?.handle)
        } else if importSource.isWorkbook {
            guard let book = importWorkbook, let catalog = book.handle,
                  let sheet = book.sheets.first(where: { $0.id == importWorksheet }) else {
                status = "Inspect the workbook and choose its exact worksheet."
                return nil
            }
            let mapping = importSheetMapping.map(\.rawValue)
            var workbookStatus: Int32 = 1
            let handle = mapping.withUnsafeBufferPointer { columns in
                withUnsafeBytes(of: group.uuid) { group in
                    sheet.exact.withUnsafeBytes { name in
                        commonsafe_synthetic_workbook_review(vault.editor, catalog, sheet.id,
                            name.bindMemory(to: UInt8.self).baseAddress, name.count,
                            group.bindMemory(to: UInt8.self).baseAddress, columns.baseAddress, columns.count,
                            &workbookStatus)
                    }
                }
            }
            if workbookStatus == 2 {
                status = "This worksheet exceeds the import preview limits."
                return nil
            }
            return checkedImportHandle(handle)
        } else {
            let mapping = importSource.usesMapping ? importMapping.map(\.rawValue) : []
            let preset = importSource.usesMapping ? 0 : importPreset.rawValue
            let handle = mapping.withUnsafeBufferPointer { columns in
                withUnsafeBytes(of: group.uuid) { group in
                    commonsafe_synthetic_import_begin(vault.editor, session.handle,
                        group.bindMemory(to: UInt8.self).baseAddress, importSource.rawValue,
                        preset, columns.baseAddress, columns.count)
                }
            }
            return checkedImportHandle(handle)
        }
    }

    private func checkedImportHandle(_ handle: UnsafeMutableRawPointer?) -> UnsafeMutableRawPointer? {
        if handle == nil {
            status = "Could not open this fixture. Check the source format, column mapping, and saved destination."
        }
        return handle
    }

    @discardableResult
    func validateImportReview(_ expected: CreatedImportReview) -> Bool {
        guard importReview === expected else { return false }
        guard let vault, let handle = expected.handle, !hasUnsavedChanges,
              (expected.authenticating ? commonsafe_synthetic_auth_current(vault.editor, handle)
                : commonsafe_synthetic_import_current(vault.editor, handle)) == 1 else {
            resetWorkbookImport()
            status = "The fixture or destination changed. Review the source again."
            return false
        }
        return true
    }

    func missingImportDecisions(_ review: CreatedImportReview) -> Int {
        guard importSource.isWorkbook || review.authenticating else { return 0 }
        return importDecisions.unresolvedCount(in: review.rows)
    }

    @discardableResult
    func stageImport(_ expected: CreatedImportReview) -> Bool {
        guard importDecisions.confirmed, !hasUnappliedInput, !importDecisions.picks.isEmpty,
              missingImportDecisions(expected) == 0,
              validateImportReview(expected), let handle = expected.handle, let vault else { return false }
        let choices = importDecisions.choices(for: expected.rows)
        var result = CommonsafeImportResult()
        let code = choices.withUnsafeBufferPointer { choices in
            if expected.authenticating {
                let added = commonsafe_synthetic_auth_stage(vault.editor, handle, choices.baseAddress,
                    choices.count, 1, nil, { _ in Task.isCancelled ? 1 : 0 })
                guard added >= 0 else { return Int32(1) }
                result.added = UInt32(added)
                result.skipped = UInt32(choices.count) - result.added
                return Int32(0)
            }
            return commonsafe_synthetic_import_stage(
                vault.editor, handle, choices.baseAddress, choices.count, 1, &result
            )
        }
        guard code == 0 else {
            if expected.authenticating { resetWorkbookImport() }
            importDecisions.confirmed = false
            status = "Could not stage this import. Check the saved destination and " +
                "whether a recovery draft already exists."
            return false
        }
        resetWorkbookImport()
        importingFixture = false
        importResult = "Staged \(result.added) entries and skipped \(result.skipped) in a separate encrypted draft."
        status = ""
        return true
    }

    func toggleMergeCandidate(_ id: UUID) {
        guard canRunCheckup, !hasUnappliedInput, entries.contains(where: { $0.id == id }) else { return }
        clearMergeReview()
        if let index = mergeCandidates.firstIndex(of: id) {
            mergeCandidates.remove(at: index)
            if mergeSurvivor == id { mergeSurvivor = nil }
        } else if mergeCandidates.count < 8 {
            mergeCandidates.append(id)
        }
    }

    func useCheckupCandidates(_ ids: [UUID]) {
        guard !hasUnappliedInput, validateCheckup(), checkup?.duplicateGroups.contains(ids) == true,
              (2...8).contains(ids.count) else { return }
        clearMergeReview()
        mergeCandidates = ids
        mergeSurvivor = nil
    }

    private func clearMergeReview() {
        mergeReview?.close()
        mergeReview = nil
        mergeChoices = [:]
        mergeRevealed = [:]
        mergedNotes = ""
        mergeNotesReviewed = false
        confirmMerge = false
    }

    func cancelMerge() {
        clearMergeReview()
        mergeCandidates = []
        mergeSurvivor = nil
    }

    @discardableResult
    func beginMergeReview() -> Bool {
        guard canRunCheckup, !hasUnsavedChanges, !hasUnappliedInput, !importingFixture,
              recoveryReview == nil, let vault, let session, let survivor = mergeSurvivor,
              mergeCandidates.contains(survivor) else { return false }
        clearMergeReview()
        let ids = mergeCandidates.flatMap { id in withUnsafeBytes(of: id.uuid, Array.init) }
        let handle = ids.withUnsafeBufferPointer { entries in
            withUnsafeBytes(of: survivor.uuid) { choice in
                commonsafe_synthetic_merge_begin(vault.editor, session.handle, entries.baseAddress,
                    mergeCandidates.count, choice.bindMemory(to: UInt8.self).baseAddress)
            }
        }
        guard let handle else {
            status = "Could not compare this selection. Save the test vault and check that the entries are supported."
            return false
        }
        guard let decodedRows = readMergeConflicts(vault, handle: handle) else {
            commonsafe_synthetic_merge_close(handle)
            return false
        }
        guard let decodedComparison = readMergeComparison(vault, handle: handle) else {
            commonsafe_synthetic_merge_close(handle)
            status = "Could not verify the saved entries for comparison."
            return false
        }
        hideCode()
        clearEmail()
        clearCustomDraft()
        mergeReview = CreatedMergeReview(handle: handle, entries: mergeCandidates, survivor: survivor,
                                         conflicts: decodedRows, comparison: decodedComparison)
        status = ""
        return true
    }

    private func readMergeConflicts(_ vault: CreatedVault, handle: UnsafeMutableRawPointer) -> MergeConflictList? {
        var rows = ValidatedOutput(MergeConflictList())
        let result = withUnsafeMutablePointer(to: &rows) { context in
            commonsafe_synthetic_merge_visit(vault.editor, handle, context) { context, row, kind, name, size, source in
                guard let context else { return }
                let rows = context.assumingMemoryBound(to: ValidatedOutput<MergeConflictList>.self)
                guard let decoded = decodeUTF8(name, size) else {
                    rows.pointee.reject()
                    return
                }
                let source = source.map { UUID(uuid: UnsafeRawPointer($0).loadUnaligned(as: uuid_t.self)) }
                rows.pointee.value.append(row: row, kind: kind, name: decoded, source: source)
            }
        }
        return result == 0 ? rows.result : nil
    }

    private func readMergeComparison(_ vault: CreatedVault, handle: UnsafeMutableRawPointer) -> MergeComparison? {
        var comparison = ValidatedOutput(MergeComparison())
        let compared = withUnsafeMutablePointer(to: &comparison) { context in
            commonsafe_synthetic_merge_compare_visit(
                vault.editor, handle, context,
                { context, kind, name, length, entry, flags, group, size, metadata, metadataSize in
                guard let context else { return }
                let output = context.assumingMemoryBound(to: ValidatedOutput<MergeComparison>.self)
                guard let name, let entry, length >= 0,
                      let row = MergeRowKey(kind: kind, name: Data(bytes: name, count: length)),
                      let value = decodeUTF8(metadata, metadataSize) else {
                    output.pointee.reject()
                    return
                }
                let source = UUID(uuid: UnsafeRawPointer(entry).loadUnaligned(as: uuid_t.self))
                output.pointee.value.insert(
                    MergeCell(flags: flags, equalityGroup: group, byteCount: size, metadata: value),
                    row: row, source: source)
            })
        }
        return compared == 0 ? comparison.result : nil
    }

    @discardableResult
    func validateMergeReview(_ expected: CreatedMergeReview) -> Bool {
        guard mergeReview === expected else { return false }
        guard let vault, let handle = expected.handle, !hasUnsavedChanges, mergeCandidates == expected.entries,
              mergeSurvivor == expected.survivor,
              commonsafe_synthetic_merge_current(vault.editor, handle) == 1 else {
            clearMergeReview()
            status = "The merge comparison expired. Select the entries and review them again."
            return false
        }
        return true
    }

    func unresolvedMergeCount(_ review: CreatedMergeReview) -> Int {
        review.conflictList.unresolvedCount(choices: mergeChoices, notesReviewed: mergeNotesReviewed,
                                            noteByteCount: mergedNotes.utf8.count)
    }

    func concealMergeValues() {
        mergeRevealed = [:]
    }

    @discardableResult
    func toggleMergeValue(_ review: CreatedMergeReview, cell: MergeCellKey) -> Bool {
        guard validateMergeReview(review), let vault, let handle = review.handle,
              review.comparison.cells[cell.row]?[cell.source]?.canReveal == true else { return false }
        if mergeRevealed.removeValue(forKey: cell) != nil { return true }
        var value: String?
        let result = withUnsafeMutablePointer(to: &value) { context in
            withUnsafeBytes(of: cell.source.uuid) { source in
                cell.row.name.withUnsafeBytes { field in
                    commonsafe_synthetic_merge_compare_reveal(vault.editor, handle,
                        source.bindMemory(to: UInt8.self).baseAddress, cell.row.kind,
                        field.bindMemory(to: UInt8.self).baseAddress, field.count, context) { context, bytes, size in
                            context?.assumingMemoryBound(to: String?.self).pointee = decodeUTF8(bytes, size)
                        }
                }
            }
        }
        guard result == 0, let value, validateMergeReview(review) else {
            concealMergeValues()
            status = "Could not reveal this field from the saved comparison."
            return false
        }
        mergeRevealed[cell] = value
        return true
    }

    @discardableResult
    func stageMerge(_ expected: CreatedMergeReview) -> Bool {
        guard confirmMerge, !hasUnappliedInput, unresolvedMergeCount(expected) == 0,
              validateMergeReview(expected), let handle = expected.handle, let vault else { return false }
        let picks = mergeChoices.map { CommonsafeMergeChoice(row: $0.key, id: $0.value.uuid) }
        let save: (UnsafePointer<UInt8>?, Int) -> Int32 = { notes, length in
            picks.withUnsafeBufferPointer {
                commonsafe_synthetic_merge_stage(vault.editor, handle,
                    $0.baseAddress, $0.count, notes, length, 1)
            }
        }
        let result: Int32
        if expected.conflicts.contains(where: { $0.kind == 2 }) {
            if mergedNotes.isEmpty {
                var empty: UInt8 = 0
                result = withUnsafePointer(to: &empty) { save($0, 0) }
            } else {
                result = CreatedVault.withBytes(mergedNotes, save)
            }
        } else {
            result = save(nil, 0)
        }
        guard result == 0 else {
            confirmMerge = false
            status = "Could not stage the merge. Check all choices and whether a recovery draft already exists."
            return false
        }
        cancelMerge()
        status = "Staged a separate encrypted merge draft. The saved vault and its duplicate findings are unchanged. " +
            "Open the recoverable draft from the vault chooser to review it."
        return true
    }

    func runCheckup(now: Int64 = Int64(Date().timeIntervalSince1970), expiryWindow: Int64 = 30 * 24 * 60 * 60) {
        checkup = nil
        guard canRunCheckup, !hasUnsavedChanges, !hasUnappliedInput, !Task.isCancelled, let vault, let session else {
            status = "Open a saved test vault to run Vault Checkup."
            return
        }
        var findings: [CheckupFinding] = []
        var revision: UInt64 = 0
        let result = withUnsafeMutablePointer(to: &findings) { rows in
            commonsafe_synthetic_checkup_visit(vault.editor, session.handle, now, expiryWindow, &revision,
                                              rows, { context, kind, group, id, flags in
                guard let context, let id, let category = CheckupKind(rawValue: kind) else { return }
                let entry = UUID(uuid: UnsafeRawPointer(id).loadUnaligned(as: uuid_t.self))
                context.assumingMemoryBound(to: [CheckupFinding].self).pointee.append(
                    CheckupFinding(kind: category, group: group, entry: entry, flags: flags))
            }, { _ in Task.isCancelled ? 1 : 0 })
        }
        guard result == 0, !Task.isCancelled, self.session?.handle == session.handle else {
            status = "Could not check this saved test vault. Reopen the latest copy and try again."
            return
        }
        status = ""
        checkup = CreatedCheckup(session: session.handle, revision: revision, findings: findings)
        _ = validateCheckup()
    }

    @discardableResult
    func validateCheckup() -> Bool {
        guard let checkup else { return false }
        guard !hasUnsavedChanges, !hasUnappliedInput, let vault, session?.handle == checkup.session,
              commonsafe_synthetic_checkup_is_current(vault.editor, checkup.session, checkup.revision) == 1
        else {
            self.checkup = nil
            status = "This vault changed. Run Vault Checkup again."
            return false
        }
        return true
    }

    func chooseCheckupEntry(_ id: UUID) {
        if hasUnappliedInput {
            status = "Apply or clear your pending inputs before selecting an entry."
            return
        }
        guard validateCheckup(), checkup?.findings.contains(where: { $0.entry == id }) == true,
              let entry = entries.first(where: { $0.id == id }) else { return }
        choose(entry)
    }
    #endif

    var showEntryEditor: Bool {
        #if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
        mergeReview == nil && !importingFixture && recoveryReview == nil
        #else
        true
        #endif
    }

    func refreshLibrary() {
        guard let rows = library?.rows() else {
            libraryRows = []
            pickedVault = nil
            status = "Could not open the private test vault library."
            return
        }
        libraryRows = rows
        if !rows.contains(where: { $0.id == pickedVault }) {
            pickedVault = rows.first?.id
        }
    }

    var canCreate: Bool {
        !password.isEmpty && password == confirmation &&
            (temporaryFixtures || (library != nil &&
            !vaultLabel.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty))
    }

    var canEdit: Bool {
        guard let session else { return false }
        return commonsafe_can_edit(session.handle) == 1
    }

    func create() {
        defer { password = ""; confirmation = "" }
        guard session == nil, !password.isEmpty, password == confirmation else {
            status = "Enter the same nonempty test password twice."
            return
        }
        let label = vaultLabel.trimmingCharacters(in: .whitespacesAndNewlines)
        let created: CreatedVault?
        #if os(macOS)
        var cleanupFailed = false
        if temporaryFixtures {
            created = CreatedVault(password: password, cleanupFailed: &cleanupFailed)
        } else {
            created = library.flatMap { CreatedVault(library: $0, label: label, password: password) }
        }
        #else
        created = library.flatMap { CreatedVault(library: $0, label: label, password: password) }
        #endif
        guard let created else {
            #if os(macOS)
            status = cleanupFailed
                ? "Could not create a new vault. Temporary workspace cleanup could not be confirmed."
                : "Could not create a new vault."
            #else
            status = "Could not create a new vault."
            #endif
            return
        }
        vault = created
        hasUnsavedChanges = true
        latest = nil
        savedCode = nil
        vaultLabel = ""
        load(handle: commonsafe_created_vault_session(created.editor))
        status = "New vault created. Add an entry or save an encrypted copy."
    }

    func add() {
        guard canEdit, let vault else { return }
        let result = CreatedVault.withBytes(title) { commonsafe_created_vault_add(vault.editor, $0, $1) }
        guard result == 0 else {
            status = "Use a nonblank entry title within 4,096 UTF-8 bytes."
            return
        }
        hasUnsavedChanges = true
        title = ""
        refresh()
        status = "Entry added. Save an encrypted copy to keep your changes."
    }

    func choose(_ entry: EntrySummary) {
        #if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
        guard mergeReview == nil, !importingFixture, recoveryReview == nil else {
            status = "Finish or cancel the current review before opening another entry."
            return
        }
        #endif
        guard let current = entries.first(where: { $0.id == entry.id }) else { return }
        selected = current
        discardEntryDrafts()
        resetRecovery()
        refreshEntryFields()
        refreshOrganization()
    }

    private func discardEntryDrafts() {
        replacement = ""
        hideCode()
        clearEmail()
        resetCustomFields()
        resetAttachments()
    }

    private func clearEmail() {
        revealedEmail = nil
        emailDraft = ""
    }

    private func readEntryFields() -> CommonsafeEntryFieldState? {
        var state = CommonsafeEntryFieldState()
        guard let vault, let selected, canEdit,
              withUnsafeBytes(of: selected.id.uuid, {
                  commonsafe_created_vault_entry_fields(vault.editor, $0.bindMemory(to: UInt8.self).baseAddress, &state)
              }) == 0 else { return nil }
        return state
    }

    private func refreshEntryFields() {
        let state = readEntryFields()
        if state == nil || entryFields?.revision != state?.revision { clearEmail() }
        entryFields = state
        refreshCustomFields()
        refreshAttachments()
        refreshRecovery()
        refreshIconSelection()
    }

    nonisolated private static func isCustomName(_ name: String) -> Bool {
        let key = name.lowercased()
        return !["title", "username", "password", "url", "notes", "email",
                 "otp", "totp seed", "totp settings"].contains(key)
            && !key.hasPrefix("timeotp-") && !key.hasPrefix("hmacotp-")
    }

    private func clearCustomDraft() {
        revealedCustomValue = nil
        customNameDraft = ""
        customValueDraft = ""
        protectNewCustomField = true
    }

    private func resetCustomFields() {
        customFields = nil
        customSelection = nil
        clearCustomDraft()
    }

    private func readCustomFields(revision: UInt64) -> CreatedCustomFields? {
        guard let vault, let session, let selected else { return nil }
        var output = ValidatedOutput(CreatedCustomFields(
            session: session.handle, entry: selected.id, revision: revision
        ))
        let result = withUnsafeMutablePointer(to: &output) { fields in
            withUnsafeBytes(of: selected.id.uuid) { id in
                commonsafe_created_vault_custom_visit(vault.editor, id.bindMemory(to: UInt8.self).baseAddress,
                                                       fields) { context, name, count, protection in
                    guard let context else { return }
                    let fields = context.assumingMemoryBound(to: ValidatedOutput<CreatedCustomFields>.self)
                    guard let name, count >= 0,
                          let field = CreatedCustomField(
                            id: Data(bytes: name, count: count), protected: protection == 1
                          ) else {
                        fields.pointee.reject()
                        return
                    }
                    if CreatedVaultModel.isCustomName(field.name) {
                        fields.pointee.value.fields.append(field)
                    }
                }
            }
        }
        return result == 0 ? output.result : nil
    }

    private func refreshCustomFields() {
        guard let revision = entryFields?.revision, let current = readCustomFields(revision: revision) else {
            resetCustomFields()
            return
        }
        if current != customFields {
            if current.session != customFields?.session || current.entry != customFields?.entry ||
                !current.fields.contains(where: { $0.id == customSelection }) {
                customSelection = nil
            }
            clearCustomDraft()
        }
        customFields = current
    }

    private func currentCustomFieldSelection(_ expected: CreatedCustomFields, _ selection: Data?) -> Bool {
        guard expected == customFields, selection == customSelection,
              let state = readEntryFields(), state.revision == expected.revision,
              readCustomFields(revision: state.revision) == expected else {
            clearCustomDraft()
            refreshEntryFields()
            status = "The custom fields changed. Review the current selection."
            return false
        }
        return true
    }

    @discardableResult
    func revealCustomField(_ expected: CreatedCustomFields, name: Data) -> Bool {
        revealedCustomValue = nil
        guard currentCustomFieldSelection(expected, name), let vault,
              expected.fields.contains(where: { $0.id == name }) else { return false }
        var value: String?
        let result = withUnsafeMutablePointer(to: &value) { output in
            withUnsafeBytes(of: expected.entry.uuid) { id in
                name.withUnsafeBytes { name in
                    commonsafe_created_vault_custom_reveal(vault.editor, id.bindMemory(to: UInt8.self).baseAddress,
                        name.bindMemory(to: UInt8.self).baseAddress, name.count, output) { context, bytes, size in
                            context?.assumingMemoryBound(to: String?.self).pointee = decodeUTF8(bytes, size)
                        }
                }
            }
        }
        guard result == 0, let value else { return false }
        revealedCustomValue = value
        return true
    }

    func hideCustomField() { revealedCustomValue = nil }

    @discardableResult
    func applyCustomField(_ expected: CreatedCustomFields, selection: Data?, remove: Bool = false) -> Bool {
        guard currentCustomFieldSelection(expected, selection), let vault else { return false }
        let name: Data
        let operation: UInt32
        let protection: Bool
        if let selection {
            guard let field = expected.fields.first(where: { $0.id == selection }) else { return false }
            name = field.id
            operation = remove ? COMMONSAFE_CUSTOM_DELETE.rawValue : COMMONSAFE_CUSTOM_REPLACE.rawValue
            protection = !remove && field.protected
        } else {
            guard !remove, (1...256).contains(customNameDraft.utf8.count), Self.isCustomName(customNameDraft) else {
                status = "Use a non-reserved custom field name."
                return false
            }
            name = Data(customNameDraft.utf8)
            operation = COMMONSAFE_CUSTOM_INSERT.rawValue
            protection = protectNewCustomField
        }
        guard remove || customValueDraft.utf8.count <= 4096 else {
            status = "Use a custom value within 4,096 UTF-8 bytes."
            return false
        }
        let result = withUnsafeBytes(of: expected.entry.uuid) { id in
            name.withUnsafeBytes { name in
                CreatedVault.withBytes(remove ? "" : customValueDraft) { bytes, length in
                    var edit = CommonsafeCustomEdit(operation: operation, protected_value: protection ? 1 : 0,
                        name: name.bindMemory(to: UInt8.self).baseAddress, name_len: name.count,
                        argument: remove ? nil : bytes, argument_len: length)
                    return commonsafe_created_vault_custom_apply(
                        vault.editor, id.bindMemory(to: UInt8.self).baseAddress, &edit, 1
                    )
                }
            }
        }
        guard result == 0 else {
            status = "Could not apply the custom field. Check the name and value."
            return false
        }
        hasUnsavedChanges = true
        clearCustomDraft()
        refresh()
        status = "Custom field edit applied. Save to keep your changes."
        return true
    }

    private func readAttachments(revision: UInt64) -> CreatedAttachments? {
        guard let vault, let session, let selected else { return nil }
        var output = ValidatedOutput(CreatedAttachments(
            session: session.handle, entry: selected.id, revision: revision
        ))
        let result = withUnsafeMutablePointer(to: &output) { items in
            withUnsafeBytes(of: selected.id.uuid) { id in
                commonsafe_created_vault_attachment_visit(vault.editor, id.bindMemory(to: UInt8.self).baseAddress,
                    items) { context, name, count, size, protection in
                    guard let context else { return }
                    let items = context.assumingMemoryBound(to: ValidatedOutput<CreatedAttachments>.self)
                    guard let name, count >= 0,
                          let attachment = CreatedAttachment(
                            id: Data(bytes: name, count: count), size: size, protected: protection == 1
                          ) else {
                        items.pointee.reject()
                        return
                    }
                    items.pointee.value.items.append(attachment)
                }
            }
        }
        return result == 0 ? output.result : nil
    }

    private func resetAttachments() {
        attachments = nil
        attachmentSelection = nil
        attachmentImports.invalidate()
    }

    private func refreshAttachments() {
        let current = entryFields.flatMap { readAttachments(revision: $0.revision) }
        if attachments != current { resetAttachments() }
        attachments = current
    }

    private func currentAttachments(_ expected: CreatedAttachments, selection: Data?) -> Bool {
        guard attachments == expected, selection == attachmentSelection,
              let state = readEntryFields(), state.revision == expected.revision,
              readAttachments(revision: state.revision) == expected,
              selection == nil || expected.items.contains(where: { $0.id == selection }) else {
            refreshEntryFields()
            status = "The attachments changed. Select an attachment again."
            return false
        }
        return true
    }

    func beginAttachmentImport(_ expected: CreatedAttachments, selection: Data?) -> UUID? {
        attachmentImports.begin(expected, selection: selection, validate: currentAttachments)
    }

    func cancelAttachmentImport(_ id: UUID) { attachmentImports.cancel(id) }

    @discardableResult
    func completeAttachmentImport(
        _ id: UUID, url: URL, load: @Sendable (URL) async -> Data? = CreatedAttachmentImports.loadFile
    ) async -> Bool {
        await attachmentImports.complete(id, url: url, load: load, validate: currentAttachments) { intake in
            switch intake {
            case .invalidName:
                status = "Choose a file with a supported name."
                return false
            case .invalidFile:
                status = "Choose a regular file up to 128 KiB."
                return false
            case .loaded(let file):
                return applyAttachment(file.inventory, name: file.name, bytes: file.bytes, operation: file.replacing
                    ? COMMONSAFE_ATTACHMENT_REPLACE.rawValue : COMMONSAFE_ATTACHMENT_ADD.rawValue,
                    protect: file.isProtected)
            }
        }
    }

    func readSelectedAttachment(_ expected: CreatedAttachments, name: Data) -> Data? {
        guard currentAttachments(expected, selection: name), let vault,
              let item = expected.items.first(where: { $0.id == name }) else { return nil }
        var output: Data?
        let result = withUnsafeMutablePointer(to: &output) { target in
            withUnsafeBytes(of: expected.entry.uuid) { id in
                name.withUnsafeBytes { name in
                    commonsafe_created_vault_attachment_read(vault.editor, id.bindMemory(to: UInt8.self).baseAddress,
                        name.bindMemory(to: UInt8.self).baseAddress, name.count, target) { context, bytes, count in
                        guard let context, count <= CreatedAttachmentImports.maxBytes else { return }
                        context.assumingMemoryBound(to: Data?.self).pointee = count == 0 ? Data() :
                            bytes.map { Data(bytes: $0, count: count) }
                    }
                }
            }
        }
        guard result == 0, let output, output.count == item.size else {
            status = "Could not read the selected attachment."
            return nil
        }
        status = "Checked the selected attachment (\(item.size) bytes)."
        return output
    }

    @discardableResult
    func removeAttachment(_ expected: CreatedAttachments, name: Data) -> Bool {
        guard currentAttachments(expected, selection: name) else { return false }
        return applyAttachment(expected, name: name, bytes: Data(),
                               operation: COMMONSAFE_ATTACHMENT_REMOVE.rawValue, protect: false)
    }

    private func applyAttachment(_ expected: CreatedAttachments, name: Data, bytes: Data,
                                 operation: UInt32, protect: Bool) -> Bool {
        guard let vault else { return false }
        let result = withUnsafeBytes(of: expected.entry.uuid) { id in
            name.withUnsafeBytes { name in
                bytes.withUnsafeBytes { bytes in
                    var edit = CommonsafeAttachmentEdit(operation: operation, protected_value: protect ? 1 : 0,
                        name: name.bindMemory(to: UInt8.self).baseAddress, name_len: name.count,
                        argument: bytes.bindMemory(to: UInt8.self).baseAddress, argument_len: bytes.count)
                    return commonsafe_created_vault_attachment_apply(vault.editor,
                        id.bindMemory(to: UInt8.self).baseAddress, &edit, 1)
                }
            }
        }
        guard result == 0 else {
            status = "Could not apply the attachment edit. Check the name and the vault limits."
            return false
        }
        hasUnsavedChanges = true
        refresh()
        status = "Attachment edit applied. Save to keep your changes."
        return true
    }

    private func resetRecovery() {
        recoveryScope = UUID()
        iconSelection = nil
        iconDraft = nil
        history = nil
        historySelection = nil
        recycleBin = nil
        recycledSelection = nil
    }

    var entryTarget: CreatedEntryTarget? {
        guard let session, let selected, let entryFields else { return nil }
        return CreatedEntryTarget(scope: recoveryScope, session: session.handle, entry: selected.id,
                                  revision: entryFields.revision)
    }

    private func readIconSelection() -> CreatedIconSelection? {
        guard let vault, let target = entryTarget else { return nil }
        var state = CommonsafeIconState()
        let result = withUnsafeBytes(of: target.entry.uuid) {
            commonsafe_created_vault_entry_icon(vault.editor, $0.bindMemory(to: UInt8.self).baseAddress, &state)
        }
        guard result == 0, state.session == target.session, state.revision == target.revision else { return nil }
        let current: CreatedIconChoice
        switch state.kind {
        case COMMONSAFE_ICON_CLEAR.rawValue: current = .clear
        case COMMONSAFE_ICON_BUILT_IN.rawValue: current = .builtIn(state.built_in)
        case COMMONSAFE_ICON_CUSTOM.rawValue: current = .custom(UUID(uuid: state.custom))
        default: return nil
        }
        var custom: [UUID] = []
        let listed = withUnsafeMutablePointer(to: &custom) {
            commonsafe_created_vault_custom_icon_visit(vault.editor, $0) { context, id in
                guard let context, let id else { return }
                context.assumingMemoryBound(to: [UUID].self).pointee.append(
                    UUID(uuid: UnsafeRawPointer(id).loadUnaligned(as: uuid_t.self)))
            }
        }
        return CreatedIconSelection(target: target, current: current, custom: listed == 0 ? custom : [])
    }

    private func refreshIconSelection() {
        let current = readIconSelection()
        if iconSelection != current { iconDraft = nil }
        iconSelection = current
    }

    @discardableResult
    func applyIcon(_ expected: CreatedIconSelection) -> Bool {
        guard let vault, expected == iconSelection, expected == readIconSelection(), let iconDraft else {
            iconDraft = nil
            refreshEntryFields()
            status = "The entry changed. Choose an icon again."
            return false
        }
        let target = expected.target
        var edit = CommonsafeIconState()
        edit.session = target.session
        edit.revision = target.revision
        switch iconDraft {
        case .clear: edit.kind = COMMONSAFE_ICON_CLEAR.rawValue
        case .builtIn(let id):
            edit.kind = COMMONSAFE_ICON_BUILT_IN.rawValue
            edit.built_in = id
        case .custom(let id):
            edit.kind = COMMONSAFE_ICON_CUSTOM.rawValue
            edit.custom = id.uuid
        }
        let result = withUnsafeBytes(of: target.entry.uuid) {
            commonsafe_created_vault_entry_icon_apply(vault.editor, $0.bindMemory(to: UInt8.self).baseAddress, &edit)
        }
        guard result == 0 else {
            status = "Could not set this icon. Check the choice and history limits."
            return false
        }
        hasUnsavedChanges = true
        self.iconDraft = nil
        refresh()
        status = iconDraft == expected.current
            ? "This icon is already set." : "Icon applied. Save to keep your changes."
        return true
    }

    private func readHistory() -> CreatedHistory? {
        guard let vault, let target = entryTarget else { return nil }
        var response: (CommonsafeHistoryUsage?, [CreatedHistoryVersion]) = (nil, [])
        let result = withUnsafeMutablePointer(to: &response) { output in
            withUnsafeBytes(of: target.entry.uuid) { id in
                commonsafe_created_vault_history_inventory(vault.editor, id.bindMemory(to: UInt8.self).baseAddress,
                    output, { context, usage in
                        context?.assumingMemoryBound(to: (CommonsafeHistoryUsage?, [CreatedHistoryVersion]).self)
                            .pointee.0 = usage?.pointee
                    }, { context, index, hasDate, timestamp in
                        let date = hasDate == 0 ? nil : Date(timeIntervalSince1970: Double(timestamp))
                        context?.assumingMemoryBound(to: (CommonsafeHistoryUsage?, [CreatedHistoryVersion]).self)
                            .pointee.1.append(CreatedHistoryVersion(id: index, modified: date))
                    })
            }
        }
        guard result == 0, let usage = response.0, UUID(uuid: usage.entry_id) == target.entry,
              usage.revision == target.revision, usage.entry_versions == response.1.count else { return nil }
        return CreatedHistory(target: target, entryLimit: usage.entry_limit,
                              vaultCount: usage.vault_versions, vaultLimit: usage.vault_limit,
                              captureAvailable: usage.next_capture_fits != 0, versions: response.1)
    }

    private func readRecycleBin() -> CreatedRecycleBin? {
        guard let vault, let session, canEdit else { return nil }
        var output = ValidatedOutput(CreatedRecycleBin(scope: recoveryScope, session: session.handle))
        let result = withUnsafeMutablePointer(to: &output) { response in
            commonsafe_created_vault_recycle_visit(
                vault.editor, response
            ) { context, revision, id, parent, title, count in
                guard let context else { return }
                let bin = context.assumingMemoryBound(to: ValidatedOutput<CreatedRecycleBin>.self)
                guard let id, let name = decodeUTF8(title, count) else {
                    bin.pointee.reject()
                    return
                }
                bin.pointee.value.revision = revision
                bin.pointee.value.entries.append(CreatedRecycledEntry(
                    id: UUID(uuid: UnsafeRawPointer(id).loadUnaligned(as: uuid_t.self)),
                    parent: parent.map { UUID(uuid: UnsafeRawPointer($0).loadUnaligned(as: uuid_t.self)) },
                    title: name))
            }
        }
        return result == 0 ? output.result : nil
    }

    private func refreshRecovery() {
        let currentHistory = readHistory()
        if history != currentHistory { historySelection = nil }
        history = currentHistory
        let currentBin = readRecycleBin()
        if recycleBin != currentBin { recycledSelection = nil }
        recycleBin = currentBin
    }

    @discardableResult
    func editHistory(_ expected: CreatedHistory, position: Int, remove: Bool = false) -> Bool {
        guard let vault, let entry = entryTarget, entry == expected.target,
              historySelection == position, expected == history, expected == readHistory(),
              expected.versions.contains(where: { $0.id == position }) else {
            refreshEntryFields()
            status = "History changed. Select a version again."
            return false
        }
        var selection = CommonsafeHistorySelection(entry_id: entry.entry.uuid, session: entry.session,
            revision: entry.revision, position: position, count: expected.versions.count)
        let result = remove ? commonsafe_created_vault_history_remove_selected(vault.editor, &selection)
                            : commonsafe_created_vault_history_restore_selected(vault.editor, &selection)
        if !remove && result == Int32(COMMONSAFE_HISTORY_UNCHANGED.rawValue) {
            status = "The selected version already matches this entry."
            return true
        }
        guard result == 0 else {
            status = "Could not change this version. Check the history limits or select it again."
            return false
        }
        hasUnsavedChanges = true
        discardEntryDrafts()
        refresh()
        status = remove ? "History version removed. Save to keep your changes."
                        : "Version restored. The previous entry is in history. Save to keep your changes."
        return true
    }

    func originalRecycleGroup(_ entry: CreatedRecycledEntry) -> String? {
        guard let parent = entry.parent, let hierarchy, hierarchy.groups.contains(where: { $0.id == parent }) else {
            return nil
        }
        return hierarchy.label(for: parent)
    }

    @discardableResult
    func restoreRecycledEntry(_ expected: CreatedRecycleBin, id: UUID) -> Bool {
        guard let vault, expected == recycleBin, expected == readRecycleBin(), recycledSelection == id,
              let entry = expected.entries.first(where: { $0.id == id }),
              let revision = expected.revision, originalRecycleGroup(entry) != nil else {
            refresh()
            status = "Could not restore the entry. Check the original group and select the entry again."
            return false
        }
        let result = withUnsafeBytes(of: id.uuid) {
            commonsafe_created_vault_recycle_restore(vault.editor, expected.session, revision,
                $0.bindMemory(to: UInt8.self).baseAddress)
        }
        guard result == 0 else {
            status = "Could not restore the entry to its original group."
            return false
        }
        hasUnsavedChanges = true
        discardEntryDrafts()
        refresh()
        status = "Entry restored to its original group. Save to keep your changes."
        return true
    }

    private func readHierarchy() -> CreatedHierarchy? {
        guard let vault, let session, canEdit else { return nil }
        var output = ValidatedOutput(CreatedHierarchy(session: session.handle))
        let result = withUnsafeMutablePointer(to: &output) { state in
            commonsafe_created_vault_hierarchy_visit(
                vault.editor, state
            ) { context, kind, id, parent, _, bytes, count in
                guard let context else { return }
                let value = context.assumingMemoryBound(to: ValidatedOutput<CreatedHierarchy>.self)
                guard let id else { value.pointee.reject(); return }
                let key = UUID(uuid: UnsafeRawPointer(id).loadUnaligned(as: uuid_t.self))
                let parentID = parent.map { UUID(uuid: UnsafeRawPointer($0).loadUnaligned(as: uuid_t.self)) }
                if kind == COMMONSAFE_HIERARCHY_GROUP.rawValue {
                    guard let name = decodeUTF8(bytes, count) else { value.pointee.reject(); return }
                    value.pointee.value.groups.append(CreatedGroup(id: key, parent: parentID, name: name))
                } else if kind == COMMONSAFE_HIERARCHY_ENTRY.rawValue {
                    value.pointee.value.parents[key] = parentID
                }
            }
        }
        return result == 0 ? output.result : nil
    }

    private func readClassification(in hierarchy: CreatedHierarchy?) -> CreatedClassification? {
        guard let vault, let session, let selected, canEdit, hierarchy?.session == session.handle,
              let parent = hierarchy?.parents[selected.id] else { return nil }
        var state = CommonsafeEntryFieldState()
        return withUnsafeBytes(of: selected.id.uuid) { id in
            let entry = id.bindMemory(to: UInt8.self).baseAddress
            guard commonsafe_created_vault_entry_fields(vault.editor, entry, &state) == 0 else { return nil }
            var output = ValidatedOutput(CreatedClassification(
                session: session.handle, entry: selected.id, revision: state.revision, parent: parent
            ))
            let result = withUnsafeMutablePointer(to: &output) { fields in
                commonsafe_created_vault_classification_visit(
                    vault.editor, COMMONSAFE_TAG_ENTRY.rawValue, entry, fields,
                    { context, source, bytes, count in
                        guard let context else { return }
                        let value = context.assumingMemoryBound(to: ValidatedOutput<CreatedClassification>.self)
                        guard let source, let tag = decodeUTF8(bytes, count) else {
                            value.pointee.reject()
                            return
                        }
                        let sourceID = UUID(uuid: UnsafeRawPointer(source).loadUnaligned(as: uuid_t.self))
                        value.pointee.value.tags.append(.init(source: sourceID, text: tag))
                    }, { context, mode, seconds in
                        guard let context else { return }
                        let value = context.assumingMemoryBound(to: ValidatedOutput<CreatedClassification>.self)
                        value.pointee.value.expiryState = mode
                        value.pointee.value.expirySeconds = seconds
                    })
            }
            return result == 0 && output.value.expiryState != nil ? output.result : nil
        }
    }

    private func refreshOrganization() {
        hierarchy = readHierarchy()
        if hierarchy?.groups.contains(where: { $0.id == groupSelection }) != true {
            groupSelection = hierarchy?.groups.first?.id
        }
        classification = readClassification(in: hierarchy)
        moveDestination = selected.flatMap { hierarchy?.parents[$0.id] }
        tagsDraft = classification?.editableTags.joined(separator: "\n") ?? ""
        expiryEdit = .keep
        let enabled = classification?.expiryState == COMMONSAFE_EXPIRY_ENABLED.rawValue
        let date = enabled ? Date(timeIntervalSince1970: Double(classification?.expirySeconds ?? 0)) : Date()
        let expiry = CreatedExpiryInput(date: date)
        expiryDate = expiry.date
        expirySecond = expiry.second
        if hierarchy == nil { groupName = "" }
    }

    @discardableResult
    func applyClassification(_ expected: CreatedClassification) -> Bool {
        guard let vault, expected == classification, expected == readClassification(in: readHierarchy()) else {
            refreshOrganization()
            status = "The entry changed. Review the current tags and expiry."
            return false
        }
        let tags: [String]?
        switch CreatedTagInput(text: tagsDraft).replacement(for: expected) {
        case .success(let replacement): tags = replacement
        case .failure(let error):
            status = error.message
            return false
        }
        var seconds: Int64 = 0
        let operation: UInt32
        switch expiryEdit {
        case .keep: operation = COMMONSAFE_EXPIRY_KEEP.rawValue
        case .never: operation = COMMONSAFE_EXPIRY_DISABLE.rawValue
        case .set:
            guard let value = CreatedExpiryInput(date: expiryDate, second: expirySecond).timestamp() else {
                status = "Choose a valid expiry date and time."
                return false
            }
            operation = COMMONSAFE_EXPIRY_SET_ENABLED.rawValue
            seconds = value
        }
        let encoded = tags?.map { Array($0.utf8) } ?? []
        let result = encoded.flatMap { $0 }.withUnsafeBufferPointer { storage in
            var offset = 0
            let values = encoded.map { bytes in
                let value = CommonsafeTagText(bytes: storage.baseAddress?.advanced(by: offset), len: bytes.count)
                offset += bytes.count
                return value
            }
            return values.withUnsafeBufferPointer { rows in
                var edit = CommonsafeClassificationEdit(replace_tags: tags == nil ? 0 : 1,
                    expiry_operation: operation, expiry_seconds: seconds, tags: rows.baseAddress, tag_count: rows.count)
                return withUnsafeBytes(of: expected.entry.uuid) {
                    commonsafe_created_vault_classification_apply(vault.editor, COMMONSAFE_TAG_ENTRY.rawValue,
                        $0.bindMemory(to: UInt8.self).baseAddress, &edit)
                }
            }
        }
        guard result == 0 else {
            status = "Could not apply tags or expiry. Check for duplicate or invalid tags."
            return false
        }
        hasUnsavedChanges = true
        refresh()
        status = "Tags and expiry applied. Save to keep your changes."
        return true
    }

    @discardableResult
    func createGroup(_ expected: CreatedHierarchy) -> Bool {
        guard let parent = groupSelection else { return false }
        let newID = UUID()
        let result = editHierarchy(expected, operation: COMMONSAFE_GROUP_CREATE.rawValue,
                                   id: newID, parent: parent, name: groupName)
        if result { groupSelection = newID; groupName = "" }
        return result
    }

    @discardableResult
    func renameGroup(_ expected: CreatedHierarchy) -> Bool {
        guard let group = groupSelection else { return false }
        let result = editHierarchy(expected, operation: COMMONSAFE_GROUP_RENAME.rawValue,
                                   id: group, name: groupName)
        if result { groupName = "" }
        return result
    }

    @discardableResult
    func moveEntry(_ expected: CreatedHierarchy, entry: CreatedClassification) -> Bool {
        guard entry == classification, entry == readClassification(in: readHierarchy()),
              let destination = moveDestination else {
            refreshOrganization()
            status = "The selection changed. Choose a destination again."
            return false
        }
        return editHierarchy(expected, operation: COMMONSAFE_GROUP_MOVE_ENTRY.rawValue,
                             id: entry.entry, parent: destination)
    }

    private func editHierarchy(_ expected: CreatedHierarchy, operation: UInt32, id: UUID,
                               parent: UUID? = nil, name: String = "") -> Bool {
        guard let vault, expected == hierarchy, expected == readHierarchy() else {
            groupName = ""
            refreshOrganization()
            status = "The groups changed. Choose a group again."
            return false
        }
        guard name.utf8.count <= 256 else {
            status = "Use a group name within 256 UTF-8 bytes."
            return false
        }
        let result = CreatedVault.withBytes(name) { bytes, count in
            var edit = CommonsafeGroupEdit(operation: operation, id: id.uuid,
                parent: parent?.uuid ?? (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0), name: bytes, name_len: count)
            return commonsafe_created_vault_hierarchy_apply(vault.editor, &edit, 1)
        }
        guard result == 0 else {
            status = "Could not change the group. Check the name or destination."
            return false
        }
        hasUnsavedChanges = true
        refresh()
        status = "Group change applied. Save to keep your changes."
        return true
    }

    func revealEmail() {
        revealedEmail = nil
        guard let vault, let selected, let state = entryFields, state.email_state != 0 else { return }
        var value: String?
        let result = withUnsafeMutablePointer(to: &value) { output in
            withUnsafeBytes(of: selected.id.uuid) { id in
                commonsafe_created_vault_email_reveal(vault.editor, id.bindMemory(to: UInt8.self).baseAddress,
                                                       state.revision, output) { context, bytes, length in
                    context?.assumingMemoryBound(to: String?.self).pointee = decodeUTF8(bytes, length)
                }
            }
        }
        if result == 0, let value {
            revealedEmail = value
        } else {
            refreshEntryFields()
            status = "Could not reveal email. Select the entry again if needed."
        }
    }

    func hideEmail() { revealedEmail = nil }

    func toggleFavorite() {
        guard let state = entryFields else { return }
        editEntryFields(favorite: state.favorite == 0 ? 2 : 1, emailOperation: 0)
    }

    func setEmail() {
        guard !emailDraft.isEmpty else { return }
        editEntryFields(favorite: 0, emailOperation: 1)
    }

    func removeEmail() { editEntryFields(favorite: 0, emailOperation: 2) }

    private func editEntryFields(favorite: UInt32, emailOperation: UInt32) {
        guard let vault, let selected, let state = entryFields else { return }
        let result = withUnsafeBytes(of: selected.id.uuid) { id in
            let key = id.bindMemory(to: UInt8.self).baseAddress
            var edit = CommonsafeEntryFieldEdit(revision: state.revision,
                                                favorite: favorite, email_operation: emailOperation,
                                                email: nil, email_len: 0)
            if emailOperation == 1 {
                return CreatedVault.withBytes(emailDraft) { bytes, length in
                    edit.email = bytes
                    edit.email_len = length
                    return commonsafe_created_vault_entry_fields_apply(vault.editor, key, &edit)
                }
            }
            return commonsafe_created_vault_entry_fields_apply(vault.editor, key, &edit)
        }
        if result == 0 { hasUnsavedChanges = true }
        clearEmail()
        refreshEntryFields()
        refreshOrganization()
        status = result == 0 ? "Edit applied. Save to keep your changes."
            : "Could not apply the edit. Check the value or select the entry again."
    }

    func showCode(at time: TimeInterval = Date().timeIntervalSince1970) {
        guard let session, let selected else { return }
        let (result, code) = session.oneTimeCode(for: selected.id, at: time)
        oneTimeCode = code
        if result == Int32(COMMONSAFE_TOTP_ABSENT.rawValue) {
            status = "This entry has no two-factor setup."
        } else if code == nil {
            status = "Could not show a current two-factor code."
        } else {
            status = ""
        }
    }

    func hideCode() { oneTimeCode = nil }

    func expireCode(_ code: OneTimeCode, sessionHandle: UInt64, entryID: UUID) {
        guard session?.handle == sessionHandle, selected?.id == entryID, oneTimeCode == code else { return }
        hideCode()
    }

    func removeTotp() {
        guard canEdit, let vault, let selected else { return }
        let result = withUnsafeBytes(of: selected.id.uuid) {
            commonsafe_created_vault_edit_totp(vault.editor, $0.bindMemory(to: UInt8.self).baseAddress, nil, 0)
        }
        if result == 0 { hasUnsavedChanges = true }
        replacement = ""
        hideCode()
        refreshEntryFields()
        refreshOrganization()
        status = result == 0 ? "Two-factor setup removed. Save to keep your changes."
            : "Could not remove the two-factor setup."
    }

    func notes(for entry: EntrySummary) -> String? {
        guard session != nil, let vault else { return nil }
        var notes: String?
        let result = withUnsafeMutablePointer(to: &notes) { output in
            withUnsafeBytes(of: entry.id.uuid) { id in
                commonsafe_created_vault_notes(vault.editor, id.bindMemory(to: UInt8.self).baseAddress,
                                               output) { context, bytes, length in
                    context?.assumingMemoryBound(to: String?.self).pointee = decodeUTF8(bytes, length)
                }
            }
        }
        return result == 0 ? notes : nil
    }

    func apply() {
        guard canEdit, let session, let selected, let vault else { return }
        if field == .totp && replacement.isEmpty { return }
        defer {
            if field == .totp { replacement = ""; hideCode() }
        }
        let result = withUnsafeBytes(of: selected.id.uuid) { id in
            CreatedVault.withBytes(replacement) { bytes, length in
                let entryID = id.bindMemory(to: UInt8.self).baseAddress
                if field == .totp {
                    return commonsafe_created_vault_edit_totp(vault.editor, entryID, bytes, length)
                }
                if field == .notes {
                    return commonsafe_created_vault_edit_notes(vault.editor, entryID, bytes, length)
                }
                return commonsafe_edit_entry(session.handle, entryID, field.rawValue, bytes, length)
            }
        }
        guard result == 0 else {
            status = field == .totp ? "Use a valid otpauth TOTP setup URI." : "Could not apply that value."
            return
        }
        hasUnsavedChanges = true
        replacement = ""
        refresh()
        status = "Edit applied. Save an encrypted copy to keep your changes."
    }

    @discardableResult
    func recycleSelectedEntry(_ expected: CreatedEntryTarget) -> Bool {
        guard let vault, entryTarget == expected, readEntryFields()?.revision == expected.revision else {
            refreshEntryFields()
            status = "The entry changed. Select it again before moving it to the Recycle Bin."
            return false
        }
        let result = withUnsafeBytes(of: expected.entry.uuid) { id in
            commonsafe_created_vault_delete(vault.editor, id.bindMemory(to: UInt8.self).baseAddress)
        }
        guard result == 0 else {
            status = "Could not move the entry to the Recycle Bin."
            return false
        }
        hasUnsavedChanges = true
        selected = nil
        discardEntryDrafts()
        resetRecovery()
        refresh()
        status = "Entry moved to the Recycle Bin. Save to keep your changes."
        return true
    }

    @discardableResult
    func save() -> Bool {
        guard canEdit, let vault else { return false }
        guard commonsafe_created_vault_save(vault.editor) == 0 else {
            status = "Could not verify and save an encrypted copy."
            return false
        }
        hasUnsavedChanges = false
        #if os(macOS)
        latest = vault.latest()
        #endif
        savedCode = vault.code()
        if !temporaryFixtures {
            refreshLibrary()
            if let code = savedCode, let id = UUID(uuidString: code),
               libraryRows.contains(where: { $0.id == id }) {
                pickedVault = id
            }
        }
        status = "Saved an encrypted copy. Previous copies are available in the same folder."
        return true
    }

    #if os(macOS)
    @discardableResult
    func saveRecoverableDraft() -> Bool {
        guard canEdit, let vault, hasUnsavedChanges, !hasUnappliedInput else {
            status = "Apply pending inputs and save a base vault before saving a recoverable draft."
            return false
        }
        guard commonsafe_created_vault_save_recovery(vault.editor) == 0 else {
            status = "Could not save the draft. A draft slot may already exist or the saved vault changed."
            return false
        }
        hasUnsavedChanges = false
        status = "Saved a separate encrypted draft. The latest saved vault is unchanged."
        return true
    }
    @discardableResult
    func discardRecoverableDraft(session expected: UInt64) -> Bool {
        guard viewingRecovery, session?.handle == expected, let vault else { return false }
        guard commonsafe_created_vault_discard_recovery(vault.editor, expected) == 0 else {
            status = "Could not confirm the draft was discarded. Reopen the vault and check the saved draft."
            return false
        }
        lock()
        status = "Discarded the encrypted draft. The saved vault is unchanged."
        return true
    }
    #endif

    func openWorkspace(recovery: Bool = false) {
        defer { password = ""; confirmation = "" }
        guard session == nil else { return }
        let reopened: CreatedVault?
        if let library, let pickedVault, libraryRows.contains(where: { $0.id == pickedVault }) {
            reopened = CreatedVault(library: library, id: pickedVault, password: password)
        } else {
            #if os(macOS)
            reopened = temporaryFixtures ? CreatedVault(code: workspaceCode, password: password) : nil
            #else
            reopened = nil
            #endif
        }
        guard let reopened else {
            status = "Could not verify the selected vault. Check the password."
            return
        }
        var handle = commonsafe_created_vault_session(reopened.editor)
        #if os(macOS)
        if recovery {
            commonsafe_created_vault_lock(reopened.editor)
            handle = CreatedVault.withBytes(password) {
                commonsafe_created_vault_open_recovery(reopened.editor, $0, $1)
            }
            guard handle != 0 else {
                status = "No verified recoverable draft could be opened for this vault."
                return
            }
        }
        #endif
        vault = reopened
        #if os(macOS)
        latest = reopened.latest()
        #endif
        savedCode = reopened.code()
        workspaceCode = ""
        #if os(macOS)
        viewingRecovery = recovery
        #endif
        load(handle: handle)
        status = recovery ? "Opened the encrypted draft read-only. The saved vault is unchanged."
            : "Opened the latest committed workspace for editing."
        #if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
        if !recovery, canRunCheckup, commonsafe_synthetic_recovery_matches_saved(reopened.editor) == 1 {
            status = "The saved generation matches the retained draft. The previous encrypted copy is still available."
        }
        #endif
    }

    private var hasUnappliedInput: Bool {
        guard session != nil else { return false }
        return !title.isEmpty || !replacement.isEmpty || !emailDraft.isEmpty
            || !customNameDraft.isEmpty || !customValueDraft.isEmpty || !groupName.isEmpty
            || tagsDraft != (classification?.editableTags.joined(separator: "\n") ?? "")
            || expiryEdit != .keep || iconDraft != nil || attachmentImports.hasPendingRequest
            || moveDestination != selected.flatMap { hierarchy?.parents[$0.id] }
    }

    func closeIfSaved() -> Bool {
        #if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
        if mergeReview != nil || importingFixture || recoveryReview != nil || backupReview != nil {
            status = "Stage or cancel the current review before returning to the vault chooser."
            return false
        }
        #endif
        if hasUnappliedInput {
            status = "Apply or clear your pending inputs before returning to the vault chooser."
            return false
        }
        if hasUnsavedChanges {
            status = "Save an encrypted copy before returning to the vault chooser."
            return false
        }
        lock()
        return true
    }

    func lock() {
        let wasUnlocked = session != nil
        let discarded = hasUnsavedChanges || hasUnappliedInput
        #if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
        cancelMerge()
        cancelImport()
        cancelRecoveryReview()
        cancelBackupReview()
        restoredBackup = nil
        #endif
        hasUnsavedChanges = false
        #if os(macOS)
        viewingRecovery = false
        #endif
        if let vault { commonsafe_created_vault_lock(vault.editor) }
        hideCode()
        session = nil
        entries = []
        selected = nil
        entryFields = nil
        clearEmail()
        resetCustomFields()
        resetAttachments()
        resetRecovery()
        refreshOrganization()
        password = ""
        confirmation = ""
        title = ""
        replacement = ""
        if discarded {
            status = "Vault locked. Unsaved changes were discarded. Only saved copies can be reopened."
        } else if wasUnlocked {
            status = "Vault locked. Only saved copies can be reopened."
        }
    }

    func reopen() { openLatest(editing: false) }

    func resumeEditing() { openLatest(editing: true) }

    private func openLatest(editing: Bool) {
        defer { password = ""; confirmation = "" }
        guard session == nil, let vault, savedCode != nil else { return }
        let handle = CreatedVault.withBytes(password) { bytes, size in
            if editing { return commonsafe_created_vault_resume_editing(vault.editor, bytes, size) }
            return commonsafe_created_vault_reopen_read_only(vault.editor, bytes, size)
        }
        guard handle != 0 else {
            status = "Could not verify the saved copy. Check the password and file."
            return
        }
        load(handle: handle)
        status = editing ? "Editing resumed from the latest verified copy." : "Opened the saved vault read-only."
    }

    private func load(handle: UInt64) {
        #if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
        checkup = nil
        cancelMerge()
        cancelImport()
        cancelRecoveryReview()
        cancelBackupReview()
        restoredBackup = nil
        importGroup = nil
        #endif
        selected = nil
        clearEmail()
        resetCustomFields()
        resetAttachments()
        resetRecovery()
        session = VaultSession(borrowing: handle)
        refresh()
    }

    private func refresh() {
        entries = session?.entriesByGroup(matching: "")?.values.joined().sorted { $0.title < $1.title } ?? []
        if let id = selected?.id { selected = entries.first { $0.id == id } }
        refreshEntryFields()
        refreshOrganization()
    }
}

#if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
@MainActor
private final class CreatedBatchImport {
    struct Destination {
        let model: CreatedVaultModel
        let group: UUID
    }

    struct Row {
        let route: UInt32
        let flags: UInt32
    }

    enum Outcome: UInt32 {
        case notAttempted, staged, refused, uncertain, skipped

        init(reportCode: UInt32) { self = Self(rawValue: reportCode) ?? .uncertain }

        var detail: String {
            switch self {
            case .notAttempted: "Staging did not start."
            case .staged: "Separate encrypted draft available in this destination."
            case .refused: "Staging refused. Any existing draft stays in place."
            case .uncertain: "Draft availability is uncertain. Check this destination before starting a new review."
            case .skipped: "Skipped in this review."
            }
        }
    }

    struct Counts {
        let eligible: Int
        let skipped: Int
        let blocked: Int
    }

    struct Summary {
        let outcomes: [Outcome]
        let note = "Saved vaults are unchanged. Review any draft separately in its destination vault."
    }

    private struct Result {
        var routeOutcomes: [Outcome] = [.notAttempted, .notAttempted, .notAttempted]
        var stopAfterFirst = false
    }

    private let destinations: [Destination]
    private var batchHandle: NativeResource<UnsafeMutableRawPointer>?
    private var handle: UnsafeMutableRawPointer? { batchHandle?.value }
    private(set) var rows: [Row] = []
    private(set) var summary: Summary?
    var selected: Set<Int> = [] { didSet { confirmed = false } }
    var separate: Set<Int> = [] { didSet { confirmed = false } }
    var literal: Set<Int> = [] { didSet { confirmed = false } }
    var confirmed = false

    init?(destinations: [Destination], fixture: UInt32) {
        self.destinations = destinations
        guard let bindings = bindings() else { return nil }
        guard let handle = bindings.withUnsafeBufferPointer({
            commonsafe_synthetic_batch_open($0.baseAddress, fixture)
        }) else { return nil }
        batchHandle = NativeResource(handle, release: commonsafe_synthetic_batch_close)
        guard let rows = readRows(handle, bindings: bindings) else { return nil }
        self.rows = rows
    }

    private func clearReview() {
        batchHandle?.close()
        batchHandle = nil
        rows = []
        selected = []
        literal = []
        separate = []
        confirmed = false
    }

    func dismiss() {
        clearReview()
        summary = nil
    }

    private func bindings() -> [CommonsafeBatchBinding]? {
        let bound = destinations.compactMap { $0.model.batchImportBinding(group: $0.group) }
        return destinations.count == 3 && bound.count == 3 ? bound : nil
    }

    private func readRows(_ handle: UnsafeMutableRawPointer, bindings: [CommonsafeBatchBinding]) -> [Row]? {
        var rows: [Row] = []
        let result = bindings.withUnsafeBufferPointer { routes in
            withUnsafeMutablePointer(to: &rows) { output in
                commonsafe_synthetic_batch_rows(handle, routes.baseAddress, output) { context, _, route, flags in
                    context?.assumingMemoryBound(to: [Row].self).pointee.append(Row(route: route, flags: flags))
                }
            }
        }
        return result == 0 ? rows : nil
    }

    var counts: Counts {
        let eligible = rows.indices.filter { rows[$0].flags & 1 == 0 }
        return Counts(
            eligible: eligible.count,
            skipped: eligible.filter { !selected.contains($0) }.count,
            blocked: rows.count - eligible.count
        )
    }

    var canConfirm: Bool {
        handle != nil && !selected.isEmpty && selected.allSatisfy { index in
            guard rows.indices.contains(index) else { return false }
            let flags = rows[index].flags
            return flags & 1 == 0 && (flags & 2 == 0 || literal.contains(index))
                && (flags & 4 == 0 || separate.contains(index))
        }
    }

    @discardableResult
    func validate() -> Bool {
        guard let handle, let bindings = bindings(), readRows(handle, bindings: bindings) != nil else {
            clearReview()
            return false
        }
        return true
    }

    @discardableResult
    func stage(stopAfterFirst: Bool = false) -> Bool {
        guard confirmed, canConfirm, !Task.isCancelled, validate(),
              let handle, let bindings = bindings() else { return false }
        let choices: [UInt8] = rows.indices.map {
            selected.contains($0) ? 1 | (literal.contains($0) ? 2 : 0) | (separate.contains($0) ? 4 : 0) : 0
        }
        var result = Result(stopAfterFirst: stopAfterFirst)
        let intendedRoutes = Set(selected.map { rows[$0].route })
        for route in 0..<3 where !intendedRoutes.contains(UInt32(route)) {
            result.routeOutcomes[route] = .skipped
        }
        let code = bindings.withUnsafeBufferPointer { routes in
            choices.withUnsafeBufferPointer { choices in
                withUnsafeMutablePointer(to: &result) { context in
                    commonsafe_synthetic_batch_stage(
                        handle, routes.baseAddress, choices.baseAddress, choices.count, 1, context,
                        { context in
                            guard let value = context?.assumingMemoryBound(to: Result.self).pointee else { return 1 }
                            return Task.isCancelled
                                || (value.stopAfterFirst && value.routeOutcomes.contains(.staged)) ? 1 : 0
                        }, { context, route, status, _ in
                            guard route < 3 else { return }
                            context?.assumingMemoryBound(to: Result.self).pointee.routeOutcomes[Int(route)] =
                                Outcome(reportCode: status)
                        })
                }
            }
        }
        summary = Summary(outcomes: result.routeOutcomes)
        clearReview()
        return code == 0
    }
}
#endif
#endif
