#if os(macOS)
import SwiftUI

enum DesktopWorkspaceLayout: Equatable {
    case spacious
    case regular
    case compact
    case narrow

    init(width: CGFloat) {
        if width >= 1280 {
            self = .spacious
        } else if width >= 1000 {
            self = .regular
        } else if width >= 700 {
            self = .compact
        } else {
            self = .narrow
        }
    }

    var navigationWidth: CGFloat? {
        switch self {
        case .spacious: 250
        case .regular: 215
        case .compact: 185
        case .narrow: nil
        }
    }

    var showsBothContentPanes: Bool {
        self == .spacious || self == .regular
    }

    enum Panes {
        case list, detail, split
    }

    func panes(hasDetails: Bool) -> Panes {
        if showsBothContentPanes { return .split }
        return hasDetails ? .detail : .list
    }
}

struct DesktopListPresentation {
    let isSearching: Bool
    let hasSelectedGroup: Bool

    var title: String {
        if isSearching { return "Search results" }
        return hasSelectedGroup ? "Entries" : "All entries"
    }

    var sidebarRootTitle: String {
        isSearching ? "All results" : "All entries"
    }

    // A missing selection in available results is zero. Unavailable results have no count.
    func entryCount<Counts: Sequence>(groupSizes: Counts?, selectedSize: Int?) -> Int?
        where Counts.Element == Int {
        guard let groupSizes else { return nil }
        return hasSelectedGroup ? (selectedSize ?? 0) : groupSizes.reduce(0, +)
    }

    static func countLabel(for count: Int?) -> String? {
        count.map { $0 == 1 ? "1 entry" : "\($0) entries" }
    }
}

struct DesktopListHeader: View {
    let title: String
    let countLabel: String?
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast

    private var secondaryText: Color {
        scheme == .light && contrast == .standard ? .primary.opacity(0.7) : .secondary
    }

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack {
                heading
                Spacer(minLength: 0)
                count
            }
            VStack(alignment: .leading, spacing: 4) {
                heading
                count
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, 20)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, minHeight: 64, alignment: .leading)
    }

    private var heading: some View {
        Text(title).font(.title2.bold()).accessibilityAddTraits(.isHeader)
    }

    @ViewBuilder private var count: some View {
        if let countLabel {
            Text(countLabel).monospacedDigit().foregroundStyle(secondaryText)
        }
    }
}
#endif
