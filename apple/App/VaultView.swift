import SwiftUI
import UniformTypeIdentifiers
#if os(macOS)
import AppKit
#endif
#if !COMMONSAFE_SYNTHETIC_EDITOR
struct VaultView: View {
    @Environment(\.scenePhase) private var phase
    #if os(iOS)
    @Environment(\.isSceneCaptured) private var isSceneCaptured
    #endif
    @State private var file = VaultRegistrationSelection()
    @AppStorage("VaultDisplayNames.v1") private var registrationData = Data()
    @State private var password = ""
    @State private var session: VaultSession?
    @State private var query = ""
    @State private var addingEntry = false
    @State private var browseResult: BrowseResult?
    @State private var selection: EntrySelection?
    @State private var error: String?
    @State private var copyStatus: String?
    @State private var latePublicationNotice: OrdinaryLatePublicationNotice?
    @State private var importing = false
    @State private var lockGeneration = UUID()
    @State private var creationFolder: VaultCreationFolderSelection?
    #if DEBUG && COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY
    @State private var showingCreatedLibrary = false
    #endif
    @State private var idleDeadline: ContinuousClock.Instant?
    @State private var pendingWork: Task<Void, Never>?
    private var idleTimeout: Duration {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("--short-idle-timeout") { return .seconds(8) }
        #endif
        return .seconds(120)
    }
    private var canShowVault: Bool {
        #if os(iOS)
        phase == .active && !isSceneCaptured
        #else
        phase == .active
        #endif
    }
    private func publicationScope(selectionID: UUID? = nil, adding: Bool = false) -> OrdinaryPublicationScope {
        OrdinaryPublicationScope(stillCurrent: { [generation = lockGeneration] in
            canShowVault && lockGeneration == generation &&
                (selectionID == nil || selection?.entry.id == selectionID) && (!adding || addingEntry)
        }, recordLate: { latePublicationNotice = $0 })
    }
    private var browseRequest: BrowseRequest? {
        guard let session else { return nil }
        return BrowseRequest(session: session.handle, query: query)
    }
    var body: some View {
        #if DEBUG && COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY
        if showingCreatedLibrary {
            CreatedVaultView(backLabel: "Back to vault chooser") { showingCreatedLibrary = false }
        } else {
            vaultChooser
        }
        #else
        vaultChooser
        #endif
    }
    private var chooserContent: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text("Commonsafe").font(.largeTitle)
                #if DEBUG && COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY
                if !file.isNamed {
                    Button("Open test vault library") {
                        lockAllVaults()
                        showingCreatedLibrary = true
                    }
                }
                #endif
                LockedVaultChooser(file: file, password: $password, snapshot: $registrationData,
                                  unlock: unlock, cancel: cancelChoice, choose: choose, loadSample: loadSample,
                                  available: canShowVault, publication: publicationScope(),
                                  lockGeneration: lockGeneration, creationFolder: $creationFolder,
                                  chooseFolder: { creationFolder = .pending; importing = true })
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .disabled(pendingWork != nil || importing)
        }
    }
    private func choose(_ intent: VaultRegistrationIntent) {
        guard session == nil, pendingWork == nil, canShowVault, !importing else { return }
        lock()
        file.begin(intent)
        importing = true
    }
    private func cancelChoice() {
        lock()
        file = VaultRegistrationSelection()
        error = "Selection cancelled. No name was saved."
    }
    private var vaultChooser: some View {
        VStack(alignment: .leading, spacing: 16) {
            if session == nil {
                chooserContent
            } else if addingEntry, let context = OrdinaryCopyContext(file: file, session: session) {
                Button("Lock vault", action: lockAllVaults)
                VaultAddEntryFlow(context: context, folder: $creationFolder, snapshot: $registrationData,
                                  available: canShowVault, publication: publicationScope(adding: true),
                                  chooseFolder: { creationFolder = .pending; importing = true },
                                  activity: { _ = recordActivity() }, done: { addingEntry = false })
            } else {
                #if os(macOS)
                DesktopWorkspace(filename: file.source?.displayName ?? "", query: $query, lockVault: lockAllVaults,
                                 navigationEnabled: selection?.editing != true,
                                 groups: browseResult?.request == browseRequest ? browseResult?.groups : nil,
                                 browser: browser, details: selection.map(entryDetails),
                                 selectedID: selection?.entry.id, clearSelection: clearDetails)
                    .onChange(of: query) { _, _ in recordActivity() }
                #else
                Text("Commonsafe").font(.largeTitle)
                Text(file.source?.displayName ?? "").font(.headline)
                Text("Vault unlocked")
                Button("Lock vault") { lockAllVaults() }
                if let selection { entryDetails(selection) } else { browser(group: nil) }
                #endif
            }
            if pendingWork != nil { Button("Cancel") { cancelChoice() } }
            if let error { Text(error).foregroundStyle(.red) }
            OrdinaryPublicationNoticeView(notice: $latePublicationNotice)
        }
        #if os(macOS)
        .padding(session == nil ? 24 : 0)
        .frame(minWidth: session == nil ? 360 : 520, minHeight: session == nil ? 280 : 440)
        .frame(maxWidth: session == nil ? 480 : .infinity)
        #else
        .padding(24)
        .modifier(MobileWorkspaceWidth(expanded: session != nil))
        #endif
        .privacySensitive()
        .opacity(canShowVault ? 1 : 0)
        .accessibilityHidden(!canShowVault)
        .allowsHitTesting(canShowVault)
        #if os(iOS)
        .overlay {
            if phase == .active && isSceneCaptured {
                Text("Vault hidden during screen capture")
            }
        }
        .background { VaultPrivacyCover(onLock: lock, onActivity: { recordActivity() }) }
        #endif
        .fileImporter(isPresented: $importing, allowedContentTypes: creationFolder == .pending ? [.folder] : [.data],
                      allowsMultipleSelection: false, onCompletion: { result in
            let url = (try? result.get()).flatMap { $0.count == 1 && canShowVault ? $0.first : nil }
            if creationFolder == .pending {
                creationFolder = url.map(VaultCreationFolderSelection.chosen) ?? .unavailable
            } else if let request = file.takePickerRequest(), let url {
                load(url, request: request)
            } else {
                error = "File unavailable. Choose the file again."
            }
        }, onCancellation: {
            if creationFolder == .pending { creationFolder = .cancelled } else { cancelChoice() }
        })
        .onDisappear { lock() }
        .onReceive(NotificationCenter.default.publisher(for: vaultLockAllNotification)) { _ in
            lock()
        }
        .onChange(of: canShowVault) { _, allowed in
            if !allowed { lock() }
        }
        .task(id: browseRequest) { [request = browseRequest] in
            guard let request else { return }
            await refreshEntries(request)
        }
        .task(id: idleDeadline) {
            guard let deadline = idleDeadline else { return }
            do {
                try await ContinuousClock().sleep(until: deadline)
            } catch {
                return
            }
            if idleDeadline == deadline { lock() }
        }
        #if os(macOS)
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.willResignActiveNotification)) { _ in
            lock()
        }
        .onReceive(vaultMacSessionLockEvents()) { _ in lock() }
        .background { VaultMacActivity(onActivity: { recordActivity() }) }
        #endif
    }
}
extension VaultView {
    private func browser(group: String?) -> some View {
        VaultBrowser(query: $query, group: group, selectedID: selection?.entry.id,
                     matchesRequest: browseResult?.request == browseRequest, groups: browseResult?.groups,
                     select: select, activity: { _ = recordActivity() },
                     canAdd: OrdinaryCopyContext(file: file, session: session) != nil,
                     add: { if selection?.editing != true && recordActivity() { clearDetails(); addingEntry = true } })
    }
    private func entryDetails(_ selection: EntrySelection) -> some View {
        VaultEntryDetails(selection: selection, copyStatus: copyStatus,
                          editing: Binding(get: { self.selection?.editing == true },
                                           set: { self.selection?.editing = $0 }),
                          editContext: OrdinaryCopyContext(file: file, session: session),
                          folder: $creationFolder, snapshot: $registrationData, available: canShowVault,
                          publication: publicationScope(selectionID: selection.entry.id),
                          lockGeneration: lockGeneration,
                          chooseFolder: { creationFolder = .pending; importing = true },
                          activity: { _ = recordActivity() }, act: { action in
            switch action {
            case .back:
                clearDetails()
                recordActivity()
            case .hideCode:
                self.selection?.oneTimeCode = nil
            case .showCode:
                showOneTimeCode()
            case .concealPassword:
                recordActivity()
                self.selection?.revealedPassword = nil
            case .revealPassword:
                revealPassword()
            case .copyPassword:
                copyPassword(for: selection.entry.id)
            case .beginCopyEdit:
                let active = recordActivity()
                self.selection?.beginEditing(ifActive: active, expectedID: selection.entry.id)
            }
        })
        .id(selection.entry.id)
        .task(id: selection.oneTimeCode?.sampledAt) {
            guard let code = selection.oneTimeCode, let handle = session?.handle else { return }
            do { try await code.waitUntilExpired() } catch { return }
            guard !Task.isCancelled, self.session?.handle == handle,
                  self.selection?.entry.id == selection.entry.id,
                  self.selection?.oneTimeCode?.sampledAt == code.sampledAt else { return }
            self.selection?.oneTimeCode = nil
        }
    }
    private func select(_ entry: EntrySummary) {
        guard selection?.editing != true else { return }
        clearDetails()
        guard recordActivity() else { return }
        guard let details = session?.details(for: entry.id) else {
            error = "Could not read entry details."
            return
        }
        selection = EntrySelection(entry: entry, details: details)
    }
    private func revealPassword() {
        guard recordActivity(), let id = selection?.entry.id else { return }
        guard let password = session?.password(for: id) else {
            error = "Could not reveal the password."
            return
        }
        selection?.revealedPassword = password
        error = nil
    }

