private extension CreatedVaultModel {
    func seedGroupTagForTest(_ group: UUID) -> Int32 {
        guard let vault else { return 1 }
        return CreatedVault.withBytes("inherited") { bytes, count in
            var tag = CommonsafeTagText(bytes: bytes, len: count)
            return withUnsafePointer(to: &tag) { tag in
                var edit = CommonsafeClassificationEdit(replace_tags: 1, expiry_operation: 0,
                    expiry_seconds: 0, tags: tag, tag_count: 1)
                return withUnsafeBytes(of: group.uuid) {
                    commonsafe_created_vault_classification_apply(vault.editor, COMMONSAFE_TAG_GROUP.rawValue,
                        $0.bindMemory(to: UInt8.self).baseAddress, &edit)
                }
            }
        }
    }
}

extension SyntheticSyncHeadless {
    @MainActor
    static func checkCreatedOrganization() throws {
        let model = CreatedVaultModel(temporaryFixtures: true)
        let password = "Synthetic organization password"
        model.password = password
        model.confirmation = password
        model.create()
        model.title = "Synthetic entry to move"
        model.add()
        let entry = model.entries[0]
        model.choose(entry)
        let (group, child) = checkGroupTreeEdits(model)
        model.toggleFavorite()
        let beforeMove = model.classification!
        precondition(model.save())
        let prior = model.latest!
        let original = try Data(contentsOf: prior)
        model.moveDestination = child
        precondition(model.moveEntry(model.hierarchy!, entry: beforeMove))
        precondition(model.hierarchy?.parents[entry.id] == child)
        precondition(!model.applyClassification(beforeMove))
        precondition(model.classification?.inherited == [.init(source: group, text: "inherited")])
        precondition(model.classification?.direct == ["Favorite"])

        let instant: Int64 = 1_789_567_843
        let unchanged = checkDirectTagsAndExpiry(model, instant: instant)
        model.lock()
        precondition(model.classification == nil && model.hierarchy == nil && model.tagsDraft.isEmpty)
        precondition(!model.applyClassification(unchanged))
        model.password = password
        model.reopen()
        model.choose(model.entries[0])
        precondition(model.hierarchy == nil && model.classification == nil)
        model.lock()
        model.password = password
        model.resumeEditing()
        model.choose(model.entries[0])
        precondition(model.hierarchy?.parents[entry.id] == child)
        precondition(model.classification?.direct == ["Favorite", "Family", "Devices"])
        precondition(model.classification?.expirySeconds == instant)
        precondition(model.classification?.inherited == [.init(source: group, text: "inherited")])
        checkDisabledExpiryReopen(model, password: password, instant: instant)
        let retained = try Data(contentsOf: prior)
        precondition(retained == original)
        model.lock()
        print("PASS native group create, rename and move, direct and inherited tags, exact expiry and encrypted backup")
    }
    @MainActor
    private static func checkGroupTreeEdits(_ model: CreatedVaultModel) -> (parent: UUID, child: UUID) {
        let root = model.hierarchy!.groups.first!.id
        model.groupName = "Synthetic parent"
        let initial = model.hierarchy!
        precondition(model.createGroup(initial))
        let group = model.groupSelection!
        precondition(model.hierarchy?.groups.first(where: { $0.id == group })?.parent == root)
        model.groupName = "Stale group"
        precondition(!model.renameGroup(initial))
        model.groupName = "Renamed synthetic parent"
        precondition(model.renameGroup(model.hierarchy!))
        model.groupSelection = root
        model.groupName = "Renamed synthetic parent"
        precondition(model.createGroup(model.hierarchy!))
        let duplicate = model.groupSelection!
        precondition(model.hierarchy?.label(for: group) != model.hierarchy?.label(for: duplicate))
        model.groupSelection = group
        model.groupName = "Synthetic child group"
        precondition(model.createGroup(model.hierarchy!))
        let child = model.groupSelection!
        precondition(model.hierarchy?.groups.first(where: { $0.id == child })?.parent == group)
        precondition(model.seedGroupTagForTest(group) == 0)
        return (group, child)
    }

    @MainActor
    private static func checkDirectTagsAndExpiry(_ model: CreatedVaultModel, instant: Int64) -> CreatedClassification {
        model.tagsDraft = "Family\nDevices"
        model.expiryEdit = .set
        model.expiryDate = Date(timeIntervalSince1970: Double(instant))
        model.expirySecond = Calendar.current.component(.second, from: model.expiryDate)
        let expected = model.classification!
        let selectedSecond = model.expirySecond
        model.expirySecond = 60
        precondition(!model.applyClassification(expected))
        precondition(model.status == "Choose a valid expiry date and time." && model.classification == expected)
        model.expirySecond = selectedSecond
        precondition(model.applyClassification(expected))
        precondition(model.classification?.direct == ["Favorite", "Family", "Devices"])
        precondition(model.classification?.expirySeconds == instant)
        precondition(model.classification?.expiryState == COMMONSAFE_EXPIRY_ENABLED.rawValue)
        let unchanged = model.classification!
        precondition(model.applyClassification(unchanged))
        precondition(model.classification == unchanged)
        model.tagsDraft = "Duplicate\nDuplicate"
        model.expiryEdit = .never
        precondition(!model.applyClassification(unchanged))
        precondition(model.classification == unchanged)
        precondition(model.save())
        return unchanged
    }

    @MainActor
    private static func checkDisabledExpiryReopen(_ model: CreatedVaultModel, password: String, instant: Int64) {
        model.expiryEdit = .never
        precondition(model.applyClassification(model.classification!))
        precondition(model.classification?.expiryState == COMMONSAFE_EXPIRY_DISABLED.rawValue)
        precondition(model.classification?.expirySeconds == instant)
        precondition(model.save())
        model.lock()
        model.password = password
        model.resumeEditing()
        model.choose(model.entries[0])
        precondition(model.classification?.expiryState == COMMONSAFE_EXPIRY_DISABLED.rawValue)
        precondition(model.classification?.expirySeconds == instant)
    }
}
