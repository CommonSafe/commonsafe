#if (os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR) || (DEBUG && COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY)
import SwiftUI

enum CreatedVaultConfirmation {
    case restore(CreatedHistory, Int)
    case remove(CreatedHistory, Int)
    case recycle(CreatedEntryTarget)
    #if os(macOS)
    case discardDraft(UInt64)
    #endif
}

@MainActor
struct CreatedVaultIdentityFields: View {
    @ObservedObject var model: CreatedVaultModel

    var body: some View {
        if let state = model.entryFields {
            HStack {
                Button(state.favorite == 0 ? "Add to favorites" : "Remove from favorites") {
                    model.toggleFavorite()
                }
                .accessibilityIdentifier("createdVaultFavorite")
                if state.email_state != 0 {
                    Button(model.revealedEmail == nil ? "Show email" : "Hide email") {
                        if model.revealedEmail == nil { model.revealEmail() } else { model.hideEmail() }
                    }
                    .accessibilityIdentifier("createdVaultEmailReveal")
                }
            }
            if let email = model.revealedEmail {
                LabeledContent("Email", value: email.isEmpty ? "Empty" : email)
                    .accessibilityIdentifier("createdVaultEmailValue")
            }
            HStack {
                SecureField(state.email_state == 0 ? "New email" : "Replacement email", text: $model.emailDraft)
                    .accessibilityIdentifier("createdVaultEmailInput")
                Button("Set email") { model.setEmail() }.disabled(model.emailDraft.isEmpty)
                if state.email_state != 0 {
                    Button("Remove email", role: .destructive) { model.removeEmail() }
                }
            }
        }
    }
}

@MainActor
struct CreatedVaultEntryFields: View {
    @ObservedObject var model: CreatedVaultModel
    let chooseAttachmentFile: (CreatedAttachments, Data?) -> Void
    let confirmRecovery: (CreatedVaultConfirmation) -> Void

    var body: some View {
        organizationFields
        arbitraryFields
        attachmentFields
        recoveryFields
        iconFields
    }

    @ViewBuilder private var organizationFields: some View {
        if let hierarchy = model.hierarchy {
            DisclosureGroup("Groups") {
                Picker("Group", selection: $model.groupSelection) {
                    ForEach(hierarchy.groups) { group in
                        Text(hierarchy.label(for: group.id)).tag(Optional(group.id))
                    }
                }.pickerStyle(.menu)
                TextField("Group name", text: $model.groupName)
                HStack {
                    Button("Create subgroup") { model.createGroup(hierarchy) }
                        .disabled(model.groupName.isEmpty || model.groupSelection == nil)
                    Button("Rename group") { model.renameGroup(hierarchy) }
                        .disabled(model.groupName.isEmpty ||
                                  hierarchy.groups.first(where: { $0.id == model.groupSelection })?.parent == nil)
                }
                if let entry = model.classification {
                    Picker("Move selected entry to", selection: $model.moveDestination) {
                        ForEach(hierarchy.groups) { group in
                            Text(hierarchy.label(for: group.id)).tag(Optional(group.id))
                        }
                    }.pickerStyle(.menu)
                    Button("Move entry") { model.moveEntry(hierarchy, entry: entry) }
                        .disabled(
                            model.moveDestination == nil || model.moveDestination == hierarchy.parents[entry.entry]
                        )
                }
            }
            if let entry = model.classification {
                DisclosureGroup("Tags and expiry") {
                    TextField("Direct tags, one per line", text: $model.tagsDraft, axis: .vertical)
                        .lineLimit(2...4)
                    LabeledContent("Inherited tags") {
                        Text(entry.inherited.isEmpty ? "None" : entry.inherited.map {
                            "\($0.text) (\(hierarchy.label(for: $0.source)))"
                        }.joined(separator: ", "))
                    }
                    LabeledContent("Current expiry") {
                        Text(entry.expiryState == COMMONSAFE_EXPIRY_ENABLED.rawValue
                             ? Date(timeIntervalSince1970: Double(entry.expirySeconds)).formatted(.iso8601)
                             : "Never")
                    }
                    Picker("Change expiry", selection: $model.expiryEdit) {
                        ForEach(CreatedExpiryEdit.allCases) { mode in Text(mode.rawValue).tag(mode) }
                    }.pickerStyle(.menu)
                    if model.expiryEdit == .set {
                        DatePicker(
                            "Expiry date and time", selection: $model.expiryDate,
                            displayedComponents: [.date, .hourAndMinute]
                        )
                        Stepper("Seconds: \(model.expirySecond)", value: $model.expirySecond, in: 0...59)
                    }
                    Button("Apply tags and expiry") { model.applyClassification(entry) }
                }
            }
        }
    }

