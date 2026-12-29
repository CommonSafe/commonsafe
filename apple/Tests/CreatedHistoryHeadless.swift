private extension CreatedVaultModel {
    func snapshotRecoveryForTest() {
        let result = withUnsafeBytes(of: selected!.id.uuid) {
            commonsafe_created_vault_history_snapshot(vault!.editor, $0.bindMemory(to: UInt8.self).baseAddress)
        }
        precondition(result == 0)
        refresh()
    }
}

extension SyntheticSyncHeadless {
    @MainActor
    static func checkCreatedHistoryAndRecycle() async throws {
        let model = CreatedVaultModel(temporaryFixtures: true)
        let password = "Synthetic recovery vault password"
        let entryPassword = "Synthetic protected history password"
        let entryTitle = "History and recycle target"
        let firstNotes = "First synthetic notes\nWith a second line"
        let bytes = Data([0x00, 0x50, 0xff])
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: directory) }
        let file = directory.appendingPathComponent("recovery.bin")
        try bytes.write(to: file)
        let key = Data("recovery.bin".utf8)

        let (entry, parent) = prepareHistoryEntry(
            model, password: password, entryTitle: entryTitle, notes: firstNotes, entryPassword: entryPassword
        )
        let request = model.beginAttachmentImport(model.attachments!, selection: nil)!
        let attached = await model.completeAttachmentImport(request, url: file)
        precondition(attached)
        precondition(model.save())
        let priorURL = model.latest!
        let prior = try Data(contentsOf: priorURL)

        let (beforeRestore, beforeRemove) = checkHistoryEdits(
            model, entry: entry, parent: parent, firstNotes: firstNotes
        )
        model.attachmentSelection = key
        precondition(model.readSelectedAttachment(model.attachments!, name: key) == bytes)

        let recycled = checkRecycleAndLock(model, entry: entry, parent: parent, entryTitle: entryTitle)

        checkRecycleRestore(
            model, password: password, entry: entry, recycled: recycled,
            history: (beforeRemove, parent)
        )

        model.password = password
        model.resumeEditing()
        model.choose(entry)
        precondition(model.history?.versions.count == beforeRestore.versions.count)
        precondition(model.notes(for: entry) == firstNotes)
        precondition(model.session?.password(for: entry.id) == entryPassword)
        precondition(model.session?.oneTimeCode(for: entry.id, at: 60).1 != nil)
        model.attachmentSelection = key
        precondition(model.readSelectedAttachment(model.attachments!, name: key) == bytes)
        precondition(model.hierarchy?.parents[entry.id] == parent)
        model.lock()
        let retained = try Data(contentsOf: priorURL)
        precondition(retained == prior)
        print(
            "PASS native entry history and Recycle Bin, stale and locked refusal, original group " +
            "and encrypted backup"
        )
    }

    @MainActor
    private static func prepareHistoryEntry(
        _ model: CreatedVaultModel, password: String, entryTitle: String,
        notes firstNotes: String, entryPassword: String
    ) -> (EntrySummary, UUID) {
        model.password = password
        model.confirmation = password
        model.create()
        for title in [entryTitle, "Other recovery entry"] {
            model.title = title
            model.add()
        }
        let entry = model.entries[0]
        model.choose(entry)
        precondition(model.history?.versions.isEmpty == true)
        precondition(model.recycleBin?.entries.isEmpty == true)
        model.groupName = "Recovery original group"
        precondition(model.createGroup(model.hierarchy!))
        let parent = model.groupSelection!
        model.moveDestination = parent
        precondition(model.moveEntry(model.hierarchy!, entry: model.classification!))
        let fields: [(EditField, String)] = [
            (.notes, firstNotes),
            (.password, entryPassword),
            (.totp, "otpauth://totp/Synthetic?secret=JBSWY3DPEHPK3PXP&issuer=Synthetic")
        ]
        for (field, value) in fields {
            model.field = field
            model.replacement = value
            model.apply()
        }
        return (entry, parent)
    }

    @MainActor
    private static func checkHistoryEdits(
        _ model: CreatedVaultModel, entry: EntrySummary, parent: UUID, firstNotes: String
    ) -> (CreatedHistory, CreatedHistory) {
        model.snapshotRecoveryForTest()
        let matching = model.history!
        model.historySelection = 0
        precondition(model.editHistory(matching, position: 0))
        precondition(model.history == matching && model.historySelection == 0)

        model.field = .notes
        model.replacement = "Second synthetic notes"
        model.apply()
        precondition(model.historySelection == nil)
        model.historySelection = 0
        precondition(!model.editHistory(matching, position: 0, remove: true))
        let stale = model.history!
        let staleEntry = model.entryTarget!
        model.choose(model.entries[1])
        model.choose(entry)
        model.historySelection = 0
        precondition(!model.editHistory(stale, position: 0))
        precondition(!model.recycleSelectedEntry(staleEntry))

        let beforeRestore = model.history!
        model.replacement = "Unapplied draft"
        precondition(model.editHistory(beforeRestore, position: 0))
        precondition(model.notes(for: entry) == firstNotes && model.replacement.isEmpty)
        precondition(model.history?.versions.count == beforeRestore.versions.count + 1)
        precondition(model.hierarchy?.parents[entry.id] == parent)
        let beforeRemove = model.history!
        model.historySelection = 0
        precondition(model.editHistory(beforeRemove, position: 0, remove: true))
        precondition(model.history?.versions.map(\.modified) == beforeRestore.versions.map(\.modified))
        precondition(model.historySelection == nil)
        model.historySelection = 0
        precondition(!model.editHistory(beforeRestore, position: 0, remove: true))
        return (beforeRestore, beforeRemove)
    }

    @MainActor
    private static func checkRecycleAndLock(
        _ model: CreatedVaultModel, entry: EntrySummary, parent: UUID, entryTitle: String
    ) -> CreatedRecycleBin {
        precondition(model.recycleSelectedEntry(model.entryTarget!))
        let recycled = model.recycleBin!
        precondition(recycled.entries == [CreatedRecycledEntry(id: entry.id, parent: parent, title: entryTitle)])
        precondition(model.originalRecycleGroup(recycled.entries[0])?.contains("Recovery original group") == true)
        precondition(model.history == nil && model.selected == nil)
        model.choose(entry)
        precondition(model.selected == nil)
        precondition(model.entries.allSatisfy { $0.id != entry.id })
        precondition(model.session?.entriesByGroup(matching: entryTitle)?.isEmpty == true)
        precondition(model.session?.details(for: entry.id) == nil)
        precondition(model.session?.password(for: entry.id) == nil)
        precondition(model.session?.oneTimeCode(for: entry.id, at: 60).1 == nil)

        model.choose(model.entries[0])
        let beforeEdit = model.recycleBin!
        model.toggleFavorite()
        model.recycledSelection = entry.id
        precondition(!model.restoreRecycledEntry(beforeEdit, id: entry.id))
        precondition(model.save())
        model.lock()
        precondition(model.history == nil && model.recycleBin == nil && model.recycledSelection == nil)
        return recycled
    }

    @MainActor
    private static func checkRecycleRestore(
        _ model: CreatedVaultModel, password: String, entry: EntrySummary, recycled: CreatedRecycleBin,
        history: (beforeRemove: CreatedHistory, parent: UUID)
    ) {
        let (beforeRemove, parent) = history
        model.password = password
        model.reopen()
        precondition(model.session != nil && !model.canEdit)
        precondition(model.recycleBin == nil && model.entries.allSatisfy { $0.id != entry.id })
        model.recycledSelection = entry.id
        precondition(!model.restoreRecycledEntry(recycled, id: entry.id))
        precondition(!model.editHistory(beforeRemove, position: 0, remove: true))
        model.lock()
        model.password = password
        model.resumeEditing()
        precondition(model.canEdit && model.recycledSelection == nil)
        model.recycledSelection = entry.id
        precondition(!model.restoreRecycledEntry(recycled, id: entry.id))
        let reopenedBin = model.recycleBin!
        model.recycledSelection = entry.id
        precondition(model.restoreRecycledEntry(reopenedBin, id: entry.id))
        precondition(model.recycleBin?.entries.isEmpty == true && model.recycledSelection == nil)
        precondition(!model.restoreRecycledEntry(reopenedBin, id: entry.id))
        precondition(model.hierarchy?.parents[entry.id] == parent)
        precondition(model.save())
        model.lock()
    }
}

