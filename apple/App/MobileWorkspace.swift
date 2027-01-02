#if os(iOS) && !COMMONSAFE_SYNTHETIC_EDITOR
import SwiftUI

struct MobileWorkspace<Details: View>: View {
    let filename: String
    @Binding var query: String
    let lockVault: () -> Void
    let browser: (String?) -> VaultBrowser
    let details: Details?
    let editing: Bool
    let clearSelection: () -> Void
    @State private var layout = MobilePaneLayout(size: .zero)
    @State private var group: String?
    @State private var lastRead: UUID?
    @State private var position: MobileListPosition?
    @State private var panel: Panel?
    @State private var pendingPanel: Panel?
    @State private var keyboardPresented = false
    @FocusState private var searching: Bool
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.verticalSizeClass) private var heightClass
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast

    private var actionSurface: Color {
        if contrast == .increased { return Color(uiColor: .label) }
        return scheme == .dark ? Color(red: 146/255, green: 189/255, blue: 1) :
            Color(red: 32/255, green: 94/255, blue: 172/255)
    }

    private enum Panel { case groups, vault }

    var body: some View {
        let results = browser(group)
        HStack(spacing: 0) {
            if let panel {
                overlay(panel, groups: results.matchesRequest ? results.groups : nil)
            } else {
                if layout.showsList(selected: details != nil) {
                    list(results)
                        .frame(width: layout.listWidth)
                        .disabled(editing)
                    if layout.split { Divider() }
                }
                // The detail always occupies the same structural slot, even when
                // the list disappears. Rotation must not recreate a local draft.
                if let details {
                    VStack(alignment: .leading, spacing: 8) {
                        if !layout.split || editing {
                            lockButton.frame(maxWidth: .infinity, alignment: .trailing)
                        }
                        details
                    }
                    .padding(.horizontal, 16)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                } else if layout.split {
                    ContentUnavailableView("Select an entry", systemImage: "rectangle.split.2x1")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background {
            // Keep keyboard avoidance for the controls. Measure the full available
            // workspace so the software keyboard cannot turn portrait into split.
            GeometryReader { proxy in
                Color.clear.onChange(of: proxy.size, initial: true) { _, size in
                    layout = MobilePaneLayout(size: size)
                }
            }
            .ignoresSafeArea(.keyboard)
        }
        .onChange(of: query) { _, _ in
            group = nil
            position = nil
            lastRead = nil
            results.activity()
        }
        .onChange(of: results.selectedID) { _, selected in
            if let selected {
                pendingPanel = nil
                searching = false
                lastRead = selected
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { _ in
            keyboardPresented = true
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardDidHideNotification)) { _ in
            keyboardPresented = false
            if let requested = pendingPanel {
                pendingPanel = nil
                if !editing && layout.showsList(selected: details != nil) { panel = requested }
            }
        }
    }

    private func list(_ results: VaultBrowser) -> some View {
        let groups = results.matchesRequest ? results.groups : nil
        return VStack(alignment: .leading, spacing: 8) {
            if editing {
                Label("Editing a copy", systemImage: "pencil")
                    .font(.headline).frame(minHeight: 56).padding(.horizontal, 16)
                Text("Save or cancel before navigating.").font(.callout).padding(.horizontal, 16)
            } else {
                MobileSearchPill(filename: filename, query: $query, searching: $searching,
                                 groups: { show(.groups) }, vault: { show(.vault) })
                    .padding(.horizontal, 12)
                if heightClass == .compact || (typeSize.isAccessibilitySize && searching) {
                    HStack {
                        Text("Vault unlocked").font(.footnote)
                        Spacer()
                        lockButton
                    }
                    .padding(.horizontal, 16)
                } else {
                    summary(groups).padding(.horizontal, 16)
                }
            }
            Divider()
            results.entryList(selectedID: results.selectedID ?? lastRead, position: $position)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .background(Color(uiColor: .systemBackground))
        }
        .padding(.top, 8)
        .background(Color(uiColor: .systemGroupedBackground))
        .safeAreaInset(edge: .bottom, alignment: .trailing, spacing: 0) {
            if results.canAdd && !searching && details == nil {
                Button(action: results.add) {
                    Label("New entry", systemImage: "plus")
                        .font(.headline).padding(.horizontal, 18).frame(minHeight: 54)
                        .background(actionSurface, in: RoundedRectangle(cornerRadius: 18))
                        .foregroundStyle(Color(uiColor: .systemBackground))
                }
                .accessibilityLabel("Add entry to a copy")
                .accessibilityInputLabels(["New entry", "Add entry to a copy"])
                .accessibilityHint("Choose a folder for a new encrypted copy.")
                .padding(.trailing, 16).padding(.bottom, 8)
            }
        }
    }

    private func summary(_ groups: [String: [EntrySummary]]?) -> some View {
        let count = group.map { groups?[$0]?.count } ?? groups?.values.reduce(0) { $0 + $1.count }
        return VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(group ?? (query.isEmpty ? "All entries" : "Search results"))
                    .font(.title2.bold()).lineLimit(2).accessibilityAddTraits(.isHeader)
                Spacer(minLength: 4)
                if let count { Text(count == 1 ? "1 entry" : "\(count) entries").font(.subheadline) }
            }
            HStack {
                if !typeSize.isAccessibilitySize {
                    Text(filename).lineLimit(1).truncationMode(.middle)
                }
                Text("Vault unlocked")
                Spacer(minLength: 0)
                lockButton
            }
            .font(.footnote)
        }
    }

    private var lockButton: some View {
        Button(action: lockVault) {
            Image(systemName: "lock.fill").frame(width: 44, height: 44).contentShape(Rectangle())
        }
        .font(.body)
        .accessibilityLabel("Lock vault")
    }

    private func show(_ panel: Panel) {
        guard !editing else { return }
        // Keep the native text field mounted until its software keyboard finishes
        // resigning. Replacing the view during the keyboard transition can leave
        // UIKit accessibility and animation state waiting on a detached responder.
        if keyboardPresented {
            pendingPanel = panel
            searching = false
        } else {
            searching = false
            self.panel = panel
        }
    }

}

extension MobileWorkspace {
    private func overlay(_ active: Panel, groups: [String: [EntrySummary]]?) -> some View {
        ZStack(alignment: active == .groups ? .leading : .center) {
            Button { panel = nil } label: {
                Color.black.opacity(0.35).ignoresSafeArea()
            }
            .accessibilityHidden(true)
            VStack(spacing: 0) {
                HStack {
                    Text(active == .groups ? "Groups" : "Active vault")
                        .font(.headline).accessibilityAddTraits(.isHeader)
                    Spacer()
                    Button { panel = nil } label: {
                        Image(systemName: "xmark").frame(width: 44, height: 44)
                    }
                    .accessibilityLabel("Close")
                }
                .padding(.horizontal, 16)
                Divider()
                if active == .groups {
                    drawer(groups)
                } else {
                    ScrollView {
                        VStack(spacing: 16) {
                            Text(filename).font(.headline).fixedSize(horizontal: false, vertical: true)
                            Text("Lock this vault to return to the vault chooser.")
                            Button("Lock and manage vaults", action: lockVault)
                                .buttonStyle(.borderedProminent).controlSize(.large)
                        }
                        .padding()
                    }
                    .scrollBounceBehavior(.basedOnSize)
                    .frame(maxHeight: 320)
                }
            }
            .frame(maxWidth: active == .groups ? layout.listWidth ?? 360 : 360)
            .background(.background, in: RoundedRectangle(cornerRadius: 18))
            .padding(.trailing, active == .groups && !layout.split ? 24 : 16)
            .padding(.leading, active == .groups ? 0 : 16)
            .accessibilityElement(children: .contain)
            .accessibilityAddTraits(.isModal)
            .accessibilityAction(.escape) { panel = nil }
        }
    }

    private func drawer(_ groups: [String: [EntrySummary]]?) -> some View {
        ScrollView {
            LazyVStack(spacing: 4) {
                groupButton(nil, groups: groups)
                ForEach(groups?.keys.sorted() ?? [], id: \.self) { path in
                    groupButton(path, groups: groups)
                }
            }
            .padding(12)
        }
    }

    private func groupButton(_ path: String?, groups: [String: [EntrySummary]]?) -> some View {
        let title = path ?? (query.isEmpty ? "All entries" : "All results")
        return Button {
            guard !editing else { return }
            if let path, let selected = browser(group).selectedID,
               groups?[path]?.contains(where: { $0.id == selected }) != true {
                clearSelection()
            }
            if group != path {
                lastRead = nil
                position = nil
            }
            group = path
            panel = nil
        } label: {
            HStack {
                Image(systemName: path == nil ? "tray" : "folder")
                Text(title).multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
                Spacer()
                if path == group { Image(systemName: "checkmark") }
            }
            .padding(.horizontal, 12).frame(minHeight: 44)
            .background(path == group ? Color.accentColor.opacity(0.12) : .clear,
                        in: RoundedRectangle(cornerRadius: 10))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: title))
        .accessibilityAddTraits(path == group ? .isSelected : [])
    }
}
#endif
