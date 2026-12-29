extension SyntheticSyncHeadless {
    @MainActor
    static func checkNativeVaultCheckup() throws {
        let library = CreatedVaultLibrary(test: nil)!
        let temporary = URL(
            fileURLWithPath: "/private/tmp/commonsafe-library-test." + library.testID()!.uuidString.lowercased()
        )
        defer { try? FileManager.default.removeItem(at: temporary) }
        let password = "Synthetic Checkup master test only"
        let model = CreatedVaultModel(library: library)
        model.vaultLabel = "Fake Checkup library"
        model.password = password
        model.confirmation = password
        model.create()
        let advisoryIDs = seedCheckupEntries(model)
        precondition(model.save())
        let base = model.latest!
        let baseBytes = try Data(contentsOf: base)
        model.runCheckup(now: 100, expiryWindow: 60)
        let first = model.checkup!
        precondition(first.duplicateGroups.map(\.count) == [3])
        precondition(first.findings.filter { $0.kind == .reuse }.count == 4)
        precondition(!String(describing: first.findings).contains("Synthetic shared marker"))

        checkAdvisoryFindings(model, first: first, advisoryIDs: advisoryIDs)

        checkCheckupInvalidation(model, first: first, library: library, password: password)

        let externalFixture = CreatedVaultModel(temporaryFixtures: true)
        externalFixture.password = password
        externalFixture.confirmation = password
        externalFixture.create()
        precondition(externalFixture.save())
        let workspace = externalFixture.latest!.deletingLastPathComponent()
        defer { try? FileManager.default.removeItem(at: workspace) }
        externalFixture.runCheckup(now: 100)
        precondition(!externalFixture.canRunCheckup && externalFixture.checkup == nil)
        externalFixture.lock()
        let unchanged = try Data(contentsOf: base)
        precondition(unchanged == baseBytes)
        print(
            "PASS native Vault Checkup shows exact advisory and duplicate IDs, redacts fields, " +
            "and clears on edit, stale commit, and lock"
        )
    }

    @MainActor
    private static func checkCheckupInvalidation(
        _ model: CreatedVaultModel, first: CreatedCheckup, library: CreatedVaultLibrary, password: String
    ) {
        let candidate = first.duplicateGroups[0][0]
        model.chooseCheckupEntry(candidate)
        precondition(model.selected?.id == candidate)
        // Change the committed fixture set through the existing recycle action.
        // This exercises a refreshed group without invoking a merge workflow.
        precondition(model.recycleSelectedEntry(model.entryTarget!))
        precondition(model.checkup == nil)
        model.runCheckup(now: 100)
        precondition(model.checkup == nil)
        precondition(model.save())
        model.runCheckup(now: 100)
        precondition(model.checkup?.duplicateGroups.map(\.count) == [2])
        precondition(Set(model.checkup!.duplicateGroups[0]) == Set(first.duplicateGroups[0].filter { $0 != candidate }))
        precondition(model.checkup?.findings.contains { $0.entry == candidate } == false)

        let competing = CreatedVaultModel(library: library)
        competing.pickedVault = model.pickedVault
        competing.password = password
        competing.openWorkspace()
        competing.title = "Another committed entry"
        competing.add()
        precondition(competing.save())
        competing.lock()
        precondition(!model.validateCheckup() && model.checkup == nil)

        let oldHandle = model.session!.handle
        model.lock()
        model.runCheckup(now: 100)
        precondition(model.checkup == nil)
        model.password = password
        model.openWorkspace()
        model.runCheckup(now: 100)
        precondition(model.checkup?.session == model.session?.handle && model.checkup?.session != oldHandle)
        precondition(model.checkup?.duplicateGroups.map(\.count) == [2])
        model.lock()
        precondition(model.checkup == nil)

    }

    @MainActor
    private static func checkAdvisoryFindings(_ model: CreatedVaultModel, first: CreatedCheckup, advisoryIDs: [UUID]) {
        let http = first.findings.filter { $0.kind == .http }
        let upcoming = first.findings.filter { $0.kind == .upcoming }
        let expired = first.findings.filter { $0.kind == .expired }
        let unknown = first.findings.filter { $0.kind == .unavailable && advisoryIDs.contains($0.entry) }
        precondition(http.map { $0.entry } == [advisoryIDs[0]])
        precondition(upcoming.map { $0.entry } == [advisoryIDs[0]])
        precondition(expired.map { $0.entry } == [advisoryIDs[1]])
        precondition(unknown.count == 1 && unknown[0].entry == advisoryIDs[1] && unknown[0].flags == 3)
        precondition(first.findings.contains {
            $0.kind == .passwordPattern && $0.entry == advisoryIDs[0] && $0.flags == 4
        })
        precondition(first.findings.contains {
            $0.kind == .passwordPattern && $0.entry == advisoryIDs[1] && $0.flags == 1
        })
        let redacted = String(describing: first.findings)
        for value in ["abcabcabc", "éééé", "transport-fixture.invalid", "Fictional advisory user"] {
            precondition(!redacted.contains(value))
        }
        model.chooseCheckupEntry(http[0].entry)
        precondition(model.selected?.id == advisoryIDs[0])
        model.runCheckup(now: 100, expiryWindow: 59)
        precondition(model.checkup?.findings.contains { $0.kind == .upcoming } == false)
        model.runCheckup(now: 100, expiryWindow: -1)
        precondition(model.checkup == nil)
        model.runCheckup(now: 100, expiryWindow: 60)

    }

    @MainActor
    private static func seedCheckupEntries(_ model: CreatedVaultModel) -> [UUID] {
        for number in 0..<4 {
            let title = "Fixture login \(number)"
            model.title = title
            model.add()
            model.choose(model.entries.first { $0.title == title }!)
            let edits: [(EditField, String)] = [
                (.username, number == 3 ? "OtherFixture" : "FixtureUser"),
                (.url, "https://fixture.invalid/path"),
                (.password, "Synthetic shared marker")
            ]
            for (field, value) in edits {
                model.field = field
                model.replacement = value
                model.apply()
            }
        }
        var advisoryIDs: [UUID] = []
        for (index, url, password, expiry) in [
            (0, "http://transport-fixture.invalid/path", "abcabcabc", 160),
            (1, "http://ambiguous-fixture.invalid/%XX", "éééé", 100)
        ] {
            let title = "Fictional advisory " + String(index)
            model.title = title
            model.add()
            let entry = model.entries.first { $0.title == title }!
            advisoryIDs.append(entry.id)
            model.choose(entry)
            let edits: [(EditField, String)] = [
                (.username, "Fictional advisory user"), (.url, url), (.password, password)
            ]
            for (field, value) in edits {
                model.field = field
                model.replacement = value
                model.apply()
            }
            model.expiryEdit = .set
            model.expiryDate = Date(timeIntervalSince1970: Double(expiry))
            model.expirySecond = Calendar.current.component(.second, from: model.expiryDate)
            precondition(model.applyClassification(model.classification!))
        }
        return advisoryIDs
    }
}

