import SwiftUI

#if !COMMONSAFE_SYNTHETIC_EDITOR
struct EntrySelection {
    let entry: EntrySummary
    let details: EntryDetails
    var revealedPassword: String?
    var oneTimeCode: OneTimeCode?
    var editing = false

    mutating func beginEditing(ifActive: Bool, expectedID: UUID) {
        guard ifActive, entry.id == expectedID else { return }
        revealedPassword = nil
        oneTimeCode = nil
        editing = true
    }
}

struct BrowseRequest: Equatable {
    let session: UInt64
    let query: String
}
struct BrowseResult {
    let request: BrowseRequest
    let groups: [String: [EntrySummary]]?

    func excludes(_ selection: UUID) -> Bool {
        guard let groups else { return false }
        return !groups.values.joined().contains { $0.id == selection }
    }
}

// Native browse presentation; the parent owns the selection, activity, and request identity.
struct VaultBrowser: View {
    @Binding var query: String
    let group: String?
    let selectedID: UUID?
    let matchesRequest: Bool
    let groups: [String: [EntrySummary]]?
    let select: (EntrySummary) -> Void
    let activity: () -> Void
    let canAdd: Bool
    let add: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            #if os(iOS)
            TextField("Search titles", text: $query)
                .accessibilityIdentifier("titleSearch")
                .textFieldStyle(.plain)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .onChange(of: query) { _, _ in activity() }
                .modifier(MobileSearchFieldChrome())
            #endif
            if canAdd { Button("Add entry to a copy", action: add) }
            if matchesRequest, let groups {
                if groups.isEmpty {
                    Text(query.isEmpty ? "No entries" : "No matching titles")
                        .modifier(EmptyEntryListStyle())
                } else {
                    VaultEntryList(groups: groups, group: group, selectedID: selectedID, select: select)
                        .frame(minHeight: 80)
                }
            } else if matchesRequest {
                Text("Search exceeded the supported limit. Try a narrower search.").foregroundStyle(.red)
            } else {
                ProgressView()
            }
        }
    }
}

struct VaultEntryList: View {
    let groups: [String: [EntrySummary]]
    let group: String?
    let selectedID: UUID?
    let select: (EntrySummary) -> Void

    private var rowSpacing: CGFloat {
        #if os(macOS)
        0
        #else
        16
        #endif
    }

    var visiblePaths: [String] {
        guard let group else { return groups.keys.sorted() }
        return groups[group] == nil ? [] : [group]
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: rowSpacing) {
                ForEach(visiblePaths, id: \.self) { path in
                    if let entries = groups[path] {
                        Section {
                            ForEach(entries) { entry in
                                entryButton(entry)
                            }
                        } header: {
                            Text(path)
                                #if os(macOS)
                                .modifier(DesktopGroupHeading())
                                #else
                                .modifier(MobileGroupHeadingStyle())
                                #endif
                                .accessibilityAddTraits(.isHeader)
                                .accessibilityIdentifier("groupBreadcrumb")
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func entryButton(_ entry: EntrySummary) -> some View {
        #if os(macOS)
        let selected = selectedID == entry.id
        return Button {
            select(entry)
        } label: {
            DesktopEntryLabel(title: entry.displayTitle, selected: selected)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityIdentifier("entry-\(entry.id.uuidString)")
        #else
        Button {
            select(entry)
        } label: {
            MobileEntryRow(title: entry.displayTitle)
        }
        .accessibilityIdentifier("entry-\(entry.id.uuidString)")
        #endif
    }
}

struct VaultEntryDetails: View {
    enum Action {
        case back, hideCode, showCode, concealPassword, revealPassword, copyPassword, beginCopyEdit
    }

    let selection: EntrySelection
    let copyStatus: String?
    @Binding var editing: Bool
    let editContext: OrdinaryCopyContext?
    @Binding var folder: VaultCreationFolderSelection?
    @Binding var snapshot: Data
    let available: Bool
    let publication: OrdinaryPublicationScope
    let lockGeneration: UUID
    let chooseFolder: () -> Void
    let activity: () -> Void
    let act: (Action) -> Void

    var body: some View {
        if editing, let editContext {
            VaultCopyEditFlow(context: editContext, entry: selection.entry, details: selection.details,
                              folder: $folder, snapshot: $snapshot, available: available, publication: publication,
                              lockGeneration: lockGeneration, chooseFolder: chooseFolder, activity: activity,
                              done: { editing = false })
        } else {
            readOnlyDetails
        }
    }

    private var readOnlyDetails: some View {
        VStack(alignment: .leading, spacing: 12) {
            #if os(macOS)
            DesktopDetailBar {
                DesktopDetailCommands(back: { act(.back) },
                                      edit: editContext != nil ? { act(.beginCopyEdit) } : nil)
            }
            #else
            Button("Back to entries") { act(.back) }
            #endif
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    #if os(macOS)
                    DesktopDetailTitle(title: selection.entry.displayTitle)
                    ordinaryField("Username", value: selection.details.username)
                    ordinaryField("URL", value: selection.details.url)
                    #else
                    Text(selection.entry.displayTitle).font(.title2)
                        .accessibilityAddTraits(.isHeader)
                    LabeledContent("Username", value: selection.details.username)
                    LabeledContent("URL", value: selection.details.url)
                    #endif
                    codeControls
                    passwordControls
                    #if os(iOS)
                    if editContext != nil {
                        Button("Edit a copy") { act(.beginCopyEdit) }
                    }
                    #endif
                    if let copyStatus {
                        Text(copyStatus).font(.footnote).foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            #if os(macOS)
            .padding(.horizontal, 24)
            #endif
            .frame(minHeight: 160)
        }
    }

    #if os(macOS)
    private func ordinaryField(_ title: LocalizedStringKey, value: String) -> some View {
        DesktopField(title: title, value: value)
    }
    #endif

    @ViewBuilder
    private var codeControls: some View {
        if let code = selection.oneTimeCode {
            LabeledContent("Two-factor code") {
                Text(code.value).monospacedDigit()
                    .accessibilityIdentifier("oneTimeCode")
            }
            Button("Hide two-factor code") { act(.hideCode) }
        } else {
            Button("Show two-factor code") { act(.showCode) }
        }
    }

    @ViewBuilder
    private var passwordControls: some View {
        LabeledContent("Password") {
            if let revealedPassword = selection.revealedPassword {
                Text(revealedPassword.isEmpty ? "Empty" : revealedPassword)
                    .monospaced()
            } else {
                Text("Hidden")
            }
        }
        .accessibilityIdentifier("entryPassword")
        if selection.revealedPassword != nil {
            Button("Conceal password") { act(.concealPassword) }
        } else {
            Button("Reveal password") { act(.revealPassword) }
        }
        if CredentialClipboard.canCopy {
            Button("Copy password") { act(.copyPassword) }
        }
    }
}
#endif
