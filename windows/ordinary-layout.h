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
    Workspace result{width < wideWidth ? Mode::compact : Mode::wide, std::nullopt, {}};
    constexpr std::array visible{
        Part::title, Part::searchLabel, Part::search, Part::headerRule,
        Part::groupsHeading, Part::groupList, Part::groupAction,
        Part::entriesHeading, Part::entries, Part::detailHeading,
        Part::userLabel, Part::userField, Part::urlLabel, Part::urlField,
        Part::footerRule, Part::statusLabel
    };
    const auto layout = placements(width, height);
    std::copy_if(layout.begin(), layout.end(), std::back_inserter(result.parts),
        [&visible](const Placement& item) {
            return std::find(visible.begin(), visible.end(), item.part) != visible.end();
        });
    return result;
}

// The caller owns the current pane and any selection across resizes.
// Only visible ordinary content is returned. No dialog or control state is changed.
inline std::optional<Workspace> compose(int width, int height, Pane current) {
    if (width < minimumWidth || height < minHeight) return std::nullopt;
    if (width >= minWidth) return columns(width, height);

    const int bodyWidth = width - 24;
    const auto destination = current == Pane::entries ? Pane::groups : Pane::entries;
    Workspace result{Mode::single, Navigation{destination,12,42,76,17}, {
        {Part::title,10,12,62,15},
        {Part::searchLabel,74,13,42,12},
        {Part::search,118,10,width-130,17},
        {Part::headerRule,0,35,width,1},
        {Part::footerRule,0,height-21,width,1},
        {Part::statusLabel,12,height-16,bodyWidth,12}
    }};
    // Leave the same seven-unit gap above the footer as the desktop lists.
    const int bottom = height - 28;
    switch (current) {
    case Pane::groups:
        result.parts.insert(result.parts.end(), {
            {Part::groupsHeading,96,43,width-108,15},
            {Part::groupList,12,66,bodyWidth,bottom-66-23},
            {Part::groupAction,12,bottom-17,bodyWidth,17}
        });
        break;
    case Pane::entries:
        result.parts.insert(result.parts.end(), {
            {Part::entriesHeading,96,43,width-108,15},
            {Part::entries,12,66,bodyWidth,bottom-66}
        });
        break;
    case Pane::detail:
        result.parts.insert(result.parts.end(), {
            {Part::detailHeading,96,43,width-108,15},
            {Part::userLabel,12,70,bodyWidth,12},
            {Part::userField,12,86,bodyWidth,16},
            {Part::urlLabel,12,114,bodyWidth,12},
            {Part::urlField,12,130,bodyWidth,16}
        });
        break;
    }
    return result;
}
}
