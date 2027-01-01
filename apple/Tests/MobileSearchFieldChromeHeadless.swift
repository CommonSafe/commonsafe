import AppKit
import SwiftUI

@main
struct MobileSearchFieldChromeHeadless {
    @MainActor
    static func main() {
        let application = NSApplication.shared
        application.setActivationPolicy(.prohibited)
        for width: CGFloat in [240, 320, 390, 768] {
            for query in ["", "Community garden scheduling"] {
                for points: CGFloat in [17, 36] {
                    let field = TextField("Search titles", text: .constant(query))
                        .textFieldStyle(.plain)
                        .font(.system(size: points))
                        .modifier(MobileSearchFieldChrome())
                        .frame(width: width)
                    let size = NSHostingView(rootView: field).fittingSize
                    precondition(abs(size.width - width) <= 1 && size.height >= 44)
                    precondition(size.height >= points)
                }
            }
        }
        print("PASS 16 native search chrome geometry cases with fictional text")
    }
}
