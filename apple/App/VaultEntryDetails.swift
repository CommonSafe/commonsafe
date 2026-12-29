import SwiftUI

#if !COMMONSAFE_SYNTHETIC_EDITOR
struct EntrySelection {
    let entry: EntrySummary
    let details: EntryDetails
    var revealedPassword: String?
    var oneTimeCode: OneTimeCode?
}

struct VaultEntryDetails: View {
    enum Action {
        case back, hideCode, showCode, concealPassword, revealPassword, copyPassword
    }

    let selection: EntrySelection
    let copyStatus: String?
    let act: (Action) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Button("Back to entries") { act(.back) }
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text(selection.entry.displayTitle).font(.title2)
                        .accessibilityAddTraits(.isHeader)
                    LabeledContent("Username", value: selection.details.username)
                    LabeledContent("URL", value: selection.details.url)
                    codeControls
                    passwordControls
                    if let copyStatus {
                        Text(copyStatus).font(.footnote).foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(minHeight: 160)
        }
    }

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
