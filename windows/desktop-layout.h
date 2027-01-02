#pragma once
#include <array>
#include <cstddef>
namespace desktop_layout {
enum class Part : std::size_t { title, searchLabel, search, headerRule, groupRule, entriesHeading, entries,
    detailRule, detailHeading, userLabel, userField, urlLabel, urlField, reveal,
    passwordLabel, passwordField, fieldRule, showCode, code, footerRule, statusLabel,
    open, close, groupsHeading, groupList, groupAction, editCopy, addEntry };
struct Placement { Part part; int x; int y; int w; int h; };
// The live dialog keeps every action reachable. minWidth remains the
// threshold for the single-row toolbar and the ordinary pane study.
inline constexpr int narrowWidth = 300;
inline constexpr int minWidth = 462;
inline constexpr int wideWidth = 554;
inline constexpr int minHeight = 270;
inline constexpr std::array<Placement,28> base{{
    {Part::title,10,12,62,15},{Part::searchLabel,116,13,54,12},{Part::search,172,10,202,17},
    {Part::headerRule,0,35,554,1},{Part::groupRule,108,36,1,213},
    {Part::entriesHeading,116,43,127,15},{Part::entries,114,61,188,181},
    {Part::detailRule,308,36,1,213},{Part::detailHeading,320,43,156,15},
    {Part::userLabel,320,60,54,12},{Part::userField,320,74,222,16},
    {Part::urlLabel,320,96,54,12},{Part::urlField,320,110,222,16},
    {Part::reveal,432,134,110,17},{Part::passwordLabel,320,137,54,12},
    {Part::passwordField,320,156,222,35},{Part::fieldRule,320,199,222,1},
    {Part::showCode,432,207,110,17},{Part::code,320,230,222,12},
    {Part::footerRule,0,249,554,1},{Part::statusLabel,12,254,530,12},
    {Part::open,382,10,78,17},{Part::close,466,10,76,17},
    {Part::groupsHeading,10,43,92,15},{Part::groupList,6,61,96,158},
    {Part::groupAction,6,225,96,17},
    {Part::editCopy,480,40,62,17},{Part::addEntry,247,41,55,17}
}};
inline constexpr std::array<Placement,28> compactBase{{
    {Part::title,10,12,62,15},{Part::searchLabel,74,13,54,12},{Part::search,130,10,152,17},
    {Part::headerRule,0,35,462,1},{Part::groupRule,2,36,1,213},
    {Part::entriesHeading,10,148,71,15},{Part::entries,6,166,134,76},
    {Part::detailRule,146,36,1,213},{Part::detailHeading,158,43,226,15},
    {Part::userLabel,158,60,54,12},{Part::userField,158,74,292,16},
    {Part::urlLabel,158,96,54,12},{Part::urlField,158,110,292,16},
    {Part::reveal,340,134,110,17},{Part::passwordLabel,158,137,54,12},
    {Part::passwordField,158,156,292,35},{Part::fieldRule,158,199,292,1},
    {Part::showCode,340,207,110,17},{Part::code,158,230,292,12},
    {Part::footerRule,0,249,462,1},{Part::statusLabel,12,254,438,12},
    {Part::open,290,10,78,17},{Part::close,374,10,76,17},
    {Part::groupsHeading,10,43,130,15},{Part::groupList,6,61,134,60},
    {Part::groupAction,6,125,134,17},
    {Part::editCopy,388,40,62,17},{Part::addEntry,85,146,55,17}
}};
// Below the single-row threshold, wrap search under the fixed actions.
// Keep both lists and the entire detail surface in the existing tab order.
inline constexpr std::array<Placement,28> narrowBase{{
    {Part::title,10,12,62,15},
    {Part::searchLabel,10,37,54,12},
    {Part::search,66,34,222,17},
    {Part::headerRule,0,57,300,1},
    {Part::groupRule,2,58,1,191},
    {Part::entriesHeading,10,160,71,15},
    {Part::entries,6,178,134,64},
    {Part::detailRule,146,58,1,191},
    {Part::detailHeading,158,60,64,15},
    {Part::userLabel,158,76,130,12},
    {Part::userField,158,89,130,16},
    {Part::urlLabel,158,107,130,12},
    {Part::urlField,158,120,130,16},
    {Part::reveal,178,151,110,17},
    {Part::passwordLabel,158,138,130,12},
    {Part::passwordField,158,171,130,35},
    {Part::fieldRule,158,209,130,1},
    {Part::showCode,178,212,110,17},
    // Allow the longest inline status at larger dialog fonts.
    {Part::code,149,231,148,12},
    {Part::footerRule,0,249,300,1},
    {Part::statusLabel,12,254,276,12},
    {Part::open,128,10,78,17},
    {Part::close,212,10,76,17},
    {Part::groupsHeading,10,61,130,15},
    {Part::groupList,6,78,134,56},
    {Part::groupAction,6,138,134,17},
    {Part::editCopy,226,58,62,17},{Part::addEntry,85,158,55,17}
}};
struct Growth { int x; int y; int w; int h; };

constexpr auto applyGrowth(std::array<Placement,28> result, const std::array<Growth,28>& growth) {
    for (std::size_t i = 0; i < result.size(); ++i) {
        auto& placement = result.at(i);
        const auto& delta = growth.at(i);
        placement.x += delta.x;
        placement.y += delta.y;
        placement.w += delta.w;
        placement.h += delta.h;
    }
    return result;
}

constexpr auto narrowPlacements(int width, int height) {
    const int horizontal = width - narrowWidth;
    const int extra = height - minHeight;
    const int groups = extra / 3;
    const std::array<Growth,28> growth{{
        {0,0,0,0},
        {0,0,0,0},
        {0,0,horizontal,0},
        {0,0,horizontal,0},
        {0,0,0,extra},
        {0,groups,0,0},
        {0,groups,0,extra-groups},
        {0,0,0,extra},
        {0,0,horizontal,0},
        {0,0,horizontal,0},
        {0,0,horizontal,0},
        {0,0,horizontal,0},
        {0,0,horizontal,0},
        {horizontal,0,0,0},
        {0,0,horizontal,0},
        {0,0,horizontal,0},
        {0,0,horizontal,0},
        {horizontal,0,0,0},
        {0,0,horizontal,0},
        {0,extra,horizontal,0},
        {0,extra,horizontal,0},
        {horizontal,0,0,0},
        {horizontal,0,0,0},
        {0,0,0,0},
        {0,0,0,groups},
        {0,groups,0,0},
        {horizontal,0,0,0},
        {0,groups,0,0}
    }};
    return applyGrowth(narrowBase,growth);
}

// A desktop can cap the client below the requested tracking minimum.
// Keep two 26-DLU rows plus border space in each list. Move Go to group
// alongside search and use inline detail labels without shrinking the edits
// vertically. The ordinary tracking minimum and tab order are unchanged.
inline constexpr int shortHeight = 187;
constexpr auto shortPlacements(int width, int height) {
    const int extra = height - shortHeight;
    const int footer = height - 14;
    const bool columns = width >= wideWidth;
    const int rail = columns ? 108 : 2;
    const int divider = columns ? 308 + (width - wideWidth) / 2 : 142 + (width - narrowWidth) / 4;
    const int listX = columns ? 114 : 4;
    const int groupRight = columns ? rail : divider;
    const int groupHeight = columns ? footer - 52 : 54 + extra / 3;
    const int headingY = columns ? 39 : 52 + groupHeight;
    const int left = divider + 4;
    const int right = width - 4;
    const int body = right - left;
    const int gap = extra / 6;
    struct Rect { int x; int y; int w; int h; };
    const std::array<Rect,28> geometry{{
        {4,2,62,15},
        {84,22,54,12},
        {140,19,width-144,17},
        {0,37,width,1},
        {rail,38,1,footer-38},
        {listX,headingY,divider-listX-63,12},
        {listX,headingY+12,divider-listX-4,footer-headingY-13},
        {divider,38,1,footer-38},
        {left,39,body-66,12},
        {left,54+gap,54,12},
        {left+56,52+gap,body-56,16},
        {left,72+2*gap,54,12},
        {left+56,70+2*gap,body-56,16},
        {right-110,87+3*gap,110,17},
        {left,90+3*gap,body-112,12},
        {left,105+4*gap,body,35},
        {left,141+5*gap,body,1},
        {right-110,143+6*gap,110,17},
        {left,161+6*gap,body,12},
        {0,footer,width,1},
        {4,footer+1,width-8,12},
        {width-164,1,78,17},
        {width-80,1,76,17},
        {4,39,groupRight-8,12},
        {4,51,groupRight-8,groupHeight},
        {4,19,76,17},
        {right-62,38,62,14},
        {divider-59,headingY,55,12}
    }};
    auto result = base;
    for (std::size_t i = 0; i < result.size(); ++i) {
        auto& placement = result.at(i);
        const auto& rect = geometry.at(i);
        placement.x = rect.x;
        placement.y = rect.y;
        placement.w = rect.w;
        placement.h = rect.h;
    }
    return result;
}

constexpr auto placements(int width, int height) {
    if (height < minHeight - 5)
        return shortPlacements(width,height < shortHeight ? shortHeight : height);
    if (width < minWidth) return narrowPlacements(width,height);
    const bool compact = width < wideWidth;
    const int baseWidth = compact ? minWidth : wideWidth;
    const int horizontal = width > baseWidth ? width - baseWidth : 0;
    const int vertical = height - minHeight;
    const int railGrowth = horizontal / 6;
    const int cappedRailGrowth = railGrowth < 45 ? railGrowth : 45;
    const int railExtra = compact ? 0 : cappedRailGrowth;
    // Ease the compact label from 74 to 116 DLU before the wide breakpoint.
    // Then follow the entries heading as the groups rail grows.
    const int searchShift = compact ? horizontal * 42 / (wideWidth - minWidth) : railExtra;
    const int listExtra = compact ? horizontal / 3 : (horizontal - railExtra) / 2;
    const int groupExtra = compact ? listExtra : railExtra;
    const int groupHeightExtra = compact ? vertical / 3 : vertical;
    const int entryShift = compact ? groupHeightExtra : 0;
    const int detailShift = railExtra + listExtra;
    const int detailExtra = horizontal - detailShift;
    const std::array<Growth,28> growth{{
        {0,0,0,0},                          // Title
        {searchShift,0,0,0},                // Search label
        {searchShift,0,horizontal-searchShift,0}, // Search
        {0,0,horizontal,0},                 // Header divider
        {railExtra,0,0,vertical},           // Groups divider
        {railExtra,entryShift,listExtra,0}, // Entries heading
        {railExtra,entryShift,listExtra,vertical-entryShift}, // Entries
        {detailShift,0,0,vertical},         // Details divider
        {detailShift,0,detailExtra,0},      // Details heading
        {detailShift,0,0,0},                // Username label
        {detailShift,0,detailExtra,0},      // Username
        {detailShift,0,0,0},                // URL label
        {detailShift,0,detailExtra,0},      // URL
        {horizontal,0,0,0},                 // Reveal button
        {detailShift,0,0,0},                // Password label
        {detailShift,0,detailExtra,0},      // Password field
        {detailShift,0,detailExtra,0},      // Field divider
        {horizontal,0,0,0},                 // Code button
        {detailShift,0,detailExtra,0},      // Code
        {0,vertical,horizontal,0},          // Footer divider
        {0,vertical,horizontal,0},          // Status
        {horizontal,0,0,0},                 // Open
        {horizontal,0,0,0},                 // Close
        {0,0,groupExtra,0},                 // Groups heading
        {0,0,groupExtra,groupHeightExtra},  // Groups list
        {0,groupHeightExtra,groupExtra,0},  // Groups action
        {horizontal,0,0,0},                // Edit a copy
        {railExtra+listExtra,entryShift,0,0} // Add entry
    }};
    return applyGrowth(compact ? compactBase : base,growth);
}
}
