// Standalone native presentation policy test; no vault or FFI is opened.
#if os(macOS)
import CoreGraphics

@main
struct DesktopWorkspaceLayoutHeadless {
    static func main() {
        check(1440, .spacious, rail: 250, bothPanes: true)
        check(1280, .spacious, rail: 250, bothPanes: true)
        check(1279, .regular, rail: 215, bothPanes: true)
        check(1080, .regular, rail: 215, bothPanes: true)
        check(1000, .regular, rail: 215, bothPanes: true)
        check(999, .compact, rail: 185, bothPanes: false)
        check(760, .compact, rail: 185, bothPanes: false)
        check(700, .compact, rail: 185, bothPanes: false)
        check(699, .narrow, rail: nil, bothPanes: false)
        check(520, .narrow, rail: nil, bothPanes: false)
        print("PASS responsive desktop layout: 10 width boundaries, rail widths and content-pane policy")
    }

    private static func check(_ width: CGFloat, _ expected: DesktopWorkspaceLayout,
                              rail: CGFloat?, bothPanes: Bool) {
        let layout = DesktopWorkspaceLayout(width: width)
        precondition(layout == expected)
        precondition(layout.navigationWidth == rail)
        precondition(layout.showsBothContentPanes == bothPanes)
    }
}
#endif
