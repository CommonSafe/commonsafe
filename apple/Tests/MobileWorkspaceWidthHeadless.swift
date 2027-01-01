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
    }

    private static func record(_ width: CGFloat, in measured: OSAllocatedUnfairLock<CGFloat>) -> Color {
        measured.withLock { $0 = width }
        return .clear
    }
}
