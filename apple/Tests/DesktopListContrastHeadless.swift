#if os(macOS)
import SwiftUI

// From apple/, compile only the ordinary presentation helpers and this test:
// swiftc -swift-version 6 -strict-concurrency=complete -warnings-as-errors App/DesktopWorkspaceLayout.swift \
//   App/MobileEntryRow.swift Tests/DesktopListContrastHeadless.swift -o "$TMPDIR/list-contrast"
// "$TMPDIR/list-contrast"
@main
@MainActor
struct DesktopListContrastHeadless {
    static func main() {
        var failures = 0
        for scheme: ColorScheme in [.light, .dark] {
            for width: CGFloat in [240, 432] {
                for font: Font? in [nil, .system(size: 20)] {
                    let search = DesktopListPresentation(isSearching: true, hasSelectedGroup: false)
                    let header = DesktopListHeader(title: search.title,
                                                   countLabel: DesktopListPresentation.countLabel(for: 0))
                    // At these widths the zero count is inline. Exclude the bold title at the left.
                    let count = ratio(header.font(font), width: width, scheme: scheme, start: 140)
                    let empty = Text("No matching titles").modifier(EmptyEntryListStyle())
                    let message = ratio(empty.font(font), width: width, scheme: scheme, start: 0)
                    print(scheme, width, font == nil ? "default" : "20 pt", count, message)
                    if min(count, message) < 4.5 { failures += 1 }
                }
            }
        }
        if failures > 0 {
            print("FAIL \(failures) cases below 4.5")
            exit(1)
        }
        print("PASS desktop count and empty message in eight cases")
    }

    private static func ratio(_ view: some View, width: CGFloat, scheme: ColorScheme, start: Int) -> Double {
        // Match DesktopWorkspace.entries. Sample the rendered surface and modal non-background ink.
        let surface = scheme == .dark ? Color(red: 0.133, green: 0.145, blue: 0.165) : Color.white
        let renderer = ImageRenderer(content: view.frame(width: width).background(surface)
            .environment(\.colorScheme, scheme).environment(\.displayScale, 2))
        renderer.scale = 2
        guard let image = renderer.cgImage else { preconditionFailure("Missing pixels") }
        precondition(image.width == Int(width * 2))
        let bitmap = pixels(image)
        let background = luminance(bitmap, pixel: 0)
        var frequencies: [Double: Int] = [:]
        for row in 0..<image.height {
            for column in (start * 2)..<image.width {
                let value = luminance(bitmap, pixel: row * image.width + column)
                if value != background { frequencies[value, default: 0] += 1 }
            }
        }
        guard let ink = frequencies.max(by: { $0.value < $1.value }), ink.value > 20 else {
            preconditionFailure("No solid text sample")
        }
        return (max(ink.key, background) + 0.05) / (min(ink.key, background) + 0.05)
    }

    private static func pixels(_ image: CGImage) -> [UInt8] {
        guard let space = CGColorSpace(name: CGColorSpace.sRGB) else { preconditionFailure("Missing sRGB") }
        let width = image.width
        let height = image.height
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        bytes.withUnsafeMutableBytes { buffer in
            guard let context = CGContext(data: buffer.baseAddress, width: width, height: height,
                                          bitsPerComponent: 8, bytesPerRow: width * 4, space: space,
                                          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
                preconditionFailure("No bitmap")
            }
            context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        }
        return bytes
    }

    private static func luminance(_ bytes: [UInt8], pixel: Int) -> Double {
        func linear(_ component: UInt8) -> Double {
            let value = Double(component) / 255
            return value <= 0.04045 ? value / 12.92 : pow((value + 0.055) / 1.055, 2.4)
        }
        let offset = pixel * 4
        precondition(bytes[offset + 3] == 255)
        return 0.2126 * linear(bytes[offset]) + 0.7152 * linear(bytes[offset + 1])
            + 0.0722 * linear(bytes[offset + 2])
    }
}
#endif
