#if (os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR) || (DEBUG && COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY)
#if os(macOS)
import AppKit
#else
import UIKit
#endif
import SwiftUI
import UniformTypeIdentifiers

#if COMMONSAFE_SYNTHETIC_EDITOR

struct SyntheticEditorView: View {
    @Environment(\.scenePhase) private var phase
    @StateObject private var model = SyntheticEditorModel()

    var body: some View {
        Group {
            if model.showCreatedVault {
                CreatedVaultView(backLabel: "Back to fixture editor") { model.showCreatedVault = false }
            } else {
                fixtureEditor
            }
        }
    }

    private var fixtureEditor: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Synthetic vault editor").font(.largeTitle)
            Text("Test only. Use synthetic values. Each copy stays in a private temporary folder.")
                .foregroundStyle(.secondary)
            if let session = model.session {
                unlocked(session)
            } else {
                locked
            }
            if !model.status.isEmpty {
                Text(model.status).foregroundStyle(model.error ? Color.red : Color.secondary)
            }
            if let workspace = model.workspace {
                HStack {
                    artifactButton("Show working copy", workspace.artifact(0))
                    artifactButton("Show recovery copy", workspace.artifact(1))
                    artifactButton("Show pending copy", workspace.artifact(2))
                }
                HStack {
                    artifactButton("Show comparison copy", model.comparisonCopy?.artifact(0))
                    artifactButton("Show recovered copy", model.recovered?.artifact(0))
                }
            }
        }
        .padding(24)
        .frame(minWidth: 540, minHeight: 435)
        .privacySensitive()
        .onChange(of: phase) { _, next in
            if next != .active { model.lockOnDeactivate() }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.willResignActiveNotification)) { _ in
            model.lockOnDeactivate()
        }
        .onDisappear { model.lock() }
    }

    private var locked: some View {
        VStack(alignment: .leading, spacing: 10) {
            if model.workspace != nil && !model.conflict {
                SecureField("Sample master password", text: $model.password)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityIdentifier("syntheticMaster")
                    .onSubmit { model.unlock() }
                Text("Sample master password is commonsafe-test.").font(.footnote)
                Button(model.saved ? "Reopen saved copy read-only" : "Unlock copy") { model.unlock() }
                if model.canCompare {
                    Button("Open comparison copy read-only") { model.open(model.comparisonCopy) }
                }
                if model.recovered != nil {
                    Button("Open recovered copy read-only") { model.open(model.recovered) }
                }
            }
            if model.saved && !model.reviewReady {
                if model.canCompare {
                    Button("Compare saved copies") { model.compareSavedCopies() }
                } else if model.comparisonCopy == nil {
                    Button("Set aside for comparison") { model.keepForComparison() }
                }
            }
            if model.reviewReady {
                if model.comparisonRows.isEmpty {
                    Text("No entry differences to show.")
                }
                ForEach(model.comparisonRows) { row in
                    LabeledContent(row.title, value: row.kind.label)
                }
                Button("Recover current copy") { model.recover(preferComparisonCopy: false) }
                Button("Recover comparison copy") { model.recover(preferComparisonCopy: true) }
                if model.canMergeDisjointCopies {
                    Button("Merge disjoint entry edits") { model.mergeDisjointCopies() }
                }
            }
            Button(model.workspace == nil ? "Create disposable copy" : "Create another disposable copy") {
                model.create()
            }
            Button("Create two-entry fixture") { model.create(useDuplicates: true) }
            Button("Open new-vault prototype") {
                model.lock()
                model.showCreatedVault = true
            }

        }
    }

    private func unlocked(_ session: VaultSession) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(model.saved ? "Saved copy · Read-only" : "Disposable copy · Editable").font(.headline)
            ScrollView {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(model.groups.keys.sorted(), id: \.self) { group in
                        Text(group).font(.headline)
                        ForEach(model.groups[group, default: []]) { entry in
                            Button(entry.displayTitle) { model.select(entry) }
                                .disabled(model.draft != nil)
                                .accessibilityIdentifier("entry-\(entry.id.uuidString)")
                        }
                    }
                }.frame(maxWidth: .infinity, alignment: .leading)
            }.frame(minHeight: 75, maxHeight: 160)
            if let entry = model.selection, let details = session.details(for: entry.id) {
                Text(entry.displayTitle).font(.title2)
                LabeledContent("Username", value: details.username)
                LabeledContent("URL", value: details.url)
                if model.saved {
                    if let revealed = model.revealed { LabeledContent("Password", value: revealed) }
                    Button(model.revealed == nil ? "Reveal password" : "Conceal password") {
                        model.revealed = model.revealed == nil ? session.password(for: entry.id) : nil
                    }
                } else {
                    editControls(session, entry)
                }
            }
            HStack {
                Button(model.saved || (!model.applied && model.draft == nil) ? "Lock" : "Discard changes and lock") {
                    let discarded = model.applied || model.draft != nil
                    model.lock()
                    model.message(discarded ? "Unsaved changes discarded. Vault locked." : "Vault locked.")
                }
                if !model.saved {
                    Button("Save and lock") { model.save() }
                        .disabled(!model.applied || model.draft != nil)
                }
            }
        }
    }

    private func editControls(_ session: VaultSession, _ entry: EntrySummary) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Picker("Field to change", selection: $model.field) {
                ForEach(EditField.allCases.filter { $0 != .notes && $0 != .totp }) { Text($0.label).tag($0) }
            }
            .disabled(model.draft != nil)
            let value = Binding(get: { model.draft ?? "" }, set: { model.draft = $0 })
            if model.field == .password {
                SecureField("Replacement password", text: value)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityIdentifier("replacementPassword")
                HStack {
                    Button("Generate password") { model.generate(session) }
                    Button("Use empty password") { model.draft = "" }
                }
            } else {
                TextField("Replacement \(model.field.label)", text: value)
                    .textFieldStyle(.roundedBorder)
            }
            HStack {
                Button("Apply edit") { model.apply(session, to: entry) }.disabled(model.draft == nil)
                Button("Discard draft") { model.draft = nil }.disabled(model.draft == nil)
                Button("Delete synthetic entry", role: .destructive) { model.confirmDeletion = true }
                    .disabled(model.draft != nil)
            }
        }
        .confirmationDialog("Delete this entry from the disposable copy?", isPresented: $model.confirmDeletion) {
            Button("Delete entry", role: .destructive) { model.delete(session, entry) }
        }
    }

    private func artifactButton(_ title: String, _ url: URL?) -> some View {
        Group {
            if let url {
                Button(title) { NSWorkspace.shared.activateFileViewerSelecting([url]) }
                    .help(url.path)
            }
        }
    }
}

#endif
#endif
