#if os(iOS)
import SwiftUI

// Compile with App/MobileEntryRow.swift alone for the iOS simulator.
@main
@MainActor
struct MobileGroupHeadingHeadless {
    static func main() {
        let path = "Garden Club / Community Greenhouse / Weekend Volunteers"
        for label in ["Garden", path] {
            for size: DynamicTypeSize in [.large, .xxxLarge, .accessibility3, .accessibility5] {
                let narrow = check(label, width: 257, size: size)
                let wide = check(label, width: 786, size: size)
                if label == path {
                    precondition(narrow > wide, "Long path should wrap more in the narrow list")
                }
                print(label, size, narrow, wide)
            }
        }
        print("PASS 16 mobile group heading layouts in light and dark")
    }

    private static func check(_ label: String, width: CGFloat, size: DynamicTypeSize) -> CGFloat {
        let light = render(label, width: width, size: size, scheme: .light)
        let dark = render(label, width: width, size: size, scheme: .dark)
        precondition(light.height == dark.height && light.pixels != dark.pixels,
                     "Expected stable geometry and adaptive ink for \(label), \(width), \(size)")
        return light.height
    }

    private static func render(
        _ label: String, width: CGFloat, size: DynamicTypeSize, scheme: ColorScheme
    ) -> (height: CGFloat, pixels: Data) {
        let heading = Text(label)
            .modifier(MobileGroupHeadingStyle())
            .lineLimit(1)
            .multilineTextAlignment(.center)
            .dynamicTypeSize(size)
            .environment(\.colorScheme, scheme)
        let actual = ImageRenderer(content: heading)
        actual.proposedSize = ProposedViewSize(width: width, height: 20)

        // Compare against unconstrained native text aligned with the entry title inset.
        let reference = Text(label)
            .font(.headline)
            .frame(width: width - 24, alignment: .leading)
            .padding(.horizontal, 12)
            .dynamicTypeSize(size)
            .environment(\.colorScheme, scheme)
        guard let image = actual.uiImage,
              let expected = ImageRenderer(content: reference).uiImage,
              let pixels = image.pngData() else {
            fatalError("Could not render group heading")
        }
        precondition(image.size.width == width && image.size == expected.size)
        precondition(pixels == expected.pngData(), "Heading alignment or wrapping changed at \(width), \(size)")
        return (image.size.height, pixels)
    }
}
#endif
