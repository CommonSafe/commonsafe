import SwiftUI

// From apple/ on Apple silicon, with a booted iOS simulator:
// xcrun --sdk iphonesimulator swiftc -target arm64-apple-ios17.0-simulator -swift-version 6 \
//   App/MobileEntryRow.swift Tests/EmptyEntryListHeadless.swift -o "$TMPDIR/EmptyEntryListHeadless"
// xcrun simctl spawn booted "$TMPDIR/EmptyEntryListHeadless"
@main
@MainActor
struct EmptyEntryListHeadless {
    static func main() {
        let sizes: [DynamicTypeSize] = [.large, .xxxLarge, .accessibility3, .accessibility5]
        var cases = 0
        for label in ["No entries", "No matching titles"] {
            for width: CGFloat in [192, 257, 272, 342, 357] {
                for size in sizes {
                    check(label, width: width, size: size)
                    cases += 1
                }
            }
        }
        precondition(cases == 40)
        print("PASS \(cases) iOS empty entry list geometry cases")
    }

    private static func check(_ label: String, width: CGFloat, size: DynamicTypeSize) {
        func measure(_ view: some View, height: CGFloat? = nil) -> CGSize {
            let renderer = ImageRenderer(content: view.dynamicTypeSize(size))
            renderer.proposedSize = ProposedViewSize(width: width, height: height)
            guard let image = renderer.uiImage else { preconditionFailure("Could not render label") }
            return image.size
        }

        let message = Text(label).modifier(EmptyEntryListStyle())
        let reference = measure(Text(label).font(.callout))
        let ideal = measure(message)
        let constrained = measure(message.lineLimit(1), height: 24)
        let context = "\(label), width \(width), \(size)"
        precondition(ideal.width > 0 && ideal.width <= width && ideal.height > 0, context)
        precondition(ideal == reference && constrained == ideal, context)
        if label == "No matching titles" && width == 192 && size == .accessibility5 {
            precondition(ideal.height > measure(Text(label).font(.callout).lineLimit(1)).height, context)
        }
    }
}
