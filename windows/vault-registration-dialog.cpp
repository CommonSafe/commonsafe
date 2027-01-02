#include "vault-registration.h"
#include "vault-file-creation.h"
#include "resource.h"
#include <array>
#include <bit>
#include <CommCtrl.h>

namespace registration {
namespace {
struct ManagerState {
    std::optional<Store> store;
    std::optional<Catalog> catalog;
    std::optional<Intent> choice;
};

void status(HWND dialog, const wchar_t* message) {
    SetDlgItemTextW(dialog,IDC_NAMES_STATUS,message);
}

std::optional<size_t> selected(HWND dialog, const ManagerState& state) {
    const auto row = SendDlgItemMessageW(dialog,IDC_NAMES_LIST,LB_GETCURSEL,0,0);
    if (row == LB_ERR || !state.catalog || static_cast<size_t>(row) >= state.catalog->rows().size()) return {};
    return static_cast<size_t>(row);
}

std::optional<std::wstring> label(HWND dialog) {
    std::array<wchar_t,129> value{};
    GetDlgItemTextW(dialog,IDC_NAMES_EDIT,value.data(),static_cast<int>(value.size()));
    return Catalog::normalized(value.data());
}

void controls(HWND dialog, const ManagerState& state) {
    const bool available = state.catalog.has_value();
    const bool hasSelection = selected(dialog,state).has_value();
    EnableWindow(GetDlgItem(dialog,IDC_NAMES_EDIT),available && state.catalog->rows().size() < Catalog::capacity);
    EnableWindow(GetDlgItem(dialog,IDC_NAMES_ADD),available && state.catalog->rows().size() < Catalog::capacity &&
        label(dialog).has_value());
    const auto typed = label(dialog);
    EnableWindow(GetDlgItem(dialog,IDC_NAMES_CREATE),available && state.catalog->rows().size() < Catalog::capacity &&
        typed && creation::validName(*typed));
    EnableWindow(GetDlgItem(dialog,IDC_NAMES_REOPEN),hasSelection);
    EnableWindow(GetDlgItem(dialog,IDC_NAMES_FORGET),hasSelection);
}

void refresh(HWND dialog, ManagerState& state) {
    auto list = GetDlgItem(dialog,IDC_NAMES_LIST);
    SendMessageW(list,LB_RESETCONTENT,0,0);
    state.catalog = state.store ? state.store->load() : std::nullopt;
    if (state.catalog) {
        for (const auto& row : state.catalog->rows()) {
            const auto text = row.name + L" (" + row.id.substr(1,8) + L")";
            const auto result = SendMessageW(list,LB_ADDSTRING,0,std::bit_cast<LPARAM>(text.c_str()));
            if (result == LB_ERR || result == LB_ERRSPACE) {
                SendMessageW(list,LB_RESETCONTENT,0,0);
                state.catalog.reset();
                break;
            }
        }
    }
    SendMessageW(list,LB_SETCURSEL,static_cast<WPARAM>(-1),0);
    status(dialog,state.catalog ? L"Select a saved name or add an existing vault."
                               : L"Saved names unavailable. You can open a file once.");
    controls(dialog,state);
}

void reportUnavailable(HWND dialog) {
    status(dialog,L"Saved names unavailable. Cancel and try again.");
    for (int id : {IDC_NAMES_EDIT,IDC_NAMES_LIST,IDC_NAMES_ADD,IDC_NAMES_REOPEN,IDC_NAMES_FORGET,IDC_NAMES_CREATE})
        EnableWindow(GetDlgItem(dialog,id),FALSE);
}

void forgetSelected(HWND dialog, ManagerState& state) {
    const auto row = selected(dialog,state);
    if (!row.has_value() || !state.store) return;
    const auto registrationId = state.catalog->rows().at(*row).id;
    if (MessageBoxW(dialog,L"Forget this saved name only? The vault file will not be changed.",
        L"Forget vault name",MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) != IDYES) return;
    const bool removed = state.store->forget(registrationId);
    refresh(dialog,state);
    status(dialog,removed ? L"Forgot the name. The vault file was not changed."
                          : L"Could not forget the saved name.");
}

bool chooseNamed(HWND dialog, ManagerState& state, Kind kind) {
    const auto name = label(dialog);
    if (!state.catalog || state.catalog->rows().size() >= Catalog::capacity || !name) {
        status(dialog,L"Enter a display name without paths or line breaks.");
        return false;
    }
    if (kind == Kind::create && !creation::validName(*name)) {
        status(dialog,L"Enter a valid new vault name.");
        return false;
    }
    state.choice = Intent{kind,*name};
    return true;
}

INT_PTR buttonCommand(HWND dialog, ManagerState& state, int id) {
    switch (id) {
    case IDOK:
        state.choice = Intent{};
        break;
    case IDC_NAMES_ADD:
        if (!chooseNamed(dialog,state,Kind::add)) return TRUE;
        break;
    case IDC_NAMES_CREATE:
        if (!chooseNamed(dialog,state,Kind::create)) return TRUE;
        break;
    case IDC_NAMES_REOPEN:
        if (const auto row = selected(dialog,state); row.has_value()) {
            state.choice = Intent{Kind::reopen,state.catalog->rows().at(*row).id};
        } else return TRUE;
        break;
    case IDC_NAMES_FORGET:
        forgetSelected(dialog,state);
        return TRUE;
    default:
        return FALSE;
    }
    EndDialog(dialog,IDOK);
    return TRUE;
}

INT_PTR CALLBACK ManagerProc(HWND dialog, UINT message, WPARAM wParam, LPARAM lParam) {
    try {
        if (message == WM_INITDIALOG) {
            SetWindowLongPtrW(dialog,DWLP_USER,lParam);
            auto& state = *std::bit_cast<ManagerState*>(lParam);
            SendDlgItemMessageW(dialog,IDC_NAMES_EDIT,EM_SETLIMITTEXT,128,0);
            refresh(dialog,state);
            return TRUE;
        }
        auto* state = std::bit_cast<ManagerState*>(GetWindowLongPtrW(dialog,DWLP_USER));
        if (!state) return FALSE;
        if (message == WM_CLOSE || (message == WM_COMMAND && LOWORD(wParam) == IDCANCEL)) {
            EndDialog(dialog,IDCANCEL);
            return TRUE;
        }
        if (message != WM_COMMAND) return FALSE;
        const int id = LOWORD(wParam);
        if ((id == IDC_NAMES_LIST && HIWORD(wParam) == LBN_SELCHANGE) ||
            (id == IDC_NAMES_EDIT && HIWORD(wParam) == EN_CHANGE)) {
            controls(dialog,*state);
            return TRUE;
        }
        return HIWORD(wParam) == BN_CLICKED ? buttonCommand(dialog,*state,id) : FALSE;
    } catch (const std::bad_alloc&) {
        reportUnavailable(dialog);
    } catch (const std::filesystem::filesystem_error&) {
        reportUnavailable(dialog);
    } catch (const std::length_error&) {
        reportUnavailable(dialog);
    }
    return TRUE;
}
}

std::optional<Intent> choose(HWND owner) {
    try {
        ManagerState state{Store::appData(),{},{}};
        const auto result = DialogBoxParamW(GetModuleHandleW(nullptr),MAKEINTRESOURCEW(IDD_NAMES),
            owner,ManagerProc,std::bit_cast<LPARAM>(&state));
        if (result == IDOK) return state.choice;
    } catch (const std::bad_alloc&) {
        MessageBoxW(owner,L"Saved names could not be opened.",L"CommonSafe",MB_ICONERROR);
    } catch (const std::filesystem::filesystem_error&) {
        MessageBoxW(owner,L"Saved names could not be opened.",L"CommonSafe",MB_ICONERROR);
    } catch (const std::length_error&) {
        MessageBoxW(owner,L"Saved names could not be opened.",L"CommonSafe",MB_ICONERROR);
    }
    return {};
}

bool finish(const Intent& intent, bool readOnly) {
    try {
        if (intent.kind == Kind::once) return true;
        if (!readOnly) return false;
        const auto store = Store::appData();
        return store && store->finish(intent,readOnly);
    } catch (const std::bad_alloc&) {
        return false;
    } catch (const std::filesystem::filesystem_error&) {
        return false;
    } catch (const std::length_error&) {
        return false;
    }
}
}
