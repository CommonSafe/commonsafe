#if os(macOS) && !COMMONSAFE_SYNTHETIC_EDITOR
import SwiftUI

struct DesktopWorkspace<Browser: View, Details: View>: View {
    let filename: String
    @Binding var query: String
    let lockVault: () -> Void
    let navigationEnabled: Bool
    let groups: [String: [EntrySummary]]?
    let browser: (String?) -> Browser
    let details: Details?
    let selectedID: UUID?
    let clearSelection: () -> Void
    @State private var group: String?

    @Environment(\.colorScheme) private var scheme
    @Environment(\.desktopPalette) private var palette

    private func header(_ layout: DesktopWorkspaceLayout) -> some View {
        HStack(spacing: 12) {
            HStack(spacing: 10) {
                Image(systemName: "lock")
                    .foregroundStyle(.blue)
                    .frame(width: 30, height: 30)
                    .background(.blue.opacity(0.18), in: RoundedRectangle(cornerRadius: 8))
                    .accessibilityHidden(true)
                if layout != .narrow {
                    Text("CommonSafe").font(.system(size: 17, weight: .bold))
                }
            }
            .padding(.leading, 16)
            .frame(width: layout.navigationWidth ?? 44, alignment: .leading)
            if layout == .narrow && details == nil {
                groupMenu.disabled(!navigationEnabled)
            }
            TextField("Search titles", text: $query, prompt: Text("Search titles").foregroundColor(palette.supporting))
                .accessibilityIdentifier("titleSearch")
                .textFieldStyle(.plain)
                .autocorrectionDisabled()
                .modifier(DesktopSearchChrome())
                .disabled(!navigationEnabled)
            if layout == .narrow {
                DesktopVaultSelector(filename: filename, compact: true, switchVault: lockVault)
                Button("Lock vault", systemImage: "lock") { lockVault() }
                    .labelStyle(.iconOnly)
                    .accessibilityLabel("Lock vault")
                    .help("Lock vault")
                    .controlSize(.large)
                    .padding(.trailing, 12)
            } else {
                Button("Lock vault", systemImage: "lock") { lockVault() }
                    .controlSize(.large)
                    .padding(.trailing, 12)
            }
        }
        .frame(minHeight: 63)
        .background(palette.rail)
    }

    private func sidebar(width: CGFloat, navigationEnabled: Bool) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                DesktopVaultSelector(filename: filename, compact: false, switchVault: lockVault)
                separator
                DesktopSectionTitle(title: "Views")
                groupButton(nil).disabled(!navigationEnabled)
                DesktopSectionTitle(title: "Groups")
                LazyVStack(alignment: .leading, spacing: 4) {
                    ForEach(groups?.keys.sorted() ?? [], id: \.self) { path in
                        groupButton(path).disabled(!navigationEnabled)
                    }
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 14)
        }
        .frame(width: width, alignment: .leading)
        .frame(maxHeight: .infinity, alignment: .top)
        .background(palette.rail)
    }

    private var separator: some View {
        Rectangle().fill(palette.border).frame(height: 1).accessibilityHidden(true)
    }

    private var groupMenu: some View {
        Menu {
            Button("All entries") { chooseGroup(nil) }
            ForEach(groups?.keys.sorted() ?? [], id: \.self) { path in
                Button(path) { chooseGroup(path) }
            }
        } label: {
            Label("Groups", systemImage: "sidebar.left").labelStyle(.iconOnly)
        }
        .accessibilityLabel("Groups")
        .help("Choose a group")
    }

    private func groupButton(_ path: String?) -> some View {
        let title = path ?? listPresentation.sidebarRootTitle
        return Button {
            chooseGroup(path)
        } label: {
            DesktopNavigationLabel(title: title, symbol: path == nil ? "tray.full" : "folder",
                                   count: navigationCount(for: path), selected: group == path)
        }
        .buttonStyle(.plain)
        .help(title)
        .accessibilityAddTraits(group == path ? .isSelected : [])
    }

    private func chooseGroup(_ path: String?) {
        guard navigationEnabled else { return }
        let visibleIDs = path.map { groups?[$0]?.map(\.id) ?? [] }
        if !DesktopListPresentation.retainsSelection(selectedID, in: visibleIDs) { clearSelection() }
        group = path
    }

    private func navigationCount(for path: String?) -> Int? {
        guard let groups else { return nil }
        if let path { return groups[path]?.count }
        return groups.values.reduce(0) { $0 + $1.count }
    }

    private var listPresentation: DesktopListPresentation {
        DesktopListPresentation(isSearching: !query.isEmpty, hasSelectedGroup: group != nil)
    }

    private var entryCount: Int? {
        listPresentation.entryCount(
            groupSizes: groups?.values.lazy.map(\.count),
            selectedSize: group.flatMap { groups?[$0]?.count }
        )
    }

    private var entries: some View {
        VStack(spacing: 0) {
            DesktopListHeader(title: listPresentation.title,
                              countLabel: DesktopListPresentation.countLabel(for: entryCount))
            separator
            browser(group)
        }
        .frame(minWidth: 0, maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(scheme == .dark ? Color(red: 0.133, green: 0.145, blue: 0.165) : Color.white)
    }

    private var detailPane: some View {
        Group {
            if let details {
                details
            } else {
                VStack(spacing: 0) {
                    DesktopDetailBar { EmptyView() }
                    ContentUnavailableView("Select an entry", systemImage: "rectangle.split.2x1")
                }
            }
        }
        .frame(minWidth: 0, maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(palette.detail)
    }

    var body: some View {
        GeometryReader { geometry in
            let layout = DesktopWorkspaceLayout(width: geometry.size.width)
            let panes = layout.panes(hasDetails: details != nil)
            VStack(spacing: 0) {
                header(layout)
                separator
                HStack(spacing: 0) {
                    if let navigationWidth = layout.navigationWidth {
                        sidebar(width: navigationWidth,
                                navigationEnabled: navigationEnabled &&
                                    (layout.showsBothContentPanes || details == nil))
                        Rectangle().fill(palette.border).frame(width: 1).accessibilityHidden(true)
                    }
                    if panes != .detail {
                        entries.frame(width: layout.listWidth(in: geometry.size.width))
                            .disabled(!navigationEnabled)
                    }
                    if panes == .split {
                        Rectangle().fill(palette.border).frame(width: 1).accessibilityHidden(true)
                    }
                    if panes != .list {
                        detailPane
                    }
                }
            }
        }
        .onChange(of: query) { _, _ in group = nil }
    }
}
#endif
