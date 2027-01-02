import SwiftUI

#if !COMMONSAFE_SYNTHETIC_EDITOR
struct OrdinaryCopyContext {
    let session: VaultSession
    let source: Data

    init?(file: VaultRegistrationSelection, session: VaultSession?) {
        guard file.source?.origin == .selectedFile, let session, let source = file.database,
              source.prefix(12).elementsEqual([3, 217, 162, 154, 103, 251, 75, 181, 1, 0, 4, 0]),
              commonsafe_can_edit(session.handle) == 0 else { return nil }
        self.session = session
        self.source = source
    }
}

// Both ordinary mutation flows publish only a verified encrypted snapshot, never the source.
enum OrdinaryCopyPublication {
    static func save(_ operation: @escaping @Sendable () -> Data?, named name: String, in directory: URL) async throws {
        let worker = Task.detached(priority: .userInitiated) {
            guard let encrypted = operation() else {
                throw Task.isCancelled ? VaultFileCreation.Failure.cancelled : VaultFileCreation.Failure.invalidSnapshot
            }
            return try VaultFileCreation.publish(encrypted, named: name, in: directory)
        }
        _ = try await withTaskCancellationHandler { try await worker.value } onCancel: { worker.cancel() }
    }

    static func register(_ name: String, in snapshot: Binding<Data>, unregistered: () -> Void) -> String {
        do {
            var catalog = try VaultRegistrationCatalog.read(snapshot.wrappedValue)
            try catalog.register(id: UUID(), name: name)
            snapshot.wrappedValue = try catalog.encoded()
            return "Separate copy saved. The original vault was not changed. Open the new copy by its name."
        } catch {
            unregistered()
            return "Separate copy saved; its name could not be registered. Add it as an existing vault."
        }
    }
}

struct OrdinaryPublicationNoticeView: View {
    @Binding var notice: OrdinaryLatePublicationNotice?

    var body: some View {
        if let notice {
            HStack(alignment: .firstTextBaseline) {
                Text(notice.text).font(.footnote)
                    .accessibilityIdentifier("ordinaryLatePublicationNotice")
                Spacer(minLength: 8)
                Button("Dismiss") { self.notice = nil }
            }
        }
    }
}

struct VaultCopyEditFlow: View {
    let context: OrdinaryCopyContext
    let entry: EntrySummary
    let details: EntryDetails
    @Binding var folder: VaultCreationFolderSelection?
    @Binding var snapshot: Data
    let available: Bool
    let publication: OrdinaryPublicationScope
    let lockGeneration: UUID
    let chooseFolder: () -> Void
    let activity: () -> Void
    let done: () -> Void
    @State private var field: OrdinaryCopyField = .title
    @State private var draft = ""
    @State private var copyName = ""
    @State private var password = ""
    #if os(iOS)
    @FocusState private var passwordFocused: Bool
    #endif
    @State private var work: Task<Void, Never>?
    @State private var message: String?