    @ViewBuilder private var arbitraryFields: some View {
        if let fields = model.customFields {
            DisclosureGroup("Custom fields") {
                Picker("Field", selection: $model.customSelection) {
                    Text("Add field").tag(nil as Data?)
                    ForEach(fields.fields) { field in
                        Text(field.protected ? "\(field.name) (protected)" : field.name)
                            .tag(Optional(field.id))
                    }
                }.pickerStyle(.menu)
                if let name = model.customSelection {
                    Button(model.revealedCustomValue == nil ? "Show value" : "Hide value") {
                        if model.revealedCustomValue == nil {
                            model.revealCustomField(fields, name: name)
                        } else {
                            model.hideCustomField()
                        }
                    }
                    if let value = model.revealedCustomValue {
                        LabeledContent("Value", value: value.isEmpty ? "Empty" : value)
                    }
                    SecureField("Replacement value", text: $model.customValueDraft)
                    HStack {
                        Button(model.customValueDraft.isEmpty ? "Set empty value" : "Set value") {
                            model.applyCustomField(fields, selection: name)
                        }
                        Button("Remove field", role: .destructive) {
                            model.applyCustomField(fields, selection: name, remove: true)
                        }
                    }
                } else {
                    TextField("Field name", text: $model.customNameDraft)
                        .autocorrectionDisabled()
                    SecureField("Value (optional)", text: $model.customValueDraft)
                    Toggle("Protect value", isOn: $model.protectNewCustomField)
                    Button("Add field") { model.applyCustomField(fields, selection: nil) }
                        .disabled(model.customNameDraft.isEmpty)
                }
            }
        }
    }

    @ViewBuilder private var attachmentFields: some View {
        if let attachments = model.attachments {
            DisclosureGroup("Attachments") {
                Picker("Attachment", selection: $model.attachmentSelection) {
                    Text("Add attachment").tag(nil as Data?)
                    ForEach(attachments.items) { item in
                        Text("\(item.name) (\(item.size) bytes)").tag(Optional(item.id))
                    }
                }.pickerStyle(.menu)
                if let name = model.attachmentSelection {
                    Button("Check attachment") { _ = model.readSelectedAttachment(attachments, name: name) }
                    Button("Choose replacement file…") { chooseAttachmentFile(attachments, name) }
                    Button("Remove attachment", role: .destructive) { model.removeAttachment(attachments, name: name) }
                } else {
                    Button("Choose file to attach…") { chooseAttachmentFile(attachments, nil) }
                }
            }
        }
    }

    @ViewBuilder private var recoveryFields: some View {
        if let history = model.history {
            DisclosureGroup("Entry history") {
                Text("\(history.versions.count) of \(history.entryLimit) versions for this entry")
                Text("\(history.vaultCount) of \(history.vaultLimit) versions in this vault")
                if !history.captureAvailable {
                    Text("History limits currently prevent keeping another version.")
                }
                if !history.versions.isEmpty {
                    Picker("Version", selection: $model.historySelection) {
                        Text("Select a version").tag(nil as Int?)
                        ForEach(history.versions) { version in
                            if let date = version.modified {
                                Text(
                                    "Version \(version.id + 1) · \(date.formatted(date: .abbreviated, time: .standard))"
                                )
                                    .tag(Optional(version.id))
                            } else {
                                Text("Version \(version.id + 1) · No recorded date").tag(Optional(version.id))
                            }
                        }
                    }.pickerStyle(.menu)
                    if let position = model.historySelection {
                        Button("Restore version…") { confirmRecovery(.restore(history, position)) }
                        Button("Remove version…", role: .destructive) {
                            confirmRecovery(.remove(history, position))
                        }
                    }
                }
            }
        }
        if let bin = model.recycleBin {
            DisclosureGroup("Recycle Bin") {
                if bin.entries.isEmpty {
                    Text("No entries in the Recycle Bin.")
                } else {
                    Picker("Recycled entry", selection: $model.recycledSelection) {
                        Text("Select an entry").tag(nil as UUID?)
                        ForEach(bin.entries) { entry in
                            Text(entry.title.isEmpty ? "Untitled" : entry.title).tag(Optional(entry.id))
                        }
                    }.pickerStyle(.menu)
                    if let entry = bin.entries.first(where: { $0.id == model.recycledSelection }) {
                        if let group = model.originalRecycleGroup(entry) {
                            LabeledContent("Original group", value: group)
                            Button("Restore to original group") { model.restoreRecycledEntry(bin, id: entry.id) }
                        } else {
                            Text("The original group is unavailable.")
                        }
                    }
                }
            }
        }
    }

