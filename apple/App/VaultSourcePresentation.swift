import Foundation

struct VaultSourcePresentation {
    enum Origin { case selectedFile, bundledSample }

    let displayName: String
    let origin: Origin

    var showsSampleHint: Bool { origin == .bundledSample && displayName == "interop.kdbx" }
}
