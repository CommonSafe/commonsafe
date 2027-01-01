import SwiftUI

#if !COMMONSAFE_SYNTHETIC_EDITOR
struct EntrySelection {
    let entry: EntrySummary
    let details: EntryDetails
    var revealedPassword: String?
    var oneTimeCode: OneTimeCode?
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
                                .font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
                                .padding(.horizontal, 20).padding(.vertical, 10)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(.primary.opacity(0.035))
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
            HStack(spacing: 12) {
                EntryMonogram(title: entry.displayTitle, size: 36)
                Text(entry.displayTitle).font(.system(size: 14, weight: .semibold)).lineLimit(1)
            }
            .padding(.horizontal, 20)
            .frame(maxWidth: .infinity, minHeight: 64, alignment: .leading)
            .background(selected ? Color.accentColor.opacity(0.22) : .clear)
            .overlay(alignment: .leading) {
                if selected { Rectangle().fill(Color.accentColor).frame(width: 3) }
            }
            .overlay(alignment: .bottom) { Rectangle().fill(.primary.opacity(0.12)).frame(height: 1) }
            .contentShape(Rectangle())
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

#if os(macOS)
private struct EntryMonogram: View {
    let title: String
    let size: CGFloat

    var body: some View {
        Text(String(title.prefix(1)).uppercased())
            .font(.system(size: size * 0.48, weight: .bold))
            .foregroundStyle(Color.accentColor)
            .frame(width: size, height: size)
            .background(Color.accentColor.opacity(0.14), in: RoundedRectangle(cornerRadius: size / 4))
            .accessibilityHidden(true)
    }
}
#endif

struct VaultEntryDetails: View {
    enum Action {
        case back, hideCode, showCode, concealPassword, revealPassword, copyPassword
    }

    let selection: EntrySelection
    let copyStatus: String?
    let act: (Action) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            #if os(macOS)
            HStack {
                Text("Entry details").font(.headline).foregroundStyle(.secondary).accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Back to entries") { act(.back) }
            }
            .padding(.horizontal, 16)
            .frame(height: 64)
            .overlay(alignment: .bottom) { Rectangle().fill(.primary.opacity(0.12)).frame(height: 1) }
            #else
            Button("Back to entries") { act(.back) }
            #endif
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    #if os(macOS)
                    HStack(spacing: 14) {
                        EntryMonogram(title: selection.entry.displayTitle, size: 52)
                        Text(selection.entry.displayTitle)
                            .font(.system(size: 24, weight: .bold))
                            .accessibilityAddTraits(.isHeader)
                    }
                    .padding(.vertical, 14)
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
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.subheadline).foregroundStyle(.secondary)
            Text(value).font(.system(size: 15))
            Divider().padding(.top, 6)
        }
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
