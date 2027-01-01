#if os(macOS) && COMMONSAFE_SYNTHETIC_EDITOR
import SwiftUI

// Compile with App/ImportPresentation.swift only. No model or vault is needed.
@main
@MainActor
struct ImportLayoutHeadless {
    static func main() {
        for title: LocalizedStringKey in ["Source", "Destination", "Review"] {
            let heading = ImportSectionHeading(title: title)
            let compact = measure(heading, width: 160)
            let wide = measure(heading, width: 720)
            precondition(abs(compact - wide) < 1)
            print("Heading heights", compact, wide)
        }
        let explanation = "Row 18 · Fictional garden club · The volunteer schedule has a duplicate column name."
        let account = "Add Fictional account 12 · " + String(repeating: "Greenhouse", count: 8)
        for label in [explanation, account] {
            checkLabel(label, font: .body)
            checkLabel(label, font: .title2)
        }
    }

    private static func checkLabel(_ label: String, font: Font) {
        let text = Text(label).font(font)
        let presented = text.importLabel().lineLimit(1)
        var previous: CGFloat = 0
        for width: CGFloat in [720, 320, 240, 160] {
            let full = measure(text, width: width)
            let actual = measure(presented, width: width, height: 12)
            precondition(abs(actual - full) < 1, "Import text lost lines under compression")
            precondition(actual >= previous)
            previous = actual
            print("Width, full and compressed heights", width, full, actual)
        }
        precondition(previous > measure(presented, width: 720))
    }

    private static func measure(_ view: some View, width: CGFloat, height: CGFloat? = nil) -> CGFloat {
        let renderer = ImageRenderer(content: view)
        renderer.proposedSize = ProposedViewSize(width: width, height: height)
        var size = CGSize.zero
        renderer.render { dimensions, _ in size = dimensions }
        precondition(size.width > 0 && size.width <= width + 1 && size.height > 0)
        return size.height
    }
}
#endif
