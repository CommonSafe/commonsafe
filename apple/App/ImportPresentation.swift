#if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
import SwiftUI

extension Text {
    func importLabel() -> some View {
        lineLimit(nil)
            .multilineTextAlignment(.leading)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct ImportSectionHeading: View {
    let title: LocalizedStringKey

    var body: some View {
        Text(title)
            .font(.subheadline.weight(.semibold))
            .importLabel()
            .padding(.top, 8)
            .accessibilityAddTraits(.isHeader)
    }
}
#endif
