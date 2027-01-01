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
    @State private var database: Data?
    @State private var filename = ""
    @State private var password = ""
    @State private var session: VaultSession?
    @State private var query = ""
    private struct BrowseRequest: Equatable {
        let session: UInt64
        let query: String
    }
    private struct BrowseResult {
        let request: BrowseRequest
        let groups: [String: [EntrySummary]]?
    }
    @State private var browseResult: BrowseResult?
    @State private var selection: EntrySelection?
    @State private var error: String?
    @State private var copyStatus: String?
    @State private var importing = false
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
        Group {
            Text("Commonsafe").font(.largeTitle)
            if database != nil {
                Text(filename).font(.headline)
                if session != nil {
                    Text("Vault unlocked")
                    Button("Lock vault") { lockAllVaults() }
                    if let selection {
                        entryDetails(selection)
                    } else {
                        browser(group: nil)
                    }
                } else {
                    SecureField("Master password", text: $password)
                        .accessibilityIdentifier("masterPassword")
                        .textFieldStyle(.roundedBorder)
                        .onSubmit { unlock() }
                    Button("Unlock vault") { unlock() }
                        .disabled(pendingWork != nil)
                }
            }
            if session == nil {
                Button("Choose vault…") { importing = true }
                    .disabled(pendingWork != nil)
                #if DEBUG && COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY
                Button("Open test vault library") {
                    lockAllVaults()
                    showingCreatedLibrary = true
                }
                .disabled(pendingWork != nil)
                #endif
                Button("Open sample vault") { loadSample("interop") }
                    .disabled(pendingWork != nil)
                #if DEBUG
                if ProcessInfo.processInfo.arguments.contains("--duplicates-fixture") {
                    Button("Open duplicate fixture") { loadSample("duplicates") }
                }
                if ProcessInfo.processInfo.arguments.contains("--totp-fixture") {
                    Button("Open code fixture") { loadSample("totp") }
                }
                #endif
                if database != nil && filename == "interop.kdbx" {
                    Text("Sample password: commonsafe-test").font(.footnote)
                }
            }
        }
    }

    private var vaultChooser: some View {
        VStack(alignment: .leading, spacing: 16) {
            #if os(macOS)
            if database != nil && session != nil {
                DesktopWorkspace(filename: filename, query: $query, lockVault: lockAllVaults,
                                 groups: browseResult?.request == browseRequest ? browseResult?.groups : nil,
                                 browser: browser, details: selection.map(entryDetails))
                    .onChange(of: query) { _, _ in recordActivity() }
            } else {
                chooserContent
            }
            #else
            chooserContent
            #endif
            if pendingWork != nil { Button("Cancel") { lock() } }
            if let error { Text(error).foregroundStyle(.red) }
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
        .fileImporter(isPresented: $importing, allowedContentTypes: [.data]) { result in
            if case .success(let url) = result { load(url) }
        }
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
        VStack(alignment: .leading, spacing: 12) {
            #if os(iOS)
            TextField("Search titles", text: $query)
                .accessibilityIdentifier("titleSearch")
                .textFieldStyle(.plain)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .onChange(of: query) { _, _ in recordActivity() }
                .modifier(MobileSearchFieldChrome())
            #endif

            if let browseResult, browseResult.request == browseRequest, let groups = browseResult.groups {
                if groups.isEmpty {
                    Text(query.isEmpty ? "No entries" : "No matching titles")
                        .modifier(EmptyEntryListStyle())
                } else {
                    VaultEntryList(groups: groups, group: group, selectedID: selection?.entry.id, select: select)
                        .frame(minHeight: 80)
                }
            } else {
                if browseResult?.request == browseRequest {
                    Text("Search exceeded the supported limit. Try a narrower search.").foregroundStyle(.red)
                } else {
                    ProgressView()
                }
            }
        }
    }

    private func entryDetails(_ selection: EntrySelection) -> some View {
        VaultEntryDetails(selection: selection, copyStatus: copyStatus) { action in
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
            }
        }
        .task(id: selection.oneTimeCode?.sampledAt) {
            guard let code = selection.oneTimeCode, let handle = session?.handle else { return }
            do { try await code.waitUntilExpired() } catch { return }
            guard !Task.isCancelled, self.session?.handle == handle,
                  self.selection?.entry.id == selection.entry.id,
                  self.selection?.oneTimeCode?.sampledAt == code.sampledAt else { return }
            self.selection?.oneTimeCode = nil
        }
    }
}

extension VaultView {
    private func select(_ entry: EntrySummary) {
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
            load(url)
        } else {
            error = "The sample vault is missing."
        }
    }

}

extension VaultView {
    private func load(_ url: URL) {
        guard pendingWork == nil, canShowVault else { return }
        lock()
        database = nil
        filename = ""
        pendingWork = Task { @MainActor in
            defer { pendingWork = nil }
            let worker = Task.detached(priority: .userInitiated) { try readVaultFile(url) }
            do {
                let data = try await withTaskCancellationHandler {
                    try await worker.value
                } onCancel: { worker.cancel() }
                guard !Task.isCancelled, canShowVault else { return }
                database = data
                filename = url.lastPathComponent
            } catch {
                if !Task.isCancelled { self.error = "Could not read a supported vault file." }
            }
        }
    }

    private func unlock() {
        guard let database, canShowVault, pendingWork == nil else { return }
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
            session = unlocked
            error = session == nil ? "Could not unlock this vault." : nil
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
    }

    private func lockAllVaults() {
        lock()
        NotificationCenter.default.post(name: vaultLockAllNotification, object: nil)
    }

    private func lock() {
        pendingWork?.cancel()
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
