#pragma once
#include <array>
namespace desktop_layout {
enum class Part { title, searchLabel, search, headerRule, groupRule, entriesHeading, entries,
    detailRule, detailHeading, userLabel, userField, urlLabel, urlField, reveal,
    passwordLabel, passwordField, fieldRule, showCode, code, footerRule, statusLabel,
    open, close, groupsHeading, groupList, groupAction };
struct Placement { Part part; int x; int y; int w; int h; };
inline constexpr int minWidth = 462;
inline constexpr int wideWidth = 554;
inline constexpr int minHeight = 270;
inline constexpr std::array<Placement,26> base{{
    {Part::title,10,12,62,15},{Part::searchLabel,74,13,42,12},{Part::search,118,10,256,17},
    {Part::headerRule,0,35,554,1},{Part::groupRule,88,36,1,213},
    {Part::entriesHeading,96,43,132,15},{Part::entries,94,61,134,181},
    {Part::detailRule,234,36,1,213},{Part::detailHeading,246,43,284,15},
    {Part::userLabel,246,64,54,12},{Part::userField,302,61,228,16},
    {Part::urlLabel,246,88,54,12},{Part::urlField,302,85,228,16},
    {Part::reveal,420,113,110,17},{Part::passwordLabel,246,116,54,12},
    {Part::passwordField,302,136,228,35},{Part::fieldRule,246,182,284,1},
    {Part::showCode,420,194,110,17},{Part::code,302,218,228,12},
    {Part::footerRule,0,249,554,1},{Part::statusLabel,12,254,530,12},
    {Part::open,382,10,78,17},{Part::close,466,10,76,17},
    {Part::groupsHeading,10,43,72,15},{Part::groupList,6,61,76,158},
    {Part::groupAction,6,225,76,17}
}};
inline constexpr std::array<Placement,26> compactBase{{
    {Part::title,10,12,62,15},{Part::searchLabel,74,13,42,12},{Part::search,118,10,164,17},
    {Part::headerRule,0,35,462,1},{Part::groupRule,2,36,1,213},
    {Part::entriesHeading,10,148,130,15},{Part::entries,6,166,134,76},
    {Part::detailRule,146,36,1,213},{Part::detailHeading,158,43,280,15},
    {Part::userLabel,158,64,54,12},{Part::userField,214,61,224,16},
    {Part::urlLabel,158,88,54,12},{Part::urlField,214,85,224,16},
    {Part::reveal,328,113,110,17},{Part::passwordLabel,158,116,54,12},
    {Part::passwordField,214,136,224,35},{Part::fieldRule,158,182,280,1},
    {Part::showCode,328,194,110,17},{Part::code,214,218,224,12},
    {Part::footerRule,0,249,462,1},{Part::statusLabel,12,254,438,12},
    {Part::open,290,10,78,17},{Part::close,374,10,76,17},
    {Part::groupsHeading,10,43,130,15},{Part::groupList,6,61,134,60},
    {Part::groupAction,6,125,134,17}
}};
constexpr auto placements(int width, int height) {
    const bool compact = width < wideWidth;
    const int baseWidth = compact ? minWidth : wideWidth;
    const int horizontal = width > baseWidth ? width - baseWidth : 0;
    const int vertical = height > minHeight ? height - minHeight : 0;
    const int railExtra = compact ? 0 : (horizontal / 6 < 45 ? horizontal / 6 : 45);
    const int listExtra = compact ? horizontal / 3 : (horizontal - railExtra) / 2;
    const int groupExtra = compact ? listExtra : railExtra;
    const int groupHeightExtra = compact ? vertical / 3 : vertical;
    const int entryShift = compact ? groupHeightExtra : 0;
    const int detailShift = railExtra + listExtra;
    const int detailExtra = horizontal - detailShift;
    auto result = compact ? compactBase : base;
    for (auto& p : result) {
        switch (p.part) {
        case Part::headerRule: case Part::search: p.w += horizontal; break;
        case Part::open: case Part::close: p.x += horizontal; break;
        case Part::groupRule: p.x += railExtra; p.h += vertical; break;
        case Part::entriesHeading: p.x += railExtra; p.w += listExtra; p.y += entryShift; break;
        case Part::entries: p.x += railExtra; p.w += listExtra; p.y += entryShift; p.h += vertical-entryShift; break;
        case Part::detailRule: p.x += detailShift; p.h += vertical; break;
        case Part::detailHeading: case Part::userField: case Part::urlField:
        case Part::passwordField: case Part::fieldRule: case Part::code:
            p.x += detailShift; p.w += detailExtra; break;
        case Part::userLabel: case Part::urlLabel: case Part::passwordLabel:
            p.x += detailShift; break;
        case Part::reveal: case Part::showCode: p.x += horizontal; break;
        case Part::footerRule: case Part::statusLabel: p.w += horizontal; p.y += vertical; break;
        case Part::groupsHeading: p.w += groupExtra; break;
        case Part::groupList: p.w += groupExtra; p.h += groupHeightExtra; break;
        case Part::groupAction: p.w += groupExtra; p.y += groupHeightExtra; break;
        case Part::title: case Part::searchLabel: break;
        }
    }
    return result;
}
}
