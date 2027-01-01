#pragma once
#include "desktop-layout.h"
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
    for (const auto& item : placements(width, height)) {
        switch (item.part) {
        case Part::title:
        case Part::searchLabel:
        case Part::search:
        case Part::headerRule:
        case Part::groupsHeading:
        case Part::groupList:
        case Part::groupAction:
        case Part::entriesHeading:
        case Part::entries:
        case Part::detailHeading:
        case Part::userLabel:
        case Part::userField:
        case Part::urlLabel:
        case Part::urlField:
        case Part::footerRule:
        case Part::statusLabel:
            result.parts.push_back(item);
            break;
        default:
            break;
        }
    }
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
        result.parts.push_back({Part::groupsHeading,96,43,width-108,15});
        result.parts.push_back({Part::groupList,12,66,bodyWidth,bottom-66-23});
        result.parts.push_back({Part::groupAction,12,bottom-17,bodyWidth,17});
        break;
    case Pane::entries:
        result.parts.push_back({Part::entriesHeading,96,43,width-108,15});
        result.parts.push_back({Part::entries,12,66,bodyWidth,bottom-66});
        break;
    case Pane::detail:
        result.parts.push_back({Part::detailHeading,96,43,width-108,15});
        result.parts.push_back({Part::userLabel,12,70,bodyWidth,12});
        result.parts.push_back({Part::userField,12,86,bodyWidth,16});
        result.parts.push_back({Part::urlLabel,12,114,bodyWidth,12});
        result.parts.push_back({Part::urlField,12,130,bodyWidth,16});
        break;
    }
    return result;
}
}
