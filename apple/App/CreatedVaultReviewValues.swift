#if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
import Foundation

enum ImportFixture: UInt32, CaseIterable, Identifiable {
    case csv = 1, tsv, chrome, firefox, apple, malformed
    case storedWorkbook, deflatedWorkbook, malformedWorkbook, authenticator

    var id: Self { self }
    var usesMapping: Bool { self == .csv || self == .tsv || self == .malformed }
    var isWorkbook: Bool { self == .storedWorkbook || self == .deflatedWorkbook || self == .malformedWorkbook }
    var label: String {
        switch self {
        case .csv: "Generic CSV"
        case .tsv: "Generic TSV"
        case .chrome: "Chrome CSV"
        case .firefox: "Firefox CSV"
        case .apple: "Apple Passwords CSV"
        case .malformed: "Malformed CSV fixture"
        case .storedWorkbook: "XLSX workbook (Stored)"
        case .deflatedWorkbook: "XLSX workbook (Deflate)"
        case .malformedWorkbook: "Refused XLSX fixture"
        case .authenticator: "Authenticator multipart fixture"
        }
    }
}

enum ImportPreset: UInt32, CaseIterable, Identifiable {
    case detect, chrome, firefox, apple

    var id: Self { self }
    var label: String {
        switch self {
        case .detect: "Detect from headers"
        case .chrome: "Chrome"
        case .firefox: "Firefox"
        case .apple: "Apple Passwords"
        }
    }
}

enum ImportColumn: UInt8, CaseIterable, Identifiable {
    case ignore, title, url, username, password, notes, recoveryCode, otherInfo

    var id: Self { self }
    var label: String {
        switch self {
        case .ignore: "Skip this column"
        case .title: "Title"
        case .url: "Website"
        case .username: "Username"
        case .password: "Password"
        case .notes: "Notes"
        case .recoveryCode: "Recovery code (protected)"
        case .otherInfo: "Other information"
        }
    }
}

struct ImportPreviewRow: Identifiable {
    let id: UInt32
    let flags: UInt32

    var blocked: Bool { flags & 1 != 0 }
    var literal: Bool { flags & 2 != 0 }
    var separate: Bool { flags & 4 != 0 }
    var explanations: [String] {
        var items: [String] = []
        if blocked { items.append("Unsupported or incomplete") }
        if literal { items.append("Confirm literal text") }
        if separate { items.append("Confirm a separate entry") }
        if flags & 8 != 0 { items.append("Source address kept as inactive metadata") }
        if flags & 16 != 0 { items.append("Source timestamps unknown") }
        if flags & 32 != 0 { items.append("Protected values hidden") }
        if flags & 64 != 0 { items.append("Formula · Skip") }
        if flags & 128 != 0 { items.append("Numeric cell · Skip") }
        if flags & 256 != 0 { items.append("Missing mapped cell · Skip") }
        if flags & 512 != 0 { items.append("Explicit empty text") }
        return items
    }

    var choice: UInt8 { 1 | (literal ? 2 : 0) | (separate ? 4 : 0) }
}

struct ImportSheetName: Identifiable {
    let id: UInt32
    let exact: Data
    let label: String

    init?(id: UInt32, exact: Data) {
        guard let label = String(data: exact, encoding: .utf8) else { return nil }
        self.id = id
        self.exact = exact
        self.label = label
    }
}

struct CreatedImportDecisions {
    var picks: Set<UInt32> = [] { didSet { confirmed = false } }
    var literalAcknowledged: Set<UInt32> = [] { didSet { confirmed = false } }
    var separateAcknowledged: Set<UInt32> = [] { didSet { confirmed = false } }
    var confirmed = false

    func unresolvedCount(in rows: [ImportPreviewRow]) -> Int {
        let picked = rows.filter { picks.contains($0.id) }
        return picks.count - picked.count + picked.filter { row in
            row.blocked || (row.literal && !literalAcknowledged.contains(row.id))
                || (row.separate && !separateAcknowledged.contains(row.id))
        }.count
    }