    private func copyPassword(for id: UUID) {
        guard recordActivity(), selection?.entry.id == id, let session else { return }
        copyStatus = nil
        guard let password = session.password(for: id), CredentialClipboard.copy(password) else {
            error = "Could not copy the password."
            return
        }
        error = nil
        copyStatus = "Password copied."
    }

    private func showOneTimeCode() {
        guard canShowVault, recordActivity(), let id = selection?.entry.id, let session else { return }
        let (status, code) = session.oneTimeCode(for: id, at: Date().timeIntervalSince1970)
        guard self.session === session, selection?.entry.id == id, canShowVault else { return }
        if let code, code.isCurrent(at: Date().timeIntervalSince1970) {
            selection?.oneTimeCode = code
            error = nil
        } else {
            switch status {
            case Int32(COMMONSAFE_TOTP_ABSENT.rawValue): error = "This entry has no two-factor code."
            case Int32(COMMONSAFE_TOTP_INVALID.rawValue):
                error = "This entry has invalid or unsupported two-factor settings."
            default: error = "Could not show a current two-factor code."
            }
        }
    }
    private func clearDetails() {
        selection = nil
        error = nil
        copyStatus = nil
    }

    private func loadSample(_ name: String) {
        if let url = Bundle.main.url(forResource: name, withExtension: "kdbx") {
            load(url, origin: .bundledSample)
        } else {
            error = "The sample vault is missing."
        }
    }

