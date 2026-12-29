#if (os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR) || (DEBUG && COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY)
#if os(macOS)
import AppKit
#else
import UIKit
#endif
import SwiftUI
import UniformTypeIdentifiers

struct CreatedVaultView: View {
    @Environment(\.scenePhase) private var phase
    #if os(iOS)
    @Environment(\.isSceneCaptured) private var isSceneCaptured
    #endif
    @StateObject private var model = CreatedVaultView.makeModel()

    private static func makeModel() -> CreatedVaultModel {
        #if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
        if ProcessInfo.processInfo.arguments.contains("--private-checkup-fixture") {
            let library = CreatedVaultLibrary(test: nil)
            return CreatedVaultModel(library: library, temporaryFixtures: library == nil)
        }
        #endif
        return CreatedVaultModel()
    }
    @State private var idleDeadline: ContinuousClock.Instant?
    #if os(iOS)
    @State private var choosingField = false
    #endif
    @State private var recoveryConfirmation: CreatedVaultConfirmation?
    @State private var choosingAttachmentFile = false
    @State private var attachmentPicker: UUID?
    let backLabel: String
    let done: () -> Void

    private var visible: Bool {
        #if os(iOS)
        phase == .active && !isSceneCaptured
        #else
        phase == .active
        #endif
    }

    private func chooseAttachmentFile(_ attachments: CreatedAttachments, selection: Data?) {
        guard attachmentPicker == nil,
              let request = model.beginAttachmentImport(attachments, selection: selection) else { return }
        attachmentPicker = request
        choosingAttachmentFile = true
    }

