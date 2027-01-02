#include "desktop-appearance-win32.h"
#include <dwmapi.h>
#include <roapi.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.UI.h>
#include <winrt/Windows.UI.ViewManagement.h>

namespace desktop_appearance {
UiThreadAppearance::UiThreadAppearance() noexcept
    : threadId(GetCurrentThreadId()), initialization(RoInitialize(RO_INIT_SINGLETHREADED)) {}

UiThreadAppearance::~UiThreadAppearance() {
    // S_OK and S_FALSE both own one initialization. A failed call owns none.
    if (SUCCEEDED(initialization)) RoUninitialize();
}

Theme UiThreadAppearance::preference() const noexcept {
    if (FAILED(initialization) || GetCurrentThreadId() != threadId) return Theme::system;
    HIGHCONTRASTW contrast{};
    contrast.cbSize = sizeof(contrast);
    if (!SystemParametersInfoW(SPI_GETHIGHCONTRAST,contrast.cbSize,&contrast,0) ||
        (contrast.dwFlags & HCF_HIGHCONTRASTON)) return Theme::system;

    Theme result = Theme::system;
    try {
        using namespace winrt::Windows::UI::ViewManagement;
        const auto ink = UISettings{}.GetColorValue(UIColorType::Foreground);
        if (ink.A == 255) result = resolve(false,(Rgb{ink.R} << 16) | (Rgb{ink.G} << 8) | Rgb{ink.B});
    } catch (...) {
        // A missing runtime or unavailable preference must not break native painting.
    }
    return result;
}

void UiThreadAppearance::refresh(HWND dialog, Theme& mode) const {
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
