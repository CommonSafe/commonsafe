extension SyntheticSyncHeadless {
    @MainActor
    static func checkCreatedCustomFields() throws {
        let model = CreatedVaultModel(temporaryFixtures: true)
        let password = "Synthetic custom field password"
        model.password = password
        model.confirmation = password
        model.create()
        for title in ["Custom field target", "Other entry"] {
            model.title = title
            model.add()
        }

        let target = model.entries[0]
        model.choose(target)
        let name = "Cafe\u{301} 東京"
        let key = Data(name.utf8)
        let emptyKey = Data("Alt reference".utf8)
        let listed = checkCustomFieldCreation(model, name: name, key: key, emptyKey: emptyKey)

        precondition(model.save())
        let originalURL = model.latest!
        let original = try Data(contentsOf: originalURL)
        let previousEntry = checkStaleCustomEdits(
            model, key: key, listed: listed, password: password
        )

        checkCustomFieldRemoval(
            model, previousEntry: previousEntry, key: key, emptyKey: emptyKey, password: password
        )
        let retained = try Data(contentsOf: originalURL)
        precondition(retained == original)
        print(
            "PASS native arbitrary custom fields, exact names, protection, selected reveal, " +
            "encrypted reopen and backup"
        )
    }

    @MainActor
    private static func checkCustomFieldCreation(
        _ model: CreatedVaultModel, name: String, key: Data, emptyKey: Data
    ) -> CreatedCustomFields {
        let initial = model.customFields!
        precondition(initial.fields.isEmpty && model.revealedCustomValue == nil)
        for reserved in ["eMaIl", "OTP", "TOTP Seed", "TimeOtp-Secret", "Title",
                         "KPEX_PASSKEY_PRIVATE_KEY", "kpex_passkey_unknown"] {
            model.customNameDraft = reserved
            precondition(!model.applyCustomField(initial, selection: nil))
            precondition(model.customFields == initial)
        }
        model.customNameDraft = name
        model.customValueDraft = "保護 value"
        precondition(model.applyCustomField(initial, selection: nil))
        model.customNameDraft = "Alt reference"
        model.protectNewCustomField = false
        precondition(model.applyCustomField(model.customFields!, selection: nil))
        let listed = model.customFields!
        precondition(listed.fields.map(Optional.some) == [
            CreatedCustomField(id: emptyKey, protected: false),
            CreatedCustomField(id: key, protected: true)
        ])
        precondition(model.revealedCustomValue == nil)
        let lookalike = Data(name.precomposedStringWithCanonicalMapping.utf8)
        precondition(lookalike != key)
        model.customSelection = lookalike
        precondition(!model.revealCustomField(listed, name: lookalike))

        model.customSelection = emptyKey
        precondition(model.revealCustomField(listed, name: emptyKey))
        precondition(model.revealedCustomValue == "")
        model.customSelection = key
        precondition(model.revealedCustomValue == nil)
        precondition(model.revealCustomField(listed, name: key))
        precondition(model.revealedCustomValue == "保護 value")
        model.hideCustomField()
        precondition(model.revealedCustomValue == nil)
        model.customValueDraft = "保護 value"
        precondition(model.applyCustomField(listed, selection: key))
        precondition(model.customFields == listed)
        return listed
    }

    @MainActor
    private static func checkStaleCustomEdits(
        _ model: CreatedVaultModel, key: Data, listed: CreatedCustomFields, password: String
    ) -> CreatedCustomFields {
        let stale = model.customFields!
        model.toggleFavorite()
        precondition(model.entryFields?.favorite == 1)
        model.customValueDraft = "Stale edit"
        precondition(!model.applyCustomField(stale, selection: key))
        precondition(model.customValueDraft.isEmpty)
        model.emailDraft = "separate@example.invalid"
        model.setEmail()
        precondition(model.entryFields?.email_state == 1)
        precondition(model.customFields?.fields == listed.fields)

        model.customValueDraft = "Updated synthetic value"
        precondition(model.applyCustomField(model.customFields!, selection: key))
        precondition(model.customFields?.fields == listed.fields)
        let previousEntry = model.customFields!
        precondition(model.revealCustomField(previousEntry, name: key))
        model.customValueDraft = "Discard this"
        model.choose(model.entries[1])
        precondition(model.revealedCustomValue == nil && model.customValueDraft.isEmpty)
        precondition(model.customSelection == nil && model.customFields?.fields.isEmpty == true)
        precondition(!model.revealCustomField(previousEntry, name: key))

        precondition(model.save())
        model.lock()
        precondition(model.customFields == nil && model.revealedCustomValue == nil)
        precondition(!model.applyCustomField(previousEntry, selection: key, remove: true))
        model.password = password
        model.reopen()
        precondition(model.session != nil && !model.canEdit)
        model.choose(model.entries[0])
        precondition(model.customFields == nil && !model.revealCustomField(previousEntry, name: key))
        model.lock()
        return previousEntry
    }

    @MainActor
    private static func checkCustomFieldRemoval(
        _ model: CreatedVaultModel, previousEntry: CreatedCustomFields, key: Data, emptyKey: Data, password: String
    ) {
        model.password = password
        model.resumeEditing()
        precondition(model.canEdit && model.revealedCustomValue == nil)
        model.choose(model.entries[0])
        precondition(model.entryFields?.favorite == 1 && model.entryFields?.email_state == 1)
        model.customSelection = key
        precondition(!model.revealCustomField(previousEntry, name: key))
        precondition(model.revealCustomField(model.customFields!, name: key))
        precondition(model.revealedCustomValue == "Updated synthetic value")
        precondition(model.applyCustomField(model.customFields!, selection: key, remove: true))
        precondition(model.revealedCustomValue == nil && model.customSelection == nil)
        precondition(model.save())
        model.lock()
        model.password = password
        model.resumeEditing()
        model.choose(model.entries[0])
        precondition(
            model.customFields?.fields.map(Optional.some) == [CreatedCustomField(id: emptyKey, protected: false)]
        )
        model.customSelection = emptyKey
        precondition(model.revealCustomField(model.customFields!, name: emptyKey))
        precondition(model.revealedCustomValue == "")
        model.lock()
        precondition(model.revealedCustomValue == nil && model.customFields == nil)
    }
}
private extension CreatedVaultModel {
    func attachmentHistoryForTest() -> CommonsafeHistoryUsage {
        var usage = CommonsafeHistoryUsage()
        let result = withUnsafeMutablePointer(to: &usage) { output in
            withUnsafeBytes(of: selected!.id.uuid) { id in
                commonsafe_created_vault_history_inventory(vault!.editor, id.bindMemory(to: UInt8.self).baseAddress,
                    output, { context, usage in
                    context!.assumingMemoryBound(to: CommonsafeHistoryUsage.self).pointee = usage!.pointee
                }, nil)
            }
        }
        precondition(result == 0)
        return usage
    }

