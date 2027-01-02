import SwiftUI

@main
struct StudyApp: App {
    var body: some Scene {
        WindowGroup { StudyForm() }
    }
}

struct StudyForm: View {
    private let expected = "commonsafe-corpus"
    private let explicit = ProcessInfo.processInfo.arguments.contains("--explicit-keyboard-traits")
    @State private var name = ""
    @State private var first = ""
    @State private var second = ""
    @State private var result = "Not checked"
    @FocusState private var confirmationFocused: Bool

    var body: some View {
        ScrollView {
            GroupBox("Disposable synthetic form") {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Fictional disposable inputs only").font(.headline)
                    TextField("Vault name", text: $name)
                        .textFieldStyle(.roundedBorder).accessibilityIdentifier("studyName")
                        .autocorrectionDisabled()
                    passwordField("Master password", value: $first, identifier: "studyFirst")
                    passwordField("Confirm master password", value: $second, identifier: "studySecond")
                        .focused($confirmationFocused)
                        .submitLabel(.done)
                        .onSubmit { confirmationFocused = false }
                    Button("Check synthetic input") {
                        let exact = first == expected && second == expected
                        result = exact ? "Both exact" :
                            "Synthetic input differs: lengths \(first.utf8.count), \(second.utf8.count); equal \(first == second)"
                    }
                    Text(result).accessibilityIdentifier("studyResult")
                }
            }
            .frame(maxWidth: 480)
            .padding(24)
        }
    }

    @ViewBuilder
    private func passwordField(_ label: String, value: Binding<String>, identifier: String) -> some View {
        if explicit {
            SecureField(label, text: value)
                .textFieldStyle(.roundedBorder).accessibilityIdentifier(identifier)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
        } else {
            SecureField(label, text: value)
                .textFieldStyle(.roundedBorder).accessibilityIdentifier(identifier)
        }
    }
}
