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
        let selected = UUID()
        let other = UUID()
        precondition(DesktopListPresentation.retainsSelection(selected, in: nil))
        precondition(DesktopListPresentation.retainsSelection(selected, in: [other, selected]))
        precondition(!DesktopListPresentation.retainsSelection(selected, in: [other]))
        precondition(!DesktopListPresentation.retainsSelection(selected, in: []))
        precondition(DesktopListPresentation.retainsSelection(nil, in: []))
        checkHeader()
        checkWorkspace()
        checkLongLabels()
        print("PASS unavailable, empty, missing, zero and multi-group counts with and without search")
        print("PASS desktop list titles, sidebar labels, counts and pane selection")
        print("PASS responsive desktop layout: 10 width boundaries, rail widths and content-pane policy")
    }

    private static func layoutOnlyAction() {
        // The isolated render measures size, not user interaction.
    }

    @MainActor
    private static func checkLongLabels() {
        let long = "Community / Garden committee / Annual volunteer scheduling and shared equipment reservations"
        for scheme: ColorScheme in [.light, .dark] {
            for width: CGFloat in [165, 195, 230] {
                checkGrowth(DesktopVaultIdentity(filename: long + ".kdbx"), width, scheme)
                let selector = DesktopVaultSelector(filename: long + ".kdbx", compact: false,
                                                    switchVault: layoutOnlyAction)
                checkGrowth(selector, width, scheme)
                for selected in [false, true] {
                    let label = DesktopNavigationLabel(title: long, symbol: "folder", count: 123456, selected: selected)
                    checkGrowth(label, width, scheme)
                }
            }
            for width: CGFloat in [391, 431, 514, 520, 574, 627] {
                checkGrowth(DesktopEntryLabel(title: long, selected: true), width, scheme)
                checkGrowth(Text(long).modifier(DesktopGroupHeading()), width, scheme)
                checkGrowth(DesktopField(title: "URL", value: String(repeating: "Garden", count: 26)),
                            width - 48, scheme)
            }
        }
        print("PASS wrapped rail, row, group and field labels at default and 22 pt")
    }

    @MainActor
    private static func checkGrowth(_ view: some View, _ width: CGFloat, _ scheme: ColorScheme) {
        func height(_ font: Font?, _ contrast: ColorSchemeContrast) -> Int {
            let palette = DesktopPalette(scheme: scheme, contrast: contrast)
            let renderer = ImageRenderer(content: view.font(font)
                .environment(\.colorScheme, scheme).environment(\.desktopPalette, palette))
            renderer.proposedSize = ProposedViewSize(width: width, height: nil)
            guard let image = renderer.cgImage else { preconditionFailure("Missing label") }
            precondition(image.width <= Int(width) && image.height > 0)
            return image.height
        }
        let normal = height(nil, .standard)
        let large = height(.system(size: 22), .standard)
        precondition(large > normal, "\(type(of: view)) at \(width) did not expand: \(normal), \(large)")
        precondition(height(nil, .increased) == normal)
        precondition(height(.system(size: 22), .increased) == large)
    }

    @MainActor
    private static func checkWorkspace() {
        for width: CGFloat in [520, 699, 700, 760, 999, 1000, 1080, 1279, 1280, 1440] {
            let layout = DesktopWorkspaceLayout(width: width)
            if let list = layout.listWidth(in: width), let rail = layout.navigationWidth {
                let detail = width - list - rail - 2
                let target = width >= 1280 ? 1.12 : 1.0
                precondition(width >= 1000 && detail >= 390 && abs(list / detail - target) < 0.006)
                print("Workspace", width, "rail", rail, "list", list, "detail", detail)
            } else {
                precondition(width < 1000 && layout.listWidth(in: width) == nil)
            }
        }
        for scheme: ColorScheme in [.light, .dark] {
            for width: CGFloat in [391, 431, 520, 627] {
                checkComponents(width: width, scheme: scheme)
            }
        }
        print("PASS desktop pane proportions and eight fictional component sets")
    }

    @MainActor
    private static func checkComponents(width: CGFloat, scheme: ColorScheme) {
        func size(_ view: some View, at proposedWidth: CGFloat) -> CGSize {
            let renderer = ImageRenderer(content: view.environment(\.colorScheme, scheme))
            renderer.proposedSize = ProposedViewSize(width: proposedWidth, height: nil)
            guard let image = renderer.cgImage else { preconditionFailure("Missing desktop render") }
            precondition(image.width > 0 && image.width <= Int(proposedWidth) && image.height > 0)
            return CGSize(width: image.width, height: image.height)
        }
        let selector = DesktopVaultSelector(filename: "Fictional.kdbx", compact: true,
                                            switchVault: layoutOnlyAction)
        let compactSelector = size(selector, at: 36)
        precondition(compactSelector.width >= 34 && compactSelector.height >= 34)
        let title = "Community garden membership and weekend volunteer schedules"
        let search = size(Text("Search titles").modifier(DesktopSearchChrome()), at: width)
        precondition(search.width == width && search.height >= 42)
        let row = size(DesktopEntryLabel(title: title, selected: false), at: width)
        precondition(row.width == width && row.height >= 66)
        precondition(size(DesktopEntryLabel(title: title, selected: true), at: width) == row)
        let bar = size(DesktopDetailBar { EmptyView() }, at: width)
        precondition(bar.height == 64 && bar.width == width)
        let readActions = size(DesktopDetailCommands(back: layoutOnlyAction, edit: nil), at: width)
        let editActions = size(DesktopDetailCommands(back: layoutOnlyAction, edit: layoutOnlyAction), at: width)
        precondition(readActions == editActions)
        for editable in [false, true] {
            let editAction: (() -> Void)? = editable ? { layoutOnlyAction() } : nil
            let actions = DesktopDetailBar {
                DesktopDetailCommands(back: layoutOnlyAction, edit: editAction)
            }
            precondition(size(actions, at: width) == bar)
        }
        let short = size(DesktopDetailTitle(title: "Garden"), at: width - 48)
        precondition(size(DesktopDetailTitle(title: title + title), at: width - 48).height > short.height)
        for rail: CGFloat in [185, 215, 250] {
            let identity = DesktopVaultIdentity(filename: "Volunteer schedules and garden inventory.kdbx")
            precondition(size(identity, at: rail - 20).height >= 52)
            let label = DesktopNavigationLabel(title: title, symbol: "folder", count: 123456, selected: true)
            precondition(size(label, at: rail - 20).height >= 36)
        }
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
