#pragma once
#include "desktop-layout.h"
#include <algorithm>
#include <array>
#include <iterator>
#include <optional>
#include <vector>

namespace desktop_layout::ordinary {
enum class Pane { groups, entries, detail };
enum class Mode { single, compact, wide };

struct Navigation {
    Pane destination;
    int x;
    int y;
    int w;
    int h;
};

struct Workspace {
    Mode mode;
    std::optional<Navigation> link;
    std::vector<Placement> parts;
};

// Dialog units. Keep the existing search origin, 126 units for input and a 12-unit inset.
inline constexpr int minimumWidth = 118 + 126 + 12;

inline Workspace columns(int width, int height) {
    using enum Part;
    Workspace result{width < wideWidth ? Mode::compact : Mode::wide, std::nullopt, {}};
    constexpr std::array visible{
        title, searchLabel, search, headerRule,
        groupsHeading, groupList, groupAction,
        entriesHeading, entries, detailHeading,
        userLabel, userField, urlLabel, urlField,
        footerRule, statusLabel
    };
    const auto layout = placements(width, height);
    std::ranges::copy_if(layout, std::back_inserter(result.parts),
        [&visible](const Placement& item) {
            return std::ranges::find(visible, item.part) != visible.end();
        });
    return result;
}

// The caller owns the current pane and any selection across resizes.
// Only visible ordinary content is returned. No dialog or control state is changed.
inline std::optional<Workspace> compose(int width, int height, Pane current) {
    using enum Part;
    if (width < minimumWidth || height < minHeight) return std::nullopt;
    if (width >= minWidth) return columns(width, height);

    const int bodyWidth = width - 24;
    const auto destination = current == Pane::entries ? Pane::groups : Pane::entries;
    Workspace result{Mode::single, Navigation{destination,12,42,76,17}, {
        {title,10,12,62,15},
        {searchLabel,74,13,42,12},
        {search,118,10,width-130,17},
        {headerRule,0,35,width,1},
        {footerRule,0,height-21,width,1},
        {statusLabel,12,height-16,bodyWidth,12}
    }};
    // Leave the same seven-unit gap above the footer as the desktop lists.
    const int bottom = height - 28;
    switch (current) {
    case Pane::groups:
        result.parts.insert(result.parts.end(), {
            {groupsHeading,96,43,width-108,15},
            {groupList,12,66,bodyWidth,bottom-66-23},
            {groupAction,12,bottom-17,bodyWidth,17}
        });
        break;
    case Pane::entries:
        result.parts.insert(result.parts.end(), {
            {entriesHeading,96,43,width-108,15},
            {entries,12,66,bodyWidth,bottom-66}
        });
        break;
    case Pane::detail:
        result.parts.insert(result.parts.end(), {
            {detailHeading,96,43,width-108,15},
            {userLabel,12,70,bodyWidth,12},
            {userField,12,86,bodyWidth,16},
            {urlLabel,12,114,bodyWidth,12},
            {urlField,12,130,bodyWidth,16}
        });
        break;
    }
    return result;
}
}