    private func load(_ url: URL, origin: VaultSourcePresentation.Origin = .selectedFile,
                      request: VaultRegistrationIntent = .once) {
        guard pendingWork == nil, canShowVault else { return }
        lock()
        file = VaultRegistrationSelection()
        pendingWork = Task { @MainActor in
            defer { pendingWork = nil }
            let worker = Task.detached(priority: .userInitiated) { try readVaultFile(url) }
            do {
                let data = try await withTaskCancellationHandler {
                    try await worker.value
                } onCancel: { worker.cancel() }
                guard !Task.isCancelled, canShowVault else { return }
                let source = VaultSourcePresentation(displayName: url.lastPathComponent, origin: origin)
                file.didRead(data, source: source, request: request)
            } catch {
                if !Task.isCancelled {
                    self.error = "File missing, inaccessible or unsupported. Choose the file again."
                }
            }
        }
    }

    private func unlock() {
        guard let database = file.database, canShowVault, pendingWork == nil else { return }
        let openVault = VaultSession.prepareUnlock(password: password)
        password = ""
        guard let openVault else {
            error = "The master password exceeds the supported size."
            return
        }
        pendingWork = Task { @MainActor in
            defer { pendingWork = nil }
            let worker = Task.detached(priority: .userInitiated) {
                openVault(database)
            }
            let unlocked = await withTaskCancellationHandler {
                await worker.value
            } onCancel: { worker.cancel() }
            guard !Task.isCancelled, canShowVault else { return }
            guard let unlocked else {
                error = "Could not unlock this vault."
                return
            }
            do {
                if let updated = try file.verifiedSnapshot(registrationData,
                                                           readOnly: commonsafe_can_edit(unlocked.handle) == 0) {
                    registrationData = updated
                }
            } catch {
                commonsafe_lock(unlocked.handle)
                file.lock()
                self.error = "Could not open this saved name read-only. Choose the file again."
                return
            }
            session = unlocked
            error = nil
            recordActivity()
        }
    }

    @MainActor
    private func refreshEntries(_ request: BrowseRequest) async {
        guard !Task.isCancelled, let session, session.handle == request.session else { return }
        let worker = Task.detached(priority: .userInitiated) {
            session.entriesByGroup(matching: request.query)
        }
        let result = await withTaskCancellationHandler {
            await worker.value
        } onCancel: { worker.cancel() }
        guard !Task.isCancelled, canShowVault, browseRequest == request else { return }
        browseResult = BrowseResult(request: request, groups: result)
        if let selection, !selection.editing, browseResult?.excludes(selection.entry.id) == true { clearDetails() }
    }
    private func lockAllVaults() {
        lock()
        NotificationCenter.default.post(name: vaultLockAllNotification, object: nil)
    }
    private func lock() {
        pendingWork?.cancel()
        addingEntry = false
        lockGeneration = UUID()
        if creationFolder != .pending { creationFolder = nil }
        file.lock()
        CredentialClipboard.clearTestCopyOnLock()
        clearDetails()
        if let session { commonsafe_lock(session.handle) }
        session = nil
        idleDeadline = nil
        query = ""
        browseResult = nil
        password = ""
    }

    @discardableResult
    private func recordActivity() -> Bool {
        guard session != nil else { return false }
        let now = ContinuousClock.now
        if let idleDeadline, idleDeadline <= now {
            lock()
            return false
        }
        idleDeadline = now + idleTimeout
        return true
    }
}
#endif
