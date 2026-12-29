private extension CreatedVaultModel {
    func seedProtectedEmailForTest(_ id: UUID, value: String) -> Int32 {
        guard let vault else { return 1 }
        return withUnsafeBytes(of: id.uuid) { entryID in
            CreatedVault.withBytes("Email") { name, nameLength in
                CreatedVault.withBytes(value) { bytes, length in
                    var edit = CommonsafeCustomEdit(operation: 1, protected_value: 1,
                                                    name: name, name_len: nameLength,
                                                    argument: bytes, argument_len: length)
                    return commonsafe_created_vault_custom_apply(vault.editor,
                        entryID.bindMemory(to: UInt8.self).baseAddress, &edit, 1)
                }
            }
        }
    }
}

extension SyntheticSyncHeadless {
    @MainActor
    static func checkCreatedEmailAndFavorite() throws {
        let model = CreatedVaultModel(temporaryFixtures: true)
        let password = "Synthetic email and favorite password"
        model.password = password
        model.confirmation = password
        model.create()
        for title in ["Email target", "Other entry"] {
            model.title = title
            model.add()
        }
        let entry = model.entries[0]
        model.choose(entry)
        precondition(model.entryFields?.email_state == 0)
        precondition(model.seedProtectedEmailForTest(entry.id, value: "first@example.invalid") == 0)
        model.emailDraft = "stale@example.invalid"
        model.setEmail()
        precondition(model.emailDraft.isEmpty && model.entryFields?.email_state == 2)
        precondition(model.revealedEmail == nil)
        model.revealEmail()
        precondition(model.revealedEmail == "first@example.invalid")
        precondition(model.save())
        let prior = model.latest!
        let original = try Data(contentsOf: prior)

        try checkProtectedEmailEdits(model, entry: entry, prior: prior, original: original)
        model.password = password
        model.reopen()
        precondition(model.session != nil && !model.canEdit)
        model.choose(model.entries[0])
        model.revealEmail()
        precondition(model.entryFields == nil && model.revealedEmail == nil)
        model.lock()
        model.password = password
        model.resumeEditing()
        precondition(model.canEdit && model.revealedEmail == nil)
        model.choose(model.entries[0])
        precondition(model.entryFields?.favorite == 1 && model.entryFields?.email_state == 2)
        model.revealEmail()
        precondition(model.revealedEmail == "second@example.invalid")
        model.removeEmail()
        precondition(model.entryFields?.email_state == 0 && model.revealedEmail == nil)
        model.toggleFavorite()
        precondition(model.entryFields?.favorite == 0)
        precondition(model.save())
        model.lock()
        model.password = password
        model.resumeEditing()
        model.choose(model.entries[0])
        precondition(model.entryFields?.email_state == 0 && model.entryFields?.favorite == 0)
        model.lock()
        print("PASS native favorite and protected email, stale edits, clearing, reopen and encrypted backup")
    }

    @MainActor
    private static func checkProtectedEmailEdits(
        _ model: CreatedVaultModel, entry: EntrySummary, prior: URL, original: Data
    ) throws {
        model.toggleFavorite()
        precondition(model.entryFields?.favorite == 1 && model.revealedEmail == nil)
        model.emailDraft = "second@example.invalid"
        model.setEmail()
        precondition(model.entryFields?.email_state == 2)
        model.revealEmail()
        precondition(model.revealedEmail == "second@example.invalid")
        model.emailDraft = "unapplied@example.invalid"
        model.choose(model.entries[1])
        precondition(model.revealedEmail == nil && model.emailDraft.isEmpty)
        precondition(model.entryFields?.favorite == 0 && model.entryFields?.email_state == 0)

        precondition(model.save())
        let retained = try Data(contentsOf: prior)
        precondition(retained == original)
        model.choose(entry)
        model.revealEmail()
        model.emailDraft = "discard@example.invalid"
        model.lock()
        precondition(model.entryFields == nil && model.revealedEmail == nil && model.emailDraft.isEmpty)
    }
}
