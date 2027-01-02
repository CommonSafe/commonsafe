#pragma once
#include <Windows.h>
#include <bit>
#include "desktop-appearance.h"

namespace desktop_appearance {
// One owner on the dialog thread, constructed before any appearance queries
// and destroyed only after the last dialog using it has closed.
class UiThreadAppearance final {
public:
    UiThreadAppearance() noexcept;
    ~UiThreadAppearance();
    UiThreadAppearance(const UiThreadAppearance&) = delete;
    UiThreadAppearance& operator=(const UiThreadAppearance&) = delete;
    UiThreadAppearance(UiThreadAppearance&&) = delete;
    UiThreadAppearance& operator=(UiThreadAppearance&&) = delete;

    Theme preference() const noexcept;
    void refresh(HWND dialog, Theme& mode) const;

private:
    const DWORD threadId = GetCurrentThreadId();
    const HRESULT initialization;
};

inline COLORREF colorRef(Rgb rgb) {
    return RGB((rgb >> 16) & 255U,(rgb >> 8) & 255U,rgb & 255U);
}

void updateEntries(HWND dialog, Theme mode);

// Use the stock DC brush, with its color set on the supplied paint DC only.
// No shared system brush is mutated and no brush outlives its owner.
inline INT_PTR paint(Theme mode, UINT message, WPARAM wParam, LPARAM lParam) {
    if (mode == Theme::system || !wParam) return FALSE;
    if (message != WM_CTLCOLORDLG && message != WM_CTLCOLORSTATIC && message != WM_CTLCOLOREDIT &&
        message != WM_CTLCOLORLISTBOX)
        return FALSE;
    const auto dc = std::bit_cast<HDC>(wParam);
    auto background = colorRef(mode == Theme::dark ? darkPalette.frame : lightPalette.frame);
    if (message != WM_CTLCOLORDLG) {
        const auto control = std::bit_cast<HWND>(lParam);
        const int id = GetDlgCtrlID(control);
        if (id == IDC_ENTRIES || (message == WM_CTLCOLORLISTBOX) != (id == IDC_GROUP_NAV)) return FALSE;
        const auto pair = colors(mode,id,IsWindowEnabled(control) != FALSE);
        if (!pair) return FALSE;
        background = colorRef(pair->background);
        SetTextColor(dc,colorRef(pair->foreground));
        SetBkColor(dc,background);
    }
    SetDCBrushColor(dc,background);
    return std::bit_cast<INT_PTR>(GetStockObject(DC_BRUSH));
}

inline bool changed(UINT message) {
    return message == WM_SETTINGCHANGE || message == WM_THEMECHANGED || message == WM_SYSCOLORCHANGE;
}

}