    func restoreAttachmentHistoryForTest(position: Int) {
        let usage = attachmentHistoryForTest()
        var selection = CommonsafeHistorySelection(entry_id: usage.entry_id, session: session!.handle,
            revision: usage.revision, position: position, count: usage.entry_versions)
        precondition(commonsafe_created_vault_history_restore_selected(vault!.editor, &selection) == 0)
        refresh()
    }
}

extension SyntheticSyncHeadless {
    @MainActor
    static func checkCreatedAttachments() async throws {
        await checkAttachmentRequestOwnership()
        let fixtureDirectory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: fixtureDirectory, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: fixtureDirectory) }
        let original = Data([0x00, 0xff, 0x4a])
        let revised = Data([0xff, 0x00, 0x03, 0x04])
        let mainFile = fixtureDirectory.appendingPathComponent("素材.bin")
        let replacement = fixtureDirectory.appendingPathComponent("replacement.bin")
        let retainedFile = fixtureDirectory.appendingPathComponent("Another.bin")
        try original.write(to: mainFile)
        try revised.write(to: replacement)
        try original.write(to: retainedFile)
        let rejected = try makeRejectedAttachmentFiles(in: fixtureDirectory, original: original, mainFile: mainFile)
        let mainKey = Data(mainFile.lastPathComponent.utf8)
        let retainedKey = Data(retainedFile.lastPathComponent.utf8)

        let model = CreatedVaultModel(temporaryFixtures: true)
        let password = "Synthetic attachment password"
        model.password = password
        model.confirmation = password
        model.create()
        for title in ["Attachment target", "Other entry"] { model.title = title; model.add() }
        model.choose(model.entries[0])
        let initial = await checkAttachmentIntake(
            model, mainFile: mainFile, retainedFile: retainedFile, original: original,
            rejected: rejected
        )

        let previousURL = model.latest!
        let previousBytes = try Data(contentsOf: previousURL)

        let preReplacement = await checkAttachmentReplacement(
            model,
            files: AttachmentReplacement(originalFile: mainFile, revisedFile: replacement,
                                         original: original, revised: revised),
            retainedKey: retainedKey, initial: initial
        )

        await checkAttachmentLock(
            model, mainFile: mainFile, original: original, initial: initial, password: password
        )

        checkAttachmentHistoryReopen(
            model, initial: initial, preReplacement: preReplacement, password: password,
            files: AttachmentHistoryFixture(original: original, mainKey: mainKey, retainedKey: retainedKey)
        )
        let retained = try Data(contentsOf: previousURL)
        precondition(retained == previousBytes)
        print(
            "PASS native selected attachments, bounded file import, stale refusal, encrypted " +
            "reopen, shared history and backup"
        )
    }

    private static func makeRejectedAttachmentFiles(
        in fixtureDirectory: URL, original: Data, mainFile: URL
    ) throws -> [URL] {
        let large = fixtureDirectory.appendingPathComponent("oversized.bin")
        let invalid = fixtureDirectory.appendingPathComponent("invalid:name.bin")
        let link = fixtureDirectory.appendingPathComponent("link.bin")
        try original.write(to: invalid)
        try Data(count: 128 * 1024 + 1).write(to: large)
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: mainFile)
        return [large, invalid, link, fixtureDirectory]
    }

    private struct AttachmentHistoryFixture {
        let original: Data
        let mainKey: Data
        let retainedKey: Data
    }

    @MainActor
    private static func checkAttachmentHistoryReopen(
        _ model: CreatedVaultModel, initial: CreatedAttachments, preReplacement: Int, password: String,
        files: AttachmentHistoryFixture
    ) {
        let (original, mainKey, retainedKey) = (files.original, files.mainKey, files.retainedKey)
        model.password = password
        model.resumeEditing()
        model.choose(model.entries[0])
        precondition(model.attachments?.items.map(\.id) == [retainedKey])
        model.attachmentSelection = retainedKey
        precondition(model.readSelectedAttachment(model.attachments!, name: retainedKey) == original)
        // Removal inserts its recovery version first, shifting the pre-replacement version to position one.
        precondition(model.attachmentHistoryForTest().entry_versions == preReplacement + 2)
        model.restoreAttachmentHistoryForTest(position: 1)
        precondition(model.attachments?.items == initial.items)
        model.attachmentSelection = mainKey
        precondition(model.readSelectedAttachment(model.attachments!, name: mainKey) == original)
        model.attachmentSelection = retainedKey
        precondition(model.readSelectedAttachment(model.attachments!, name: retainedKey) == original)
        model.lock()
    }
    private struct AttachmentReplacement {
        let originalFile: URL
        let revisedFile: URL
        let original: Data
        let revised: Data
    }

    @MainActor
    private static func checkAttachmentIntake(
        _ model: CreatedVaultModel, mainFile: URL, retainedFile: URL, original: Data, rejected: [URL]
    ) async -> CreatedAttachments {
        let mainKey = Data(mainFile.lastPathComponent.utf8)
        let retainedKey = Data(retainedFile.lastPathComponent.utf8)
        let empty = model.attachments!
        precondition(empty.items.isEmpty)
        for url in rejected {
            let request = model.beginAttachmentImport(empty, selection: nil)!
            do {
                let applied = await model.completeAttachmentImport(request, url: url)
                precondition(!applied)
            }
            precondition(model.attachments == empty)
        }
        let cancelled = model.beginAttachmentImport(empty, selection: nil)!
        model.cancelAttachmentImport(cancelled)
        let mainImport = model.beginAttachmentImport(empty, selection: nil)!
        do {
            let applied = await model.completeAttachmentImport(cancelled, url: mainFile)
            precondition(!applied)
        }
        do {
            let applied = await model.completeAttachmentImport(mainImport, url: mainFile)
            precondition(applied)
        }
        let retainedImport = model.beginAttachmentImport(model.attachments!, selection: nil)!
        do {
            let applied = await model.completeAttachmentImport(retainedImport, url: retainedFile)
            precondition(applied)
        }
        let initial = model.attachments!
        precondition(initial.items.map(Optional.some) == [
            CreatedAttachment(id: retainedKey, size: original.count, protected: true),
            CreatedAttachment(id: mainKey, size: original.count, protected: true)
        ])
        let duplicate = model.beginAttachmentImport(initial, selection: nil)!
        do {
            let applied = await model.completeAttachmentImport(duplicate, url: mainFile)
            precondition(!applied)
        }
        precondition(model.attachments == initial)
        precondition(model.save())
        return initial
    }

    @MainActor
    private static func checkAttachmentReplacement(
        _ model: CreatedVaultModel, files: AttachmentReplacement, retainedKey: Data, initial: CreatedAttachments
    ) async -> Int {
        let mainFile = files.originalFile
        let mainKey = Data(mainFile.lastPathComponent.utf8)
        let replacement = files.revisedFile
        let original = files.original
        let revised = files.revised
        model.attachmentSelection = mainKey
        precondition(model.readSelectedAttachment(initial, name: retainedKey) == nil)
        precondition(model.readSelectedAttachment(initial, name: mainKey) == original)
        let stale = model.beginAttachmentImport(initial, selection: mainKey)!
        model.choose(model.entries[1])
        model.choose(model.entries[0])
        model.attachmentSelection = mainKey
        do {
            let applied = await model.completeAttachmentImport(stale, url: replacement)
            precondition(!applied)
        }
        let revisionStale = model.beginAttachmentImport(model.attachments!, selection: mainKey)!
        model.toggleFavorite()
        do {
            let applied = await model.completeAttachmentImport(revisionStale, url: replacement)
            precondition(!applied)
        }
        precondition(model.attachmentSelection == nil && model.readSelectedAttachment(initial, name: mainKey) == nil)

        model.attachmentSelection = mainKey
        let preReplacement = model.attachmentHistoryForTest().entry_versions
        let unchangedInventory = model.attachments!
        let identical = model.beginAttachmentImport(unchangedInventory, selection: mainKey)!
        do {
            let applied = await model.completeAttachmentImport(identical, url: mainFile)
            precondition(applied)
        }
        precondition(model.attachments == unchangedInventory)
        precondition(model.attachmentHistoryForTest().entry_versions == preReplacement)
        let replace = model.beginAttachmentImport(model.attachments!, selection: mainKey)!
        do {
            let applied = await model.completeAttachmentImport(replace, url: replacement)
            precondition(applied)
        }
        precondition(model.attachmentSelection == nil && model.attachments?.items.last?.size == revised.count)
        model.attachmentSelection = mainKey
        precondition(model.readSelectedAttachment(model.attachments!, name: mainKey) == revised)
        precondition(model.removeAttachment(model.attachments!, name: mainKey))
        precondition(model.attachments?.items.map(\.id) == [retainedKey])
        precondition(model.save())
        return preReplacement
    }

    @MainActor
    private static func checkAttachmentLock(
        _ model: CreatedVaultModel, mainFile: URL, original: Data, initial: CreatedAttachments, password: String
    ) async {
        let mainKey = Data(mainFile.lastPathComponent.utf8)
        let pending = model.beginAttachmentImport(model.attachments!, selection: nil)!
        let late = await model.completeAttachmentImport(pending, url: mainFile) { _ in
            await model.lock()
            return original
        }
        precondition(!late && model.attachments == nil && model.attachmentSelection == nil)
        model.password = password
        model.reopen()
        model.choose(model.entries[0])
        precondition(!model.canEdit && model.attachments == nil)
        precondition(model.beginAttachmentImport(initial, selection: nil) == nil)
        precondition(model.readSelectedAttachment(initial, name: mainKey) == nil)
        precondition(!model.removeAttachment(initial, name: mainKey))
        model.lock()
    }
}
