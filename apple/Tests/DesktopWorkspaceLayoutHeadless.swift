// Standalone native presentation policy test; no vault or FFI is opened.
#if os(macOS)
import SwiftUI

@main
struct DesktopWorkspaceLayoutHeadless {
    @MainActor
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
        checkLabels()
        checkCounts()
        checkHeader()
        print("PASS unavailable, empty, missing, zero and multi-group counts with and without search")
        print("PASS desktop list titles, sidebar labels, counts and pane selection")
        print("PASS responsive desktop layout: 10 width boundaries, rail widths and content-pane policy")
    }

    @MainActor
    private static func checkHeader() {
        let search = DesktopListPresentation(isSearching: true, hasSelectedGroup: false)
        let standard = headerHeight(search.title, count: nil, width: 432)
        precondition(standard >= 64)
        for count in [0, 1, 123456] {
            let height = headerHeight(search.title, count: count, width: 432)
            precondition(height >= 64 && abs(height - standard) < 1)
        }

        let title = "Search results for the fictional community garden and neighborhood volunteer schedule"
        let wide = headerHeight(title, count: 123456, width: 1000)
        let narrow = headerHeight(title, count: 123456, width: 240)
        let titleOnly = headerHeight(title, count: nil, width: 240)
        precondition(narrow > wide && narrow > standard)
        precondition(narrow > titleOnly, "A stacked count needs space below the wrapped heading")
        print("PASS header heights: standard \(standard), wide \(wide), narrow \(narrow), title only \(titleOnly)")
    }

    @MainActor
    private static func headerHeight(_ title: String, count: Int?, width: CGFloat) -> CGFloat {
        let header = DesktopListHeader(title: title, countLabel: DesktopListPresentation.countLabel(for: count))
        let renderer = ImageRenderer(content: header)
        renderer.proposedSize = ProposedViewSize(width: width, height: nil)
        var size = CGSize.zero
        // Measure SwiftUI's proposal without invoking the drawing closure.
        renderer.render { dimensions, _ in size = dimensions }
        precondition(size.width > 0 && size.width <= width + 1 && size.height > 0)
        return size.height
    }

    private static func check(_ width: CGFloat, _ expected: DesktopWorkspaceLayout,
                              rail: CGFloat?, bothPanes: Bool) {
        let layout = DesktopWorkspaceLayout(width: width)
        precondition(layout == expected)
        precondition(layout.navigationWidth == rail)
        precondition(layout.showsBothContentPanes == bothPanes)
        precondition(layout.panes(hasDetails: false) == (bothPanes ? .split : .list))
        precondition(layout.panes(hasDetails: true) == (bothPanes ? .split : .detail))
    }

    private static func checkCounts() {
        let unavailable: [Int]? = nil
        for searching in [false, true] {
            let all = DesktopListPresentation(isSearching: searching, hasSelectedGroup: false)
            let group = DesktopListPresentation(isSearching: searching, hasSelectedGroup: true)
            precondition(all.entryCount(groupSizes: unavailable, selectedSize: nil) == nil)
            precondition(group.entryCount(groupSizes: unavailable, selectedSize: nil) == nil)
            precondition(all.entryCount(groupSizes: [], selectedSize: nil) == 0)
            precondition(group.entryCount(groupSizes: [], selectedSize: nil) == 0)
            let sizes = [0, 1, 4]
            precondition(all.entryCount(groupSizes: sizes, selectedSize: nil) == 5)
            precondition(group.entryCount(groupSizes: sizes, selectedSize: nil) == 0)
            precondition(group.entryCount(groupSizes: sizes, selectedSize: 0) == 0)
            precondition(group.entryCount(groupSizes: sizes, selectedSize: 4) == 4)
            let unvisited = sizes.lazy.map { _ -> Int in preconditionFailure("Unexpected full scan") }
            precondition(group.entryCount(groupSizes: unvisited, selectedSize: 1) == 1)
        }
    }

    private static func checkLabels() {
        let all = DesktopListPresentation(isSearching: false, hasSelectedGroup: false)
        let group = DesktopListPresentation(isSearching: false, hasSelectedGroup: true)
        precondition(all.title == "All entries")
        precondition(group.title == "Entries")
        precondition(all.sidebarRootTitle == "All entries")
        precondition(group.sidebarRootTitle == "All entries")
        for selected in [false, true] {
            let search = DesktopListPresentation(isSearching: true, hasSelectedGroup: selected)
            precondition(search.title == "Search results")
            precondition(search.sidebarRootTitle == "All results")
        }
        precondition(DesktopListPresentation.countLabel(for: nil) == nil)
        precondition(DesktopListPresentation.countLabel(for: 0) == "0 entries")
        precondition(DesktopListPresentation.countLabel(for: 1) == "1 entry")
        precondition(DesktopListPresentation.countLabel(for: 42) == "42 entries")
    }
}
#endif
