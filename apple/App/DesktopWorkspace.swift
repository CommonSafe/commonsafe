#if os(macOS) && !COMMONSAFE_SYNTHETIC_EDITOR
import SwiftUI

struct DesktopWorkspace<Browser: View, Details: View>: View {
    let filename: String
    @Binding var query: String
    let lockVault: () -> Void
    let groups: [String: [EntrySummary]]?
    let browser: (String?) -> Browser
    let details: Details?
    @State private var group: String?

    @Environment(\.colorScheme) private var scheme

    private var sidebarColor: Color {
        scheme == .dark ? Color(red: 0.118, green: 0.129, blue: 0.149) : Color(white: 0.95)
    }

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
                groupMenu
            }
            HStack(spacing: 12) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary).accessibilityHidden(true)
                TextField("Search titles", text: $query)
                    .accessibilityIdentifier("titleSearch")
                    .textFieldStyle(.plain)
                    .autocorrectionDisabled()
                    .font(.system(size: 15))
            }
            .padding(.horizontal, 14)
            .frame(height: 40)
            .background(.primary.opacity(0.08), in: RoundedRectangle(cornerRadius: 9))
            if layout == .narrow {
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
        .frame(height: 63)
        .background(sidebarColor)
    }

    private func sidebar(width: CGFloat, navigationEnabled: Bool) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            Label {
                VStack(alignment: .leading, spacing: 5) {
                    Text(filename).font(.headline).lineLimit(1).truncationMode(.middle).help(filename)
                    Text("Vault unlocked").font(.subheadline).foregroundStyle(.secondary)
                }
            } icon: {
                Image(systemName: "folder").foregroundStyle(.blue)
            }
            .padding(8)
            Divider()
            groupButton(nil).disabled(!navigationEnabled)
            Text("Groups").textCase(.uppercase).font(.caption.bold()).tracking(1)
                .foregroundStyle(.secondary).padding(.leading, 8).accessibilityAddTraits(.isHeader)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 4) {
                    ForEach(groups?.keys.sorted() ?? [], id: \.self) { path in
                        groupButton(path).disabled(!navigationEnabled)
                    }
                }
            }
        }
        .padding(.horizontal, 10)
        .padding(.top, 14)
        .frame(width: width, alignment: .leading)
        .frame(maxHeight: .infinity, alignment: .top)
        .background(sidebarColor)
    }

    private var groupMenu: some View {
        Menu {
            Button("All entries") { group = nil }
            ForEach(groups?.keys.sorted() ?? [], id: \.self) { path in
                Button(path) { group = path }
            }
        } label: {
            Label("Groups", systemImage: "sidebar.left").labelStyle(.iconOnly)
        }
        .accessibilityLabel("Groups")
        .help("Choose a group")
    }

    private func groupButton(_ path: String?) -> some View {
        let title = path ?? (query.isEmpty ? "All entries" : "All results")
        return Button {
            group = path
        } label: {
            Label(title, systemImage: path == nil ? "tray.full" : "folder")
                .font(.system(size: 14, weight: group == path ? .semibold : .regular))
                .lineLimit(1)
                .truncationMode(.middle)
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(group == path ? Color.accentColor.opacity(0.18) : .clear,
                            in: RoundedRectangle(cornerRadius: 6))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(title)
        .accessibilityAddTraits(group == path ? .isSelected : [])
    }

    private var listTitle: String {
        if !query.isEmpty { return "Search results" }
        return group == nil ? "All entries" : "Entries"
    }

    private var entries: some View {
        VStack(spacing: 0) {
            HStack {
                Text(listTitle)
                    .font(.title2.bold()).accessibilityAddTraits(.isHeader)
                Spacer()
                if let groups {
                    let count = group.map { groups[$0]?.count ?? 0 } ?? groups.values.reduce(0) { $0 + $1.count }
                    Text(count == 1 ? "1 entry" : "\(count) entries").foregroundStyle(.secondary)
                }
            }
            .padding(.horizontal, 20)
            .frame(height: 64)
            Divider()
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
                ContentUnavailableView("Select an entry", systemImage: "rectangle.split.2x1")
            }
        }
        .frame(minWidth: 0, maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(scheme == .dark ? Color(red: 0.098, green: 0.110, blue: 0.129) : Color(white: 0.985))
    }

    var body: some View {
        GeometryReader { geometry in
            let layout = DesktopWorkspaceLayout(width: geometry.size.width)
            VStack(spacing: 0) {
                header(layout)
                Divider()
                HStack(spacing: 0) {
                    if let navigationWidth = layout.navigationWidth {
                        sidebar(width: navigationWidth,
                                navigationEnabled: layout.showsBothContentPanes || details == nil)
                        Divider()
                    }
                    if layout.showsBothContentPanes || details == nil {
                        entries
                    }
                    if layout.showsBothContentPanes {
                        Divider()
                    }
                    if layout.showsBothContentPanes || details != nil {
                        detailPane
                    }
                }
            }
        }
        .onChange(of: query) { _, _ in group = nil }
    }
}
#endif
