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
    func body(content: Content) -> some View {
        content
            .foregroundStyle(.secondary)
            #if os(iOS)
            .font(.callout)
            .lineLimit(nil)
            .fixedSize(horizontal: false, vertical: true)
            #endif
    }
}