    func choices(for rows: [ImportPreviewRow]) -> [UInt8] {
        rows.map { picks.contains($0.id) && !$0.blocked ? $0.choice : 0 }
    }
}

struct MergeConflict: Identifiable {
    let id: UInt32
    let kind: UInt32
    let label: String
    var sources: [UUID]
}

struct MergeConflictList {
    private(set) var items: [MergeConflict] = []

    mutating func append(row: UInt32, kind: UInt32, name: String, source: UUID?) {
        if let last = items.indices.last, items[last].id == row, let source {
            items[last].sources.append(source)
            return
        }
        let label = switch kind {
        case 1: "Sign-in details and two-factor setup"
        case 2: "Notes"
        default: name
        }
        items.append(MergeConflict(id: row, kind: kind, label: label, sources: source.map { [$0] } ?? []))
    }

    func unresolvedCount(choices: [UInt32: UUID], notesReviewed: Bool, noteByteCount: @autoclosure () -> Int) -> Int {
        items.filter { conflict in
            if conflict.kind == 2 { return !notesReviewed || noteByteCount() > 4096 }
            guard let source = choices[conflict.id] else { return true }
            return !conflict.sources.contains(source)
        }.count
    }
}

struct MergeRowKey: Hashable {
    let kind: UInt32
    let name: Data
    let label: String

    init?(kind: UInt32, name: Data) {
        guard let text = String(data: name, encoding: .utf8) else { return nil }
        self.kind = kind
        self.name = name
        self.label = Self.displayLabel(kind: kind, text: text)
    }

    init(kind: UInt32, name: String) {
        self.kind = kind
        self.name = Data(name.utf8)
        self.label = Self.displayLabel(kind: kind, text: name)
    }

    private static func displayLabel(kind: UInt32, text: String) -> String {
        switch (kind, text) {
        case (0, "UserName"): "Username"
        case (0, "otp"): "Two-factor setup"
        default: text
        }
    }
}

struct MergeCellKey: Hashable {
    let row: MergeRowKey
    let source: UUID
}

struct MergeCell {
    let flags: UInt32
    let equalityGroup: UInt32
    let byteCount: Int
    let metadata: String

    var present: Bool { flags & 1 != 0 }
    var protected: Bool { flags & 2 != 0 }
    var canReveal: Bool { flags & 4 != 0 }
}

struct MergeComparison {
    var order: [MergeRowKey] = []
    var cells: [MergeRowKey: [UUID: MergeCell]] = [:]

    mutating func insert(_ cell: MergeCell, row: MergeRowKey, source: UUID) {
        if cells[row] == nil { order.append(row) }
        cells[row, default: [:]][source] = cell
    }
}

enum CheckupKind: UInt32, CaseIterable {
    case duplicate = 1, reuse, missing, expired, http, upcoming, passwordPattern, unavailable

    var title: String {
        switch self {
        case .duplicate: "Possible duplicates"
        case .reuse: "Reused passwords"
        case .missing: "Missing or ambiguous information"
        case .expired: "Expired"
        case .http: "Unencrypted HTTP links"
        case .upcoming: "Upcoming expiry"
        case .passwordPattern: "Password observations"
        case .unavailable: "Checks unavailable"
        }
    }
}

struct CheckupFinding {
    let kind: CheckupKind
    let group: UInt32
    let entry: UUID
    let flags: UInt32

    var reasons: [String] {
        let labels: [String]
        switch kind {
        case .passwordPattern: labels = ["Fewer than 8 characters", "One repeated character", "Short repeated block"]
        case .unavailable: labels = ["Unsupported or ambiguous URL", "Password pattern check unavailable"]
        default: return []
        }
        return labels.enumerated().compactMap { index, label in flags & (1 << index) != 0 ? label : nil }
    }
}

struct CreatedCheckup {
    let id = UUID()
    let session: UInt64
    let revision: UInt64
    let findings: [CheckupFinding]

    var duplicateGroups: [[UUID]] {
        let groups = Dictionary(grouping: findings.filter { $0.kind == .duplicate }, by: \.group)
        return groups.keys.sorted().map { groups[$0, default: []].map(\.entry) }
    }
}
#endif
