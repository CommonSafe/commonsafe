extension SyntheticSyncHeadless {
    @MainActor
    static func checkAttachmentRequestOwnership() async {
        let imports = CreatedAttachmentImports()
        let before = CreatedAttachments(session: 1, entry: UUID(), revision: 1)
        let after = CreatedAttachments(session: 2, entry: before.entry, revision: before.revision)
        let url = URL(fileURLWithPath: "/private/tmp/fictional-attachment-ownership.bin")
        let request = imports.begin(before, selection: nil) { $0 == before && $1 == nil }!
        let refused = await imports.complete(request, url: url, load: { _ in
            await MainActor.run {
                imports.invalidate()
                precondition(!imports.hasPendingRequest)
                precondition(imports.begin(after, selection: nil) { _, _ in true } == nil)
            }
            return Data([7])
        }, validate: { $0 == before && $1 == nil }, finish: { _ in
            preconditionFailure("A revoked import must not publish or report a result.")
        })
        precondition(!refused && !imports.hasPendingRequest)

        let fresh = imports.begin(after, selection: nil) { $0 == after && $1 == nil }!
        imports.cancel(request)
        precondition(imports.hasPendingRequest)
        let accepted = await imports.complete(fresh, url: url, load: { _ in Data([8]) },
                                              validate: { $0 == after && $1 == nil }, finish: { intake in
            guard case .loaded(let file) = intake else {
                preconditionFailure("The fresh request must complete with the new fixture bytes.")
            }
            precondition(file.inventory == after && file.bytes == Data([8]) && !file.replacing && file.isProtected)
            return true
        })
        precondition(accepted && !imports.hasPendingRequest)
        print("PASS revoked in-flight attachment cannot apply or block a fresh request after it settles")
    }
}
