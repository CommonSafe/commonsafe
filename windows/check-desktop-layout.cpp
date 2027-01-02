#include "desktop-layout.h"
#include "desktop-appearance.h"
#include <cmath>
#include "ordinary-layout.h"
#include <algorithm>
#include <array>
#include <iostream>
#include <stdexcept>
namespace {
using desktop_layout::Part;
using desktop_layout::Placement;
constexpr std::size_t index(Part part) {
    for (std::size_t i = 0; i < desktop_layout::base.size(); ++i) {
        if (desktop_layout::base.at(i).part == part) return i;
    }
    throw std::out_of_range("Unknown workspace part");
}
bool verifyHeader() {
    int previousLeft = 74;
    int previousWidth = 152;
    for (int w = 462; w <= 1100; ++w) {
        const auto p = desktop_layout::placements(w,270);
        const auto& title = p.at(index(Part::title));
        const auto& label = p.at(index(Part::searchLabel));
        const auto& field = p.at(index(Part::search));
        if (const auto& open = p.at(index(Part::open));
            label.x < previousLeft || label.x > previousLeft+1 || label.w != 54 ||
            label.x < title.x+title.w+2 || field.x != label.x+label.w+2 ||
            field.w < previousWidth || field.x+field.w+8 != open.x || open.x != w-172)
            return false;
        if (w >= 554 && label.x != p.at(index(Part::entriesHeading)).x) return false;
        previousLeft = label.x;
        previousWidth = field.w;
    }
    return true;
}
bool verify(int w,int h) {
    const auto p=desktop_layout::placements(w,h);
    for (std::size_t i=0;i<p.size();++i) {
        const auto& z=p.at(i); const auto& orig=desktop_layout::base.at(i);
        if (z.part!=orig.part || z.w<orig.w || z.h<orig.h || z.x<0 || z.y<0 ||
            z.x+z.w>w || z.y+z.h>h) return false;
        if (w==554 && h==270 && (z.x!=orig.x || z.y!=orig.y || z.w!=orig.w || z.h!=orig.h)) return false;
    }
    const auto& search=p.at(index(Part::search));
    const auto& open=p.at(index(Part::open));
    const auto& close=p.at(index(Part::close));
    const auto& groups=p.at(index(Part::groupList));
    const auto& entries=p.at(index(Part::entries));
    const auto& detail=p.at(index(Part::detailHeading));
    const auto& footer=p.at(index(Part::footerRule));
    if (search.x+search.w>=open.x || open.x+open.w>=close.x || groups.x+groups.w>=entries.x ||
        entries.x+entries.w>=detail.x) return false;
    return close.x+close.w==w-12 && footer.w==w && footer.y==h-21 &&
        groups.h==158+h-270 && entries.h==181+h-270;
}
}
bool verifyCompact(int w, int h) {
    const auto p=desktop_layout::placements(w,h);
    for (std::size_t i = 0; i < p.size(); ++i) {
        const auto& z = p.at(i);
        if (z.part != desktop_layout::base.at(i).part || z.x<0 || z.y<0 || z.w<=0 || z.h<=0 || z.x+z.w>w || z.y+z.h>h) return false;
    }
    const auto& groups=p.at(index(Part::groupList));
    const auto& go=p.at(index(Part::groupAction));
    const auto& entries=p.at(index(Part::entries));
    const auto& detail=p.at(index(Part::detailHeading));
    const auto& search=p.at(index(Part::search));
    const auto& open=p.at(index(Part::open));
    const auto& close=p.at(index(Part::close));
    return groups.x==entries.x && groups.w==entries.w &&
        groups.y+groups.h<go.y && go.y+go.h<entries.y &&
        entries.x+entries.w<detail.x && entries.h>=75 &&
        p.at(index(Part::userField)).w>=260 && search.x+search.w<open.x &&
        open.x+open.w<close.x && close.x+close.w==w-12;
}
namespace {
using desktop_layout::ordinary::compose;
using desktop_layout::ordinary::Mode;
using desktop_layout::ordinary::Pane;
using desktop_layout::ordinary::Workspace;

template<class Rect>
bool inside(const Rect& r, int w, int h) {
    return r.x >= 0 && r.y >= 0 && r.w > 0 && r.h > 0 && r.x <= w-r.w && r.y <= h-r.h;
}

template<class Rect>
bool separate(const Placement& a, const Rect& b) {
    return a.x+a.w <= b.x || b.x+b.w <= a.x || a.y+a.h <= b.y || b.y+b.h <= a.y;
}

bool disjoint(const std::array<Placement,28>& grid, int w, int h) {
    for (const auto& item : grid) {
        if (!inside(item,w,h)) return false;
        for (const auto& other : grid) {
            if (item.part != other.part && !separate(item,other)) return false;
        }
    }
    return true;
}

bool verifyLiveGrid(int w, int h) {
    using enum Part;
    const auto grid = desktop_layout::placements(w,h);
    if (!disjoint(grid,w,h)) return false;
    const auto& field = grid.at(index(search));
    const auto& action = grid.at(index(reveal));
    const auto& second = grid.at(index(showCode));
    const auto& list = grid.at(index(entries));
    const auto& group = grid.at(index(groupList));
    const auto& user = grid.at(index(userField));
    const auto& heading = grid.at(index(detailHeading));
    const auto& edit = grid.at(index(editCopy));
    if (heading.x+heading.w+4 != edit.x || edit.x+edit.w != user.x+user.w || edit.w != 62) return false;
    if (action.x != w-122 || second.x != action.x || action.w != 110 || second.w != 110 ||
        list.y+list.h != h-28 || list.h < 64 || group.h < 56 ||
        user.x+user.w != w-12 || user.w < 114 || field.w < 152) return false;
    if (group.w < 96 || list.w < 134 || user.x != heading.x) return false;
    if (w < 462) return field.y > grid.at(index(open)).y+grid.at(index(open)).h && field.x+field.w == w-12 &&
        group.x == list.x && group.w == list.w && list.x+list.w < heading.x;
    return user.w == heading.w + 4 + edit.w &&
        (w < 554 || list.w*5 >= user.w*4);
}

bool validParts(const Workspace& view, int w, int h, Pane pane) {
    using enum Part;
    const bool single = w < 462;
    std::vector expected{title, searchLabel, search,
        headerRule, footerRule, statusLabel};
    if (!single || pane == Pane::groups)
        expected.insert(expected.end(), {groupsHeading, groupList, groupAction});
    if (!single || pane == Pane::entries)
        expected.insert(expected.end(), {entriesHeading, entries});
    if (!single || pane == Pane::detail)
        expected.insert(expected.end(), {detailHeading, userLabel, userField,
            urlLabel, urlField});

    for (const auto& item : view.parts) {
        const auto found = std::ranges::find(expected, item.part);
        if (found == expected.end() || !inside(item,w,h)) return false;
        expected.erase(found);
        if (view.link && !separate(item,*view.link)) return false;
        for (const auto& other : view.parts) {
            if (item.part != other.part && !separate(item,other)) return false;
        }
    }
    return expected.empty();
}

bool verifyColumns(const Workspace& view, int w, int h) {
    if (const auto mode = w < 554 ? Mode::compact : Mode::wide;
        view.mode != mode || view.link) return false;
    const auto original = desktop_layout::placements(w,h);
    return std::ranges::all_of(view.parts, [&original](const Placement& item) {
        const auto& ref = original.at(index(item.part));
        return item.x == ref.x && item.y == ref.y && item.w == ref.w && item.h == ref.h;
    });
}

bool verifyList(const Placement& item, int w, int h, Pane pane) {
    const int bottom = h - (pane == Pane::groups ? 51 : 28);
    return item.x == 12 && item.w == w-24 && item.y == 66 && item.y+item.h == bottom;
}

bool verifyBody(const Placement& item, int w, int h, Pane pane) {
    using enum Part;
    if (item.part == groupList || item.part == entries)
        return verifyList(item,w,h,pane);
    if (item.part == groupAction)
        return item.y+item.h == h-28 && item.h >= 17;
    if (item.part == userField || item.part == urlField)
        return item.x == 12 && item.w == w-24 && item.h >= 16;
    return true;
}

bool verifySingle(const Workspace& view, int w, int h, Pane pane) {
    using enum Pane;
    const auto& link = view.link;
    if (const auto destination = pane == entries ? groups : entries;
        view.mode != Mode::single || !link || !inside(*link,w,h) ||
        link->destination != destination || link->w < 76 || link->h < 17) return false;
    return std::ranges::all_of(view.parts, [w,h,pane](const Placement& item) {
        if (item.part == Part::search)
            return item.x == 118 && item.w >= 126 && item.x+item.w == w-12;
        if (item.part == Part::footerRule)
            return item.y == h-21 && item.w == w;
        return verifyBody(item,w,h,pane);
    });
}

bool verifyView(int w, int h, Pane pane) {
    const auto view = compose(w,h,pane);
    if (!view || !validParts(*view,w,h,pane)) return false;
    return w >= 462 ? verifyColumns(*view,w,h) : verifySingle(*view,w,h,pane);
}

bool verifyWidths(int h, Pane pane) {
    for (int w = 256; w <= 555; ++w) {
        if (!verifyView(w,h,pane)) {
            std::cerr << "FAIL ordinary workspace " << w << " x " << h << '\n';
            return false;
        }
    }
    return true;
}

bool rejectsUnsupportedSizes() {
    using enum Pane;
    struct Sample { int width; int height; Pane pane; };
    constexpr std::array samples{
        Sample{255,270,entries}, Sample{256,269,groups},
        Sample{0,0,detail}, Sample{-1,650,entries}, Sample{554,-1,detail}
    };
    return std::ranges::none_of(samples, [](const Sample& sample) {
        return compose(sample.width,sample.height,sample.pane).has_value();
    });
}

bool verifyResponsive() {
    using enum Pane;
    if (!rejectsUnsupportedSizes()) return false;

    // Return from a fictional detail to its list, visit groups, then return to the list.
    auto current = detail;
    for (const auto next : {entries, groups, entries}) {
        const auto view = compose(256,270,current);
        if (!view || !view->link || view->link->destination != next) return false;
        current = view->link->destination;
    }

    for (const auto pane : {groups, entries, detail}) {
        for (const int h : {270,271,341,650}) {
            if (!verifyWidths(h,pane)) return false;
        }
        // Keep the caller's pane through collapse, expansion and a second collapse.
        for (const int w : {900,554,553,462,461,320,256,461,462,553,554,900,320}) {
            if (!verifyView(w,490,pane)) return false;
        }
    }
    return true;
}
// The actual narrow workspace must never hide lock/close or a required action
// when a contiguous group, entry or detail pane is active.
bool verifyProductPartVisibility(const desktop_layout::ordinary::Workspace& view,
                                 int width, Pane pane) {
    using enum Part;
    const auto has=[&view](Part part) {
        return std::ranges::any_of(view.parts,[part](const Placement& p){return p.part==part;});
    };
    for (auto part : {title,searchLabel,search,headerRule,footerRule,statusLabel,open,close})
        if (!has(part)) return false;
    const bool single=width<462;
    if (single!=(view.mode==Mode::single) || single!=view.link.has_value()) return false;
    const bool groupVisible=!single || pane==Pane::groups;
    const bool entriesVisible=!single || pane==Pane::entries;
    const bool detailVisible=!single || pane==Pane::detail;
    for (auto part : {groupsHeading,groupList,groupAction}) if (has(part)!=groupVisible) return false;
    for (auto part : {entriesHeading,entries,addEntry}) if (has(part)!=entriesVisible) return false;
    constexpr std::array details{detailHeading,userLabel,userField,urlLabel,urlField,editCopy,reveal,
                                 passwordLabel,passwordField,showCode,code};
    return std::ranges::all_of(details,[has,detailVisible](Part part){return has(part)==detailVisible;});
}

bool verifyProductPartGeometry(const desktop_layout::ordinary::Workspace& view,
                               int width, int height, Pane pane) {
    using enum Pane;
    for (const auto& item : view.parts) {
        if (!inside(item,width,height) || (view.link && !separate(item,*view.link))) return false;
        for (const auto& other : view.parts)
            if (item.part!=other.part && !separate(item,other)) return false;
    }
    return !view.link || (view.link->destination==(pane==entries ? groups : entries) &&
                          inside(*view.link,width,height));
}

bool verifyProductPane(int width, int height, Pane pane) {
    const auto view=desktop_layout::ordinary::liveCompose(width,height,pane);
    return view && verifyProductPartVisibility(*view,width,pane) &&
        verifyProductPartGeometry(*view,width,height,pane);
}

bool verifyProductWidth(int width, Pane pane) {
    constexpr std::array heights{270,340,490,650};
    return std::ranges::all_of(heights,[width,pane](int height){return verifyProductPane(width,height,pane);});
}

bool verifyProductPanes() {
    using enum Pane;
    for (const auto pane : {groups,entries,detail}) {
        for (int width=300;width<=1100;++width)
            if (!verifyProductWidth(width,pane)) return false;
    }
    return true;
}
bool verifyShortGrid(int w, int h) {
    using enum Part;
    const auto grid = desktop_layout::placements(w,h);
    if (!disjoint(grid,w,h)) return false;
    for (std::size_t i = 0; i < grid.size(); ++i) {
        const auto& item = grid.at(i);
        const auto& original = desktop_layout::base.at(i);
        if (item.part != original.part || item.h < std::min(12,original.h)) return false;
    }
    for (const auto part : {search,open,close,groupAction,reveal,showCode,userField,urlField,passwordField}) {
        if (grid.at(index(part)).h < desktop_layout::base.at(index(part)).h) return false;
    }
    const auto& groups = grid.at(index(groupList));
    const auto& tree = grid.at(index(entries));
    const auto& footer = grid.at(index(footerRule));
    return groups.h >= 54 && tree.h >= 54 && groups.w >= 96 && tree.w >= 134 &&
        grid.at(index(search)).w >= 152 && grid.at(index(reveal)).w >= 110 &&
        grid.at(index(showCode)).w >= 110 && footer.y == h-14 && footer.w == w;
}

bool verifyShortFrames() {
    // 1028 x 749 client, native base units 11 x 28 and 13 x 32 pixels.
    if (!verifyShortGrid(374,214) || !verifyShortGrid(316,187)) return false;
    for (int h = 187; h < 265; ++h) {
        for (int w = 300; w <= 1100; ++w) {
            if (!verifyShortGrid(w,h)) {
                std::cerr << "FAIL short client " << w << " x " << h << '\n';
                return false;
            }
        }
    }
    std::cout << "PASS 62478 short client sizes with 28 disjoint controls and two full rows per list\n";
    return true;
}

bool verifyLiveSizes() {
    for (int w = 300; w <= 1100; ++w) {
        for (int h : {270,271,340,650}) {
            if (!verifyLiveGrid(w,h)) {
                std::cerr << "FAIL live grid " << w << " x " << h << '\n';
                return false;
            }
        }
    }
    std::cout << "PASS 3204 live grid sizes with all controls present and disjoint\n";
    // A capped native frame can leave slightly less than the tracking minimum.
    for (int w : {300,461,462,553,554,720}) {
        for (int h = 265; h < 270; ++h) {
            if (!disjoint(desktop_layout::placements(w,h),w,h)) {
                std::cerr << "FAIL capped frame " << w << " x " << h << '\n';
                return false;
            }
        }
    }
    return true;
}
}
namespace {
double luminance(desktop_appearance::Rgb rgb) {
    const auto linear = [](unsigned channel) {
        const double component = (channel & 255U) / 255.0;
        if (component <= 0.04045) return component / 12.92;
        return std::pow((component + 0.055) / 1.055,2.4);
    };
    return 0.2126*linear(rgb >> 16) + 0.7152*linear(rgb >> 8) + 0.0722*linear(rgb);
}

bool verifyContrast(desktop_appearance::Theme mode, int id, double& minimum) {
    using namespace desktop_appearance;
    using enum Theme;
    const auto pair = colors(mode,id,true);
    if (!pair || colors(mode,id,false) || colors(system,id,true)) return false;
    const double fg = luminance(pair->foreground);
    const double bg = luminance(pair->background);
    if ((fg > bg) != (mode == dark)) return false;
    const double ratio = (std::max(fg,bg)+0.05)/(std::min(fg,bg)+0.05);
    minimum = std::min(minimum,ratio);
    if (id == IDC_ENTRIES || id == IDC_GROUP_NAV) {
        std::cout << (mode == light ? "Light" : "Dark")
                  << (id == IDC_ENTRIES ? " entries " : " groups ") << ratio << ":1\n";
    }
    return true;
}

bool verifyAppearanceMode(desktop_appearance::Theme mode) {
    using namespace desktop_appearance;
    double minimum = 21.0;
    for (const int id : {IDC_WORKSPACE_TITLE,IDC_ENTRIES_HEADING,IDC_GROUPS_HEADING,IDC_DETAILS_HEADING,
            IDC_SEARCH_LABEL,IDC_WORKSPACE_USER_LABEL,IDC_COPY_MASTER_LABEL,IDC_STATUS,IDC_CODE,
            IDC_SEARCH,IDC_COPY_NAME,IDC_COPY_FOLDER,IDC_ADD_USERNAME,IDC_ADD_URL,IDC_USERNAME,IDC_URL,
            IDC_GROUP_NAV,IDC_ENTRIES}) {
        if (!verifyContrast(mode,id,minimum)) return false;
    }
    if (minimum < 4.5) return false;
    for (int id : {IDC_OPEN,IDC_COPY_EDIT,IDC_ENTRY_PASSWORD,
                   IDC_COPY_MASTER,IDC_COPY_VALUE,IDC_ADD_PASSWORD,IDC_COPY_FIELD,-1}) {
        if (colors(mode,id,true)) return false;
    }
    std::cout << (mode == Theme::light ? "Light" : "Dark") << " minimum text contrast " << minimum << ":1\n";
    return true;
}

bool verifyAppearance() {
    using namespace desktop_appearance;
    using enum Theme;
    using enum Role;
    static_assert(resolve(false,0U) == light && resolve(false,0xFFFFFFU) == dark);
    static_assert(resolve(false,0x777777U) == system && resolve(false,std::nullopt) == system);
    static_assert(resolve(std::nullopt,0U) == system && resolve(true,0xFFFFFFU) == system);
    static_assert(role(IDC_WORKSPACE_TITLE) == title && role(IDC_STATUS) == heading);
    static_assert(role(IDC_SEARCH_LABEL) == label && role(IDC_SEARCH) == input);
    static_assert(role(IDC_USERNAME) == detail);
    return verifyAppearanceMode(light) && verifyAppearanceMode(dark);
}
}

