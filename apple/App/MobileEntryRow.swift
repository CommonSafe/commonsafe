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
    var selected = false
    @ScaledMetric(relativeTo: .footnote) private var indicatorWidth: CGFloat = 18
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        HStack(spacing: 12) {
            if !typeSize.isAccessibilitySize {
                Text(String(title.prefix(1)).uppercased())
                    .font(.headline).foregroundStyle(.primary)
                    .lineLimit(1).minimumScaleFactor(0.6)
                    .frame(width: 40, height: 40)
                    .background(Color.accentColor.opacity(0.14), in: RoundedRectangle(cornerRadius: 10))
                    .accessibilityHidden(true)
            }
            Text(title)
                .fontWeight(.semibold)
                .lineLimit(nil)
                .multilineTextAlignment(.leading)
                .accessibilityLabel(Text(verbatim: title))
                .foregroundStyle(.primary)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 8)
            Image(systemName: selected ? "checkmark" : "chevron.right")
                .font(.footnote.weight(.semibold))
                .frame(width: indicatorWidth)
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .frame(minHeight: 66)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(selected ? Color.accentColor.opacity(0.12) : .clear)
        .overlay(alignment: .leading) {
            if selected { Rectangle().fill(Color.accentColor).frame(width: 3) }
        }
        .overlay(alignment: .bottom) { Divider().padding(.leading, 12) }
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