extension SyntheticSyncHeadless {
    @MainActor
    static func checkPasswordPolicy() throws {
        let library = CreatedVaultLibrary(test: nil)!
        let directory = URL(
            fileURLWithPath: "/private/tmp/commonsafe-library-test." + library.testID()!.uuidString.lowercased()
        )
        defer { try? FileManager.default.removeItem(at: directory) }
        let password = "Fictional generator fixture only"
        let model = CreatedVaultModel(library: library)
        model.vaultLabel = "Fictional password generator"
        model.password = password
        model.confirmation = password
        model.create()
        model.title = "Fictional first account"
        model.add()
        model.title = "Fictional second account"
        model.add()
        precondition(model.save())
        let prior = model.latest!
        let original = try Data(contentsOf: prior)
        let left = model.entries[0]
        let right = model.entries[1]
        model.choose(left)
        model.field = .password
        let entry = model.entryTarget!
        let restricted = CreatedPasswordPolicy(length: 32, uppercase: false, lowercase: false, digits: true,
                                               symbols: true, omitAmbiguous: true, permittedSymbols: "!@#$")
        checkRejectedPasswordPolicies(model, restricted: restricted, entry: entry, left: left, right: right)
        let active = model.entryTarget!
        precondition(model.applyGeneratedPassword(active, policy: restricted))
        precondition(model.replacement.isEmpty && !model.applyGeneratedPassword(active, policy: restricted))
        precondition(!model.closeIfSaved())
        let stillOriginal = try Data(contentsOf: prior)
        precondition(model.latest == prior && original == stillOriginal)
        precondition(model.save())
        let saved = model.latest!
        precondition(saved != prior)
        model.lock()
        precondition(!model.applyGeneratedPassword(active, policy: restricted))
        model.password = password
        model.openWorkspace()
        checkGeneratedPasswordAfterReopen(model, left: left, right: right)
        let priorAfter = try Data(contentsOf: prior)
        precondition(original == priorAfter)
        model.lock()
        print("PASS native policy draft, stale selection/revision, explicit encrypted save, and restart")
    }

    @MainActor
    private static func checkGeneratedPasswordAfterReopen(
        _ model: CreatedVaultModel, left: EntrySummary, right: EntrySummary
    ) {
        let generated = model.session!.password(for: left.id)!
        let symbols = "!@#$".utf8
        precondition(
            generated.utf8.count == 32 && generated.utf8.allSatisfy { (50...57).contains($0) || symbols.contains($0) }
        )
        precondition(generated.utf8.contains { symbols.contains($0) })
        precondition(generated.utf8.contains { (50...57).contains($0) })
        precondition(model.session!.password(for: right.id)?.isEmpty ?? true)
    }

    @MainActor
    private static func checkRejectedPasswordPolicies(
        _ model: CreatedVaultModel, restricted: CreatedPasswordPolicy, entry: CreatedEntryTarget,
        left: EntrySummary, right: EntrySummary
    ) {
        var invalid = restricted
        invalid.permittedSymbols = "!!"
        precondition(!model.applyGeneratedPassword(entry, policy: invalid))
        invalid.permittedSymbols = "!"
        invalid.symbols = false
        precondition(!model.applyGeneratedPassword(entry, policy: invalid))
        let empty = CreatedPasswordPolicy(uppercase: false, lowercase: false, digits: false, symbols: false)
        precondition(!model.applyGeneratedPassword(entry, policy: empty))
        model.replacement = "Fictional input to preserve"
        precondition(!model.applyGeneratedPassword(entry, policy: restricted) && !model.replacement.isEmpty)
        model.choose(right)
        precondition(!model.applyGeneratedPassword(entry, policy: restricted))
        model.choose(left)
    }
}
