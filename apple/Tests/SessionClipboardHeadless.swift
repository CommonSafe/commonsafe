@main
struct SessionClipboardHeadless {
    @MainActor
    static func main() throws {
        try checkSessions()
        checkClipboard()
    }

    private static func checkSessions() throws {
        let fixture = try Data(contentsOf: URL(fileURLWithPath: "fixtures/totp.kdbx"))
        let prepare = VaultSession.prepareUnlock(password: "commonsafe-test")!
        let first = prepare(fixture)!
        let wrongPassword = VaultSession.prepareUnlock(password: "Fictional wrong password")!
        precondition(wrongPassword(fixture) == nil)
        let second = VaultSession(database: fixture, password: "commonsafe-test")!
        defer { commonsafe_lock(second.handle) }
        let entry = first.entriesByGroup(matching: "Authenticator")!.values.joined().first!
        let other = second.entriesByGroup(matching: "Authenticator")!.values.joined().first!
        precondition(entry.id == other.id && entry.title == other.title)
        precondition(first.handle != second.handle)
        precondition(first.details(for: entry.id) != nil)
        precondition(first.password(for: entry.id) != nil)
        let code = first.oneTimeCode(for: entry.id, at: 59).1!
        precondition(!code.isCurrent(at: 58) && code.isCurrent(at: 59))
        precondition(!code.isCurrent(at: TimeInterval(code.expiry)))
        commonsafe_lock(first.handle)
        precondition(first.entriesByGroup(matching: "") == nil)
        precondition(first.details(for: entry.id) == nil)
        precondition(first.password(for: entry.id) == nil)
        precondition(first.oneTimeCode(for: entry.id, at: 59).1 == nil)
        precondition(second.oneTimeCode(for: entry.id, at: 59).1 == code)
        let reopened = VaultSession(database: fixture, password: "commonsafe-test")!
        defer { commonsafe_lock(reopened.handle) }
        precondition(reopened.handle != first.handle && reopened.handle != second.handle)
        precondition(reopened.oneTimeCode(for: entry.id, at: 59).1 == code)
        precondition(first.password(for: entry.id) == nil)
        print("PASS Swift session wrappers reject locked handles across same-entry reopen and isolate another session")
    }

    @MainActor
    private static func checkClipboard() {
        let prefix = "org.commonsafe.headless."
        guard let rawName = ProcessInfo.processInfo.environment["COMMONSAFE_TEST_PASTEBOARD"],
              rawName.hasPrefix(prefix), UUID(uuidString: String(rawName.dropFirst(prefix.count))) != nil else {
            preconditionFailure("A private test pasteboard name is required.")
        }
        let name = NSPasteboard.Name(rawName)
        precondition(name != .general)
        let board = NSPasteboard(name: name)
        defer {
            CredentialClipboard.clearTestCopyOnLock()
            board.releaseGlobally()
        }
        var expirations: [@MainActor () -> Void] = []
        func copy(_ value: String) {
            precondition(CredentialClipboard.copyTestPassword(value) { expirations.append($0) })
        }

        copy("fixture A")
        copy("fixture B")
        expirations[0]()
        precondition(board.string(forType: .string) == "fixture B")
        expirations[1]()
        precondition(board.string(forType: .string) == nil)

        copy("fixture C")
        board.clearContents()
        precondition(board.setString("fixture C", forType: .string))
        expirations[2]()
        CredentialClipboard.clearTestCopyOnLock()
        precondition(board.string(forType: .string) == "fixture C")

        copy("fixture D")
        CredentialClipboard.clearTestCopyOnLock()
        precondition(board.string(forType: .string) == nil)
        print("PASS private Mac pasteboard expiry and lock clear only the exact owned copy")
    }
}
