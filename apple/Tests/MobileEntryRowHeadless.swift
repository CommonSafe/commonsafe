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
    }

    @MainActor
    private static func checkEntryTypography() {
        let heading = "Moonrise Observatory weekend telescope maintenance and volunteer training schedule"
        // AppKit does not scale body text like iOS. Supply representative body sizes explicitly.
        let sizes: [(DynamicTypeSize, CGFloat)] = [(.large, 17), (.xxxLarge, 23), (.accessibility3, 40)]
        for width: CGFloat in [288, 343] {
            var previousHeight: CGFloat = 0
            for (category, points) in sizes {
                func measure(_ title: String, limit: Int?) -> CGSize {
                    NSHostingView(rootView: MobileEntryRow(title: title)
                        .lineLimit(limit)
                        .font(.system(size: points))
                        .dynamicTypeSize(category)
                        .frame(width: width)).fittingSize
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
                previousHeight = wrapped.height
            }
        }
    }
}
