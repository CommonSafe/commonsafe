#pragma once
#include "resource.h"
#include <cstdint>
#include <optional>

namespace desktop_appearance {
enum class Theme { system, light, dark };
enum class Role { heading, title, label, input, detail, entries, native };
using Rgb = std::uint32_t;
struct Palette {
    Rgb frame;
    Rgb input;
    Rgb detail;
    Rgb entries;
    Rgb text;
    Rgb secondary;
    Rgb emphasis;
};

// Desktop v10. The shared dialog surface uses the header/sidebar token.
inline constexpr Palette lightPalette{0xF3F5F8,0xE9EDF4,0xFFFFFF,0xFFFFFF,0x172536,0x536477,0x215BA1};
inline constexpr Palette darkPalette{0x1E2126,0x30343B,0x191C21,0x22252A,0xEDF0F5,0xA0A8B6,0xA6CEE9};

// UISettings foreground is light for a dark app preference. Unknown or
// custom colors leave the complete system palette in charge.
constexpr Theme resolve(std::optional<bool> highContrast, std::optional<Rgb> foreground) {
    using enum Theme;
    if (highContrast.value_or(true) || !foreground.has_value()) return system;
    if (*foreground == 0xFFFFFF) return dark;
    if (*foreground == 0) return light;
    return system;
}

constexpr Role role(int id) {
    using enum Role;
    switch (id) {
    case IDC_WORKSPACE_TITLE: return title;
    case IDC_ENTRIES: return entries;
    case IDC_GROUP_NAV:
    case IDC_ENTRIES_HEADING: case IDC_DETAILS_HEADING: case IDC_GROUPS_HEADING:
    case IDC_STATUS: case IDC_CODE: case IDC_COPY_NOTICE: return heading;
    case IDC_WORKSPACE_USER_LABEL: case IDC_WORKSPACE_URL_LABEL: case IDC_WORKSPACE_PASSWORD_LABEL:
    case IDC_SEARCH_LABEL: case IDC_COPY_FIELD_LABEL: case IDC_COPY_VALUE_LABEL:
    case IDC_COPY_FOLDER_LABEL: case IDC_COPY_NAME_LABEL: case IDC_COPY_MASTER_LABEL:
    case IDC_ADD_USERNAME_LABEL: case IDC_ADD_URL_LABEL: case IDC_ADD_PASSWORD_LABEL: return label;
    case IDC_SEARCH: case IDC_COPY_NAME: case IDC_COPY_FOLDER: case IDC_ADD_USERNAME:
    case IDC_ADD_URL: return input;
    case IDC_USERNAME: case IDC_URL: return detail;
    default: return native;
    }
}

struct Pair { Rgb foreground; Rgb background; };
constexpr std::optional<Pair> colors(Theme mode, int id, bool enabled) {
    if (mode == Theme::system || !enabled) return std::nullopt;
    const auto& p = mode == Theme::dark ? darkPalette : lightPalette;
    using enum Role;
    switch (role(id)) {
    case title: return Pair{p.emphasis,p.frame};
    case heading: return Pair{p.text,p.frame};
    case label: return Pair{p.secondary,p.frame};
    case input: return Pair{p.text,p.input};
    case detail: return Pair{p.text,p.detail};
    case entries: return Pair{p.text,p.entries};
    case native: return std::nullopt;
    }
    return std::nullopt;
}
}
