#include "desktop-layout.h"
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
int main() {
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
