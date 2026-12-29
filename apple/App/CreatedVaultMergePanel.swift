#if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
import SwiftUI

@MainActor
struct CreatedVaultMergePanel: View {
    @ObservedObject var model: CreatedVaultModel

    private func mergeEntryLabel(_ id: UUID) -> String {
        let number = model.mergeCandidates.firstIndex(of: id).map { $0 + 1 } ?? 0
        if let review = model.mergeReview {
            let title = review.comparison.cells[MergeRowKey(kind: 0, name: "Title")]?[id]?.metadata ?? ""
            return title.isEmpty ? "Entry \(number)" : "\(number). \(title)"
        }
        let title = model.entries.first(where: { $0.id == id })?.displayTitle ?? "Entry"
        return "\(number). \(title)"
    }

    private let mergeFieldWidth: CGFloat = 150
    private let mergeEntryWidth: CGFloat = 185

    @ViewBuilder
    private func mergeCell(_ review: CreatedMergeReview, row: MergeRowKey, source: UUID) -> some View {
        let key = MergeCellKey(row: row, source: source)
        let cell = review.comparison.cells[row]?[source]
        VStack(alignment: .leading, spacing: 4) {
            if let cell, cell.present {
                if row.kind == 1 {
                    Text("\(cell.byteCount) bytes").monospacedDigit()
                    if cell.protected { Text("Protected").font(.caption).foregroundStyle(.secondary) }
                } else if cell.canReveal {
                    if model.mergeRevealed[key] == nil {
                        Text("••••••").accessibilityLabel("Concealed")
                    }
                } else if row.kind == 0 && row.name == Data("otp".utf8) {
                    Text("Configured")
                } else {
                    Text(verbatim: cell.metadata)
                }
                if let text = model.mergeRevealed[key] {
                    Text(verbatim: text)
                        .font(row.kind == 1 ? .system(.body, design: .monospaced) : .body)
                        .textSelection(.disabled)
                }
                if cell.canReveal {
                    Button(model.mergeRevealed[key] == nil
                           ? (row.kind == 1 ? "Preview text" : "Reveal")
                           : (row.kind == 1 ? "Close preview" : "Conceal")) {
                        model.toggleMergeValue(review, cell: key)
                    }
                    .accessibilityHint("\(row.label), \(mergeEntryLabel(source))")
                }
            } else {
                Text("—").foregroundStyle(.secondary).accessibilityLabel("Absent")
            }
        }
        .frame(width: mergeEntryWidth, alignment: .leading)
    }

    private func mergeRowStatus(_ review: CreatedMergeReview, row: MergeRowKey) -> String? {
        guard row.kind != 2 else { return nil }
        let matching = review.comparison.cells[row]?.values.filter(\.present) ?? []
        let groups = Set(matching.map(\.equalityGroup))
        if row.kind == 1 {
            if groups.count > 1 { return "Content or protection differs · Keep both" }
            return matching.count > 1 ? "Identical · Keep one" : "Keep attachment"
        }
        if groups.count > 1 { return "Different" }
        if matching.count > 1 { return "Matching" }
        return nil
    }

    @ViewBuilder
    private func mergeChoice(_ conflict: MergeConflict) -> some View {
        if conflict.kind == 2 {
            VStack(alignment: .leading) {
                Text("Combined notes").font(.headline)
                TextEditor(text: $model.mergedNotes)
                    .font(.body)
                    .frame(minHeight: 65)
                    .accessibilityLabel("Combined notes")
                Toggle("Use these notes, even if empty", isOn: $model.mergeNotesReviewed)
                if model.mergedNotes.utf8.count > 4096 { Text("Notes exceed the 4 KB limit.") }
            }
        } else {
            Picker(conflict.label, selection: Binding<UUID?>(
                get: { model.mergeChoices[conflict.id] },
                set: { model.mergeChoices[conflict.id] = $0 }
            )) {
                Text("Choose an entry").tag(nil as UUID?)
                ForEach(conflict.sources, id: \.self) { id in
                    Text(mergeEntryLabel(id)).tag(Optional(id))
                }
            }
        }
    }