    @ViewBuilder private var iconFields: some View {
        if let icon = model.iconSelection {
            DisclosureGroup("Entry icon") {
                LabeledContent("Current icon", value: icon.current.label)
                Picker("Icon", selection: $model.iconDraft) {
                    Text("Choose an icon").tag(nil as CreatedIconChoice?)
                    Text("Default icon").tag(Optional(CreatedIconChoice.clear))
                    ForEach(0..<69) { index in
                        let choice = CreatedIconChoice.builtIn(UInt32(index))
                        Text(choice.label).tag(Optional(choice))
                    }
                    ForEach(icon.custom, id: \.self) { id in
                        let choice = CreatedIconChoice.custom(id)
                        Text(choice.label).tag(Optional(choice))
                    }
                }.pickerStyle(.menu)
                Button("Apply icon") { model.applyIcon(icon) }
                    .disabled(model.iconDraft == nil)
            }
        }
    }
}

@MainActor
struct CreatedVaultLibraryPicker: View {
    @ObservedObject var model: CreatedVaultModel

    var body: some View {
        SecureField("Vault password", text: $model.password)
            .accessibilityIdentifier("createdVaultPassword")
        if model.savedCode != nil {
            Button("Open latest copy read-only") { model.reopen() }
            Button("Resume editing verified copy") { model.resumeEditing() }
        }
        if !model.libraryRows.isEmpty {
            Picker("Saved vault", selection: $model.pickedVault) {
                ForEach(model.libraryRows) { row in
                    Text(row.label).tag(Optional(row.id))
                }
            }
            .pickerStyle(.menu)
            .accessibilityIdentifier("createdVaultPicker")
            Button("Open selected vault for editing") { model.openWorkspace() }
                .disabled(model.password.isEmpty || model.pickedVault == nil)
            #if os(macOS)
            Button("Open selected vault’s recoverable draft") { model.openWorkspace(recovery: true) }
                .disabled(model.password.isEmpty || model.pickedVault == nil)
            #endif
        }
        TextField("Vault name (visible before unlock)", text: $model.vaultLabel)
            .accessibilityIdentifier("createdVaultName")
        SecureField("Confirm password for a new vault", text: $model.confirmation)
            .accessibilityIdentifier("createdVaultConfirmation")
        Button("Create empty vault") { model.create() }.disabled(!model.canCreate)
    }
}

@MainActor
struct CreatedVaultConfirmationDialog: ViewModifier {
    let model: CreatedVaultModel
    @Binding var recoveryConfirmation: CreatedVaultConfirmation?

    func body(content: Content) -> some View {
        content
            .confirmationDialog("Confirm vault change", isPresented: Binding(
                get: { recoveryConfirmation != nil },
                set: { if !$0 { recoveryConfirmation = nil } }
            ), presenting: recoveryConfirmation) { action in
                switch action {
                case .restore(let history, let position):
                    Button("Restore version") { model.editHistory(history, position: position) }
                case .remove(let history, let position):
                    Button("Remove this version", role: .destructive) {
                        model.editHistory(history, position: position, remove: true)
                    }
                case .recycle(let target):
                    Button("Move to Recycle Bin", role: .destructive) { model.recycleSelectedEntry(target) }
                #if os(macOS)
                case .discardDraft(let session):
                    Button("Discard encrypted draft", role: .destructive) {
                        model.discardRecoverableDraft(session: session)
                    }
                #endif
                }
            } message: { action in
                switch action {
                case .restore: Text("Restore the selected version? The current entry will be kept in history.")
                case .remove: Text("Remove only the selected version from the next save?")
                case .recycle: Text("Move this entry to the Recycle Bin? You can restore it to its original group.")
                #if os(macOS)
                case .discardDraft:
                    Text("Permanently remove this draft? Your saved vault and its earlier copies will be kept.")
                #endif
                }
            }
    }
}
#endif
