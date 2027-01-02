@main
struct VaultSourcePresentationHeadless {
    static func main() {
        let sameName = VaultSourcePresentation(displayName: "interop.kdbx", origin: .selectedFile)
        precondition(!sameName.showsSampleHint, "A selected file must not be labeled as the bundled sample")
        let imported = VaultSourcePresentation(displayName: "Garden.kdbx", origin: .selectedFile)
        precondition(!imported.showsSampleHint)
        let sample = VaultSourcePresentation(displayName: "interop.kdbx", origin: .bundledSample)
        precondition(sample.showsSampleHint)
        let otherSample = VaultSourcePresentation(displayName: "duplicates.kdbx", origin: .bundledSample)
        precondition(!otherSample.showsSampleHint)
        print("PASS four source-presentation cases")
    }
}
