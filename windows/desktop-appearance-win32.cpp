#include "desktop-appearance-win32.h"
#include <dwmapi.h>
#include <roapi.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.UI.h>
#include <winrt/Windows.UI.ViewManagement.h>

namespace desktop_appearance {
Theme preference() noexcept {
    HIGHCONTRASTW contrast{};
    contrast.cbSize = sizeof(contrast);
    if (!SystemParametersInfoW(SPI_GETHIGHCONTRAST,contrast.cbSize,&contrast,0) ||
        (contrast.dwFlags & HCF_HIGHCONTRASTON)) return Theme::system;

    // Query on the UI thread, balancing even an existing STA's S_FALSE.
    if (FAILED(RoInitialize(RO_INIT_SINGLETHREADED))) return Theme::system;
    Theme result = Theme::system;
    try {
        using namespace winrt::Windows::UI::ViewManagement;
        const auto ink = UISettings{}.GetColorValue(UIColorType::Foreground);
        if (ink.A == 255) result = resolve(false,(Rgb{ink.R} << 16) | (Rgb{ink.G} << 8) | Rgb{ink.B});
    } catch (...) {
        // A missing runtime or unavailable preference must not break native painting.
    }
    RoUninitialize();
    return result;
}

void refresh(HWND dialog, Theme& mode) {
    const auto previous = mode;
    mode = preference();
    // Supported on Windows 11. Older DWM versions retain their default frame.
    if (previous != mode) {
        const BOOL immersive = mode == Theme::dark;
        DwmSetWindowAttribute(dialog,DWMWA_USE_IMMERSIVE_DARK_MODE,&immersive,sizeof(immersive));
    }
    RedrawWindow(dialog,nullptr,nullptr,RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
}
}
