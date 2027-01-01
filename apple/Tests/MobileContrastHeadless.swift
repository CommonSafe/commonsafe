import SwiftUI
import UIKit

// From apple/ with a booted iOS simulator on Apple silicon:
// xcrun --sdk iphonesimulator swiftc -target arm64-apple-ios17.0-simulator -swift-version 6 -warnings-as-errors \
//   App/MobileEntryRow.swift App/MobileSearchFieldChrome.swift Tests/MobileContrastHeadless.swift -o "$TMPDIR/contrast"
// xcrun simctl spawn booted "$TMPDIR/contrast"
@MainActor
private final class Capture {
    var values: EnvironmentValues?
}

private struct Probe: View {
    @Environment(\.self) private var environment
    let capture: Capture

    var body: some View {
        capture.values = environment
        return Text("Example")
    }
}

@main
@MainActor
struct MobileContrastHeadless {
    static func main() {
        var lightSizes: [CGSize] = []
        for scheme: ColorScheme in [.light, .dark] {
            var sizes: [CGSize] = []
            let standard = environment(scheme, increased: false)
            let increased = environment(scheme, increased: true)
            for size: DynamicTypeSize in [.large, .xxxLarge, .accessibility5] {
                func check(_ name: String, _ view: some View, icon: Bool = false) {
                    let sample = view.dynamicTypeSize(size)
                    let normal = measure(sample, in: standard, icon: icon)
                    let high = measure(sample, in: increased, icon: icon)
                    print(name, scheme, size, normal.size, normal.ratio, high.ratio)
                    precondition(high.ratio > normal.ratio && normal.ratio > 1)
                    precondition(normal.size == high.size)
                    sizes.append(normal.size)
                }
                for label in ["No entries", "No matching titles"] {
                    check(label, Text(label).modifier(EmptyEntryListStyle()))
                }
                check("Search", Color.clear.frame(height: 44).modifier(MobileSearchFieldChrome()), icon: true)
            }
            precondition(sizes.count == 9)
            if scheme == .light {
                lightSizes = sizes
            } else {
                precondition(sizes == lightSizes)
            }
        }
        print("PASS 18 contrast pairs with stable dimensions")
    }

    // colorSchemeContrast is read-only. Seed SwiftUI from local UIKit traits on an invisible window.
    private static func environment(_ scheme: ColorScheme, increased: Bool) -> EnvironmentValues {
        let capture = Capture()
        let host = UIHostingController(rootView: Probe(capture: capture))
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 320, height: 200))
        window.traitOverrides.accessibilityContrast = increased ? .high : .normal
        window.overrideUserInterfaceStyle = scheme == .light ? .light : .dark
        window.addSubview(host.view)
        window.updateTraitsIfNeeded()
        host.view.updateTraitsIfNeeded()
        _ = host.sizeThatFits(in: window.bounds.size)
        guard let values = capture.values else { preconditionFailure("No environment") }
        precondition(values.colorScheme == scheme)
        precondition(values.colorSchemeContrast == (increased ? .increased : .standard))
        return values
    }

    private static func measure(
        _ view: some View, in values: EnvironmentValues, icon: Bool
    ) -> (size: CGSize, ratio: Double) {
        let light = values.colorScheme == .light
        let renderer = ImageRenderer(content: view.background(light ? Color.white : Color.black)
            .environment(\.self, values))
        renderer.proposedSize = ProposedViewSize(width: 240, height: nil)
        renderer.scale = 3
        guard let image = renderer.cgImage, let space = CGColorSpace(name: CGColorSpace.sRGB) else {
            preconditionFailure("Missing render or color space")
        }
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
        // Compare the strongest ink to its own surface. The blank search content leaves
        // the capsule center unobstructed, even when its fill changes with contrast.
        let backdrop = light ? 1.0 : 0.0
        let surface = icon ? luminance(bytes, pixel: height / 2 * width + width / 2) : backdrop
        var ink = surface
        for pixel in 0..<(width * height) {
            let value = luminance(bytes, pixel: pixel)
            ink = light ? min(ink, value) : max(ink, value)
        }
        let ratio = (max(ink, surface) + 0.05) / (min(ink, surface) + 0.05)
        return (CGSize(width: width, height: height), ratio)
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
