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
            let worker = Task.detached(priority: .userInitiated) {
                guard let encrypted = operation() else {
                    throw Task.isCancelled ? VaultFileCreation.Failure.cancelled :
                        VaultFileCreation.Failure.invalidSnapshot
                }
                return try VaultFileCreation.publish(encrypted, named: name, in: directory)
            }
            do {
                _ = try await withTaskCancellationHandler { try await worker.value } onCancel: { worker.cancel() }
                switch publication.disposition(cancelled: Task.isCancelled) {
                case .register:
                    registerCopy(name)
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

    private func registerCopy(_ name: String) {
        do {
            var catalog = try VaultRegistrationCatalog.read(snapshot)
            try catalog.register(id: UUID(), name: name)
            snapshot = try catalog.encoded()
            message = "Separate copy saved. The original vault was not changed. Open the new copy by its name."
        } catch {
            publication.recordLate(.saved)
            message = "Separate copy saved; its name could not be registered. Add it as an existing vault."
        }
    }
}
#endif
