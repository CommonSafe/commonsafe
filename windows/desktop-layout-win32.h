#pragma once
#include <Windows.h>
#include <CommCtrl.h>
#include "resource.h"
#include "desktop-layout.h"
#include "ordinary-layout.h"

namespace desktop_layout {
// Let the entry tree receive Enter instead of the dialog's default button.
inline LRESULT CALLBACK entryReadKeys(HWND control, UINT message, WPARAM wParam, LPARAM lParam,
                                     UINT_PTR id, DWORD_PTR) {
    if (message == WM_NCDESTROY) RemoveWindowSubclass(control,entryReadKeys,id);
    const auto result=DefSubclassProc(control,message,wParam,lParam);
    if (message==WM_GETDLGCODE && wParam==VK_RETURN) return result | DLGC_WANTMESSAGE;
    return result;
}
inline bool installEntryReadKeys(HWND tree) {
    return tree && SetWindowSubclass(tree,entryReadKeys,3,0)!=FALSE;
}

inline constexpr std::array<int,28> controlIds{
    IDC_WORKSPACE_TITLE, IDC_SEARCH_LABEL, IDC_SEARCH, IDC_WORKSPACE_HEADER_SEPARATOR,
    IDC_WORKSPACE_GROUP_SEPARATOR, IDC_ENTRIES_HEADING, IDC_ENTRIES, IDC_WORKSPACE_DETAIL_SEPARATOR,
    IDC_DETAILS_HEADING, IDC_WORKSPACE_USER_LABEL, IDC_USERNAME, IDC_WORKSPACE_URL_LABEL, IDC_URL,
    IDC_REVEAL, IDC_WORKSPACE_PASSWORD_LABEL, IDC_ENTRY_PASSWORD, IDC_WORKSPACE_FIELD_SEPARATOR,
    IDC_SHOW_CODE, IDC_CODE, IDC_WORKSPACE_FOOTER_SEPARATOR, IDC_STATUS, IDC_OPEN, IDCANCEL,
    IDC_GROUPS_HEADING, IDC_GROUP_NAV, IDC_GO_TO_GROUP, IDC_COPY_EDIT, IDC_ADD_ENTRY
};

inline bool minimumWindow(HWND dialog, MINMAXINFO* info)
{
    if (!info) return false;
    RECT client{0,0,narrowWidth,minHeight};
    if (!MapDialogRect(dialog,&client) ||
        !AdjustWindowRectEx(&client,static_cast<DWORD>(GetWindowLongPtrW(dialog,GWL_STYLE)),FALSE,
            static_cast<DWORD>(GetWindowLongPtrW(dialog,GWL_EXSTYLE)))) return false;
    info->ptMinTrackSize.x = client.right-client.left;
    info->ptMinTrackSize.y = client.bottom-client.top;
    return true;
}

inline bool resize(HWND dialog)
{
    RECT client{};
    RECT units{0,0,4,8};
    if (!GetClientRect(dialog,&client) || !MapDialogRect(dialog,&units) ||
        units.right <= 0 || units.bottom <= 0) return false;
    const auto target = placements(MulDiv(client.right,4,units.right),MulDiv(client.bottom,8,units.bottom));
    struct Move { HWND child; RECT rect; };
    std::array<Move,controlIds.size()> moves{};
    for (std::size_t i = 0; i < target.size(); ++i) {
        const auto& part = target.at(i);
        const auto child = GetDlgItem(dialog,controlIds.at(i));
        RECT rect{part.x,part.y,part.x+part.w,part.y+part.h};
        if (!child || !MapDialogRect(dialog,&rect)) return false;
        // A round trip through dialog units can overshoot by a pixel.
        if (part.part == Part::headerRule || part.part == Part::footerRule) rect.right = client.right;
        moves.at(i) = {child,rect};
    }
    auto batch = BeginDeferWindowPos(static_cast<int>(moves.size()));
    if (!batch) return false;
    for (const auto& move : moves) {
        const auto& rect = move.rect;
        batch = DeferWindowPos(batch,move.child,nullptr,rect.left,rect.top,rect.right-rect.left,
            rect.bottom-rect.top,SWP_NOZORDER|SWP_NOACTIVATE);
        if (!batch) return false;
    }
    return EndDeferWindowPos(batch) != FALSE;
}
template<class Position>
bool presentPaneLink(HWND navigation, const ordinary::Workspace& target,
                     ordinary::Pane pane, bool unlocked, Position position) {
    if (!target.link) {
        ShowWindow(navigation,SW_HIDE);
        return true;
    }
    if (!position(navigation,*target.link,false)) return false;
    const wchar_t* caption=L"&Entries";
    if (pane==ordinary::Pane::entries) caption=L"&Groups";
    else if (pane==ordinary::Pane::detail) caption=L"&Back to entries";
    SetWindowTextW(navigation,caption);
    EnableWindow(navigation,unlocked);
    ShowWindow(navigation,SW_SHOWNA);
    return true;
}
// Change only presentation; enabled states and the native control instances are owned
// by the protected workspace. The form must never be uncovered during a resize.
inline std::optional<ordinary::Mode> presentOrdinary(HWND dialog,ordinary::Pane pane,bool editing,bool unlocked)
{
    using ordinary::Mode;
    RECT client{};
    RECT units{0,0,4,8};
    const auto navigation=GetDlgItem(dialog,IDC_PANE_NAV);
    if (!navigation || !GetClientRect(dialog,&client) || !MapDialogRect(dialog,&units) ||
        units.right<=0 || units.bottom<=0) return std::nullopt;
    const int width=MulDiv(client.right,4,units.right);
    const int height=MulDiv(client.bottom,8,units.bottom);
    const auto target=ordinary::liveCompose(width,height,pane);
    if (editing) {
        ShowWindow(navigation,SW_HIDE);
        return resize(dialog) ? std::optional{Mode::compact} : std::nullopt;
    }
    if (!target) return std::nullopt;
    auto position=[dialog,&client](HWND child,const auto& part,bool rule) {
        RECT rect{part.x,part.y,part.x+part.w,part.y+part.h};
        if (!child || !MapDialogRect(dialog,&rect)) return false;
        if (rule) rect.right=client.right;
        return MoveWindow(child,rect.left,rect.top,rect.right-rect.left,rect.bottom-rect.top,TRUE)!=FALSE;
    };
    std::array<bool,controlIds.size()> visible{};
    for (const auto& part : target->parts) {
        const auto found=std::ranges::find(base,part.part,&Placement::part);
        if (found==base.end()) return std::nullopt;
        const auto index=static_cast<size_t>(std::distance(base.begin(),found));
        if (index>=controlIds.size() || visible.at(index)) return std::nullopt;
        visible.at(index)=true;
        if (!position(GetDlgItem(dialog,controlIds.at(index)),part,
                      part.part==Part::headerRule || part.part==Part::footerRule)) return std::nullopt;
    }
    for (size_t index=0;index<controlIds.size();++index)
        ShowWindow(GetDlgItem(dialog,controlIds.at(index)),visible.at(index) ? SW_SHOWNA : SW_HIDE);
    if (!presentPaneLink(navigation,*target,pane,unlocked,position)) return std::nullopt;
    return target->mode;
}

}
