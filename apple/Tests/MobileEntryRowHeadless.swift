import AppKit
import SwiftUI

@main
struct MobileEntryRowHeadless {
    @MainActor
    static func main() {
        let application = NSApplication.shared
        application.setActivationPolicy(.prohibited)
        let widths: [CGFloat] = [240, 320, 390, 768]
        let titles = ["Workshop", "Library inventory with a substantially longer title"]
        for width in widths {
            for title in titles {
                let row = NSHostingView(rootView: MobileEntryRow(title: title).frame(width: width))
                let size = row.fittingSize
                precondition(size.height >= 44 && size.width <= width + 1)
            }
        }
        print("PASS 8 native mobile entry row geometry cases")
        checkEntryTypography()
        checkHeadingAppearance()
    }

    @MainActor
    private static func checkEntryTypography() {
        let heading = "Moonrise Observatory weekend telescope maintenance and volunteer training schedule"
        // AppKit does not scale body text like iOS. Supply representative body sizes explicitly.
        let sizes: [(DynamicTypeSize, CGFloat)] = [(.large, 17), (.xxxLarge, 23), (.accessibility3, 40)]
        for width: CGFloat in [288, 343] {
            var previousHeight: CGFloat = 0
            for (category, points) in sizes {
                func row(_ title: String, limit: Int?) -> some View {
                    MobileEntryRow(title: title)
                        .lineLimit(limit)
                        .font(.system(size: points))
                        .dynamicTypeSize(category)
                        .frame(width: width)
                }

                func measure(_ title: String, limit: Int?) -> CGSize {
                    NSHostingView(rootView: row(title, limit: limit)).fittingSize
                }

                let short = measure("Moon", limit: 1)
                let wrapped = measure(heading, limit: 1)
                let unrestricted = measure(heading, limit: nil)
                let minimumTextHeight = NSHostingView(rootView: Text(heading)
                    .font(.system(size: points))
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(width: width)).fittingSize.height
                precondition(wrapped.height >= minimumTextHeight + 20)
                print("Width \(width), body \(points), short \(short), wrapped \(wrapped)")
                precondition(short.height >= 44 && wrapped.height > short.height)
                precondition(wrapped == unrestricted && wrapped.height > previousHeight)
                precondition(short.width == width && wrapped.width == width)
                checkAppearance(row(heading, limit: 1), expected: wrapped)
                previousHeight = wrapped.height
            }
        }
    }

    @MainActor
    private static func checkHeadingAppearance() {
        let path = "Garden Club / Community Greenhouse / Weekend Volunteers"
        for width: CGFloat in [257, 786] {
            let heading = Text(path)
                .modifier(MobileGroupHeadingStyle())
                .lineLimit(1)
                .frame(width: width)
            let reference = Text(path)
                .font(.headline)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 12)
                .frame(width: width)
            checkAppearance(heading, expected: NSHostingView(rootView: reference).fittingSize)
        }
    }

    @MainActor
    private static func checkAppearance(_ content: some View, expected: CGSize) {
        for scheme: ColorScheme in [.light, .dark] {
            let sample = content
                .background(scheme == .dark ? Color.black : Color.white)
                .environment(\.colorScheme, scheme)
            precondition(NSHostingView(rootView: sample).fittingSize == expected)
            guard let image = ImageRenderer(content: sample).cgImage else {
                fatalError("Could not render fictional label")
            }
            let bitmap = NSBitmapImageRep(cgImage: image)
            // Sample only the title side, away from the chevron. Look for solid strokes
            // against the known backdrop without depending on exact antialiasing.
            var strokes = 0
            for column in stride(from: 12, to: bitmap.pixelsWide / 2, by: 2) {
                for line in stride(from: 0, to: bitmap.pixelsHigh, by: 2) {
                    guard let color = bitmap.colorAt(x: column, y: line)?.usingColorSpace(.genericGray) else {
                        fatalError("Could not sample label")
                    }
                    if scheme == .dark ? color.whiteComponent > 0.7 : color.whiteComponent < 0.3 {
                        strokes += 1
                    }
                }
            }
            precondition(strokes > 30, "Label lost visible strokes in \(scheme) at \(expected)")
        }
    }
}
