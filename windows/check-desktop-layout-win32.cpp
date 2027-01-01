#include "desktop-layout-win32.h"
#include <windowsx.h>
#include <iostream>
namespace {
constexpr int layoutStudyId=3100;
constexpr int largeStudyId=3101;
INT_PTR CALLBACK studyProc(HWND,UINT,WPARAM,LPARAM) { return FALSE; }
bool sized(HWND dialog, int width, int height) {
    RECT expected{0,0,width,height};
    if (!MapDialogRect(dialog,&expected) ||
        !AdjustWindowRectEx(&expected,static_cast<DWORD>(GetWindowLongPtrW(dialog,GWL_STYLE)),FALSE,
            static_cast<DWORD>(GetWindowLongPtrW(dialog,GWL_EXSTYLE)))) return false;
    if (!SetWindowPos(dialog,nullptr,0,0,expected.right-expected.left,expected.bottom-expected.top,
        SWP_NOZORDER|SWP_NOACTIVATE)) return false;
    return desktop_layout::resize(dialog);
}
bool captionFits(HWND dialog, int id) {
    const auto label = GetDlgItem(dialog,id);
    std::array<wchar_t,64> caption{};
    RECT bounds{};
    if (!label || !GetClientRect(label,&bounds) ||
        GetWindowTextLengthW(label) >= static_cast<int>(caption.size()) ||
        !GetWindowTextW(label,caption.data(),static_cast<int>(caption.size()))) return false;
    const auto dc = GetDC(label);
    if (!dc) return false;
    const auto previous = SelectObject(dc,GetWindowFont(label));
    RECT text{};
    const auto height = DrawTextW(dc,caption.data(),-1,&text,DT_CALCRECT | DT_SINGLELINE);
    if (previous) SelectObject(dc,previous);
    ReleaseDC(label,dc);
    std::cout << "Control " << id << " caption " << text.right << "x" << height
              << " in " << bounds.right << "x" << bounds.bottom << " px\n";
    return previous && height > 0 && height <= bounds.bottom && text.right <= bounds.right;
}
bool captionsFit(HWND dialog) {
    for (const int id : {IDC_SEARCH_LABEL, IDC_WORKSPACE_TITLE, IDC_GROUPS_HEADING,
                         IDC_ENTRIES_HEADING, IDC_DETAILS_HEADING}) {
        if (!captionFits(dialog,id)) return false;
    }
    return true;
}
bool actual(HWND dialog) {
    RECT client{};
    RECT units{0,0,4,8};
    if (!GetClientRect(dialog,&client) || !MapDialogRect(dialog,&units) || !units.right || !units.bottom) return false;
    const auto expected=desktop_layout::placements(MulDiv(client.right,4,units.right),MulDiv(client.bottom,8,units.bottom));
    for (std::size_t i = 0; i < expected.size(); ++i) {
        const auto& p = expected.at(i);
        const auto id=desktop_layout::controlIds.at(i);
        auto child=GetDlgItem(dialog,id);
        RECT want{p.x,p.y,p.x+p.w,p.y+p.h};
        RECT got{};
        if (!child || !MapDialogRect(dialog,&want) || !GetWindowRect(child,&got)) return false;
        std::array<POINT,2> corners{{{got.left,got.top},{got.right,got.bottom}}};
        MapWindowPoints(nullptr,dialog,corners.data(),static_cast<UINT>(corners.size()));
        got = {corners[0].x,corners[0].y,corners[1].x,corners[1].y};
        if (!EqualRect(&want,&got)) { std::cerr << "Unexpected rectangle for control " << id << '\n'; return false; }
        if (!(GetWindowLongPtrW(child,GWL_STYLE) & WS_VISIBLE)) return false;
    }
    return true;
}
int study(int resource, RECT& units) {
    const auto dialog=CreateDialogParamW(GetModuleHandleW(nullptr),MAKEINTRESOURCEW(resource),
        nullptr,studyProc,0);
    if (!dialog) return 1;
    units = {0,0,4,8};
    if (!MapDialogRect(dialog,&units)) { DestroyWindow(dialog); return 1; }
    std::cout << "Resource " << resource << " base units " << units.right << "x" << units.bottom << " px\n";
    if (MINMAXINFO bounds{}; !desktop_layout::minimumWindow(dialog,&bounds) || bounds.ptMinTrackSize.x<=0 || bounds.ptMinTrackSize.y<=0) {
        DestroyWindow(dialog); return 1;
    }
    const auto search=GetDlgItem(dialog,IDC_SEARCH);
    const auto list=GetDlgItem(dialog,IDC_ENTRIES);
    if (!search || !list || !SetWindowTextW(search,L"Workshop")) { DestroyWindow(dialog); return 1; }
    ListBox_AddString(list,L"Notes");
    ListBox_AddString(list,L"Calendar");
    SendMessageW(list,LB_SETCURSEL,1,0);
    constexpr std::array<int,9> widths{554,720,1100,520,462,553,554,720,554};
    constexpr std::array<int,9> heights{270,340,650,340,270,650,340,340,270};
    for (std::size_t i=0;i<widths.size();++i) {
        std::array<wchar_t,32> query{};
        if (!sized(dialog,widths.at(i),heights.at(i)) || !actual(dialog) || !captionsFit(dialog) ||
            GetWindowTextW(search,query.data(),static_cast<int>(query.size()))!=8 ||
            lstrcmpW(query.data(),L"Workshop")!=0 || SendMessageW(list,LB_GETCURSEL,0,0)!=1) {
            std::cerr << "FAIL Win32 presentation adapter size " << widths.at(i) << '\n';
            DestroyWindow(dialog); return 1;
        }
    }
    DestroyWindow(dialog);
    return 0;
}
}
int main() {
    RECT normal{};
    RECT large{};
    if (study(layoutStudyId,normal) || study(largeStudyId,large)) return 1;
    if (large.right <= normal.right || large.bottom <= normal.bottom) {
        std::cerr << "FAIL larger font did not increase dialog base units\n";
        return 1;
    }
    std::cout << "PASS 9 native adapter transitions per font, 5 captions fit, all 26 positions and fictional state preserved\n";
}
