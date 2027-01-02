import SwiftUI

struct MobileWorkspaceWidth: ViewModifier {
    let expanded: Bool

    func body(content: Content) -> some View {
        content.frame(minWidth: 240, maxWidth: expanded ? .infinity : 480)
    }
}

// Measure the workspace, not the screen. A short landscape phone or a
// narrow Stage Manager window still uses the single-pane navigation path.
struct MobilePaneLayout: Equatable {
    let listWidth: CGFloat?

    init(size: CGSize) {
        guard size.width >= 800, size.height >= 460, size.width > size.height else {
            listWidth = nil
            return
        }
        listWidth = min(405, max(305, (size.width * 0.31).rounded()))
    }

    var split: Bool { listWidth != nil }
    func showsList(selected: Bool) -> Bool { split || !selected }
}
