#if os(macOS)
import SwiftUI

enum DesktopWorkspaceLayout: Equatable {
    case spacious
    case regular
    case compact
    case narrow

    init(width: CGFloat) {
        if width >= 1280 {
            self = .spacious
        } else if width >= 1000 {
            self = .regular
        } else if width >= 700 {
            self = .compact
        } else {
            self = .narrow
        }
    }

    var navigationWidth: CGFloat? {
        switch self {
        case .spacious: 250
        case .regular: 215
        case .compact: 185
        case .narrow: nil
        }
    }

    var showsBothContentPanes: Bool {
        self == .spacious || self == .regular
    }

    // Two one-point pane dividers. Single-pane layouts fill the remaining space.
    func listWidth(in width: CGFloat) -> CGFloat? {
        guard showsBothContentPanes, let navigationWidth else { return nil }
        let available = width - navigationWidth - 2
        return (available * (self == .spacious ? 112.0 / 212.0 : 0.5)).rounded(.down)
    }

    enum Panes {
        case list, detail, split
    }

    func panes(hasDetails: Bool) -> Panes {
        if showsBothContentPanes { return .split }
        return hasDetails ? .detail : .list
    }
}

struct DesktopListPresentation {
    let isSearching: Bool
    let hasSelectedGroup: Bool

    var title: String {
        if isSearching { return "Search results" }
        return hasSelectedGroup ? "Entries" : "All entries"
    }

    var sidebarRootTitle: String {
        isSearching ? "All results" : "All entries"
    }

    // A missing selection in available results is zero. Unavailable results have no count.
    func entryCount<Counts: Sequence>(groupSizes: Counts?, selectedSize: Int?) -> Int?
        where Counts.Element == Int {
        guard let groupSizes else { return nil }
        return hasSelectedGroup ? (selectedSize ?? 0) : groupSizes.reduce(0, +)
    }

    // A nil group means All entries. A real empty group has no selected entry.
    static func retainsSelection(_ selection: UUID?, in visibleIDs: [UUID]?) -> Bool {
        guard let selection, let visibleIDs else { return true }
        return visibleIDs.contains(selection)
    }

    static func countLabel(for count: Int?) -> String? {
        count.map { $0 == 1 ? "1 entry" : "\($0) entries" }
    }
}

struct DesktopListHeader: View {
    let title: String
    let countLabel: String?
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast

    private var secondaryText: Color {
        scheme == .light && contrast == .standard ? .primary.opacity(0.7) : .secondary
    }

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack {
                heading
                Spacer(minLength: 0)
                count
            }
            VStack(alignment: .leading, spacing: 4) {
                heading
                count
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, 20)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, minHeight: 64, alignment: .leading)
    }

    private var heading: some View {
        Text(title).font(.title2.bold()).accessibilityAddTraits(.isHeader)
    }

    @ViewBuilder private var count: some View {
        if let countLabel {
            Text(countLabel).monospacedDigit().foregroundStyle(secondaryText)
        }
    }
}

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

struct DesktopSectionTitle: View {
    let title: LocalizedStringKey
    @Environment(\.desktopPalette) private var palette

    var body: some View {
        Text(title).textCase(.uppercase).font(.subheadline).fontWeight(.semibold).tracking(1)
            .foregroundStyle(palette.supporting).padding(.leading, 10).accessibilityAddTraits(.isHeader)
    }
}

struct DesktopSearchChrome: ViewModifier {
    @Environment(\.desktopPalette) private var palette
    @Environment(\.font) private var font

    func body(content: Content) -> some View {
        HStack(spacing: 12) {
            Image(systemName: "magnifyingglass").foregroundStyle(palette.supporting).accessibilityHidden(true)
            content.font(font ?? .title3)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .frame(maxWidth: .infinity, minHeight: 42, alignment: .leading)
        .background(palette.input, in: RoundedRectangle(cornerRadius: 9))
        .overlay { RoundedRectangle(cornerRadius: 9).strokeBorder(palette.border).allowsHitTesting(false) }
    }
}

struct DesktopVaultIdentity: View {
    let filename: String
    @Environment(\.desktopPalette) private var palette
    @Environment(\.font) private var font

    var body: some View {
        HStack(alignment: .top, spacing: 9) {
            Image(systemName: "folder").foregroundStyle(palette.accent)
                .frame(width: 30, height: 30)
                .background(palette.input, in: RoundedRectangle(cornerRadius: 8))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                Text(filename).font(font ?? .headline).fixedSize(horizontal: false, vertical: true)
                    .help(filename)
                Text("Vault unlocked").font(font ?? .subheadline).foregroundStyle(palette.supporting)
            }
        }
        .padding(.leading, 4)
        .frame(maxWidth: .infinity, minHeight: 52, alignment: .leading)
    }
}

// Switching is deliberately the existing lock operation followed by the chooser.
// It never opens another vault directly or carries its authentication state forward.
struct DesktopVaultSelector: View {
    let filename: String
    let compact: Bool
    let switchVault: () -> Void
    @Environment(\.desktopPalette) private var palette

    var body: some View {
        Button(action: switchVault) {
            if compact {
                Label("Switch vault", systemImage: "folder")
                    .labelStyle(.iconOnly)
                    .frame(minWidth: 34, minHeight: 34)
                    .contentShape(Rectangle())
            } else {
                HStack(spacing: 6) {
                    DesktopVaultIdentity(filename: filename)
                    Image(systemName: "chevron.up.chevron.down")
                        .foregroundStyle(palette.supporting)
                        .accessibilityHidden(true)
                }
                .contentShape(Rectangle())
            }
        }
        .buttonStyle(.plain)
        .controlSize(.large)
        .accessibilityIdentifier("desktopVaultSelector")
        .accessibilityLabel("Switch vault")
        .accessibilityValue(filename)
        .accessibilityHint("Locks the current vault and opens the vault chooser.")
        .help("Switch vault (locks the current vault)")
    }
}

