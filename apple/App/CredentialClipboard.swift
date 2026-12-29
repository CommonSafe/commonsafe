import Foundation
import UniformTypeIdentifiers

#if os(macOS)
import AppKit
#else
import UIKit
#endif

@MainActor
enum CredentialClipboard {
    #if os(macOS) && DEBUG
    private static var clearCopy: (() -> Void)?

    private static var testPasteboard: NSPasteboard? {
        guard let name = ProcessInfo.processInfo.environment["COMMONSAFE_TEST_PASTEBOARD"],
              !name.isEmpty, NSPasteboard.Name(name) != .general else { return nil }
        return NSPasteboard(name: .init(name))
    }
    #endif

    static var canCopy: Bool {
        #if os(macOS) && DEBUG
        testPasteboard != nil
        #elseif os(macOS)
        false
        #else
        true
        #endif
    }

    static func copy(_ password: String) -> Bool {
        #if os(macOS) && DEBUG
        return copyTestPassword(password) { clearIfOwned in
            let deadline = ContinuousClock.now + .seconds(expirationSeconds)
            Task { @MainActor in
                do { try await ContinuousClock().sleep(until: deadline) } catch { return }
                clearIfOwned()
            }
        }
        #elseif os(macOS)
        return false
        #else
        let pasteboard: UIPasteboard
        #if DEBUG && targetEnvironment(simulator)
        if ProcessInfo.processInfo.arguments.contains("--private-test-pasteboard") {
            pasteboard = .withUniqueName()
        } else {
            pasteboard = .general
        }
        #else
        pasteboard = .general
        #endif
        pasteboard.setItems([[UTType.utf8PlainText.identifier: password]], options: [
            .localOnly: true,
            .expirationDate: Date.now.addingTimeInterval(TimeInterval(expirationSeconds))
        ])
        return true
        #endif
    }

    #if os(macOS) && DEBUG
    static func copyTestPassword(_ password: String, schedule: (@escaping @MainActor () -> Void) -> Void) -> Bool {
        guard let pasteboard = testPasteboard else { return false }
        let marker = NSPasteboard.PasteboardType("org.commonsafe.clipboard-copy")
        let token = Data(UUID().uuidString.utf8)
        let item = NSPasteboardItem()
        guard item.setString(password, forType: .string),
              item.setData(token, forType: marker),
              item.setData(Data(), forType: .init("org.nspasteboard.ConcealedType")) else {
            return false
        }
        pasteboard.clearContents()
        guard pasteboard.writeObjects([item]) else { return false }
        let changeCount = pasteboard.changeCount
        let clearIfOwned: () -> Void = {
            guard pasteboard.changeCount == changeCount,
                  pasteboard.data(forType: marker) == token,
                  pasteboard.changeCount == changeCount else { return }
            pasteboard.clearContents()
        }
        clearCopy = clearIfOwned
        schedule(clearIfOwned)
        return true
    }
    #endif

    static func clearTestCopyOnLock() {
        #if os(macOS) && DEBUG
        clearCopy?()
        clearCopy = nil
        #endif
    }

    private static var expirationSeconds: Int {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("--short-clipboard-expiry") { return 8 }
        #endif
        return 30
    }
}
