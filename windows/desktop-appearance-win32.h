#pragma once
#include <windows.h>
#include <bit>
#include "desktop-appearance.h"

namespace desktop_appearance {
Theme preference() noexcept;

inline COLORREF colorRef(Rgb rgb) {
    return RGB((rgb >> 16) & 255U,(rgb >> 8) & 255U,rgb & 255U);
}

// Use the stock DC brush, with its color set on the supplied paint DC only.
// No shared system brush is mutated and no brush outlives its owner.
inline INT_PTR paint(Theme mode, UINT message, WPARAM wParam, LPARAM lParam) {
    if (mode == Theme::system || !wParam) return FALSE;
    if (message != WM_CTLCOLORDLG && message != WM_CTLCOLORSTATIC && message != WM_CTLCOLOREDIT)
        return FALSE;
    const auto dc = std::bit_cast<HDC>(wParam);
    auto background = colorRef(mode == Theme::dark ? dark.frame : light.frame);
    if (message != WM_CTLCOLORDLG) {
        const auto control = std::bit_cast<HWND>(lParam);
        const auto pair = colors(mode,GetDlgCtrlID(control),IsWindowEnabled(control) != FALSE);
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

void refresh(HWND dialog, Theme& mode);
}
