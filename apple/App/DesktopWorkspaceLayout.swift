#if os(macOS)
import CoreGraphics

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
}
#endif
