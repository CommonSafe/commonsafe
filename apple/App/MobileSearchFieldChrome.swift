import SwiftUI

struct MobileSearchFieldChrome: ViewModifier {
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .foregroundStyle(contrast == .increased ? HierarchicalShapeStyle.primary : .secondary)
                .accessibilityHidden(true)
            content
                .frame(minHeight: 44)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 4)
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .background(.quaternary, in: Capsule())
    }
}
