// Compile with CheckupPresentation.swift and -D COMMONSAFE_SYNTHETIC_EDITOR only.
#if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
import SwiftUI

@main
@MainActor
struct CheckupPresentationHeadless {
    static func main() {
        let title = "Community garden volunteer assignments"
        let single = CheckupCategoryHeading(title: title, count: 1)
        let many = CheckupCategoryHeading(title: title, count: 123456)
        precondition(single.countLabel == "1 entry")
        precondition(many.countLabel == "123456 entries")
        precondition(CheckupCategoryHeading(title: "Garden", count: 2).countLabel == "2 entries")

        let wide = height(many, width: 560)
        let stacked = height(many, width: 300)
        let wrapped = height(many, width: 156)
        print("Category heights at 560, 300, 156 pt:", wide, stacked, wrapped)
        precondition(wide == height(single, width: 560))
        precondition(wrapped > stacked && stacked > wide)
        precondition(height(many, width: 560) == wide)

        checkEntry("Fictional garden volunteers and neighborhood orchard planting assignments")
        checkEntry(String(repeating: "Moonflower", count: 7))
    }

    private static func checkEntry(_ title: String) {
        let button = Button {
            // This fictional button is measured, never activated.
        } label: { CheckupEntryLabel(title: title) }
        let wide = height(button, width: 640)
        let narrow = height(button, width: 156)
        let label = height(CheckupEntryLabel(title: title), width: 156)
        print("Entry button heights at 640, 156 pt and narrow label:", wide, narrow, label)
        precondition(narrow > wide && narrow >= label)
    }

    private static func height(_ content: some View, width: CGFloat) -> CGFloat {
        let renderer = ImageRenderer(content: content.lineLimit(1))
        renderer.proposedSize = ProposedViewSize(width: width, height: nil)
        var size = CGSize.zero
        renderer.render { dimensions, _ in size = dimensions }
        precondition(size.width > 0 && size.width <= width + 1 && size.height > 0)
        return size.height
    }
}
#endif
