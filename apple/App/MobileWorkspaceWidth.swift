import SwiftUI

struct MobileWorkspaceWidth: ViewModifier {
    let expanded: Bool

    func body(content: Content) -> some View {
        content.frame(minWidth: 240, maxWidth: expanded ? .infinity : 480)
    }
}