extension SyntheticSyncHeadless {
    @MainActor
    static func checkCreatedIcons() throws {
        let model = CreatedVaultModel(temporaryFixtures: true)
        let password = "Synthetic Apple icon password"
        model.password = password
        model.confirmation = password
        model.create()
        for title in ["Icon target", "Other icon entry"] {
            model.title = title
            model.add()
        }
        let entry = model.entries[0]
        model.choose(entry)
        let initial = model.iconSelection!
        precondition(initial.current == .clear && initial.custom.isEmpty && model.iconDraft == nil)
        precondition(model.save())
        let priorURL = model.latest!
        let prior = try Data(contentsOf: priorURL)

        model.iconDraft = .builtIn(69)
        precondition(!model.applyIcon(initial) && model.iconSelection == initial)
        model.iconDraft = .custom(UUID())
        precondition(!model.applyIcon(initial) && model.iconSelection == initial)
        model.choose(model.entries[1])
        precondition(model.iconDraft == nil)
        model.choose(entry)
        model.iconDraft = .builtIn(68)
        precondition(!model.applyIcon(initial))
        model.iconDraft = .builtIn(68)
        precondition(model.applyIcon(model.iconSelection!))
        let changed = model.iconSelection!
        precondition(changed.current == .builtIn(68) && model.iconDraft == nil)
        let history = model.history!
        model.iconDraft = .builtIn(68)
        precondition(model.applyIcon(changed))
        precondition(model.iconSelection == changed && model.history == history)
        precondition(model.save())

        checkIconReopenAndClear(model, changed: changed, entry: entry, password: password)

        model.password = password
        model.resumeEditing()
        model.choose(entry)
        precondition(model.iconSelection?.current == .clear)
        model.historySelection = 0
        precondition(model.editHistory(model.history!, position: 0))
        precondition(model.iconSelection?.current == .builtIn(68))
        model.lock()
        let retained = try Data(contentsOf: priorURL)
        precondition(retained == prior)
        print(
            "PASS native selected entry icon, explicit clear, stale and read-only refusal, " +
            "history and encrypted backup"
        )
    }

    @MainActor
    private static func checkIconReopenAndClear(
        _ model: CreatedVaultModel, changed: CreatedIconSelection, entry: EntrySummary, password: String
    ) {
        model.lock()
        precondition(model.iconSelection == nil && model.iconDraft == nil)
        precondition(!model.applyIcon(changed))
        model.password = password
        model.reopen()
        model.choose(entry)
        precondition(!model.canEdit && model.iconSelection == nil)
        precondition(!model.applyIcon(changed))
        model.lock()
        model.password = password
        model.resumeEditing()
        model.choose(entry)
        precondition(model.iconSelection?.current == .builtIn(68))
        model.iconDraft = .clear
        precondition(model.applyIcon(model.iconSelection!))
        precondition(model.iconSelection?.current == .clear)
        precondition(model.save())
        model.lock()
    }
}