    private var canSave: Bool {
        available && VaultFileCreation.validName(copyName) && !password.isEmpty && password.utf8.count <= 4096 &&
            draft.utf8.count <= 4096 && draft != originalValue &&
            (field != .title || !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
    }

    private var originalValue: String {
        switch field {
        case .title: entry.title
        case .username: details.username
        case .url: details.url
        case .password: ""
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text("Edit a separate copy").font(.headline)
                Text("Original vault stays read-only. Save creates a new encrypted file; unsupported data is refused.")
                    .font(.footnote)
                if work != nil {
                    Text("Verifying and saving encrypted copy…")
                    Button("Cancel") { work?.cancel() }
                } else if let message {
                    Text(message).font(.footnote)
                    Button("Back to read-only entry", action: done)
                } else if case .chosen(let directory) = folder, available {
                    editForm(directory)
                } else {
                    Button("Choose copy folder…", action: chooseFolder)
                    Button("Cancel", action: done)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding()
        }
        .onChange(of: folder) { _, new in
            if new == .cancelled { folder = nil }
            if new == .unavailable { folder = nil; message = "Folder unavailable. No copy saved." }
            if case .chosen = new { draft = originalValue; activity() }
        }
        .onChange(of: field) { _, _ in draft = originalValue; activity() }
        .onChange(of: lockGeneration) { _, _ in
            if folder != .pending { clearDraft(); work?.cancel(); if work == nil { done() } }
        }
        .onDisappear { clearDraft(); work?.cancel(); folder = nil }
    }

    private func editForm(_ directory: URL) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Copy folder: \(directory.lastPathComponent)").font(.footnote)
            Picker("Field", selection: $field) {
                ForEach(OrdinaryCopyField.allCases) { item in Text(item.label).tag(item) }
            }
            if field == .password {
                SecureField("New password", text: $draft).accessibilityIdentifier("copyEditValue")
            } else {
                TextField("New value", text: $draft).accessibilityIdentifier("copyEditValue")
            }
            TextField("New copy name", text: $copyName).accessibilityIdentifier("copyEditName")
                .autocorrectionDisabled()
            SecureField("Confirm vault master password", text: $password)
                .accessibilityIdentifier("copyEditPassword")
                #if os(iOS)
                .focused($passwordFocused)
                .submitLabel(.done)
                .onSubmit { passwordFocused = false }
                #endif
            Button("Save separate copy") { save(in: directory) }.disabled(!canSave)
            Button("Cancel") { clearDraft(); folder = nil; done() }
        }
        .textFieldStyle(.roundedBorder)
        .onChange(of: draft) { _, _ in activity() }
        .onChange(of: copyName) { _, _ in activity() }
        .onChange(of: password) { _, _ in activity() }
    }

    private func clearDraft() {
        draft = ""
        password = ""
    }

    private func save(in directory: URL) {
        guard canSave, publication.stillCurrent(),
              let operation = context.session.prepareCopyEdit(source: context.source, id: entry.id,
                                                               field: field, value: draft, password: password)
        else { message = "Could not prepare the separate copy."; return }
        let name = copyName
        clearDraft()
        folder = nil
        activity()
        work = Task { @MainActor in
            defer { work = nil }
            do {
                try await OrdinaryCopyPublication.save(operation, named: name, in: directory)
                switch publication.disposition(cancelled: Task.isCancelled) {
                case .register:
                    message = OrdinaryCopyPublication.register(name, in: $snapshot) { publication.recordLate(.saved) }
                case .unregistered:
                    publication.recordLate(.saved)
                    message = "A new copy was saved. Add it as an existing vault when ready."
                case .late:
                    publication.recordLate(.saved)
                }
            } catch VaultFileCreation.Failure.collision {
                message = "A file with that name exists. The original and existing file were not changed."
            } catch VaultFileCreation.Failure.cancelled {
                message = "Edit cancelled. No new copy saved."
            } catch VaultFileCreation.Failure.uncertain {
                publication.recordLate(.uncertain)
                message = "Copy publication could not be confirmed. Check the chosen folder before trying again."
            } catch {
                message = "Could not verify and save a separate copy. Check the password and supported vault format."
            }
        }
    }

}

struct VaultAddEntryFlow: View {
    let context: OrdinaryCopyContext
    @Binding var folder: VaultCreationFolderSelection?
    @Binding var snapshot: Data
    let available: Bool
    let publication: OrdinaryPublicationScope
    let chooseFolder: () -> Void
    let activity: () -> Void
    let done: () -> Void
    @State private var title = ""
    @State private var username = ""
    @State private var url = ""
    @State private var entryPassword = ""
    @State private var vaultPassword = ""
    @State private var copyName = ""
    @State private var work: Task<Void, Never>?
    @State private var message: String?
    #if os(iOS)
    @FocusState private var vaultPasswordFocused: Bool
    #endif

