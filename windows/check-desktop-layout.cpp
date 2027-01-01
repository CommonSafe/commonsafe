#include "desktop-layout.h"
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
        detail.w>=260 && search.x+search.w<open.x &&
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

bool validParts(const Workspace& view, int w, int h, Pane pane) {
    const bool single = w < 462;
    std::vector expected{Part::title, Part::searchLabel, Part::search,
        Part::headerRule, Part::footerRule, Part::statusLabel};
    if (!single || pane == Pane::groups)
        expected.insert(expected.end(), {Part::groupsHeading, Part::groupList, Part::groupAction});
    if (!single || pane == Pane::entries)
        expected.insert(expected.end(), {Part::entriesHeading, Part::entries});
    if (!single || pane == Pane::detail)
        expected.insert(expected.end(), {Part::detailHeading, Part::userLabel, Part::userField,
            Part::urlLabel, Part::urlField});

    for (const auto& item : view.parts) {
        const auto found = std::find(expected.begin(), expected.end(), item.part);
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
    return std::all_of(view.parts.begin(), view.parts.end(), [&original](const Placement& item) {
        const auto& ref = original.at(index(item.part));
        return item.x == ref.x && item.y == ref.y && item.w == ref.w && item.h == ref.h;
    });
}

bool verifyList(const Placement& item, int w, int h, Pane pane) {
    const int bottom = h - (pane == Pane::groups ? 51 : 28);
    return item.x == 12 && item.w == w-24 && item.y == 66 && item.y+item.h == bottom;
}

bool verifyBody(const Placement& item, int w, int h, Pane pane) {
    if (item.part == Part::groupList || item.part == Part::entries)
        return verifyList(item,w,h,pane);
    if (item.part == Part::groupAction)
        return item.y+item.h == h-28 && item.h >= 17;
    if (item.part == Part::userField || item.part == Part::urlField)
        return item.x == 12 && item.w == w-24 && item.h >= 16;
    return true;
}

bool verifySingle(const Workspace& view, int w, int h, Pane pane) {
    const auto& link = view.link;
    if (const auto destination = pane == Pane::entries ? Pane::groups : Pane::entries;
        view.mode != Mode::single || !link || !inside(*link,w,h) ||
        link->destination != destination || link->w < 76 || link->h < 17) return false;
    return std::all_of(view.parts.begin(), view.parts.end(), [w,h,pane](const Placement& item) {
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
    struct Sample { int width; int height; Pane pane; };
    constexpr std::array samples{
        Sample{255,270,Pane::entries}, Sample{256,269,Pane::groups},
        Sample{0,0,Pane::detail}, Sample{-1,650,Pane::entries}, Sample{554,-1,Pane::detail}
    };
    return std::none_of(samples.begin(), samples.end(), [](const Sample& sample) {
        return compose(sample.width,sample.height,sample.pane).has_value();
    });
}

bool verifyResponsive() {
    if (!rejectsUnsupportedSizes()) return false;

    // Return from a fictional detail to its list, visit groups, then return to the list.
    auto current = Pane::detail;
    for (const auto next : {Pane::entries, Pane::groups, Pane::entries}) {
        const auto view = compose(256,270,current);
        if (!view || !view->link || view->link->destination != next) return false;
        current = view->link->destination;
    }

    for (const auto pane : {Pane::groups, Pane::entries, Pane::detail}) {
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
}
int main() {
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
    std::cout << "PASS 32 product-resource geometry cases, 26 placements per size\n";
}
