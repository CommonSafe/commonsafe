#if os(macOS)
import SwiftUI

// From apple/, compile only the ordinary presentation helpers and this test:
// swiftc -swift-version 6 -strict-concurrency=complete -warnings-as-errors App/DesktopWorkspaceLayout.swift \
//   App/DesktopPalette.swift App/MobileEntryRow.swift \
//   Tests/DesktopListContrastHeadless.swift -o "$TMPDIR/list-contrast"
// "$TMPDIR/list-contrast"
@main
@MainActor
struct DesktopListContrastHeadless {
    static func main() {
        checkDesktopSurfaces()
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

    // The native increased setting is read-only. Exercise the same palette branch locally
    // without simulating system preferences or changing the host appearance.
    private static func checkDesktopSurfaces() {
        for scheme: ColorScheme in [.light, .dark] {
            for font: Font? in [nil, .system(size: 22)] {
                let normal = measurements(DesktopPalette(scheme: scheme), font: font)
                let high = measurements(DesktopPalette(scheme: scheme, contrast: .increased), font: font)
                for (name, value) in normal {
                    guard let increased = high[name] else { preconditionFailure(name) }
                    let minimum = name.hasSuffix("border") || name.hasSuffix("indicator") ? 3.0 : 4.5
                    print(scheme, font == nil ? "default" : "22pt", name, value, increased)
                    precondition(value >= minimum && increased >= value - 0.01, name)
                }
            }
        }
    }

    private static func measurements(_ palette: DesktopPalette, font: Font?) -> [String: Double] {
        let fixture = Fixture(palette: palette, font: font)
        var results: [String: Double] = [:]
        let list = palette.scheme == .dark ? Color(red: 0.133, green: 0.145, blue: 0.165) : Color.white
        for selected in [false, true] {
            let state = selected ? "selected" : "ordinary"
            let label = DesktopNavigationLabel(title: "Garden", symbol: "folder", count: 123456, selected: selected)
            let rail = fixture.draw(label, palette.rail)
            results[state + " navigation"] = rail.ink(50..<200)
            results[state + " count"] = rail.ink(240..<350)
            results[state + " navigation indicator"] = rail.ink(10..<27)
            let row = fixture.draw(DesktopEntryLabel(title: "Garden", selected: selected), list)
            results[state + " row"] = row.ink(64..<240)
            results[state + " monogram"] = row.ink(22..<46, part: 0.31..<0.69)
            results[state + " row border"] = row.edge()
            if selected { results["check indicator"] = row.ink(300..<350) }
        }
        results.merge(secondarySurfaces(palette, font: font)) { _, new in new }
        return results
    }

    private static func secondarySurfaces(_ palette: DesktopPalette, font: Font?) -> [String: Double] {
        let fixture = Fixture(palette: palette, font: font)
        var results: [String: Double] = [:]
        let list = palette.scheme == .dark ? Color(red: 0.133, green: 0.145, blue: 0.165) : Color.white
        let vault = fixture.draw(DesktopVaultIdentity(filename: "Garden.kdbx"), palette.rail)
        results["filename"] = vault.ink(44..<280, part: 0.1..<0.48)
        results["status"] = vault.ink(44..<280, part: 0.56..<0.95)
        let section = DesktopSectionTitle(title: "Groups").frame(maxWidth: .infinity, alignment: .leading)
        results["section"] = fixture.draw(section, palette.rail).ink(8..<180)
        let prompt = Text("Search titles").foregroundColor(palette.supporting)
        let input = fixture.draw(prompt.modifier(DesktopSearchChrome()), palette.rail)
        results["search prompt"] = input.ink(60..<260)
        results["search border"] = input.edge()
        let typed = fixture.draw(Text("Garden").modifier(DesktopSearchChrome()), palette.rail)
        results["search text"] = typed.ink(60..<260)
        results["group"] = fixture.draw(Text("Garden").modifier(DesktopGroupHeading()), list).ink(60..<260)
        results["detail bar"] = fixture.draw(DesktopDetailBar { EmptyView() }, palette.detail).ink(16..<200)
        let detail = fixture.draw(DesktopDetailTitle(title: "Garden").frame(maxWidth: .infinity, alignment: .leading),
                                  palette.detail)
        results["detail monogram"] = detail.ink(10..<42, part: 0.35..<0.65)
        results["detail title"] = detail.ink(70..<240, part: 0.1..<0.54)
        results["read only"] = detail.ink(70..<240, part: 0.56..<0.95)
        let field = fixture.draw(DesktopField(title: "Username", value: "Garden"), palette.detail)
        results["field label"] = field.ink(0..<180, part: 0..<0.37)
        results["field value"] = field.ink(0..<180, part: 0.42..<0.8)
        results["detail border"] = field.edge()
        return results
    }

    @MainActor private struct Fixture {
        let palette: DesktopPalette
        let font: Font?

        func draw(_ view: some View, _ background: Color) -> Sample {
            let content = view.font(font).frame(width: 360).background(background)
                .environment(\.colorScheme, palette.scheme).environment(\.displayScale, 2)
            return Sample(content.environment(\.desktopPalette, palette))
        }
    }

    private struct Sample {
        let bytes: [UInt8]
        let width: Int
        let height: Int

        @MainActor init(_ view: some View) {
            let renderer = ImageRenderer(content: view)
            renderer.scale = 2
            guard let image = renderer.cgImage else { preconditionFailure("Missing component") }
            width = image.width
            height = image.height
            precondition(width == 720 && height > 8)
            bytes = pixels(image)
        }

        // Isolate one label, exclude borders, and use the modal non-background
        // ink rather than a single antialiased pixel or a neighboring symbol.
        @MainActor func ink(_ columns: Range<Int>, part: Range<Double> = 0..<1) -> Double {
            var frequencies: [Double: Int] = [:]
            let top = max(4, Int(Double(height) * part.lowerBound))
            let bottom = min(height - 4, Int(Double(height) * part.upperBound))
            for row in top..<bottom {
                for column in (columns.lowerBound * 2)..<(columns.upperBound * 2) {
                    frequencies[luminance(bytes, pixel: row * width + column), default: 0] += 1
                }
            }
            let colors = frequencies.sorted { $0.value > $1.value }
            precondition(colors.count >= 2 && colors[1].value >= 8, "Missing ink at \(columns)")
            return contrast(colors[0].key, colors[1].key)
        }

        @MainActor func edge() -> Double {
            let center = width / 2
            return contrast(luminance(bytes, pixel: (height - 1) * width + center),
                            luminance(bytes, pixel: (height - 5) * width + center))
        }

        private func contrast(_ first: Double, _ second: Double) -> Double {
            (max(first, second) + 0.05) / (min(first, second) + 0.05)
        }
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
