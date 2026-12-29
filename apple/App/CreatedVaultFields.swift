#if (os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR) || (DEBUG && COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY)
import Foundation

enum EditField: UInt32, CaseIterable, Identifiable {
    case title = 1, username, url, password, notes, totp

    var id: Self { self }

    var label: String {
        switch self {
        case .title: "Title"
        case .username: "Username"
        case .url: "URL"
        case .password: "Password"
        case .notes: "Notes"
        case .totp: "Two-factor setup URI"
        }
    }
}

struct CreatedLibraryRow: Identifiable {
    let id: UUID
    let label: String
}

struct CreatedGroup: Identifiable, Equatable {
    let id: UUID
    let parent: UUID?
    let name: String
}

struct CreatedHierarchy: Equatable {
    let session: UInt64
    var groups: [CreatedGroup] = []
    var parents: [UUID: UUID] = [:]

    func label(for id: UUID) -> String {
        var paths: [UUID: String] = [:]
        var counts: [String: Int] = [:]
        // The hierarchy visitor emits each group before its descendants.
        for group in groups {
            let name = group.name.isEmpty ? "Root" : group.name
            let path = group.parent.flatMap { paths[$0] }.map { $0 + " / " + name } ?? name
            paths[group.id] = path
            counts[path, default: 0] += 1
        }
        guard let path = paths[id] else { return id.uuidString }
        return counts[path, default: 0] > 1 ? path + " [" + id.uuidString + "]" : path
    }
}

struct CreatedClassification: Equatable {
    struct Tag: Equatable {
        let source: UUID
        let text: String
    }

    let session: UInt64
    let entry: UUID
    let revision: UInt64
    let parent: UUID
    var tags: [Tag] = []
    var expiryState: UInt32?
    var expirySeconds: Int64 = 0

    var direct: [String] { tags.filter { $0.source == entry }.map(\.text) }
    var inherited: [Tag] { tags.filter { $0.source != entry } }
    var editableTags: [String] { direct.filter { $0 != "Favorite" } }
}

enum CreatedTagInputError: Error {
    case tooLarge, invalidLine, repeatedFavorite, tooMany

    var message: String {
        switch self {
        case .tooLarge: "Use up to 32 direct tags."
        case .invalidLine: "Use one tag per line. Use the favorite control for Favorite."
        case .repeatedFavorite: "Resolve duplicate Favorite tags before editing direct tags."
        case .tooMany: "Use up to 32 direct tags, including Favorite."
        }
    }
}

struct CreatedTagInput {
    let text: String

    func replacement(for classification: CreatedClassification) -> Result<[String]?, CreatedTagInputError> {
        guard text.utf8.count <= 32 * 129 else { return .failure(.tooLarge) }
        var tags = text.isEmpty ? [] : text.components(separatedBy: "\n")
        let direct = classification.direct
        guard tags != direct.filter({ $0 != "Favorite" }) else { return .success(nil) }
        guard tags.count <= 32, !tags.contains("Favorite"),
              tags.allSatisfy({ (1...128).contains($0.utf8.count) }) else { return .failure(.invalidLine) }
        let favorites = direct.indices.filter { direct[$0] == "Favorite" }
        guard favorites.count <= 1 else { return .failure(.repeatedFavorite) }
        if let position = favorites.first {
            tags.insert("Favorite", at: min(position, tags.count))
        }
        return tags.count <= 32 ? .success(tags) : .failure(.tooMany)
    }
}

struct CreatedExpiryInput {
    let date: Date
    let second: Int

    init(date: Date, second: Int) {
        self.date = date
        self.second = second
    }

    init(date: Date, calendar: Calendar = .current) {
        self.init(date: date, second: calendar.component(.second, from: date))
    }

    func timestamp(calendar: Calendar = .current) -> Int64? {
        let minute = date.timeIntervalSince1970.rounded(.down)
            - Double(calendar.component(.second, from: date))
        guard (0...59).contains(second) else { return nil }
        return Int64(exactly: minute + Double(second))
    }
}

enum CreatedExpiryEdit: String, CaseIterable, Identifiable {
    case keep = "Keep"
    case never = "Never"
    case set = "Date and time"

    var id: Self { self }
}

struct CreatedCustomField: Equatable, Identifiable {
    let id: Data
    let protected: Bool
    let name: String

    init?(id: Data, protected: Bool) {
        guard let name = String(data: id, encoding: .utf8) else { return nil }
        self.id = id
        self.protected = protected
        self.name = name
    }
}

struct CreatedCustomFields: Equatable {
    let session: UInt64
    let entry: UUID
    let revision: UInt64
    var fields: [CreatedCustomField] = []
}

struct CreatedAttachment: Equatable, Identifiable {
    let id: Data
    let size: Int
    let protected: Bool
    let name: String

    init?(id: Data, size: Int, protected: Bool) {
        guard let name = String(data: id, encoding: .utf8) else { return nil }
        self.id = id
        self.size = size
        self.protected = protected
        self.name = name
    }
}

struct CreatedAttachments: Equatable {
    let session: UInt64
    let entry: UUID
    let revision: UInt64
    var items: [CreatedAttachment] = []
}

struct CreatedEntryTarget: Equatable {
    let scope: UUID
    let session: UInt64
    let entry: UUID
    let revision: UInt64
}

enum CreatedIconChoice: Hashable {
    case clear
    case builtIn(UInt32)
    case custom(UUID)

    var label: String {
        switch self {
        case .clear: "Default icon"
        case .builtIn(let id): "Built-in icon \(id)"
        case .custom(let id): "Custom icon \(id.uuidString)"
        }
    }
}

struct CreatedIconSelection: Equatable {
    let target: CreatedEntryTarget
    let current: CreatedIconChoice
    let custom: [UUID]
}

struct CreatedHistoryVersion: Equatable, Identifiable {
    let id: Int
    let modified: Date?
}

struct CreatedHistory: Equatable {
    let target: CreatedEntryTarget
    let entryLimit: Int
    let vaultCount: Int
    let vaultLimit: Int
    let captureAvailable: Bool
    let versions: [CreatedHistoryVersion]
}

struct CreatedRecycledEntry: Equatable, Identifiable {
    let id: UUID
    let parent: UUID?
    let title: String
}

struct CreatedRecycleBin: Equatable {
    let scope: UUID
    let session: UInt64
    var revision: UInt64?
    var entries: [CreatedRecycledEntry] = []
}
#endif