    @ViewBuilder
    private func mergeTable(_ review: CreatedMergeReview) -> some View {
        ScrollView([.horizontal, .vertical]) {
            LazyVStack(alignment: .leading, spacing: 0, pinnedViews: [.sectionHeaders]) {
                Section {
                    ForEach(review.comparison.order, id: \.self) { row in
                        mergeTableRow(review, row: row)
                    }
                } header: {
                    HStack(alignment: .top, spacing: 12) {
                        Text("Field").frame(width: mergeFieldWidth, alignment: .leading)
                        ForEach(review.entries, id: \.self) { id in
                            VStack(alignment: .leading, spacing: 3) {
                                Text(mergeEntryLabel(id))
                                Text(id == review.survivor ? "Keep this entry" : "Recycle in draft")
                                    .font(.caption).foregroundStyle(.secondary)
                            }.frame(width: mergeEntryWidth, alignment: .leading)
                        }
                    }
                    .font(.headline)
                    .padding(.vertical, 8)
                    .background(.regularMaterial)
                }
            }
            .frame(width: mergeFieldWidth + CGFloat(review.entries.count) * (mergeEntryWidth + 12),
                   alignment: .leading)
            .padding(.horizontal, 6)
        }
        .frame(height: 330)
        Divider()
        let remaining = model.unresolvedMergeCount(review)
        Text(remaining == 0 ? "All conflicts resolved" : "\(remaining) conflicts to resolve")
            .accessibilityAddTraits(.updatesFrequently)
        if !model.mergeRevealed.isEmpty {
            Button("Conceal all revealed values") { model.concealMergeValues() }
        }
        Toggle("Create a separate encrypted draft with these choices", isOn: $model.confirmMerge)
            .disabled(remaining > 0)
        Button("Stage merge draft") { model.stageMerge(review) }
            .disabled(!model.confirmMerge || remaining > 0)
    }

    @ViewBuilder
    private func mergeTableRow(_ review: CreatedMergeReview, row: MergeRowKey) -> some View {
        HStack(alignment: .top, spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(row.label).fontWeight(.medium)
                if let state = mergeRowStatus(review, row: row) {
                    Text(state).font(.caption).foregroundStyle(.secondary)
                }
            }.frame(width: mergeFieldWidth, alignment: .leading)
            ForEach(review.entries, id: \.self) { id in
                mergeCell(review, row: row, source: id)
            }
        }.padding(.vertical, 8)
        if row.kind == 0 {
            ForEach(review.conflicts.filter { conflict in
                switch conflict.kind {
                case 1: row.name == Data("otp".utf8)
                case 2: row.name == Data("Notes".utf8)
                default: row.name == Data(conflict.label.utf8)
                }
            }) { conflict in
                mergeChoice(conflict).padding(.vertical, 7)
            }
        }
        Divider()
    }

    var body: some View {
        if model.canRunCheckup, !model.mergeCandidates.isEmpty {
            GroupBox("Compare and Merge") {
                if let review = model.mergeReview {
                    mergeTable(review)
                } else {
                    Picker("Entry to keep", selection: $model.mergeSurvivor) {
                        Text("Choose an entry").tag(nil as UUID?)
                        ForEach(model.mergeCandidates, id: \.self) { id in
                            Text(mergeEntryLabel(id)).tag(Optional(id))
                        }
                    }
                    Button("Compare selected entries") { model.beginMergeReview() }
                        .disabled(model.mergeCandidates.count < 2 || model.mergeSurvivor == nil)
                }
                Button("Cancel comparison") { model.cancelMerge() }
            }
            .task(id: model.mergeReview?.id) {
                guard let review = model.mergeReview else { return }
                while !Task.isCancelled {
                    do { try await Task.sleep(for: .seconds(3)) } catch { return }
                    guard !Task.isCancelled, model.validateMergeReview(review) else { return }
                }
            }
        }
    }
}
#endif
