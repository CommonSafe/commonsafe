#include "desktop-appearance-win32.h"
#include <dwmapi.h>
#include <roapi.h>
#include <commctrl.h>
#include <windows.ui.viewmanagement.h>
#include <wrl/client.h>
#include <wrl/wrappers/corewrappers.h>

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

    using namespace ABI::Windows::UI::ViewManagement;
    const Microsoft::WRL::Wrappers::HStringReference name(RuntimeClass_Windows_UI_ViewManagement_UISettings);
    Microsoft::WRL::ComPtr<IInspectable> instance;
    if (FAILED(RoActivateInstance(name.Get(),instance.GetAddressOf())) || !instance.Get()) return Theme::system;
    Microsoft::WRL::ComPtr<IUISettings3> settings;
    if (FAILED(instance.As(&settings)) || !settings.Get()) return Theme::system;
    ABI::Windows::UI::Color ink{};
    if (FAILED(settings->GetColorValue(UIColorType_Foreground,&ink)) || ink.A != 255) return Theme::system;
    return resolve(false,(Rgb{ink.R} << 16) | (Rgb{ink.G} << 8) | Rgb{ink.B});
}

void updateEntries(HWND dialog, Theme mode) {
    const auto tree = GetDlgItem(dialog,IDC_ENTRIES);
    if (!tree) return;
    // Native tree drawing retains selection, focus and expand/collapse states.
    // CLR_NONE restores live system defaults, including high contrast.
    const auto pair = colors(mode,IDC_ENTRIES,IsWindowEnabled(tree) != FALSE);
    TreeView_SetBkColor(tree,pair ? colorRef(pair->background) : CLR_NONE);
    TreeView_SetTextColor(tree,pair ? colorRef(pair->foreground) : CLR_NONE);
}

void UiThreadAppearance::refresh(HWND dialog, Theme& mode) const {
    const auto previous = mode;
    mode = preference();
    updateEntries(dialog,mode);
    // Supported on Windows 11. Older DWM versions retain their default frame.
    if (previous != mode) {
        const BOOL immersive = mode == Theme::dark;
        DwmSetWindowAttribute(dialog,DWMWA_USE_IMMERSIVE_DARK_MODE,&immersive,sizeof(immersive));
    }
    RedrawWindow(dialog,nullptr,nullptr,RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
}
}
