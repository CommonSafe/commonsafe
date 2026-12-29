import SwiftUI

@main
struct CommonsafeApp: App {
    var body: some Scene {
        #if COMMONSAFE_SYNTHETIC_EDITOR
        Window("Commonsafe Synthetic Editor", id: "synthetic-editor") {
            SyntheticEditorView()
        }
        #else
        WindowGroup { VaultView() }
        #endif
    }
}
