#pragma once
#include <Windows.h>
#include "resource.h"
#include "desktop-layout.h"

namespace desktop_layout {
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
}
