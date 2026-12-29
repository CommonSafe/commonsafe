extension SyntheticSyncHeadless {
    @MainActor
    static func checkImportDecisionObservation() {
        let model = CreatedVaultModel(temporaryFixtures: true)
        let rows = [ImportPreviewRow(id: 1, flags: 6), ImportPreviewRow(id: 2, flags: 1)]
        var latest = CreatedImportDecisions()
        let observation = model.$importDecisions.sink { latest = $0 }
        defer { observation.cancel() }

        model.importDecisions.picks = [1, 2, 99]
        precondition(latest.unresolvedCount(in: rows) == 3)
        precondition(latest.choices(for: rows) == [7, 0])
        model.importDecisions.picks = [1]
        model.importDecisions.confirmed = true
        model.importDecisions.literalAcknowledged.insert(1)
        precondition(!latest.confirmed && latest.unresolvedCount(in: rows) == 1)
        model.importDecisions.separateAcknowledged.insert(1)
        precondition(latest.unresolvedCount(in: rows) == 0)
        model.importDecisions.confirmed = true
        model.cancelImport()
        precondition(!latest.confirmed && latest.picks.isEmpty)
        precondition(latest.literalAcknowledged.isEmpty && latest.separateAcknowledged.isEmpty)
        print("PASS import decisions publish exact selections, invalidate confirmation and clear on cancellation")
    }
}
