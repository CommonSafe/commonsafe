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
                    let input = TextField("Search titles", text: .constant(query))
                        .textFieldStyle(.plain)
                        .font(.system(size: points))
                    let field = input
                        .modifier(MobileSearchFieldChrome())
                        .frame(width: width)
                    let size = NSHostingView(rootView: field).fittingSize
                    precondition(abs(size.width - width) <= 1 && size.height >= 44)
                    precondition(size.height >= points)
                    let light = NSHostingView(rootView: field.environment(\.colorScheme, .light)).fittingSize
                    let dark = NSHostingView(rootView: field.environment(\.colorScheme, .dark)).fittingSize
                    precondition(light == size && dark == size, "Appearance changed search field geometry")
                    let inputHeight = NSHostingView(rootView: input.frame(width: width)).fittingSize.height
                    precondition(light.height >= max(44, inputHeight) + 8, "Search field lost vertical padding")
                }
            }
        }
        print("PASS 16 native search chrome geometry cases with fictional text")
        for width: CGFloat in [240, 296, 366, 744] {
            for query in ["", "Fictional garden appointments"] {
                for size: CGFloat in [17, 36] {
                    let pill = Pill(query: query).font(.system(size: size)).frame(width: width)
                    let light = NSHostingView(rootView: pill.environment(\.colorScheme, .light)).fittingSize
                    let dark = NSHostingView(rootView: pill.environment(\.colorScheme, .dark)).fittingSize
                    precondition(light == dark && light.width == width && light.height >= 56)
                }
            }
        }
        print("PASS 16 compact search pill layouts with groups, active vault and optional clear control")
    }

    private struct Pill: View {
        let query: String
        @FocusState private var searching: Bool

        var body: some View {
            MobileSearchPill(filename: "Garden.kdbx", query: .constant(query),
                             searching: $searching, groups: { preconditionFailure("Layout probe opened groups") },
                             vault: { preconditionFailure("Layout probe opened vault manager") })
        }
    }
}