int main() {
    if (!verifyAppearance()) {
        std::cerr << "FAIL workspace contrast or native color fallback\n";
        return 1;
    }
    std::cout << "PASS ordinary appearance, high contrast, disabled and native states\n";
    if (!verifyProductPanes()) { std::cerr << "FAIL live protected pane geometry\n"; return 1; }
    std::cout << "PASS live protected pane geometry: full actions and navigation\n";
    if (!verifyLiveSizes()) return 1;
    if (!verifyShortFrames()) return 1;
    if (!verifyHeader()) {
        std::cerr << "FAIL responsive search header\n";
        return 1;
    }
    std::cout << "PASS search header alignment and input growth at 639 widths\n";
    if (!verifyResponsive()) {
        std::cerr << "FAIL responsive presentation geometry\n";
        return 1;
    }
    std::cout << "PASS ordinary pane sweep and resize transitions\n";
    for (int w:std::array<int,4>{462,480,520,553}) {
        for (int h:std::array<int,3>{270,340,650}) {
            if (!verifyCompact(w,h)) {
                std::cerr << "FAIL compact workspace geometry " << w << " x " << h << '\n';
                return 1;
            }
        }
    }

    constexpr std::array<int,5> widths{554,600,720,900,1100};
    constexpr std::array<int,4> heights{270,340,490,650};
    for (int w:widths) for (int h:heights) {
        if (!verify(w,h)) {
            std::cerr << "FAIL product-resource geometry " << w << " x " << h << '\n';
            return 1;
        }
    }
    std::cout << "PASS 32 product-resource geometry cases, 28 placements per size\n";
}
