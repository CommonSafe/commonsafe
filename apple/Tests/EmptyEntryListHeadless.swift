import SwiftUI
import UIKit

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
                    let light = check(label, width: width, size: size, scheme: .light)
                    let dark = check(label, width: width, size: size, scheme: .dark)
                    precondition(light.size == dark.size && light.pixels != dark.pixels,
                                 "Expected stable geometry and adaptive ink for \(label), \(width), \(size)")
                    cases += 1
                }
            }
        }
        precondition(cases == 40)
        print("PASS \(cases) iOS empty entry list geometry cases in light and dark")
    }

    private static func check(
        _ label: String, width: CGFloat, size: DynamicTypeSize, scheme: ColorScheme
    ) -> (size: CGSize, pixels: Data) {
        func render(_ view: some View, height: CGFloat? = nil) -> UIImage {
            let renderer = ImageRenderer(content: view.dynamicTypeSize(size).environment(\.colorScheme, scheme))
            renderer.proposedSize = ProposedViewSize(width: width, height: height)
            guard let image = renderer.uiImage else { preconditionFailure("Could not render label") }
            return image
        }

        let message = Text(label).modifier(EmptyEntryListStyle())
        let reference = render(Text(label).font(.callout)).size
        let image = render(message)
        let ideal = image.size
        let constrained = render(message.lineLimit(1), height: 24).size
        let context = "\(label), width \(width), \(size)"
        precondition(ideal.width > 0 && ideal.width <= width && ideal.height > 0, context)
        precondition(ideal == reference && constrained == ideal, context)
        if label == "No matching titles" && width == 192 && size == .accessibility5 {
            precondition(ideal.height > render(Text(label).font(.callout).lineLimit(1)).size.height, context)
        }
        guard let pixels = image.pngData() else { preconditionFailure(context) }
        return (ideal, pixels)
    }
}
