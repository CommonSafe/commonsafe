import SwiftUI

struct VaultCreationForm: View {
    let directory: URL
    let submit: (String, String) -> Void
    let cancel: () -> Void
    @State private var name = ""
    @State private var password = ""
    @State private var confirmation = ""
    #if os(iOS)
    @FocusState private var confirmationFocused: Bool
    #endif

    private var valid: Bool {
        VaultFileCreation.validName(name) && VaultFileCreation.confirmationMatches(password, confirmation)
    }

    var body: some View {
        GroupBox("Create new local vault") {
            VStack(alignment: .leading, spacing: 8) {
                Text("Folder: \(directory.lastPathComponent)").font(.headline)
                Text("Creates a new encrypted KDBX 4.1 file. An existing file is never replaced.")
                    .font(.footnote)
                TextField("Vault name", text: $name)
                    .textFieldStyle(.roundedBorder).accessibilityIdentifier("newVaultName")
                    .autocorrectionDisabled()
                if !name.isEmpty && !VaultFileCreation.validName(name) {
                    Text("Use a simple name without a path or leading period.").font(.footnote)
                }
                SecureField("Master password", text: $password)
                    .textFieldStyle(.roundedBorder).accessibilityIdentifier("newVaultPassword")
                SecureField("Confirm master password", text: $confirmation)
                    .textFieldStyle(.roundedBorder).accessibilityIdentifier("newVaultConfirmation")
                    #if os(iOS)
                    .focused($confirmationFocused)
                    .submitLabel(.done)
                    .onSubmit { confirmationFocused = false }
                    #endif
                if !confirmation.isEmpty && !VaultFileCreation.confirmationMatches(password, confirmation) {
                    Text("Passwords do not match.").font(.footnote).accessibilityIdentifier("creationPasswordMismatch")
                }
                Text("Keep your master password safe. CommonSafe cannot recover it.").font(.footnote)
                Button("Create vault") {
                    guard valid else { return }
                    let key = password
                    clearPassword()
                    submit(name, key)
                }
                .disabled(!valid)
                Button("Cancel") { clearPassword(); cancel() }
            }
        }
        .onDisappear { clearPassword() }
    }

    private func clearPassword() {
        password = ""
        confirmation = ""
    }
}

// One native importer per window. A pending folder selection carries no password.
enum VaultCreationFolderSelection: Equatable {
    case pending, chosen(URL), cancelled, unavailable
}

struct VaultCreationFlow: View {
    @Binding var snapshot: Data
    @Binding var folder: VaultCreationFolderSelection?
    let available: Bool
    let publication: OrdinaryPublicationScope
    let lockGeneration: UUID
    let chooseFolder: () -> Void
    let done: () -> Void
    @State private var work: Task<Void, Never>?
    @State private var message: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if case .chosen(let directory) = folder, available {
                VaultCreationForm(directory: directory, submit: create, cancel: cancel)
            } else if work != nil {
                Text("Creating encrypted vault…")
                Button("Cancel") { work?.cancel() }
            } else {
                if let message {
                    Text(message).font(.footnote)
                } else {
                    Text("Choose a local folder where the new encrypted vault will be stored.").font(.footnote)
                    Button("Choose local folder…", action: chooseFolder)
                }
                Button("Back to vault chooser", action: done)
            }
        }
        .onChange(of: folder) { _, new in
            if new == .cancelled { folder = nil; done() }
            if new == .unavailable { folder = nil; message = "Folder unavailable. Choose it again." }
        }
        .onChange(of: lockGeneration) { _, _ in
            // The system folder picker can deactivate the scene, before any password is collected.
            if folder != .pending { cancel() }
        }
        .onDisappear { work?.cancel(); folder = nil }
    }

    private func cancel() {
        folder = nil
        if let work { work.cancel() } else { done() }
    }

    private func create(name: String, password: String) {
        guard case .chosen(let directory) = folder, available, publication.stillCurrent(), work == nil,
              let catalog = try? VaultRegistrationCatalog.read(snapshot), !catalog.isFull,
              VaultFileCreation.validName(name), let operation = VaultSession.prepareCreation(password: password)
        else { message = "Could not prepare the new vault."; return }
        folder = nil
        work = Task { @MainActor in
            defer { work = nil }
            let worker = Task.detached(priority: .userInitiated) {
                guard let bytes = operation() else {
                    throw Task.isCancelled ? VaultFileCreation.Failure.cancelled : VaultFileCreation.Failure.staging
                }
                return try VaultFileCreation.publish(bytes, named: name, in: directory)
            }
            do {
                _ = try await withTaskCancellationHandler { try await worker.value } onCancel: { worker.cancel() }
                switch publication.disposition(cancelled: Task.isCancelled) {
                case .register:
                    registerCreatedName(name)
                case .unregistered:
                    publication.recordLate(.saved)
                    message = "New file created; add it as an existing vault when ready."
                case .late:
                    publication.recordLate(.saved)
                }
            } catch VaultFileCreation.Failure.collision {
                message = "A vault with that filename already exists. It was not changed."
            } catch VaultFileCreation.Failure.cancelled {
                message = "Creation cancelled. No name was saved."
            } catch VaultFileCreation.Failure.uncertain {
                publication.recordLate(.uncertain)
                message = "Creation could not be confirmed. Check the chosen folder before trying again."
            } catch {
                message = "Could not create a local vault. Choose another local folder."
            }
        }
    }

    private func registerCreatedName(_ name: String) {
        do {
            var catalog = try VaultRegistrationCatalog.read(snapshot)
            try catalog.register(id: UUID(), name: name)
            snapshot = try catalog.encoded()
            message = "New local vault created. Choose its file by name to unlock."
        } catch {
            publication.recordLate(.saved)
            message = "New file created, but its name could not be saved. Add it as an existing vault."
        }
    }
}
