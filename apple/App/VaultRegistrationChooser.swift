import SwiftUI

struct VaultRegistrationChooser: View {
    @Binding var snapshot: Data
    let choose: (VaultRegistrationIntent) -> Void
    let create: () -> Void
    @State private var name = ""
    #if os(iOS)
    @FocusState private var nameFocused: Bool
    #endif
    @State private var failed = false

    var body: some View {
        GroupBox("Saved vault names") {
            VStack(alignment: .leading, spacing: 8) {
                Text("Names are visible before unlock. Choose the file each time. A name can’t verify its identity.")
                    .font(.footnote)
                if let catalog = try? VaultRegistrationCatalog.read(snapshot) {
                    if catalog.isFull {
                        Text("Forget a name before adding another.")
                    } else {
                        TextField("Display name", text: $name)
                            .textFieldStyle(.roundedBorder)
                            .accessibilityIdentifier("vaultDisplayName")
                            .autocorrectionDisabled()
                            #if os(iOS)
                            .focused($nameFocused)
                            .submitLabel(.done)
                            .onSubmit { nameFocused = false }
                            #endif
                        if !name.isEmpty && VaultRegistrationCatalog.normalized(name) == nil {
                            Text("Use up to 128 characters without paths or line breaks.").font(.footnote)
                        }
                        Button("Add existing vault…") {
                            guard let label = VaultRegistrationCatalog.normalized(name) else { return }
                            name = ""
                            choose(.register(label))
                        }
                        .disabled(VaultRegistrationCatalog.normalized(name) == nil)
                        Text("Only the name is saved after a read-only unlock.").font(.footnote)
                        Button("Create new vault…", action: create)
                    }
                    ForEach(catalog.entries) { entry in
                        VStack(alignment: .leading) {
                            let suffix = entry.id.uuidString.prefix(8)
                            Button("Choose file for \(entry.name) (\(suffix))…") { choose(.reopen(entry.id)) }
                                .accessibilityIdentifier("reopen-\(entry.id)")
                            Button("Forget name") { forget(entry.id) }
                                .accessibilityLabel("Forget \(entry.name) (\(suffix))")
                                .accessibilityHint("Removes only the saved name. The file stays where it is.")
                        }
                        Divider()
                    }
                    if failed { Text("Could not forget this name.") }
                } else {
                    Text("Saved names are unavailable. Choose a vault directly to open it once.")
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func forget(_ id: UUID) {
        guard var current = try? VaultRegistrationCatalog.read(snapshot), current.forget(id),
              let updated = try? current.encoded() else {
            failed = true
            return
        }
        snapshot = updated
        failed = false
    }
}

struct LockedVaultChooser: View {
    let file: VaultRegistrationSelection
    @Binding var password: String
    @Binding var snapshot: Data
    let unlock: () -> Void
    let cancel: () -> Void
    let choose: (VaultRegistrationIntent) -> Void
    let loadSample: (String) -> Void
    let available: Bool
    let publication: OrdinaryPublicationScope
    let lockGeneration: UUID
    @Binding var creationFolder: VaultCreationFolderSelection?
    let chooseFolder: () -> Void
    @State private var showingCreation = false

    var body: some View {
        if showingCreation {
            VaultCreationFlow(snapshot: $snapshot, folder: $creationFolder, available: available,
                              publication: publication, lockGeneration: lockGeneration, chooseFolder: chooseFolder) {
                showingCreation = false
            }
        } else {
            ordinaryChooser
        }
    }

    private var ordinaryChooser: some View {
        Group {
            if let source = file.source {
                if let name = file.loaded?.name(in: snapshot) {
                    Text(name).font(.headline)
                    Text("Check the selected file before unlocking.").font(.footnote)
                }
                Text(source.displayName).font(.headline)
                SecureField("Master password", text: $password)
                    .accessibilityIdentifier("masterPassword")
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { unlock() }
                Button("Unlock vault", action: unlock)
                if source.showsSampleHint { Text("Sample password: commonsafe-test").font(.footnote) }
            }
            if file.isNamed {
                Button("Cancel", action: cancel)
            } else {
                Button("Choose vault…") { choose(.once) }
                Button("Open sample vault") { loadSample("interop") }
                #if DEBUG
                if ProcessInfo.processInfo.arguments.contains("--duplicates-fixture") {
                    Button("Open duplicate fixture") { loadSample("duplicates") }
                }
                if ProcessInfo.processInfo.arguments.contains("--totp-fixture") {
                    Button("Open code fixture") { loadSample("totp") }
                }
                #endif
                VaultRegistrationChooser(snapshot: $snapshot, choose: choose) {
                    password = ""
                    showingCreation = true
                }
            }
        }
    }
}
