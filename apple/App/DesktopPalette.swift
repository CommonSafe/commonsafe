#if os(macOS)
import SwiftUI

// Desktop v10 surfaces. Keep native control styles and the system focus ring.
struct DesktopPalette {
    let scheme: ColorScheme
    var contrast: ColorSchemeContrast = .standard
    private var strong: Bool { contrast == .increased }

    private func color(_ light: Int, _ dark: Int) -> Color {
        let rgb = scheme == .dark ? dark : light
        return Color(red: Double(rgb >> 16) / 255, green: Double((rgb >> 8) & 255) / 255,
                     blue: Double(rgb & 255) / 255)
    }

    var rail: Color { color(0xF3F5F8, 0x1E2126) }
    var input: Color { color(0xE9EDF4, 0x30343B) }
    var raised: Color { color(0xF4F6FA, 0x24282F) }
    var detail: Color { color(0xFFFFFF, 0x191C21) }
    var border: Color { strong ? color(0x485869, 0xBECCDF) : color(0x708095, 0x91A0B6) }
    var accent: Color { strong ? color(0x093875, 0xF0F7FF) : color(0x205EAC, 0xACD0FF) }
    var navigation: Color { color(0xD7E7FB, 0x314766) }
    var selection: Color { color(0xE7F0FC, 0x293E5A) }
    var supporting: Color { strong ? color(0x25364B, 0xF1F5FA) : color(0x536477, 0xBAC6D8) }
}

private struct DesktopPaletteKey: EnvironmentKey {
    static let defaultValue: DesktopPalette? = nil
}

extension EnvironmentValues {
    var desktopPalette: DesktopPalette {
        get { self[DesktopPaletteKey.self] ?? DesktopPalette(scheme: colorScheme, contrast: colorSchemeContrast) }
        set { self[DesktopPaletteKey.self] = newValue }
    }
}
#endif
