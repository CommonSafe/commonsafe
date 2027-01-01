#if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
import SwiftUI

@MainActor
struct CreatedVaultImportPanel: View {
    @ObservedObject var model: CreatedVaultModel

    @ViewBuilder private var workbookImportSelection: some View {
        Button(model.importWorkbook == nil ? "Inspect workbook" : "Inspect workbook again") {
            model.inspectImportWorkbook()
        }
        if let book = model.importWorkbook {
            Picker("Worksheet", selection: Binding(get: { model.importWorksheet },
                                                    set: { model.selectImportWorksheet($0) })) {
                Text("Choose a worksheet").tag(nil as UInt32?)
                ForEach(book.sheets) { sheet in Text(sheet.label).tag(Optional(sheet.id)) }
            }
            ForEach(Array(model.importSheetHeaders.enumerated()), id: \.offset) { index, header in
                Picker(header, selection: $model.importSheetMapping[index]) {
                    ForEach(ImportColumn.allCases) { column in Text(column.label).tag(column) }
                }
            }
        }
    }

    private func inclusion(_ row: UInt32, in values: Binding<Set<UInt32>>) -> Binding<Bool> {
        Binding(
            get: { values.wrappedValue.contains(row) },
            set: { included in
                if included {
                    values.wrappedValue.insert(row)
                } else {
                    values.wrappedValue.remove(row)
                }
            }
        )
    }

    var body: some View {
        if model.canRunCheckup, model.mergeReview == nil {
            if let result = model.importResult { Text(result).importLabel() }
            if model.importingFixture {
                GroupBox("Import a test fixture") {
                    ImportSectionHeading(title: "Source")
                    Picker("Source", selection: $model.importSource) {
                        ForEach(ImportFixture.allCases) { source in Text(source.label).tag(source) }
                    }
                    if model.importSource == .authenticator {
                        ForEach(1...5, id: \.self) { part in
                            let labels = ["Receive part 1", "Receive part 2", "Test foreign part",
                                          "Test conflicting part 2", "Test malformed part"]
                            Button(labels[part - 1]) { model.acceptAuthenticatorPart(UInt32(part)) }
                                .disabled(model.importGroup == nil || model.importReview != nil)
                        }
                        ForEach(0..<2, id: \.self) { index in
                            let received = model.authenticatorProgress.received & (1 << index) != 0
                            Text("Part \(index + 1) · \(received ? "Received" : "Missing")")
                                .importLabel()
                        }
                    } else if model.importSource.isWorkbook {
                        workbookImportSelection
                    } else if model.importSource.usesMapping {
                        ForEach(
                            Array(["Name", "Website", "Login", "Secret", "Comment"].enumerated()), id: \.offset
                        ) { index, header in
                            Picker(header, selection: $model.importMapping[index]) {
                                ForEach(Array(ImportColumn.allCases.prefix(6))) { column in
                                    Text(column.label).tag(column)
                                }
                            }
                        }
                    } else {
                        Picker("Browser preset", selection: $model.importPreset) {
                            ForEach(ImportPreset.allCases) { preset in Text(preset.label).tag(preset) }
                        }
                    }
                    ImportSectionHeading(title: "Destination")
                    Picker("Destination group", selection: $model.importGroup) {
                        Text("Choose a group in this vault").tag(nil as UUID?)
                        if let hierarchy = model.hierarchy {
                            ForEach(hierarchy.groups) { group in
                                Text(hierarchy.label(for: group.id)).tag(Optional(group.id))
                            }
                        }
                    }
                    ImportSectionHeading(title: "Review")
                    Button("Review rows") { model.beginImportReview() }
                        .disabled(model.importGroup == nil
                            || (model.importSource.isWorkbook && model.importWorksheet == nil)
                            || (model.importSource == .authenticator && !model.authenticatorReady))
                    if let review = model.importReview {
                        Text("\(review.rows.count) rows · \(model.importDecisions.picks.count) selected")
                            .importLabel()
                        ForEach(review.rows) { row in
                            if row.blocked {
                                Text("Row \(row.id + 1) · \(row.explanations.joined(separator: " · "))")
                                    .importLabel()
                            } else {
                                Toggle(isOn: inclusion(row.id, in: $model.importDecisions.picks)) {
                                    let rowName = review.authenticating
                                        ? "Fictional account \(row.id + 1)" : "Row \(row.id + 1)"
                                    Text((["Add " + rowName] + row.explanations).joined(separator: " · "))
                                        .importLabel()
                                }
                                if (model.importSource.isWorkbook || review.authenticating)
                                    && model.importDecisions.picks.contains(row.id) {
                                    if row.literal {
                                        Toggle(
                                            "Import row \(row.id + 1) as literal text",
                                            isOn: inclusion(row.id, in: $model.importDecisions.literalAcknowledged)
                                        )
                                    }
                                    if row.separate {
                                        Toggle(
                                            "Add row \(row.id + 1) as a separate entry",
                                            isOn: inclusion(row.id, in: $model.importDecisions.separateAcknowledged)
                                        )
                                    }
                                }
                            }
                        }
                        let unresolved = model.missingImportDecisions(review)
                        if unresolved > 0 { Text("\(unresolved) selected rows need a decision").importLabel() }
                        Toggle("Confirm selected rows and their review choices", isOn: $model.importDecisions.confirmed)
                            .disabled(unresolved > 0)
                        Button("Stage encrypted import draft") { model.stageImport(review) }
                            .disabled(
                                !model.importDecisions.confirmed || model.importDecisions.picks.isEmpty
                                    || unresolved > 0
                            )
                    }
                    Button("Cancel import") { model.cancelImport() }
                }
                .task(id: model.authenticatorImport?.id) {
                    while model.authenticatorImport != nil && !Task.isCancelled {
                        do { try await Task.sleep(for: .seconds(3)) } catch { return }
                        guard !Task.isCancelled, model.validateAuthenticatorImport() else { return }
                    }
                }
                .task(id: model.importReview?.id) {
                    guard let review = model.importReview else { return }
                    while !Task.isCancelled {
                        do { try await Task.sleep(for: .seconds(3)) } catch { return }
                        guard !Task.isCancelled, model.validateImportReview(review) else { return }
                    }
                }
            } else {
                Button("Import from a test fixture") { model.startImport() }
            }
        }
    }
}
#endif