    private func finishAttachmentPicker(_ request: UUID?, result: Result<[URL], any Error>?) {
        guard let request, request == attachmentPicker else { return }
        attachmentPicker = nil
        if visible, let urls = try? result?.get(), urls.count == 1, let url = urls.first {
            Task { await model.completeAttachmentImport(request, url: url) }
        } else {
            model.cancelAttachmentImport(request)
        }
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Test vault library").font(.largeTitle)
            Text("Use test values only. Encrypted copies stay in the private prototype library.")
                .foregroundStyle(.secondary)
            if model.session == nil {
                CreatedVaultLibraryPicker(model: model)
            } else {
                ScrollView {
                    VStack(alignment: .leading) {
                        ForEach(model.entries) { entry in
                            HStack {
                                Button(entry.displayTitle) { model.choose(entry) }
                                #if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
                                if model.canRunCheckup, model.mergeReview == nil, !model.importingFixture,
                                   model.recoveryReview == nil {
                                    Button(
                                        model.mergeCandidates.contains(entry.id)
                                            ? "Remove from comparison" : "Select for comparison"
                                    ) {
                                        model.toggleMergeCandidate(entry.id)
                                    }
                                }
                                #endif
                            }
                        }
                    }.frame(maxWidth: .infinity, alignment: .leading)
                }.frame(maxHeight: 110)
                if model.showEntryEditor, let selected = model.selected,
                   let details = model.session?.details(for: selected.id) {
                    LabeledContent("Username", value: details.username)
                    LabeledContent("URL", value: details.url)
                    CreatedVaultIdentityFields(model: model)
                    if let code = model.oneTimeCode, let handle = model.session?.handle {
                        LabeledContent("Two-factor code") {
                            Text(code.value).monospacedDigit()
                                .accessibilityIdentifier("createdVaultCode")
                        }
                        .task(id: code) {
                            do { try await code.waitUntilExpired() } catch { return }
                            guard !Task.isCancelled else { return }
                            model.expireCode(code, sessionHandle: handle, entryID: selected.id)
                        }
                        Button("Hide two-factor code") { model.hideCode() }
                    } else {
                        Button("Show two-factor code") { model.showCode() }
                    }
                    if let notes = model.notes(for: selected), !notes.isEmpty {
                        LabeledContent("Notes") {
                            Text(notes).accessibilityIdentifier("createdVaultNotesValue")
                        }
                    }
                }
                if model.canEdit, model.showEntryEditor {
                    CreatedVaultEntryFields(
                        model: model,
                        chooseAttachmentFile: { chooseAttachmentFile($0, selection: $1) },
                        confirmRecovery: { recoveryConfirmation = $0 }
                    )
                    TextField("New entry title", text: $model.title)
                        .accessibilityIdentifier("createdVaultNewTitle")
                    Button("Add entry") { model.add() }.disabled(model.title.isEmpty)
                    if let selected = model.selected {
                        #if os(iOS)
                        Button("Field: \(model.field.label)") { choosingField.toggle() }
                            .accessibilityIdentifier("createdVaultField")
                            .accessibilityValue(model.field.label)
                        if choosingField {
                            ForEach(EditField.allCases) { field in
                                Button(field.label) {
                                    model.field = field
                                    choosingField = false
                                }
                                .accessibilityIdentifier("createdVaultField-\(field.rawValue)")
                            }
                        }
                        #else
                        Picker("Field in \(selected.displayTitle)", selection: $model.field) {
                            ForEach(EditField.allCases) { Text($0.label).tag($0) }
                        }
                        .pickerStyle(.menu)
                        .accessibilityIdentifier("createdVaultField")
                        #endif
                        if model.field == .password {
                            SecureField("New value", text: $model.replacement)
                            #if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
                            CreatedVaultPasswordGenerator(model: model)
                            #endif
                        } else if model.field == .totp {
                            SecureField("Setup URI", text: $model.replacement)
                                .accessibilityIdentifier("createdVaultOTPInput")
                            Button("Remove two-factor setup", role: .destructive) { model.removeTotp() }
                        } else if model.field == .notes {
                            TextField("New notes", text: $model.replacement, axis: .vertical)
                                .accessibilityIdentifier("createdVaultNotesInput")
                                .lineLimit(2...5)
                        } else {
                            TextField("New value", text: $model.replacement)
                        }
                        Button("Apply edit") { model.apply() }
                        if let target = model.entryTarget {
                            Button("Move to Recycle Bin…", role: .destructive) {
                                recoveryConfirmation = .recycle(target)
                            }
                        }
                    }
                    Button("Save encrypted copy") { model.save() }
                    #if os(macOS)
                    if model.savedCode != nil {
                        Button("Save separate recoverable draft") { model.saveRecoverableDraft() }
                    }
                    #endif
                }
                #if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
                CreatedVaultLocalReviews(model: model)
                #endif
                #if os(macOS)
                if model.viewingRecovery, let session = model.session {
                    Button("Discard this encrypted draft…", role: .destructive) {
                        recoveryConfirmation = .discardDraft(session.handle)
                    }
                }
                #endif
                Button(model.canEdit ? "Lock and discard unsaved edits" : "Lock") { lock() }
            }
            if !model.status.isEmpty { Text(model.status) }
            #if os(macOS)
            if let latest = model.latest {
                Button("Show latest encrypted copy") { NSWorkspace.shared.activateFileViewerSelecting([latest]) }
            }
            #endif
            Button(backLabel) {
                if model.closeIfSaved() { done() }
            }
        }
        .modifier(CreatedVaultConfirmationDialog(model: model, recoveryConfirmation: $recoveryConfirmation))
        .padding(24)
    }

    var body: some View {
        Group {
            #if os(iOS)
            ScrollView { content }
                .scrollDismissesKeyboard(.interactively)
            #else
            content.frame(minWidth: 540, minHeight: 435)
            #endif
        }
        .fileImporter(isPresented: $choosingAttachmentFile, allowedContentTypes: [.data],
                      allowsMultipleSelection: false,
                      onCompletion: { [request = attachmentPicker] in finishAttachmentPicker(request, result: $0) },
                      onCancellation: { [request = attachmentPicker] in finishAttachmentPicker(request, result: nil) })
        .privacySensitive()
        .opacity(visible ? 1 : 0)
        .accessibilityHidden(!visible)
        .allowsHitTesting(visible)
        #if os(iOS)
        .onChange(of: model.selected?.id) { _, _ in choosingField = false }
        #endif
        .onChange(of: visible) { _, allowed in
            if !allowed { lock() }
        }
        .onReceive(NotificationCenter.default.publisher(for: vaultLockAllNotification)) { _ in
            lock()
        }
        #if os(macOS)
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.willResignActiveNotification)) { _ in
            lock()
        }
        .onReceive(vaultMacSessionLockEvents()) { _ in lock() }
        .background { VaultMacActivity(onActivity: recordActivity) }
        #else
        .background { VaultPrivacyCover(onLock: lock, onActivity: recordActivity) }
        #endif
        .onChange(of: model.session?.handle) { _, handle in
            if handle == nil { idleDeadline = nil } else { recordActivity() }
        }
        .task(id: idleDeadline) { [deadline = idleDeadline] in
            guard let deadline else { return }
            do { try await ContinuousClock().sleep(until: deadline) } catch { return }
            if idleDeadline == deadline { lock() }
        }
        .onDisappear { lock() }
    }

    private func lock() {
        recoveryConfirmation = nil
        #if os(iOS)
        choosingField = false
        #endif
        idleDeadline = nil
        model.lock()
    }

    private func recordActivity() {
        guard model.session != nil else { return }
        let now = ContinuousClock.now
        if let idleDeadline, idleDeadline <= now {
            lock()
        } else {
            idleDeadline = now + .seconds(120)
        }
    }
}
#endif
