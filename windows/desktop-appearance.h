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
inline constexpr Palette light{0xF3F5F8,0xE9EDF4,0xFFFFFF,0xFFFFFF,0x172536,0x536477,0x215BA1};
inline constexpr Palette dark{0x1E2126,0x30343B,0x191C21,0x22252A,0xEDF0F5,0xA0A8B6,0xA6CEE9};

// UISettings foreground is light for a dark app preference. Unknown or
// custom colors leave the complete system palette in charge.
constexpr Theme resolve(std::optional<bool> highContrast, std::optional<Rgb> foreground) {
    if (highContrast.value_or(true) || !foreground) return Theme::system;
    if (*foreground == 0xFFFFFF) return Theme::dark;
    if (*foreground == 0) return Theme::light;
    return Theme::system;
}

constexpr Role role(int id) {
    switch (id) {
    case IDC_WORKSPACE_TITLE: return Role::title;
    case IDC_ENTRIES: return Role::entries;
    case IDC_GROUP_NAV:
    case IDC_ENTRIES_HEADING: case IDC_DETAILS_HEADING: case IDC_GROUPS_HEADING:
    case IDC_STATUS: case IDC_CODE: case IDC_COPY_NOTICE: return Role::heading;
    case IDC_WORKSPACE_USER_LABEL: case IDC_WORKSPACE_URL_LABEL: case IDC_WORKSPACE_PASSWORD_LABEL:
    case IDC_SEARCH_LABEL: case IDC_COPY_FIELD_LABEL: case IDC_COPY_VALUE_LABEL:
    case IDC_COPY_FOLDER_LABEL: case IDC_COPY_NAME_LABEL: case IDC_COPY_MASTER_LABEL:
    case IDC_ADD_USERNAME_LABEL: case IDC_ADD_URL_LABEL: case IDC_ADD_PASSWORD_LABEL: return Role::label;
    case IDC_SEARCH: case IDC_COPY_NAME: case IDC_COPY_FOLDER: case IDC_ADD_USERNAME:
    case IDC_ADD_URL: return Role::input;
    case IDC_USERNAME: case IDC_URL: return Role::detail;
    default: return Role::native;
    }
}

struct Pair { Rgb foreground; Rgb background; };
constexpr std::optional<Pair> colors(Theme mode, int id, bool enabled) {
    if (mode == Theme::system || !enabled) return std::nullopt;
    const auto& p = mode == Theme::dark ? dark : light;
    switch (role(id)) {
    case Role::title: return Pair{p.emphasis,p.frame};
    case Role::heading: return Pair{p.text,p.frame};
    case Role::label: return Pair{p.secondary,p.frame};
    case Role::input: return Pair{p.text,p.input};
    case Role::detail: return Pair{p.text,p.detail};
    case Role::entries: return Pair{p.text,p.entries};
    case Role::native: return std::nullopt;
    }
    return std::nullopt;
}
}
