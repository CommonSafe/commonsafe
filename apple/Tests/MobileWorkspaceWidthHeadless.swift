import os
import SwiftUI

@main
struct MobileWorkspaceWidthHeadless {
    @MainActor
    static func main() {
        for width: CGFloat in [320, 390, 507, 768, 834, 1024, 1366] {
            for expanded in [false, true] {
                let measured = OSAllocatedUnfairLock(initialState: CGFloat.zero)
                let workspace = Color.clear
                    .modifier(MobileWorkspaceWidth(expanded: expanded))
                    .background {
                        GeometryReader { geometry in
                            record(geometry.size.width, in: measured)
                        }
                    }
                    .frame(width: width, height: 300)
                ImageRenderer(content: workspace).render { _, _ in
                    // Layout measurements are recorded by the view; drawing is unnecessary.
                }
                let actual = measured.withLock { $0 }
                let expected = expanded ? width : min(width, 480)
                precondition(abs(actual - expected) <= 0.5,
                             "Workspace width: \(actual), expected \(expected)")
            }
        }
        print("PASS 14 actual mobile workspace width layouts")
        checkPaneTransitions()
    }

    private static func checkPaneTransitions() {
        func check(_ width: CGFloat, _ height: CGFloat, _ expected: CGFloat?) {
            let layout = MobilePaneLayout(size: CGSize(width: width, height: height))
            precondition(layout.listWidth == expected)
            precondition(layout.showsList(selected: false))
            precondition(layout.showsList(selected: true) == (expected != nil))
        }
        check(390, 844, nil)
        check(956, 440, nil)
        check(507, 744, nil)
        check(799, 600, nil)
        check(800, 600, 305)
        check(1024, 1024, nil)
        check(1024, 768, 317)
        check(1180, 820, 366)
        check(820, 1180, nil)
        check(1366, 1024, 405)
        check(1024, 1366, nil)
        check(1194, 834, 370)
        check(600, 834, nil)
        print("PASS compact, split window and rotation transitions at 13 available sizes")
    }

    private static func record(_ width: CGFloat, in measured: OSAllocatedUnfairLock<CGFloat>) -> Color {
        measured.withLock { $0 = width }
        return .clear
    }
}
