// Probe live controls through the native Windows UI Automation client.
#include <windows.h>
#include <uiautomation.h>
#include <wrl/client.h>
#include <cstdio>
#include <cstdlib>
#include <cstring>
using Microsoft::WRL::ComPtr;

static int check(HWND window, const char* action) {
    ComPtr<IUIAutomation> automation;
    ComPtr<IUIAutomationElement> edit;
    if (FAILED(CoCreateInstance(CLSID_CUIAutomation, nullptr, CLSCTX_INPROC_SERVER,
                                IID_PPV_ARGS(&automation))) ||
        FAILED(automation->ElementFromHandle(window, &edit))) return 1;
    if (std::strcmp(action, "name") == 0) {
        BSTR name = nullptr;
        if (FAILED(edit->get_CurrentName(&name))) return 1;
        std::printf("%ls\n", name ? name : L"");
        SysFreeString(name);
        return 0;
    }
    if (std::strcmp(action, "invoke") == 0) {
        ComPtr<IUIAutomationInvokePattern> invoke;
        return FAILED(edit->GetCurrentPatternAs(UIA_InvokePatternId, IID_PPV_ARGS(&invoke))) ||
               !invoke || FAILED(invoke->Invoke());
    }
    if (std::strcmp(action, "password") != 0) return 1;
    BOOL password = FALSE;
    CONTROLTYPEID type = 0;
    if (FAILED(edit->get_CurrentControlType(&type)) ||
        FAILED(edit->get_CurrentIsPassword(&password))) return 1;
    std::printf("Native UIA control type %d, IsPassword %d\n", type, password);
    if (type != UIA_EditControlTypeId || !password) return 1;
    ComPtr<IUIAutomationValuePattern> pattern;
    if (FAILED(edit->GetCurrentPatternAs(UIA_ValuePatternId, IID_PPV_ARGS(&pattern)))) return 1;
    if (pattern) {
        BSTR value = nullptr;
        HRESULT result = pattern->get_CurrentValue(&value);
        bool exposed = SysStringLen(value) != 0;
        SysFreeString(value);
        if (exposed || (FAILED(result) && result != E_ACCESSDENIED && result != static_cast<HRESULT>(UIA_E_NOTSUPPORTED))) return 1;
    }
    return 0;
}

int main(int argc, char** argv) {
    if ((argc < 2 || argc > 3) || FAILED(CoInitializeEx(nullptr, COINIT_MULTITHREADED))) return 1;
    int result = check(reinterpret_cast<HWND>(std::strtoull(argv[1], nullptr, 10)),
                       argc == 3 ? argv[2] : "password");
    CoUninitialize();
    return result;
}