struct DesktopNavigationLabel: View {
    let title: String
    let symbol: String
    let count: Int?
    let selected: Bool
    @Environment(\.desktopPalette) private var palette
    @Environment(\.font) private var font

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 9) {
            Image(systemName: selected ? "checkmark" : symbol)
                .frame(minWidth: 16).accessibilityHidden(true)
                .foregroundStyle(selected ? palette.accent : palette.supporting)
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 6) {
                    name
                    Spacer(minLength: 0)
                    total
                }
                VStack(alignment: .leading, spacing: 4) {
                    name
                    total
                }
            }
            .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.horizontal, 10).padding(.vertical, 9)
        .frame(maxWidth: .infinity, minHeight: 36, alignment: .leading)
        .background(selected ? palette.navigation : .clear, in: RoundedRectangle(cornerRadius: 7))
        .contentShape(Rectangle())
    }

    private var name: some View {
        Text(title).font(font ?? .body).fontWeight(selected ? .semibold : .regular)
            .fixedSize(horizontal: false, vertical: true)
    }

    @ViewBuilder private var total: some View {
        if let count {
            Text(String(count)).font(font ?? .subheadline).monospacedDigit()
                .foregroundStyle(palette.supporting)
        }
    }
}

struct DesktopMonogram: View {
    let title: String
    let size: CGFloat
    @Environment(\.desktopPalette) private var palette

    var body: some View {
        Text(String(title.prefix(1)).uppercased())
            .font(.system(size: size * 0.48, weight: .bold))
            .lineLimit(1).minimumScaleFactor(0.7)
            .foregroundStyle(palette.accent)
            .frame(width: size, height: size)
            .background(palette.accent.opacity(0.13), in: RoundedRectangle(cornerRadius: size / 4))
            .accessibilityHidden(true)
    }
}

struct DesktopEntryLabel: View {
    let title: String
    let selected: Bool
    @Environment(\.desktopPalette) private var palette
    @Environment(\.font) private var font

    var body: some View {
        HStack(spacing: 12) {
            DesktopMonogram(title: title, size: 36)
            Text(title).font(font ?? .headline).fontWeight(.semibold)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
            Image(systemName: "checkmark").foregroundStyle(palette.accent)
                .opacity(selected ? 1 : 0).accessibilityHidden(true)
        }
        .padding(.horizontal, 16).padding(.vertical, 11)
        .frame(maxWidth: .infinity, minHeight: 66, alignment: .leading)
        .background(selected ? palette.selection : .clear)
        .overlay(alignment: .leading) {
            if selected { Rectangle().fill(palette.accent).frame(width: 3) }
        }
        .overlay(alignment: .bottom) { Rectangle().fill(palette.border).frame(height: 1) }
        .contentShape(Rectangle())
    }
}

struct DesktopDetailTitle: View {
    let title: String
    @Environment(\.desktopPalette) private var palette
    @Environment(\.font) private var font

    var body: some View {
        HStack(spacing: 14) {
            DesktopMonogram(title: title, size: 52)
            VStack(alignment: .leading, spacing: 4) {
                Text(title).font(.title).fontWeight(.semibold)
                    .fixedSize(horizontal: false, vertical: true).accessibilityAddTraits(.isHeader)
                Text("Read only").font(font ?? .subheadline).foregroundStyle(palette.supporting)
            }
        }
        .padding(.vertical, 14)
    }
}

struct DesktopGroupHeading: ViewModifier {
    @Environment(\.desktopPalette) private var palette
    @Environment(\.font) private var font

    func body(content: Content) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "folder").accessibilityHidden(true)
            content.fixedSize(horizontal: false, vertical: true)
        }
        .font(font ?? .subheadline).fontWeight(.semibold)
        .foregroundStyle(palette.supporting)
        .padding(.horizontal, 16).padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(palette.raised)
    }
}

struct DesktopDetailBar<Actions: View>: View {
    @ViewBuilder let actions: () -> Actions
    @Environment(\.font) private var font
    @Environment(\.desktopPalette) private var palette

    var body: some View {
        HStack {
            Text("Entry details").font(font ?? .headline).foregroundStyle(palette.supporting)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
            Spacer()
            actions().fixedSize()
        }
        .padding(.horizontal, 16)
        .frame(minHeight: 64)
        .overlay(alignment: .bottom) { Rectangle().fill(palette.border).frame(height: 1) }
    }
}

struct DesktopDetailCommands: View {
    let back: () -> Void
    let edit: (() -> Void)?

    var body: some View {
        HStack(spacing: 8) {
            Button("Back to entries", systemImage: "chevron.left", action: back)
                .controlSize(.large)
            if let edit {
                Button(action: edit) {
                    Label("Edit a copy", systemImage: "square.and.pencil")
                        .labelStyle(.iconOnly)
                        .frame(minWidth: 34, minHeight: 34)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .controlSize(.large)
                .accessibilityLabel("Edit a copy")
                .help("Edit a separate copy; the original stays read-only")
            } else {
                Color.clear.frame(width: 34, height: 34)
                    .accessibilityHidden(true).allowsHitTesting(false)
            }
        }
    }
}

struct DesktopField: View {
    let title: LocalizedStringKey
    let value: String
    @Environment(\.desktopPalette) private var palette
    @Environment(\.font) private var font

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(font ?? .subheadline).fontWeight(.medium).foregroundStyle(palette.supporting)
            Text(value).font(font ?? .title3).fixedSize(horizontal: false, vertical: true)
            Rectangle().fill(palette.border).frame(height: 1).padding(.top, 6).accessibilityHidden(true)
        }
    }
}
#endif
