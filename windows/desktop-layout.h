#pragma once
#include <array>
#include <cstddef>
namespace desktop_layout {
enum class Part : std::size_t { title, searchLabel, search, headerRule, groupRule, entriesHeading, entries,
    detailRule, detailHeading, userLabel, userField, urlLabel, urlField, reveal,
    passwordLabel, passwordField, fieldRule, showCode, code, footerRule, statusLabel,
    open, close, groupsHeading, groupList, groupAction };
struct Placement { Part part; int x; int y; int w; int h; };
// The live dialog keeps every action reachable. minWidth remains the
// threshold for the single-row toolbar and the ordinary pane study.
inline constexpr int narrowWidth = 300;
inline constexpr int minWidth = 462;
inline constexpr int wideWidth = 554;
inline constexpr int minHeight = 270;
inline constexpr std::array<Placement,26> base{{
    {Part::title,10,12,62,15},{Part::searchLabel,116,13,54,12},{Part::search,172,10,202,17},
    {Part::headerRule,0,35,554,1},{Part::groupRule,108,36,1,213},
    {Part::entriesHeading,116,43,186,15},{Part::entries,114,61,188,181},
    {Part::detailRule,308,36,1,213},{Part::detailHeading,320,43,222,15},
    {Part::userLabel,320,60,54,12},{Part::userField,320,74,222,16},
    {Part::urlLabel,320,96,54,12},{Part::urlField,320,110,222,16},
    {Part::reveal,432,134,110,17},{Part::passwordLabel,320,137,54,12},
    {Part::passwordField,320,156,222,35},{Part::fieldRule,320,199,222,1},
    {Part::showCode,432,207,110,17},{Part::code,320,230,222,12},
    {Part::footerRule,0,249,554,1},{Part::statusLabel,12,254,530,12},
    {Part::open,382,10,78,17},{Part::close,466,10,76,17},
    {Part::groupsHeading,10,43,92,15},{Part::groupList,6,61,96,158},
    {Part::groupAction,6,225,96,17}
}};
inline constexpr std::array<Placement,26> compactBase{{
    {Part::title,10,12,62,15},{Part::searchLabel,74,13,54,12},{Part::search,130,10,152,17},
    {Part::headerRule,0,35,462,1},{Part::groupRule,2,36,1,213},
    {Part::entriesHeading,10,148,130,15},{Part::entries,6,166,134,76},
    {Part::detailRule,146,36,1,213},{Part::detailHeading,158,43,292,15},
    {Part::userLabel,158,60,54,12},{Part::userField,158,74,292,16},
    {Part::urlLabel,158,96,54,12},{Part::urlField,158,110,292,16},
    {Part::reveal,340,134,110,17},{Part::passwordLabel,158,137,54,12},
    {Part::passwordField,158,156,292,35},{Part::fieldRule,158,199,292,1},
    {Part::showCode,340,207,110,17},{Part::code,158,230,292,12},
    {Part::footerRule,0,249,462,1},{Part::statusLabel,12,254,438,12},
    {Part::open,290,10,78,17},{Part::close,374,10,76,17},
    {Part::groupsHeading,10,43,130,15},{Part::groupList,6,61,134,60},
    {Part::groupAction,6,125,134,17}
}};
// Below the single-row threshold, wrap search under the fixed actions.
// Keep both lists and the entire detail surface in the existing tab order.
constexpr auto narrowPlacements(int width, int height) {
    const int extra = height - minHeight;
    const int groups = extra / 3;
    // Match the compact rail at the breakpoint. Allow for both native
    // scrollbars, the root expander and an indented selected child.
    constexpr int rail = 146;
    const int left = rail + 12;
    const int body = width - left - 12;
    const int action = width - 122;
    return std::array<Placement,26>{{
        {Part::title,10,12,62,15},{Part::searchLabel,10,37,54,12},
        {Part::search,66,34,width-78,17},{Part::headerRule,0,57,width,1},
        {Part::groupRule,2,58,1,height-79},
        {Part::entriesHeading,10,160+groups,rail-16,15},
        {Part::entries,6,178+groups,rail-12,64+extra-groups},
        {Part::detailRule,rail,58,1,height-79},{Part::detailHeading,left,60,body,15},
        {Part::userLabel,left,76,body,12},{Part::userField,left,89,body,16},
        {Part::urlLabel,left,107,body,12},{Part::urlField,left,120,body,16},
        {Part::reveal,action,151,110,17},{Part::passwordLabel,left,138,body,12},
        {Part::passwordField,left,171,body,35},{Part::fieldRule,left,209,body,1},
        {Part::showCode,action,212,110,17},{Part::code,left,231,body,12},
        {Part::footerRule,0,height-21,width,1},{Part::statusLabel,12,height-16,width-24,12},
        {Part::open,width-172,10,78,17},{Part::close,width-88,10,76,17},
        {Part::groupsHeading,10,61,rail-16,15},{Part::groupList,6,78,rail-12,56+groups},
        {Part::groupAction,6,138+groups,rail-12,17}
    }};
}

constexpr auto placements(int width, int height) {
    // Windows may cap the outer frame below the requested tracking size.
    // Use the five spare units above the footer before the last value meets it.
    constexpr int shortest = minHeight - 5;
    if (height < shortest) height = shortest;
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
    auto result = compact ? compactBase : base;
    struct Growth { int x; int y; int w; int h; };
    const std::array<Growth,26> growth{{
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
        {0,groupHeightExtra,groupExtra,0}   // Groups action
    }};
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
}
