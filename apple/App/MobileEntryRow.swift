import SwiftUI

struct MobileGroupHeadingStyle: ViewModifier {
    func body(content: Content) -> some View {
        content
            .font(.headline)
            .lineLimit(nil)
            .multilineTextAlignment(.leading)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct MobileEntryRow: View {
    let title: String

    var body: some View {
        HStack(spacing: 12) {
            Text(title)
                .lineLimit(nil)
                .multilineTextAlignment(.leading)
                .accessibilityLabel(Text(verbatim: title))
                .foregroundStyle(.primary)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 8)
            Image(systemName: "chevron.right")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .frame(minHeight: 44)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }
}

struct EmptyEntryListStyle: ViewModifier {
    #if os(macOS)
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast

    private var secondaryText: Color {
        scheme == .light && contrast == .standard ? .primary.opacity(0.7) : .secondary
    }
    #endif

    func body(content: Content) -> some View {
        content
            #if os(macOS)
            .foregroundStyle(secondaryText)
            #else
            .foregroundStyle(.secondary)
            #endif
            #if os(iOS)
            .font(.callout)
            .lineLimit(nil)
            .fixedSize(horizontal: false, vertical: true)
            #endif
    }
}
