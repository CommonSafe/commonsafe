#if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
import SwiftUI

struct CheckupCategoryHeading: View {
    let title: String
    let count: Int

    var countLabel: String {
        count == 1 ? "1 entry" : "\(count) entries"
    }

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
                category
                quantity
            }
            VStack(alignment: .leading, spacing: 4) {
                category
                quantity
            }
        }
        .lineLimit(nil)
        .fixedSize(horizontal: false, vertical: true)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
        .padding(.top, 8)
    }

    private var category: some View {
        Text(title).font(.headline)
    }

    private var quantity: some View {
        Text(countLabel).monospacedDigit().foregroundStyle(.secondary)
    }
}

struct CheckupEntryLabel: View {
    let title: String

    var body: some View {
        Text(verbatim: title)
            .lineLimit(nil)
            .multilineTextAlignment(.leading)
            .fixedSize(horizontal: false, vertical: true)
    }
}
#endif
