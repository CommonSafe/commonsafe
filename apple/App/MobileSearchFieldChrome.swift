import SwiftUI

struct MobileSearchFieldChrome: ViewModifier {
    var embeddedControls = false
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        HStack(spacing: 8) {
            if !embeddedControls {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(contrast == .increased ? HierarchicalShapeStyle.primary : .secondary)
                    .accessibilityHidden(true)
            }
            content
                .frame(minHeight: 44)
        }
        .padding(.horizontal, embeddedControls ? 6 : 14)
        .padding(.vertical, embeddedControls ? 6 : 4)
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .background(.quaternary, in: Capsule())
    }
}

struct MobileSearchPill: View {
    let filename: String
    @Binding var query: String
    let searching: FocusState<Bool>.Binding
    let groups: () -> Void
    let vault: () -> Void
    @ScaledMetric(relativeTo: .body) private var lineHeight: CGFloat = 24

    var body: some View {
        HStack(spacing: 4) {
            Button(action: groups) {
                Image(systemName: "line.3.horizontal").frame(width: 44, height: 44).contentShape(Rectangle())
            }
            .accessibilityLabel("Groups")
            TextField("Search titles", text: $query)
                .accessibilityIdentifier("titleSearch")
                .accessibilityLabel("Search titles")
                .textFieldStyle(.plain)
                .autocorrectionDisabled()
                #if os(iOS)
                .textInputAutocapitalization(.never)
                #endif
                .focused(searching)
                .submitLabel(.search)
                .onSubmit { searching.wrappedValue = false }
                .frame(minHeight: max(44, lineHeight))
            if !query.isEmpty {
                Button { query = "" } label: {
                    Image(systemName: "xmark.circle.fill").frame(width: 44, height: 44)
                }
                .accessibilityLabel("Clear search")
            }
            Button(action: vault) {
                Text(String(filename.prefix(1)).uppercased())
                    .font(.headline).lineLimit(1).minimumScaleFactor(0.6)
                    .frame(width: 44, height: 44)
                    .background(Color.accentColor.opacity(0.15), in: Circle())
                    .overlay(Circle().strokeBorder(.primary))
                    .contentShape(Circle())
            }
            .accessibilityLabel("Active vault")
            .accessibilityValue(Text(verbatim: filename))
            .accessibilityHint("Shows how to lock and manage vaults.")
        }
        .buttonStyle(.plain)
        .modifier(MobileSearchFieldChrome(embeddedControls: true))
    }
}
