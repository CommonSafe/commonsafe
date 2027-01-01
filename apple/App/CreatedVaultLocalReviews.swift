#if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
import SwiftUI

@MainActor
struct CreatedVaultPasswordGenerator: View {
    @ObservedObject var model: CreatedVaultModel

    var body: some View {
        if model.canRunCheckup, let target = model.entryTarget {
            GroupBox("Generate test password") {
                Stepper("Length: \(model.passwordPolicy.length)", value: $model.passwordPolicy.length, in: 16...128)
                Toggle("Uppercase", isOn: $model.passwordPolicy.uppercase)
                Toggle("Lowercase", isOn: $model.passwordPolicy.lowercase)
                Toggle("Digits", isOn: $model.passwordPolicy.digits)
                Toggle("Symbols", isOn: $model.passwordPolicy.symbols)
                if model.passwordPolicy.symbols || !model.passwordPolicy.permittedSymbols.isEmpty {
                    TextField("Allowed symbols (blank uses defaults)", text: $model.passwordPolicy.permittedSymbols)
                }
                Toggle("Omit 0, O, 1, l and I", isOn: $model.passwordPolicy.omitAmbiguous)
                Button("Generate and apply to unsaved edit") {
                    model.applyGeneratedPassword(target, policy: model.passwordPolicy)
                }
                .disabled(model.passwordPolicy.flags & 15 == 0 || !model.replacement.isEmpty)
            }
        }
    }
}

@MainActor
struct CreatedVaultLocalReviews: View {
    @ObservedObject var model: CreatedVaultModel

    var body: some View {
        if model.recoveryReview == nil && model.backupReview == nil {
            if !model.importingFixture {
                if model.mergeReview == nil { vaultCheckup }
                CreatedVaultMergePanel(model: model)
            }
            CreatedVaultImportPanel(model: model)
        }
        if model.backupReview == nil { vaultRecoveryEligibility }
        vaultPortableBackup
    }

    @ViewBuilder private var vaultPortableBackup: some View {
        if model.canRunCheckup, model.mergeReview == nil, !model.importingFixture, model.recoveryReview == nil {
            if let review = model.backupReview {
                GroupBox(review.restoring ? "Restore encrypted test backup" : "Encrypted test backup") {
                    Text(review.restoring
                        ? "Restore the verified saved generation as a separate KDBX for read-only opening."
                        : "Copy the current saved generation to portable-backup.kdbx in this private test workspace.")
                    Toggle(review.restoring ? "Confirm this separate restore" : "Confirm this encrypted backup",
                           isOn: $model.confirmBackup)
                    Button(review.restoring ? "Restore verified copy" : "Create verified backup") {
                        model.copyBackup(review)
                    }.disabled(!model.confirmBackup)
                    Button("Cancel review") { model.cancelBackupReview() }
                }
            } else {
                Button("Review encrypted backup") { model.beginBackupReview() }
                Button("Review backup for restore") { model.beginBackupReview(restoring: true) }
            }
        }
    }

    @ViewBuilder private var vaultRecoveryEligibility: some View {
        if model.canRunCheckup, model.mergeReview == nil, !model.importingFixture {
            if let review = model.recoveryReview {
                GroupBox("Encrypted draft eligibility") {
                    LabeledContent("Saved vault entries", value: String(review.summary.current_count))
                    LabeledContent("Draft entries", value: String(review.summary.draft_count))
                    if model.recoveryReadyToCommit {
                        Toggle(
                            "Confirm saving this test draft as a new generation", isOn: $model.confirmRecoveryAdoption
                        )
                        Button("Save draft as a new test generation") { model.adoptRecoveryDraft(review) }
                            .disabled(!model.confirmRecoveryAdoption)
                    } else {
                        Toggle("Confirm this exact draft for eligibility review", isOn: $model.confirmRecoveryReview)
                        Button("Verify draft eligibility") {
                            model.checkRecoveryEligibility(review, prepareAdoption: true)
                        }
                            .disabled(!model.confirmRecoveryReview)
                    }
                    Button("Cancel draft review") { model.cancelRecoveryReview() }
                }
                .task(id: review.id) {
                    while !Task.isCancelled {
                        do { try await Task.sleep(for: .seconds(3)) } catch { return }
                        guard !Task.isCancelled, model.validateRecoveryReview(review) else { return }
                    }
                }
            } else {
                Button("Review encrypted draft eligibility") { model.beginRecoveryReview() }
            }
        }
    }

    @ViewBuilder private var vaultCheckup: some View {
        if model.canRunCheckup {
            Button("Run Vault Checkup") { model.runCheckup() }
            if let checkup = model.checkup {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Vault Checkup")
                        .font(.title2.bold())
                        .accessibilityAddTraits(.isHeader)
                    if checkup.findings.isEmpty { Text("No findings in the local checks.") }
                    ForEach(Array(checkup.duplicateGroups.enumerated()), id: \.offset) { _, ids in
                        CheckupCategoryHeading(title: "Possible duplicate", count: ids.count)
                        if (2...8).contains(ids.count), model.mergeReview == nil {
                            Button("Select this group for comparison") { model.useCheckupCandidates(ids) }
                        }
                        ForEach(ids, id: \.self) { id in
                            if let entry = model.entries.first(where: { $0.id == id }) {
                                Button { model.chooseCheckupEntry(id) } label: {
                                    CheckupEntryLabel(title: entry.displayTitle)
                                }
                            }
                        }
                    }
                    ForEach(CheckupKind.allCases.filter { $0 != .duplicate }, id: \.self) { kind in
                        let rows = checkup.findings.filter { $0.kind == kind }
                        if !rows.isEmpty {
                            CheckupCategoryHeading(title: kind.title, count: rows.count)
                            ForEach(rows, id: \.entry) { item in
                                if let entry = model.entries.first(where: { $0.id == item.entry }) {
                                    Button { model.chooseCheckupEntry(item.entry) } label: {
                                        CheckupEntryLabel(title: entry.displayTitle)
                                    }
                                    if !item.reasons.isEmpty { Text(item.reasons.joined(separator: " · ")) }
                                }
                            }
                        }
                    }
                    Text("Local observations only. Upcoming expiry covers the next 30 days at the time of the check.")
                        .font(.caption)
                }
                .task(id: checkup.id) {
                    while !Task.isCancelled {
                        do { try await Task.sleep(for: .seconds(3)) } catch { return }
                        guard !Task.isCancelled, model.checkup?.id == checkup.id,
                              model.validateCheckup() else { return }
                    }
                }
            }
        }
    }
}
#endif