    private var canSave: Bool {
        available && VaultFileCreation.validName(copyName) && !vaultPassword.isEmpty &&
            !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty &&
            [title, username, url, entryPassword, vaultPassword].allSatisfy { $0.utf8.count <= 4096 }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text("Add entry to a separate copy").font(.headline)
                Text("Your original vault stays read-only. A new encrypted file will contain the entry.")
                    .font(.footnote)
                if work != nil {
                    Text("Verifying and saving encrypted copy…")
                    Button("Cancel") { work?.cancel() }
                } else if let message {
                    Text(message).font(.footnote)
                    Button("Back to read-only vault", action: done)
                } else if case .chosen(let directory) = folder, available {
                    form(directory)
                } else {
                    Button("Choose copy folder…", action: chooseFolder)
                    Button("Cancel", action: done)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding()
        }
        .onChange(of: folder) { _, new in
            if new == .cancelled { folder = nil }
            if new == .unavailable { folder = nil; message = "Folder unavailable. No copy saved." }
            if case .chosen = new { activity() }
        }
        .onDisappear { clearDraft(); work?.cancel(); folder = nil }
    }

    private func form(_ directory: URL) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Copy folder: \(directory.lastPathComponent)").font(.footnote)
            TextField("Title", text: $title).accessibilityIdentifier("addEntryTitle")
            TextField("Username", text: $username).accessibilityIdentifier("addEntryUsername")
            TextField("Website", text: $url).accessibilityIdentifier("addEntryURL")
            SecureField("Entry password", text: $entryPassword).accessibilityIdentifier("addEntryPassword")
            TextField("New copy name", text: $copyName).accessibilityIdentifier("addEntryName").autocorrectionDisabled()
            SecureField("Confirm vault master password", text: $vaultPassword).accessibilityIdentifier("addEntryMaster")
                #if os(iOS)
                .focused($vaultPasswordFocused)
                .submitLabel(.done)
                .onSubmit { vaultPasswordFocused = false }
                #endif
            Button("Save separate copy") { save(in: directory) }.disabled(!canSave)
            Button("Cancel") { clearDraft(); folder = nil; done() }
        }
        .textFieldStyle(.roundedBorder)
        .onChange(of: title) { _, _ in activity() }
        .onChange(of: username) { _, _ in activity() }
        .onChange(of: url) { _, _ in activity() }
        .onChange(of: entryPassword) { _, _ in activity() }
        .onChange(of: copyName) { _, _ in activity() }
        .onChange(of: vaultPassword) { _, _ in activity() }
    }

    private func clearDraft() {
        title = ""; username = ""; url = ""; entryPassword = ""; vaultPassword = ""
    }

    private func save(in directory: URL) {
        let entry = OrdinaryEntryInput(title: title, username: username, url: url, password: entryPassword)
        guard canSave, publication.stillCurrent(),
              let operation = context.session.prepareAddEntryCopy(source: context.source, entry: entry,
                                                                   password: vaultPassword)
        else { message = "Could not prepare the separate copy."; return }
        let name = copyName
        clearDraft()
        folder = nil
        activity()
        work = Task { @MainActor in
            defer { work = nil }
            do {
                try await OrdinaryCopyPublication.save(operation, named: name, in: directory)
                switch publication.disposition(cancelled: Task.isCancelled) {
                case .register:
                    message = OrdinaryCopyPublication.register(name, in: $snapshot) { publication.recordLate(.saved) }
                case .unregistered:
                    publication.recordLate(.saved)
                    message = "A new copy was saved. Add it as an existing vault when ready."
                case .late:
                    publication.recordLate(.saved)
                }
            } catch VaultFileCreation.Failure.collision {
                message = "A file with that name exists. The original and existing file were not changed."
            } catch VaultFileCreation.Failure.cancelled {
                message = "Add entry cancelled. No new copy saved."
            } catch VaultFileCreation.Failure.uncertain {
                publication.recordLate(.uncertain)
                message = "Copy publication could not be confirmed. Check the chosen folder before trying again."
            } catch {
                message = "Could not verify and save a separate copy. Check the password and supported vault format."
            }
        }
    }
}
#endif
