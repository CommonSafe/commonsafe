#include "vault-file-creation.h"
#include <memory>
#include <objbase.h>
#include <ShObjIdl.h>

namespace creation {
namespace {
struct ComScope {
    HRESULT status = CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    ComScope() = default;
    ComScope(const ComScope&) = delete;
    ComScope& operator=(const ComScope&) = delete;
    ComScope(ComScope&&) = delete;
    ComScope& operator=(ComScope&&) = delete;
    ~ComScope() { if (SUCCEEDED(status)) CoUninitialize(); }
};
struct ReleaseInterface {
    template<class T> void operator()(T* ptr) const { if (ptr) ptr->Release(); }
};
}

std::optional<std::filesystem::path> chooseDirectory(HWND owner) {
    ComScope com;
    if (FAILED(com.status)) return {};
    IFileOpenDialog* raw{};
    if (FAILED(CoCreateInstance(CLSID_FileOpenDialog,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&raw)))) return {};
    std::unique_ptr<IFileOpenDialog,ReleaseInterface> picker(raw);
    if (FILEOPENDIALOGOPTIONS options{}; FAILED(picker->GetOptions(&options)) ||
        FAILED(picker->SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM |
                                  FOS_PATHMUSTEXIST | FOS_DONTADDTORECENT)) ||
        FAILED(picker->SetTitle(L"Choose local folder for new vault")) ||
        FAILED(picker->Show(owner))) return {};
    IShellItem* selected{};
    if (FAILED(picker->GetResult(&selected))) return {};
    std::unique_ptr<IShellItem,ReleaseInterface> item(selected);
    PWSTR name{};
    if (FAILED(item->GetDisplayName(SIGDN_FILESYSPATH,&name))) return {};
    const auto release = [](wchar_t* value) { CoTaskMemFree(value); };
    std::unique_ptr<wchar_t,decltype(release)> path(name,release);
    if (!path) return {};
    try { return std::filesystem::path(path.get()); }
    catch (const std::filesystem::filesystem_error&) { return {}; }
    catch (const std::bad_alloc&) { return {}; }
}
}