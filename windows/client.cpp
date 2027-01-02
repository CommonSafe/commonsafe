#include <windows.h>
#include <commctrl.h>
#include <windowsx.h>
#include <commdlg.h>
#include <wtsapi32.h>
#include <algorithm>
#include <array>
#include <atomic>
#include <thread>
#include <type_traits>
#include <utility>
#include <climits>
#include <ctime>
#include <cwchar>
#include <cstring>
#include <iterator>
#include <map>
#include <memory>
#include <new>
#include <optional>
#include "resource.h"
#include "vault.h"
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
#include "desktop-layout-win32.h"
#include "desktop-appearance-win32.h"
#include "vault-registration.h"
#include "vault-file-creation.h"
#endif
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
#include <objbase.h>
#endif
#ifdef COMMONSAFE_PERSISTENT_DRAFT
#include "draft-close.h"
#include "ntfs-fixture-store.h"
#endif

#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
enum class DraftAction { None, Create, Reopen, Save, Attachment };

struct RecoveryPanel {
    std::optional<DraftHistory> history;
    std::optional<DraftRecycleBin> bin;
    std::optional<size_t> confirmedRemoval;
};

struct AttachmentBytes {
    std::array<uint8_t, draftAttachmentLimit + 1> data{};
    size_t size = 0;
    ~AttachmentBytes() { SecureZeroMemory(data.data(), data.size()); }
};

struct AttachmentImport {
    DraftAttachments expected;
    std::string name;
    uint64_t epoch = 0;
    bool replacing = false;
    std::unique_ptr<AttachmentBytes> bytes;
};
#endif

struct UnlockWork {
    std::array<uint8_t, 4096> key{};
    size_t keyLength = 0;
    std::unique_ptr<Vault> opened;
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    std::optional<registration::Intent> named;
    bool creationRequested = false;
    bool copyEditRequested = false;
    std::array<uint8_t,4096> copyValue{};
    size_t copyLength = 0;
    std::array<std::array<uint8_t,4096>,3> newFields{};
    std::array<size_t,3> newLengths{};
    void clearCopyFields() noexcept {
        SecureZeroMemory(copyValue.data(),copyValue.size());
        for (auto& field : newFields) SecureZeroMemory(field.data(),field.size());
    }
    creation::Result creationResult = creation::Result::unavailable;
#endif
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
    DraftAction draftAction = DraftAction::None;
    std::wstring draftLabel;
    std::optional<AttachmentImport> attachment;
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    std::shared_ptr<fixture::Store> store;
    std::optional<fixture::Commit> committed;
#else
    DraftSnapshot saved;
#endif
#endif
    std::atomic<bool> cancelled{false};
    std::atomic<bool> finished{false};

    ~UnlockWork() {
        SecureZeroMemory(key.data(), key.size());
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
        clearCopyFields();
#endif
    }
};

struct UnlockRequest {
    UnlockWork& work;
    HWND& prompt;
    bool confirmCreation = false;
};

struct DialogState {
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    desktop_appearance::UiThreadAppearance appearanceThread;
    std::unique_ptr<std::remove_pointer_t<HFONT>, decltype(&DeleteObject)> headingFont{nullptr, DeleteObject};
#endif
    std::unique_ptr<Vault> vault = std::make_unique<Vault>();
    std::shared_ptr<UnlockWork> pending;
    std::jthread ordinaryWorker;
    HWND passwordPrompt = nullptr;
    bool protectionReady = false;
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    desktop_appearance::Theme appearance = desktop_appearance::Theme::system;
    bool copyEditing = false;
    bool addingEntry = false;
    desktop_layout::ordinary::Pane ordinaryPane = desktop_layout::ordinary::Pane::entries;
    desktop_layout::ordinary::Mode ordinaryMode = desktop_layout::ordinary::Mode::wide;
#endif
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    std::shared_ptr<fixture::Store> draftStore;
    std::optional<fixture::Commit> draftCommit;
    DraftCloseState draftClose;
#else
    DraftLibrary drafts;
#endif
    std::wstring draftLabel;
    bool draftFieldsReady = false;
    std::optional<DraftEntryFields> draftEntryFields;
    bool draftEmailVisible = false;
    std::optional<DraftOrganization> organization;
    std::optional<DraftCustomFields> customFields;
    bool customValueVisible = false;
    uint64_t customSelectionEpoch = 0;
    std::optional<DraftAttachments> attachments;
    uint64_t attachmentEpoch = 0;
    bool attachmentPicker = false;
    std::optional<RecoveryPanel> recovery;
    std::optional<DraftIcons> icons;
    std::optional<DraftEntryFields> recycleConfirmation;
#endif
    ULONGLONG idleDeadline = 0;
    std::vector<EntrySummary> entries;
    std::optional<EntryId> selected;
    bool passwordVisible = false;
    uint64_t sampledAt = 0;
    uint64_t expires = 0;

    ~DialogState() { if (pending) pending->cancelled.store(true); }
};

constexpr UINT_PTR codeTimer = 1;
constexpr UINT_PTR protectionTimer = 2;
constexpr ULONGLONG idleMilliseconds = 2 * 60 * 1000;
constexpr UINT shutdownPrompt = WM_APP + 1;

static void LockVault(HWND dialog, DialogState& state);
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
static void UpdateDraftControls(HWND dialog, const DialogState& state);
#endif

static LRESULT CALLBACK ObserveInput(HWND control, UINT message, WPARAM wParam, LPARAM lParam,
                                     UINT_PTR id, DWORD_PTR data)
{
    auto& state = *reinterpret_cast<DialogState*>(data);
    if (state.vault->unlocked() &&
        (message == WM_KEYDOWN || message == WM_SYSKEYDOWN || message == WM_LBUTTONDOWN ||
         message == WM_RBUTTONDOWN || message == WM_MOUSEWHEEL)) {
        if (GetTickCount64() >= state.idleDeadline) {
            LockVault(GetParent(control), state);
            return 0;
        }
        state.idleDeadline = GetTickCount64() + idleMilliseconds;
    }
    if (message == WM_NCDESTROY) RemoveWindowSubclass(control, ObserveInput, id);
    return DefSubclassProc(control, message, wParam, lParam);
}

static LRESULT CALLBACK ProtectPasswordControl(HWND control, UINT message, WPARAM wParam,
                                               LPARAM lParam, UINT_PTR id, DWORD_PTR)
{
    if (message == WM_COPY || message == WM_CUT || message == WM_CONTEXTMENU) return 0;
    if (message == WM_KEYDOWN || message == WM_SYSKEYDOWN) {
        const bool controlKey = (GetKeyState(VK_CONTROL) & 0x8000) != 0;
        const bool shiftKey = (GetKeyState(VK_SHIFT) & 0x8000) != 0;
        if ((controlKey && (wParam == 'C' || wParam == 'X' || wParam == VK_INSERT)) ||
            (shiftKey && wParam == VK_DELETE)) return 0;
    }
    if (message == WM_CHAR && (wParam == 3 || wParam == 24)) return 0;
    if (message == WM_NCDESTROY) RemoveWindowSubclass(control, ProtectPasswordControl, id);
    return DefSubclassProc(control, message, wParam, lParam);
}

static void ClearCode(HWND dialog, DialogState& state)
{
    KillTimer(dialog, codeTimer);
    state.sampledAt = 0;
    state.expires = 0;
    SetDlgItemTextW(dialog, IDC_CODE, L"");
}

static void ShowCode(HWND dialog, DialogState& state)
{
    ClearCode(dialog, state);
    if (!state.selected || !state.vault->unlocked()) return;

    auto sampledAt = std::time(nullptr);
    OneTimeCode code;
    auto status = sampledAt < 0 ? COMMONSAFE_TOTP_ERROR
        : state.vault->totp(*state.selected, static_cast<uint64_t>(sampledAt), code);
    auto now = std::time(nullptr);
    if (status == COMMONSAFE_TOTP_OK && now >= sampledAt &&
        static_cast<uint64_t>(now) < code.expires && SetTimer(dialog, codeTimer, 100, nullptr)) {
        state.sampledAt = static_cast<uint64_t>(sampledAt);
        state.expires = code.expires;
        SetDlgItemTextW(dialog, IDC_CODE, code.digits.data());
    } else if (status == COMMONSAFE_TOTP_ABSENT) {
        SetDlgItemTextW(dialog, IDC_CODE, L"This entry has no two-factor code.");
    } else if (status == COMMONSAFE_TOTP_INVALID) {
        SetDlgItemTextW(dialog, IDC_CODE, L"Invalid or unsupported two-factor settings.");
    } else {
        SetDlgItemTextW(dialog, IDC_CODE, L"Could not show a current two-factor code.");
    }
    SecureZeroMemory(code.digits.data(), code.digits.size() * sizeof(wchar_t));
}

static bool ReadQuery(HWND edit, std::string& query)
{
    const int units = GetWindowTextLengthW(edit);
    if (units > 256) return false;
    std::wstring text(static_cast<size_t>(units) + 1, L'\0');
    int length = GetWindowTextW(edit, text.data(), static_cast<int>(text.size()));
    if (length == 0) return true;
    int bytes = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, text.data(), length,
                                    nullptr, 0, nullptr, nullptr);
    if (bytes <= 0 || bytes > 256) return false;
    query.resize(bytes);
    return WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, text.data(), length,
                               query.data(), bytes, nullptr, nullptr) == bytes;
}

static std::wstring DisplayText(const std::string& utf8)
{
    if (utf8.empty() || utf8.size() > INT_MAX) return {};
    int length = static_cast<int>(utf8.size());
    int units = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, utf8.data(), length,
                                    nullptr, 0);
    if (units == 0) return {};
    std::wstring text(units, L'\0');
    if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, utf8.data(), length,
                            text.data(), units) != units) return {};
    return text;
}

static void ConcealPassword(HWND dialog, DialogState& state)
{
    state.passwordVisible = false;
    HWND edit = GetDlgItem(dialog, IDC_ENTRY_PASSWORD);
    SetWindowTextW(edit, L"");
    SendMessageW(edit, EM_EMPTYUNDOBUFFER, 0, 0);
    EnableWindow(edit, FALSE);
    SetDlgItemTextW(dialog, IDC_REVEAL, L"Re&veal password");
}

#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
constexpr int fieldByteLimit = 4096;

template <typename Character, size_t Size>
struct FieldBuffer {
    std::array<Character, Size> text{};
    int length = 0;
    ~FieldBuffer() { SecureZeroMemory(text.data(), sizeof(text)); }
};

static void ClearDraftInput(HWND dialog, int id)
{
    SetDlgItemTextW(dialog, id, L"");
    SendDlgItemMessageW(dialog, id, EM_EMPTYUNDOBUFFER, 0, 0);
}

static void ResetDraftPassword(HWND dialog)
{
    ClearDraftInput(dialog, IDC_DRAFT_PASSWORD);
    CheckDlgButton(dialog, IDC_DRAFT_REPLACE_PASSWORD, BST_UNCHECKED);
}

static void UpdateRecoverySelection(HWND dialog, const DialogState& state, bool editing);

static void ClearDraftIcons(HWND dialog, DialogState& state)
{
    state.icons.reset();
    SendDlgItemMessageW(dialog, IDC_ICON_LIST, CB_RESETCONTENT, 0, 0);
    SetDlgItemTextW(dialog, IDC_ICON_CURRENT, L"");
}

static void ClearDraftRecovery(HWND dialog, DialogState& state)
{
    state.recovery.reset();
    CheckDlgButton(dialog, IDC_REC_CONFIRM, BST_UNCHECKED);
    SendDlgItemMessageW(dialog, IDC_REC_HISTORY, CB_RESETCONTENT, 0, 0);
    SendDlgItemMessageW(dialog, IDC_REC_BIN, CB_RESETCONTENT, 0, 0);
    SetDlgItemTextW(dialog, IDC_REC_USAGE, L"");
    SetDlgItemTextW(dialog, IDC_REC_PARENT, L"");
}

static void ClearDraftAttachments(HWND dialog, DialogState& state)
{
    ++state.attachmentEpoch;
    state.attachments.reset();
    SendDlgItemMessageW(dialog, IDC_ATTACH_LIST, CB_RESETCONTENT, 0, 0);
}

static const DraftAttachment* SelectedDraftAttachment(HWND dialog, const DialogState& state);

static void HideCustomValue(HWND dialog, DialogState& state)
{
    state.customValueVisible = false;
    ClearDraftInput(dialog, IDC_CUSTOM_VIEW);
    EnableWindow(GetDlgItem(dialog, IDC_CUSTOM_VIEW), FALSE);
    SetDlgItemTextW(dialog, IDC_CUSTOM_SHOW, L"Show value");
}

static void ResetCustomDraft(HWND dialog, DialogState& state)
{
    HideCustomValue(dialog, state);
    ClearDraftInput(dialog, IDC_CUSTOM_NAME);
    ClearDraftInput(dialog, IDC_CUSTOM_INPUT);
    CheckDlgButton(dialog, IDC_CUSTOM_PROTECT, BST_CHECKED);
}

static void ClearDraftCustom(HWND dialog, DialogState& state)
{
    ++state.customSelectionEpoch;
    state.customFields.reset();
    ResetCustomDraft(dialog, state);
    SendDlgItemMessageW(dialog, IDC_CUSTOM_LIST, CB_RESETCONTENT, 0, 0);
}

static const DraftCustomField* SelectedDraftCustom(HWND dialog, const DialogState& state)
{
    const auto row = SendDlgItemMessageW(dialog, IDC_CUSTOM_LIST, CB_GETCURSEL, 0, 0);
    if (!state.customFields || row <= 0 || static_cast<size_t>(row) > state.customFields->fields.size())
        return nullptr;
    return &state.customFields->fields[static_cast<size_t>(row) - 1];
}

static void ClearOrganization(HWND dialog, DialogState& state)
{
    state.organization.reset();
    for (int id : {IDC_ORG_DIRECT, IDC_ORG_INHERITED, IDC_ORG_EXPIRY, IDC_ORG_NAME}) {
        ClearDraftInput(dialog, id);
    }
    SendDlgItemMessageW(dialog, IDC_ORG_GROUP, CB_RESETCONTENT, 0, 0);
    SetDlgItemTextW(dialog, IDC_ORG_EXPIRY_LABEL, L"Expiry (UTC YYYY-MM-DD HH:MM:SS)");
}

static void HideDraftEmail(HWND dialog, DialogState& state)
{
    state.draftEmailVisible = false;
    ClearDraftInput(dialog, IDC_DRAFT_EMAIL_VIEW);
    EnableWindow(GetDlgItem(dialog, IDC_DRAFT_EMAIL_VIEW), FALSE);
    SetDlgItemTextW(dialog, IDC_DRAFT_EMAIL_REVEAL, L"Show email");
}

static void RefreshDraftEntryFields(HWND dialog, DialogState& state)
{
    state.draftEntryFields.reset();
    state.recycleConfirmation.reset();
    CheckDlgButton(dialog, IDC_DRAFT_DELETE_CONFIRM, BST_UNCHECKED);
    HideDraftEmail(dialog, state);
    ClearDraftInput(dialog, IDC_DRAFT_EMAIL_INPUT);
    if (state.selected && !state.pending) {
        state.draftEntryFields = state.vault->draftEntryFields(*state.selected);
    }
    const auto* fields = state.draftEntryFields ? &state.draftEntryFields->state : nullptr;
    SetDlgItemTextW(dialog, IDC_DRAFT_EMAIL_LABEL, !fields ? L"Email" :
        fields->email_state == 2 ? L"Protected email" :
        fields->email_state == 1 ? L"Email" : L"No email");
    SetDlgItemTextW(dialog, IDC_DRAFT_FAVORITE, fields && fields->favorite ? L"Unfavorite" : L"Favorite");
}

static bool LoadDraftNotes(HWND dialog, const Vault& vault, const EntryId& id)
{
    FieldBuffer<wchar_t, fieldByteLimit * 2 + 1> display;
    display.length = -1;
    if (!vault.draftNotes(id, &display, [](void* context, const uint8_t* bytes, size_t size) noexcept {
            auto& output = *static_cast<decltype(display)*>(context);
            if (size > fieldByteLimit) return;
            FieldBuffer<wchar_t, fieldByteLimit> source;
            const auto units = size == 0 ? 0 : MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS,
                reinterpret_cast<const char*>(bytes), static_cast<int>(size), source.text.data(),
                static_cast<int>(source.text.size()));
            if (size && !units) return;
            output.length = 0;
            for (int index = 0; index < units; ++index) {
                const auto ch = source.text[index];
                if (ch == L'\n') output.text[output.length++] = L'\r';
                output.text[output.length++] = ch;
            }
        }) || display.length < 0) return false;
    return SetDlgItemTextW(dialog, IDC_DRAFT_NOTES, display.text.data()) != FALSE;
}
#endif

#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
constexpr std::array copyControls{
    IDC_COPY_NOTICE,IDC_COPY_FIELD_LABEL,IDC_COPY_FIELD,IDC_COPY_VALUE_LABEL,IDC_COPY_VALUE,
    IDC_COPY_FOLDER_LABEL,IDC_COPY_FOLDER,IDC_COPY_NAME_LABEL,IDC_COPY_NAME,
    IDC_COPY_MASTER_LABEL,IDC_COPY_MASTER,IDC_COPY_SAVE,IDC_COPY_CANCEL
};
constexpr std::array addControls{
    IDC_ADD_USERNAME_LABEL,IDC_ADD_USERNAME,IDC_ADD_URL_LABEL,IDC_ADD_URL,IDC_ADD_PASSWORD_LABEL,IDC_ADD_PASSWORD
};
constexpr std::array browseControls{
    IDC_GROUPS_HEADING,IDC_GROUP_NAV,IDC_GO_TO_GROUP,IDC_ENTRIES_HEADING,IDC_ENTRIES,
    IDC_DETAILS_HEADING,IDC_COPY_EDIT,IDC_ADD_ENTRY,IDC_WORKSPACE_USER_LABEL,IDC_USERNAME,
    IDC_WORKSPACE_URL_LABEL,IDC_URL,IDC_REVEAL,IDC_WORKSPACE_PASSWORD_LABEL,
    IDC_ENTRY_PASSWORD,IDC_WORKSPACE_FIELD_SEPARATOR,IDC_SHOW_CODE,IDC_CODE,
    IDC_WORKSPACE_GROUP_SEPARATOR,IDC_WORKSPACE_DETAIL_SEPARATOR
};

// Responsive pane navigation changes visibility only. Selection/credentials remain
// owned by the existing vault state, and leaving details promptly conceals secrets.
static bool LayoutOrdinaryPane(HWND dialog,DialogState& state,bool focus=false)
{
    using desktop_layout::ordinary::Mode;
    using desktop_layout::ordinary::Pane;
    if (!state.vault->unlocked()) state.ordinaryPane=Pane::entries;
    const auto mode=desktop_layout::presentOrdinary(dialog,state.ordinaryPane,state.copyEditing,
                                                     state.vault->unlocked() && !state.pending);
    if (!mode) return false;
    if (state.copyEditing) return true;
    state.ordinaryMode=*mode;
    if (*mode==Mode::single && state.ordinaryPane!=Pane::detail) {
        ClearCode(dialog,state);
        ConcealPassword(dialog,state);
    }
    if (focus && *mode==Mode::single && state.vault->unlocked()) {
        int target=IDC_PANE_NAV;
        if (state.ordinaryPane==Pane::groups && IsWindowEnabled(GetDlgItem(dialog,IDC_GROUP_NAV)))
            target=IDC_GROUP_NAV;
        else if (state.ordinaryPane==Pane::entries) target=IDC_ENTRIES;
        SetFocus(GetDlgItem(dialog,target));
    }
    return true;
}

static void NavigateOrdinaryPane(HWND dialog,DialogState& state,desktop_layout::ordinary::Pane pane)
{
    if (!state.vault->unlocked() || state.copyEditing || state.pending) return;
    state.ordinaryPane=pane;
    if (!LayoutOrdinaryPane(dialog,state,true)) LockVault(dialog,state);
}

static void ClearCopyField(HWND dialog, int id)
{
    SetDlgItemTextW(dialog,id,L"");
    SendDlgItemMessageW(dialog,id,EM_EMPTYUNDOBUFFER,0,0);
}

static void ClearCopyInputs(HWND dialog)
{
    for (int id : {IDC_COPY_VALUE,IDC_COPY_MASTER,IDC_COPY_FOLDER,IDC_COPY_NAME,
                   IDC_ADD_USERNAME,IDC_ADD_URL,IDC_ADD_PASSWORD}) ClearCopyField(dialog,id);
}

static void EndCopyEdit(HWND dialog, DialogState& state)
{
    if (!state.copyEditing) return;
    state.copyEditing = false;
    state.addingEntry = false;
    ClearCopyInputs(dialog);
    for (int id : copyControls) ShowWindow(GetDlgItem(dialog,id),SW_HIDE);
    for (int id : addControls) ShowWindow(GetDlgItem(dialog,id),SW_HIDE);
    EnableWindow(GetDlgItem(dialog,IDC_SEARCH),state.vault->unlocked() && !state.pending);
    // Restore the previously selected product pane rather than exposing every control.
    if (!LayoutOrdinaryPane(dialog,state)) LockVault(dialog,state);
}

static bool PlaceCopyControls(HWND dialog,bool adding)
{
    RECT client{};
    RECT unit{0,0,4,8};
    if (!GetClientRect(dialog,&client) || !MapDialogRect(dialog,&unit) ||
        unit.right <= 0 || unit.bottom <= 0) return false;
    RECT header{};
    RECT footer{};
    if (!GetWindowRect(GetDlgItem(dialog,IDC_WORKSPACE_HEADER_SEPARATOR),&header) ||
        !GetWindowRect(GetDlgItem(dialog,IDC_WORKSPACE_FOOTER_SEPARATOR),&footer)) return false;
    const int bodyHeight = footer.top-header.bottom;
    const int scale = unit.bottom;
    if (bodyHeight < MulDiv(130,scale,8)) return false;
    // Header position is mapped into the parent client, not screen coordinates.
    POINT origin{0,header.bottom};
    if (!ScreenToClient(dialog,&origin)) return false;
    const int y = MulDiv(origin.y,8,scale)+1;
    const int width = MulDiv(client.right,4,unit.right);
    const int right = width-12;
    const int left = 86;
    const int editWidth = right-left;
    if (editWidth < 150) return false;
    if (adding) {
        // Compact single-column form with all controls inside the protected main window.
        auto move=[&](int id,int x,int top,int end,int bottom) {
            RECT r{x,y+top,end,y+bottom};
            return MapDialogRect(dialog,&r) &&
                MoveWindow(GetDlgItem(dialog,id),r.left,r.top,r.right-r.left,r.bottom-r.top,TRUE);
        };
        if (!move(IDC_COPY_NOTICE,12,0,right,12)) return false;
        constexpr std::array labels{IDC_COPY_VALUE_LABEL,IDC_ADD_USERNAME_LABEL,IDC_ADD_URL_LABEL,
            IDC_ADD_PASSWORD_LABEL,IDC_COPY_FOLDER_LABEL,IDC_COPY_NAME_LABEL,IDC_COPY_MASTER_LABEL};
        constexpr std::array fields{IDC_COPY_VALUE,IDC_ADD_USERNAME,IDC_ADD_URL,IDC_ADD_PASSWORD,
            IDC_COPY_FOLDER,IDC_COPY_NAME,IDC_COPY_MASTER};
        for (size_t i=0;i<labels.size();++i) {
            const int row=13+static_cast<int>(i)*14;
            if (!move(labels.at(i),12,row+1,82,row+13) || !move(fields.at(i),left,row,right,row+13)) return false;
        }
        return move(IDC_COPY_SAVE,left,112,left+96,129) && move(IDC_COPY_CANCEL,left+106,112,left+202,129);
    }
    const std::array<RECT,13> geometry{{
        {12,y,right,y+12},
        {12,y+14,82,y+28},{left,y+12,right,y+88},
        {12,y+33,82,y+47},{left,y+31,right,y+47},
        {12,y+52,82,y+66},{left,y+50,right,y+66},
        {12,y+71,82,y+85},{left,y+69,right,y+85},
        {12,y+90,82,y+104},{left,y+88,right,y+104},
        {left,y+109,left+96,y+126},{left+106,y+109,left+202,y+126}
    }};
    for (size_t i=0;i<copyControls.size();++i) {
        auto r=geometry.at(i);
        if (!MapDialogRect(dialog,&r) ||
            !MoveWindow(GetDlgItem(dialog,copyControls.at(i)),r.left,r.top,r.right-r.left,r.bottom-r.top,TRUE))
            return false;
    }
    return true;
}

static void BeginCopyEdit(HWND dialog, DialogState& state,bool adding=false)
{
    if (!state.protectionReady || state.pending || state.copyEditing || (!adding && !state.selected) ||
        !state.vault->copySource() || GetActiveWindow()!=dialog || !PlaceCopyControls(dialog,adding)) return;
    ClearCode(dialog,state);
    ConcealPassword(dialog,state);
    ClearCopyInputs(dialog);
    state.copyEditing=true;
    state.addingEntry=adding;
    ShowWindow(GetDlgItem(dialog,IDC_PANE_NAV),SW_HIDE);
    for (int id : browseControls) ShowWindow(GetDlgItem(dialog,id),SW_HIDE);
    EnableWindow(GetDlgItem(dialog,IDC_SEARCH),FALSE);
    for (int id : copyControls) ShowWindow(GetDlgItem(dialog,id),SW_SHOW);
    SendDlgItemMessageW(dialog,IDC_COPY_FIELD,CB_SETCURSEL,0,0);
    SendDlgItemMessageW(dialog,IDC_COPY_VALUE,EM_SETPASSWORDCHAR,0,0);
    SetDlgItemTextW(dialog,IDC_COPY_VALUE_LABEL,adding ? L"&Title" : L"&New value");
    SetDlgItemTextW(dialog,IDC_COPY_CANCEL,adding ? L"&Cancel add" : L"&Cancel edit");
    if (adding) {
        for (int id : {IDC_COPY_FIELD_LABEL,IDC_COPY_FIELD}) ShowWindow(GetDlgItem(dialog,id),SW_HIDE);
        for (int id : addControls) ShowWindow(GetDlgItem(dialog,id),SW_SHOW);
    }
    SetDlgItemTextW(dialog,IDC_STATUS,adding ? L"Adding an entry to a separate copy. Enter an absolute local folder." :
        L"Editing a separate copy. Enter an absolute local folder.");
    SetFocus(GetDlgItem(dialog,adding ? IDC_COPY_VALUE : IDC_COPY_FIELD));
}

// Bounded temporary UTF-16 and byte buffers are erased even on conversion failure.
static bool ReadCopySecret(HWND dialog,int id,std::array<uint8_t,4096>& output,size_t& bytes)
{
    std::array<wchar_t,1025> input{};
    std::array<char,4096> utf8{};
    const auto control=GetDlgItem(dialog,id);
    const int length=GetWindowTextLengthW(control);
    const bool valid=length>=0 && length<static_cast<int>(input.size()) &&
        GetWindowTextW(control,input.data(),static_cast<int>(input.size()))==length;
    const int converted=valid && length>0 ?
        WideCharToMultiByte(CP_UTF8,WC_ERR_INVALID_CHARS,input.data(),length,utf8.data(),
                            static_cast<int>(utf8.size()),nullptr,nullptr) : 0;
    SecureZeroMemory(output.data(),output.size());
    if (converted>0) std::memcpy(output.data(),utf8.data(),static_cast<size_t>(converted));
    SecureZeroMemory(input.data(),input.size()*sizeof(wchar_t));
    SecureZeroMemory(utf8.data(),utf8.size());
    bytes=static_cast<size_t>(converted);
    return valid && (length==0 || converted>0);
}

template<size_t N>
static bool ReadCopyLocation(HWND dialog,int id,std::array<wchar_t,N>& output)
{
    const HWND control=GetDlgItem(dialog,id);
    const int length=GetWindowTextLengthW(control);
    return length>0 && length<static_cast<int>(output.size()) &&
        GetWindowTextW(control,output.data(),static_cast<int>(output.size()))==length;
}

static void SaveCopyEdit(HWND dialog,DialogState& state)
{
    const bool adding=state.addingEntry;
    if (!state.copyEditing || state.pending || (!adding && !state.selected) || GetActiveWindow()!=dialog) return;
    const auto source=state.vault->copySource();
    if (!source) return;
    auto work=std::make_shared<UnlockWork>();
    const auto choice=SendDlgItemMessageW(dialog,IDC_COPY_FIELD,CB_GETCURSEL,0,0);
    std::array<wchar_t,1025> folder{};
    std::array<wchar_t,65> name{};
    if (!ReadCopyLocation(dialog,IDC_COPY_FOLDER,folder) || !ReadCopyLocation(dialog,IDC_COPY_NAME,name)) {
        EndCopyEdit(dialog,state);
        SetDlgItemTextW(dialog,IDC_STATUS,L"Copy input is missing or exceeds the supported limit. No copy saved.");
        return;
    }
    const std::filesystem::path destination(folder.data());
    if ((!adding && (choice<0 || choice>3)) || !destination.is_absolute() || !creation::validName(name.data()) ||
        !ReadCopySecret(dialog,IDC_COPY_VALUE,work->copyValue,work->copyLength) ||
        !ReadCopySecret(dialog,IDC_COPY_MASTER,work->key,work->keyLength) || work->keyLength==0 ||
        ((adding || choice==0 || choice==3) && work->copyLength==0)) {
        ClearCopyField(dialog,IDC_COPY_MASTER);
        SetDlgItemTextW(dialog,IDC_STATUS,L"Enter a local folder, valid name, field value and master password.");
        return;
    }
    if (adding) {
        constexpr std::array fields{IDC_ADD_USERNAME,IDC_ADD_URL,IDC_ADD_PASSWORD};
        for (size_t i=0;i<fields.size();++i) {
            if (!ReadCopySecret(dialog,fields.at(i),work->newFields.at(i),work->newLengths.at(i))) {
                ClearCopyField(dialog,IDC_COPY_MASTER);
                SetDlgItemTextW(dialog,IDC_STATUS,L"One of the new entry fields exceeds the supported size.");
                return;
            }
        }
    }
    work->copyEditRequested=true;
    work->named=registration::Intent{registration::Kind::add,name.data()};
    const auto id=state.selected;
    const auto field=static_cast<uint32_t>(choice+1);
    state.pending=work;
    EndCopyEdit(dialog,state);
    EnableWindow(GetDlgItem(dialog,IDC_COPY_EDIT),FALSE);
    EnableWindow(GetDlgItem(dialog,IDC_ADD_ENTRY),FALSE);
    EnableWindow(GetDlgItem(dialog,IDC_ENTRIES),FALSE);
    desktop_appearance::updateEntries(dialog,state.appearance);
    EnableWindow(GetDlgItem(dialog,IDC_GROUP_NAV),FALSE);
    EnableWindow(GetDlgItem(dialog,IDC_GO_TO_GROUP),FALSE);
    SetDlgItemTextW(dialog,IDC_STATUS,L"Authenticating and saving separate encrypted copy...");
    try {
        state.ordinaryWorker = std::jthread([work,source,id,field,destination,adding] {
            if (adding) {
                const auto input=[&](size_t index) -> commonsafe_utf8_input {
                    return {work->newFields.at(index).data(),work->newLengths.at(index)};
                };
                const commonsafe_ordinary_entry_draft draft{
                    {work->copyValue.data(),work->copyLength},input(0),input(1),input(2)};
                work->creationResult=creation::addEntryCopy(destination,work->named->value,{*source,draft,
                    work->key.data(),work->keyLength},&work->cancelled);
            } else if (id) {
                work->creationResult=creation::editCopy(destination,work->named->value,{*source,*id,field,
                    work->copyValue.data(),work->copyLength,work->key.data(),work->keyLength},&work->cancelled);
            }
            work->clearCopyFields();
            SecureZeroMemory(work->key.data(),work->key.size());
            work->finished.store(true,std::memory_order_release);
        });
    } catch (...) {
        state.pending.reset();
        LockVault(dialog,state);
        SetDlgItemTextW(dialog,IDC_STATUS,L"Could not start copy operation. Original unchanged.");
    }
}
#endif

#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
static std::wstring EntryHeading(const std::string& title)
{
    const auto text = title.empty() ? L"(Untitled)" : DisplayText(title);
    std::wstring caption;
    caption.reserve(text.size());
    // Windows static labels and their accessibility proxy interpret a single
    // ampersand as a mnemonic. Escape it for literal display and spoken name.
    for (wchar_t character : text) {
        caption.push_back(character);
        if (character == L'&') caption.push_back(character);
    }
    return caption;
}
#endif

static void ShowEntry(HWND dialog, DialogState& state, LPARAM row)
{
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    EndCopyEdit(dialog,state);
#endif
    state.selected.reset();
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    SetDlgItemTextW(dialog, IDC_DETAILS_HEADING, L"Entry details");
#endif
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
    state.draftFieldsReady = false;
    ClearOrganization(dialog, state);
    ClearDraftCustom(dialog, state);
    ClearDraftAttachments(dialog, state);
    ClearDraftRecovery(dialog, state);
    ClearDraftIcons(dialog, state);
    RefreshDraftEntryFields(dialog, state);
    ClearDraftInput(dialog, IDC_DRAFT_TITLE);
    ClearDraftInput(dialog, IDC_DRAFT_NOTES);
    ClearDraftInput(dialog, IDC_DRAFT_TOTP_URI);
    ResetDraftPassword(dialog);
#endif
    ClearCode(dialog, state);
    ConcealPassword(dialog, state);

    EntryDetails details;
    if (row > 0 && static_cast<size_t>(row) <= state.entries.size()) {
        const auto& entry = state.entries[static_cast<size_t>(row) - 1];
        if (state.vault->details(entry.id, details)) {
            state.selected = entry.id;
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
            SetDlgItemTextW(dialog, IDC_DETAILS_HEADING, EntryHeading(entry.title).c_str());
#endif
            SetDlgItemTextW(dialog, IDC_STATUS, L"Vault unlocked");
        } else {
            SetDlgItemTextW(dialog, IDC_STATUS, L"Could not load entry details.");
        }
    }
    if (state.selected) {
        SetDlgItemTextW(dialog, IDC_USERNAME, DisplayText(details.username).c_str());
        SetDlgItemTextW(dialog, IDC_URL, DisplayText(details.url).c_str());
    } else {
        SetDlgItemTextW(dialog, IDC_USERNAME, L"");
        SetDlgItemTextW(dialog, IDC_URL, L"");
    }
    EnableWindow(GetDlgItem(dialog, IDC_USERNAME), state.selected.has_value());
    EnableWindow(GetDlgItem(dialog, IDC_URL), state.selected.has_value());
    bool allowReveal = state.selected.has_value();
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
    if (state.selected && state.vault->draftSession()) {
        state.draftFieldsReady = LoadDraftNotes(dialog, *state.vault, *state.selected);
    }
    for (int id : {IDC_USERNAME, IDC_URL, IDC_DRAFT_NOTES}) {
        SendDlgItemMessageW(dialog, id, EM_EMPTYUNDOBUFFER, 0, 0);
    }
    allowReveal = allowReveal && !state.vault->syntheticDraft();
    CheckDlgButton(dialog, IDC_DRAFT_DELETE_CONFIRM, BST_UNCHECKED);
    if (state.selected) RefreshDraftEntryFields(dialog, state);
    UpdateDraftControls(dialog, state);
#endif
    EnableWindow(GetDlgItem(dialog, IDC_REVEAL), allowReveal);
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    EnableWindow(GetDlgItem(dialog, IDC_SHOW_CODE), allowReveal);
    EnableWindow(GetDlgItem(dialog,IDC_COPY_EDIT),state.selected.has_value() &&
        !state.pending && state.vault->copySource().has_value());
    EnableWindow(GetDlgItem(dialog,IDC_ADD_ENTRY),!state.pending && state.vault->copySource().has_value());
#endif
}

struct RevealText {
    std::unique_ptr<wchar_t[]> text;
    size_t capacity = 0;
    bool valid = false;

    ~RevealText()
    {
        if (text) SecureZeroMemory(text.get(), capacity * sizeof(wchar_t));
    }
};

static void CollectPassword(void* context, const uint8_t* bytes, size_t size) noexcept
{
    if (size > INT_MAX) return;
    const auto* utf8 = reinterpret_cast<const char*>(bytes);
    int length = static_cast<int>(size);
    int units = 0;
    if (length != 0) {
        units = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, utf8, length, nullptr, 0);
        if (units == 0) return;
    }

    auto& result = *static_cast<RevealText*>(context);
    result.capacity = static_cast<size_t>(units) + 1;
    result.text.reset(new (std::nothrow) wchar_t[result.capacity]);
    if (!result.text) return;
    if (units != 0 && MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, utf8, length,
                                           result.text.get(), units) != units) return;
    result.text[units] = L'\0';
    // An edit control cannot display an embedded NUL as part of a password.
    result.valid = std::wmemchr(result.text.get(), L'\0', units) == nullptr;
}

static void TogglePassword(HWND dialog, DialogState& state)
{
    if (!state.selected) return;
    if (state.passwordVisible) {
        ConcealPassword(dialog, state);
        return;
    }

    HWND edit = GetDlgItem(dialog, IDC_ENTRY_PASSWORD);
    bool displayed = false;
    {
        RevealText result;
        if (state.vault->reveal(*state.selected, &result, CollectPassword) && result.valid) {
            // Window messages can dispatch more UI work. Send them after the ABI callback returns.
            state.passwordVisible = true;
            displayed = SetWindowTextW(edit, result.text.get()) != FALSE;
        }
    }
    if (!displayed || !state.passwordVisible) {
        ConcealPassword(dialog, state);
        if (!displayed && state.selected) SetDlgItemTextW(dialog, IDC_STATUS, L"Could not display password.");
        return;
    }
    EnableWindow(edit, TRUE);
    SetDlgItemTextW(dialog, IDC_REVEAL, L"Hide re&vealed password");
    SetDlgItemTextW(dialog, IDC_STATUS, L"Vault unlocked");
}

static HTREEITEM AddTreeItem(HWND tree, HTREEITEM parent, std::wstring text, LPARAM row = 0)
{
    TVINSERTSTRUCTW insert{};
    insert.hParent = parent;
    insert.hInsertAfter = TVI_LAST;
    insert.item.mask = TVIF_TEXT | TVIF_PARAM;
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    if (parent == TVI_ROOT) {
        insert.item.mask |= TVIF_STATE;
        insert.item.stateMask = TVIS_BOLD;
        insert.item.state = TVIS_BOLD;
    }
#endif
    insert.item.pszText = text.data();
    insert.item.lParam = row;
    return reinterpret_cast<HTREEITEM>(
        SendMessageW(tree, TVM_INSERTITEMW, 0, reinterpret_cast<LPARAM>(&insert)));
}

#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
static void ClearGroupNavigator(HWND dialog)
{
    const HWND list = GetDlgItem(dialog, IDC_GROUP_NAV);
    EnableWindow(GetDlgItem(dialog, IDC_GO_TO_GROUP), FALSE);
    EnableWindow(list, FALSE);
    SendMessageW(list, LB_RESETCONTENT, 0, 0);
}

static void NavigateToGroup(HWND dialog)
{
    const HWND tree = GetDlgItem(dialog, IDC_ENTRIES);
    const HWND list = GetDlgItem(dialog, IDC_GROUP_NAV);
    if (!IsWindowEnabled(tree) || !IsWindowEnabled(list)) return;
    const LRESULT index = SendMessageW(list, LB_GETCURSEL, 0, 0);
    if (index == LB_ERR) return;
    // Resolve by root order, never by a duplicate label or a retained handle.
    auto group = TreeView_GetRoot(tree);
    for (LRESULT i = 0; group && i < index; ++i) group = TreeView_GetNextSibling(tree, group);
    if (group) TreeView_SelectSetFirstVisible(tree, group);
}
#endif

static void RefreshEntries(HWND dialog, DialogState& state)
{
    HWND tree = GetDlgItem(dialog, IDC_ENTRIES);
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    state.ordinaryPane=desktop_layout::ordinary::Pane::entries;
    if (!LayoutOrdinaryPane(dialog,state)) { LockVault(dialog,state); return; }
#endif
    ShowEntry(dialog, state, 0);
    state.entries.clear();
    TreeView_DeleteAllItems(tree);
    std::string query;
    if (!ReadQuery(GetDlgItem(dialog, IDC_SEARCH), query) || !state.vault->browse(query, state.entries)) {
        SetDlgItemTextW(dialog, IDC_STATUS, L"Could not load entries within the search limits.");
        return;
    }

    std::map<std::string_view, HTREEITEM> groups;
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    const HWND navigator = GetDlgItem(dialog, IDC_GROUP_NAV);
    bool complete = true;
#endif
    for (size_t index = 0; index < state.entries.size(); ++index) {
        const auto& entry = state.entries[index];
        auto [group, inserted] = groups.try_emplace(entry.path, nullptr);
        if (inserted) {
            auto heading = entry.path.empty() ? L"(Root group)" : DisplayText(entry.path);
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
            if (complete) {
                complete = SendMessageW(navigator, LB_ADDSTRING, 0,
                    reinterpret_cast<LPARAM>(heading.c_str())) >= 0;
            }
#endif
            group->second = AddTreeItem(tree, TVI_ROOT, std::move(heading));
        }
        if (!group->second || !AddTreeItem(tree, group->second,
                entry.title.empty() ? L"(Untitled)" : DisplayText(entry.title),
                static_cast<LPARAM>(index + 1))) {
            ShowEntry(dialog, state, 0);
            state.entries.clear();
            TreeView_DeleteAllItems(tree);
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
            ClearGroupNavigator(dialog);
#endif
            SetDlgItemTextW(dialog, IDC_STATUS, L"Could not display entries.");
            return;
        }
    }
    for (const auto& group : groups) TreeView_Expand(tree, group.second, TVE_EXPAND);
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    if (complete && !groups.empty() && IsWindowEnabled(tree) &&
        SendMessageW(navigator, LB_GETCOUNT, 0, 0) == static_cast<LRESULT>(groups.size())) {
        EnableWindow(navigator, TRUE);
        EnableWindow(GetDlgItem(dialog, IDC_GO_TO_GROUP), TRUE);
    } else {
        ClearGroupNavigator(dialog);
    }
#endif
    const auto emptyStatus = query.empty() ? L"No entries" : L"No matching titles";
    SetDlgItemTextW(dialog, IDC_STATUS,
        state.entries.empty() ? emptyStatus : L"Vault unlocked");
}

#ifdef COMMONSAFE_PERSISTENT_DRAFT
static bool DraftSavePending(const DialogState& state)
{
    return state.pending && state.pending->draftAction == DraftAction::Save;
}

static void ShowDraftCloseChoice(HWND dialog, const DialogState& state)
{
    const bool show = state.draftClose.confirming();
    const auto* const focused = GetFocus();
    const auto keepOpen = GetDlgItem(dialog, IDC_DRAFT_KEEP_OPEN);
    const auto discard = GetDlgItem(dialog, IDC_DRAFT_DISCARD_CLOSE);
    for (int id : {IDC_STATUS, IDCANCEL, IDC_ORG_OPEN, IDC_CUSTOM_OPEN, IDC_ATTACH_OPEN}) {
        ShowWindow(GetDlgItem(dialog, id), show ? SW_HIDE : SW_SHOWNA);
    }
    for (int id : {IDC_DRAFT_CLOSE_NOTICE, IDC_DRAFT_KEEP_OPEN, IDC_DRAFT_DISCARD_CLOSE}) {
        ShowWindow(GetDlgItem(dialog, id), show ? SW_SHOWNA : SW_HIDE);
    }
    if (show) {
        const bool savePending = DraftSavePending(state);
        EnableWindow(discard, state.draftClose.canDiscard(savePending));
        SetDlgItemTextW(dialog, IDC_DRAFT_CLOSE_NOTICE, savePending
            ? L"An explicit save is in progress. Wait for it to finish."
            : L"This test vault has unsaved changes.");
    }
    SendMessageW(dialog, DM_SETDEFID, show ? IDC_DRAFT_KEEP_OPEN : IDC_OPEN, 0);
    if (show || focused == keepOpen || focused == discard) {
        SendMessageW(dialog, WM_NEXTDLGCTL,
            reinterpret_cast<WPARAM>(show ? keepOpen : GetDlgItem(dialog, IDCANCEL)), TRUE);
    }
}
#endif

static void LockVault(HWND dialog, DialogState& state)
{
    if (state.pending) {
        state.pending->cancelled.store(true);
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
        if (state.pending->draftAction == DraftAction::Attachment &&
            state.pending->finished.load(std::memory_order_acquire)) state.pending->attachment.reset();
#endif
    }
    // Clearing Win32 controls can synchronously reenter DialogProc.
    state.vault->lock();
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    state.ordinaryPane=desktop_layout::ordinary::Pane::entries;
#endif
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
    state.draftLabel.clear();
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    state.draftStore.reset();
    state.draftCommit.reset();
    const bool wasConfirming = state.draftClose.confirming();
    state.draftClose.locked();
    if (wasConfirming) ShowDraftCloseChoice(dialog, state);
#endif
    SetDlgItemTextW(dialog, IDC_DRAFT_TITLE, L"");
    SendDlgItemMessageW(dialog, IDC_DRAFT_TITLE, EM_EMPTYUNDOBUFFER, 0, 0);
#endif
    state.idleDeadline = 0;
    if (state.passwordPrompt) SendMessageW(state.passwordPrompt, shutdownPrompt, 0, 0);
    ShowEntry(dialog, state, 0);
    state.entries.clear();
    TreeView_DeleteAllItems(GetDlgItem(dialog, IDC_ENTRIES));
    SetDlgItemTextW(dialog, IDC_SEARCH, L"");
    SendDlgItemMessageW(dialog, IDC_SEARCH, EM_EMPTYUNDOBUFFER, 0, 0);
    EnableWindow(GetDlgItem(dialog, IDC_SEARCH), FALSE);
    EnableWindow(GetDlgItem(dialog, IDC_ENTRIES), FALSE);
    SetDlgItemTextW(dialog, IDC_STATUS, L"Vault locked");
    SetDlgItemTextW(dialog, IDC_OPEN, L"&Open vault...");
    EnableWindow(GetDlgItem(dialog, IDC_OPEN), state.protectionReady && !state.pending);
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    desktop_appearance::updateEntries(dialog,state.appearance);
    // If a host constrains the window below the supported client size, retain the
    // original safe layout rather than leaving the locked dialog's Open action hidden.
    if (!LayoutOrdinaryPane(dialog,state)) {
        ShowWindow(GetDlgItem(dialog,IDC_PANE_NAV),SW_HIDE);
        ShowWindow(GetDlgItem(dialog,IDC_OPEN),SW_SHOWNA);
        ShowWindow(GetDlgItem(dialog,IDCANCEL),SW_SHOWNA);
    }
#endif
}

static void RequestWindowClose(HWND dialog, DialogState& state)
{
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    if (state.vault->draftSession() && GetTickCount64() < state.idleDeadline &&
        !state.draftClose.requestClose()) {
        ShowDraftCloseChoice(dialog, state);
        return;
    }
#endif
    LockVault(dialog, state);
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    // Publication may already have won the race with cancellation. Keep the
    // locked dialog alive until the timer reports even a finished worker's result.
    if (state.pending && (state.pending->copyEditRequested || state.pending->creationRequested)) {
        SetDlgItemTextW(dialog, IDC_STATUS, L"Vault locked. Wait for the save result before closing.");
        return;
    }
#endif
    EndDialog(dialog, 0);
}

static bool ConfirmNewPassword(HWND dialog, const wchar_t* password, int length)
{
    HWND edit = GetDlgItem(dialog,IDC_PASSWORD_CONFIRM);
    std::array<wchar_t,1025> confirmation{};
    const int actual = GetWindowTextLengthW(edit);
    const bool bounded = length > 0 && actual == length && actual < static_cast<int>(confirmation.size());
    const bool same = bounded && GetWindowTextW(edit,confirmation.data(),static_cast<int>(confirmation.size())) == actual &&
        std::equal(password,password+length,confirmation.begin());
    SecureZeroMemory(confirmation.data(),sizeof(confirmation));
    SetWindowTextW(edit,L"");
    SendMessageW(edit,EM_EMPTYUNDOBUFFER,0,0);
    if (!same) SetDlgItemTextW(dialog,IDC_CREATE_STATUS,L"Enter the same nonempty master password twice.");
    return same;
}
static INT_PTR CALLBACK PasswordProc(HWND dialog, UINT message, WPARAM wParam, LPARAM lParam)
{
    if (message == WM_INITDIALOG) {
        SetWindowLongPtrW(dialog, DWLP_USER, lParam);
        auto& request = *reinterpret_cast<UnlockRequest*>(lParam);
        request.prompt = dialog;
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
        if (request.work.draftAction != DraftAction::None &&
            !SetWindowSubclass(GetDlgItem(dialog, IDC_PASSWORD), ProtectPasswordControl, 2, 0)) {
            request.prompt = nullptr;
            EndDialog(dialog, IDABORT);
            return TRUE;
        }
        if (request.work.draftAction == DraftAction::Create) {
#ifdef COMMONSAFE_PERSISTENT_DRAFT
            SetWindowTextW(dialog, L"Create persistent test vault");
#else
            SetWindowTextW(dialog, L"Create temporary test vault");
#endif
            SetDlgItemTextW(dialog, IDOK, L"&Create");
        }
#endif
        // Capture exclusion is best effort and does not replace the lock transition.
        SetWindowDisplayAffinity(dialog, WDA_EXCLUDEFROMCAPTURE);
        return TRUE;
    }
    if (message == WM_COMMAND && LOWORD(wParam) == IDOK) {
        auto* request = reinterpret_cast<UnlockRequest*>(GetWindowLongPtrW(dialog, DWLP_USER));
        wchar_t password[1025] = {};
        HWND edit = GetDlgItem(dialog, IDC_PASSWORD);
        int length = GetWindowTextLengthW(edit);
        if (length >= static_cast<int>(ARRAYSIZE(password))) {
            MessageBoxW(dialog, L"Password exceeds 1024 UTF-16 code units.", L"Unlock vault", MB_ICONERROR);
            return TRUE;
        }
        GetWindowTextW(edit, password, ARRAYSIZE(password));
        SetWindowTextW(edit, L"");
        SendMessageW(edit, EM_EMPTYUNDOBUFFER, 0, 0);
        if (request->confirmCreation && !ConfirmNewPassword(dialog,password,length)) {
            SecureZeroMemory(password,sizeof(password));
            return TRUE;
        }
        int bytes = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, password, length,
                                       reinterpret_cast<char*>(request->work.key.data()),
                                       static_cast<int>(request->work.key.size()), nullptr, nullptr);
        SecureZeroMemory(password, sizeof(password));
        request->work.keyLength = static_cast<size_t>(bytes);
        request->prompt = nullptr;
        EndDialog(dialog, length == 0 || bytes > 0 ? IDOK : IDABORT);
        return TRUE;
    }
    const auto deactivated = message == WM_ACTIVATE && LOWORD(wParam) == WA_INACTIVE;
    auto* request = reinterpret_cast<UnlockRequest*>(GetWindowLongPtrW(dialog, DWLP_USER));
    if (message == shutdownPrompt || message == WM_CLOSE ||
        (deactivated && request && request->prompt == dialog) ||
        (message == WM_COMMAND && LOWORD(wParam) == IDCANCEL)) {
        if (request) request->prompt = nullptr;
        HWND edit = GetDlgItem(dialog, IDC_PASSWORD);
        SetWindowTextW(edit, L"");
        SendMessageW(edit, EM_EMPTYUNDOBUFFER, 0, 0);
        if (auto confirm = GetDlgItem(dialog,IDC_PASSWORD_CONFIRM)) {
            SetWindowTextW(confirm,L"");
            SendMessageW(confirm,EM_EMPTYUNDOBUFFER,0,0);
        }
        EndDialog(dialog, IDCANCEL);
        return TRUE;
    }
    return FALSE;
}

static void OpenOrCreateWorker(const std::shared_ptr<UnlockWork>& work, const std::filesystem::path& file)
{
    try {
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
        if (work->creationRequested && work->named) {
            work->creationResult = creation::createNew(file,work->named->value,
                work->key.data(),work->keyLength,&work->cancelled);
            SecureZeroMemory(work->key.data(),work->key.size());
            work->finished.store(true,std::memory_order_release);
            return;
        }
#endif
        auto vault = std::make_unique<Vault>();
        if (!work->cancelled.load() &&
            vault->open(file, work->key.data(), work->keyLength, &work->cancelled) &&
            !work->cancelled.load()) {
            work->opened = std::move(vault);
        }
    } catch (const std::bad_alloc&) {
        work->opened.reset();
    } catch (const std::filesystem::filesystem_error&) {
        work->opened.reset();
    }
    SecureZeroMemory(work->key.data(), work->key.size());
    work->finished.store(true, std::memory_order_release);
}

static void OpenVault(HWND dialog, DialogState& state
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
                      , const registration::Intent& intent
#endif
)
{
    constexpr DWORD pathCapacity = 32768;
    std::unique_ptr<std::array<wchar_t, pathCapacity>> path(new (std::nothrow) std::array<wchar_t, pathCapacity>{});
    if (!path) {
        MessageBoxW(dialog, L"Windows could not open the file picker.", L"Commonsafe", MB_ICONERROR);
        return;
    }
    OPENFILENAMEW picker = {};
    picker.lStructSize = sizeof(picker);
    picker.hwndOwner = dialog;
    picker.lpstrFilter = L"KeePass vaults (*.kdbx)\0*.kdbx\0All files\0*.*\0";
    picker.lpstrFile = path->data();
    picker.nMaxFile = pathCapacity;
    picker.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR |
                   OFN_DONTADDTORECENT | OFN_EXPLORER;
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    const bool creating = intent.kind == registration::Kind::create;
    const auto folder = creating ? creation::chooseDirectory(dialog) : std::nullopt;
    const bool chosen = creating ? folder.has_value() : GetOpenFileNameW(&picker) != FALSE;
    if (creating && !chosen) {
        SetDlgItemTextW(dialog,IDC_STATUS,L"Selection cancelled. No saved names changed.");
        return;
    }
#else
    const bool chosen = GetOpenFileNameW(&picker) != FALSE;
#endif
    if (chosen) {
        try {
            auto work = std::make_shared<UnlockWork>();
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
            if (intent.kind != registration::Kind::once) work->named = intent;
            work->creationRequested = creating;
#endif
            UnlockRequest request{*work, state.passwordPrompt};
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
            request.confirmCreation = creating;
#endif
            INT_PTR result = DialogBoxParamW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(request.confirmCreation ? IDD_CREATE_PASSWORD : IDD_PASSWORD),
                                             dialog, PasswordProc, reinterpret_cast<LPARAM>(&request));
            state.passwordPrompt = nullptr;
            if (result == IDOK && GetActiveWindow() == dialog) {
                auto file = std::filesystem::path(path->data());
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
                if (creating) file = *folder;
#endif
                state.ordinaryWorker = std::jthread(OpenOrCreateWorker,work,std::move(file));
                state.pending = std::move(work);
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
                UpdateDraftControls(dialog, state);
#endif
                SetDlgItemTextW(dialog,IDC_STATUS,request.confirmCreation ? L"Creating local vault..." : L"Unlocking vault...");
                EnableWindow(GetDlgItem(dialog, IDC_OPEN), FALSE);
            } else if (result == IDABORT || result == -1) {
                SetDlgItemTextW(dialog, IDC_STATUS, L"Unlock failed. Check the vault file and master password.");
            }
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
            else if (intent.kind != registration::Kind::once) {
                SetDlgItemTextW(dialog,IDC_STATUS,L"Unlock cancelled. No saved names changed.");
            }
#endif
        } catch (...) {
            SetDlgItemTextW(dialog, IDC_STATUS, L"Could not start vault unlock.");
        }
    } else if (CommDlgExtendedError() != 0) {
        MessageBoxW(dialog, L"Windows could not open the file picker.", L"Commonsafe", MB_ICONERROR);
    }
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    else if (intent.kind != registration::Kind::once) {
        SetDlgItemTextW(dialog,IDC_STATUS,L"Selection cancelled. No saved names changed.");
    }
#endif
}

#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
static void FinishOrdinaryCreation(HWND dialog, DialogState& state, const UnlockWork& work)
{
    const bool visible = !work.cancelled.load() && GetActiveWindow() == dialog;
    if (!visible) LockVault(dialog,state);
    const wchar_t* message = L"Could not create a local vault. Choose another local folder.";
    switch (work.creationResult) {
    case creation::Result::created:
        if (visible && work.named && registration::finish({registration::Kind::add,work.named->value},true)) {
            message = L"New local vault created. Choose its file by name to unlock.";
        } else {
            message = L"New file created. Add it as an existing vault when ready.";
        }
        break;
    case creation::Result::collision:
        message = L"A vault with that filename already exists. It was not changed.";
        break;
    case creation::Result::cancelled:
        message = L"Creation cancelled. No saved names changed.";
        break;
    case creation::Result::uncertain:
        message = L"Creation could not be confirmed. Check the chosen folder before trying again.";
        break;
    default:
        break;
    }
    SetDlgItemTextW(dialog,IDC_STATUS,message);
}
#endif
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
static void DraftChanged(DialogState& state)
{
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    state.draftClose.changed();
#else
    (void)state;
#endif
}

static void UpdateDraftControls(HWND dialog, const DialogState& state)
{
    const bool chooser = state.protectionReady && !state.pending &&
        !state.passwordPrompt && !state.vault->unlocked();
    const bool editing = state.protectionReady && !state.pending && state.vault->draftSession();
    const bool organized = state.organization.has_value();
    const bool custom = state.customFields.has_value();
    const bool attachments = state.attachments.has_value();
    const bool recovery = state.recovery.has_value();
    const bool icons = state.icons.has_value();
    for (int id : {IDC_DRAFT_NOTES_LABEL, IDC_DRAFT_NOTES, IDC_DRAFT_REPLACE_PASSWORD,
                   IDC_DRAFT_PASSWORD, IDC_DRAFT_GENERATE, IDC_DRAFT_APPLY,
                   IDC_DRAFT_TOTP_LABEL, IDC_DRAFT_TOTP_URI, IDC_DRAFT_TOTP_SET, IDC_DRAFT_TOTP_REMOVE,
                   IDC_DRAFT_EMAIL_LABEL, IDC_DRAFT_EMAIL_VIEW, IDC_DRAFT_EMAIL_REVEAL,
                   IDC_DRAFT_EMAIL_INPUT_LABEL, IDC_DRAFT_EMAIL_INPUT, IDC_DRAFT_EMAIL_SET,
                   IDC_DRAFT_EMAIL_REMOVE, IDC_DRAFT_FAVORITE}) {
        ShowWindow(GetDlgItem(dialog, id), (organized || custom || attachments || recovery || icons) ? SW_HIDE : SW_SHOWNA);
    }
    for (int id : {IDC_ORG_DIRECT_LABEL, IDC_ORG_DIRECT, IDC_ORG_TAGS, IDC_ORG_INHERITED_LABEL,
                   IDC_ORG_INHERITED, IDC_ORG_EXPIRY_LABEL, IDC_ORG_EXPIRY, IDC_ORG_SET, IDC_ORG_NEVER,
                   IDC_ORG_GROUP_LABEL, IDC_ORG_GROUP, IDC_ORG_MOVE, IDC_ORG_NAME_LABEL,
                   IDC_ORG_NAME, IDC_ORG_CREATE, IDC_ORG_RENAME}) {
        ShowWindow(GetDlgItem(dialog, id), organized ? SW_SHOWNA : SW_HIDE);
        EnableWindow(GetDlgItem(dialog, id), organized && editing);
    }
    SetDlgItemTextW(dialog, IDC_ORG_OPEN, organized ? L"Entry fields" : L"Organize");
    EnableWindow(GetDlgItem(dialog, IDC_ORG_OPEN), editing && state.selected.has_value());
    for (int id : {IDC_CUSTOM_LIST_LABEL, IDC_CUSTOM_LIST, IDC_CUSTOM_VIEW, IDC_CUSTOM_SHOW,
                   IDC_CUSTOM_NAME_LABEL, IDC_CUSTOM_NAME, IDC_CUSTOM_VALUE_LABEL, IDC_CUSTOM_INPUT,
                   IDC_CUSTOM_PROTECT, IDC_CUSTOM_ADD, IDC_CUSTOM_SET, IDC_CUSTOM_RENAME, IDC_CUSTOM_REMOVE}) {
        ShowWindow(GetDlgItem(dialog, id), custom ? SW_SHOWNA : SW_HIDE);
        EnableWindow(GetDlgItem(dialog, id), custom && editing);
    }
    SetDlgItemTextW(dialog, IDC_CUSTOM_OPEN, custom ? L"Entry fields" : L"Custom fields");
    EnableWindow(GetDlgItem(dialog, IDC_CUSTOM_OPEN), editing && state.selected.has_value());
    const bool customReady = custom && editing;
    const bool customSelected = customReady && SelectedDraftCustom(dialog, state);
    EnableWindow(GetDlgItem(dialog, IDC_CUSTOM_ADD), customReady &&
                 SendDlgItemMessageW(dialog, IDC_CUSTOM_LIST, CB_GETCURSEL, 0, 0) == 0);
    for (int id : {IDC_CUSTOM_SET, IDC_CUSTOM_RENAME, IDC_CUSTOM_REMOVE, IDC_CUSTOM_SHOW}) {
        EnableWindow(GetDlgItem(dialog, id), customSelected);
    }
    EnableWindow(GetDlgItem(dialog, IDC_CUSTOM_VIEW), customSelected && state.customValueVisible);
    for (int id : {IDC_ATTACH_LABEL, IDC_ATTACH_LIST, IDC_ATTACH_ADD, IDC_ATTACH_REPLACE, IDC_ATTACH_REMOVE}) {
        ShowWindow(GetDlgItem(dialog, id), attachments ? SW_SHOWNA : SW_HIDE);
        EnableWindow(GetDlgItem(dialog, id), attachments && editing);
    }
    SetDlgItemTextW(dialog, IDC_ATTACH_OPEN, attachments ? L"Entry fields" : L"Attachments");
    EnableWindow(GetDlgItem(dialog, IDC_ATTACH_OPEN), editing && state.selected.has_value());
    const bool selectedAttachment = attachments && editing && SelectedDraftAttachment(dialog, state);
    EnableWindow(GetDlgItem(dialog, IDC_ATTACH_REPLACE), selectedAttachment);
    EnableWindow(GetDlgItem(dialog, IDC_ATTACH_REMOVE), selectedAttachment);
    for (int id : {IDC_REC_HISTORY_LABEL, IDC_REC_USAGE, IDC_REC_HISTORY, IDC_REC_RESTORE,
                   IDC_REC_CONFIRM, IDC_REC_REMOVE, IDC_REC_BIN_LABEL, IDC_REC_BIN, IDC_REC_PARENT, IDC_REC_RECOVER}) {
        ShowWindow(GetDlgItem(dialog, id), recovery ? SW_SHOWNA : SW_HIDE);
        EnableWindow(GetDlgItem(dialog, id), recovery && editing);
    }
    SetDlgItemTextW(dialog, IDC_REC_OPEN, recovery ? L"Entry fields" : L"History and Recycle Bin");
    EnableWindow(GetDlgItem(dialog, IDC_REC_OPEN), editing);
    UpdateRecoverySelection(dialog, state, editing);
    for (int id : {IDC_ICON_CURRENT_LABEL, IDC_ICON_CURRENT, IDC_ICON_LIST_LABEL, IDC_ICON_LIST, IDC_ICON_APPLY}) {
        ShowWindow(GetDlgItem(dialog, id), icons ? SW_SHOWNA : SW_HIDE);
        EnableWindow(GetDlgItem(dialog, id), icons && editing);
    }
    SetDlgItemTextW(dialog, IDC_ICON_OPEN, icons ? L"Entry fields" : L"Entry icon");
    EnableWindow(GetDlgItem(dialog, IDC_ICON_OPEN), editing && state.selected.has_value());
    EnableWindow(GetDlgItem(dialog, IDC_ICON_APPLY), icons && editing &&
        SendDlgItemMessageW(dialog, IDC_ICON_LIST, CB_GETCURSEL, 0, 0) >= 0);
    for (int id : {IDC_DRAFT_NAME, IDC_DRAFT_CREATE}) {
        EnableWindow(GetDlgItem(dialog, id), chooser);
    }
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    EnableWindow(GetDlgItem(dialog, IDC_DRAFT_RESUME), chooser);
#else
    EnableWindow(GetDlgItem(dialog, IDC_DRAFT_LIST), chooser);
    EnableWindow(GetDlgItem(dialog, IDC_DRAFT_RESUME), chooser && !state.drafts.names().empty());
#endif
    for (int id : {IDC_DRAFT_TITLE, IDC_DRAFT_ADD, IDC_DRAFT_SAVE}) {
        EnableWindow(GetDlgItem(dialog, id), editing);
    }
    for (int id : {IDC_DRAFT_RENAME, IDC_DRAFT_DELETE_CONFIRM, IDC_DRAFT_DELETE}) {
        EnableWindow(GetDlgItem(dialog, id), editing && state.selected.has_value());
    }
    for (int id : {IDC_DRAFT_TOTP_URI, IDC_DRAFT_TOTP_SET, IDC_DRAFT_TOTP_REMOVE}) {
        EnableWindow(GetDlgItem(dialog, id), editing && state.selected && !custom && !attachments && !recovery && !icons);
    }
    EnableWindow(GetDlgItem(dialog, IDC_SHOW_CODE), state.selected && state.vault->canShowTotp() && !state.pending);
    const bool metadata = editing && !custom && !attachments && !recovery && !icons && state.selected && state.draftEntryFields;
    const bool hasEmail = metadata && state.draftEntryFields->state.email_state != 0;
    for (int id : {IDC_DRAFT_EMAIL_INPUT, IDC_DRAFT_EMAIL_SET, IDC_DRAFT_FAVORITE}) {
        EnableWindow(GetDlgItem(dialog, id), metadata);
    }
    for (int id : {IDC_DRAFT_EMAIL_REVEAL, IDC_DRAFT_EMAIL_REMOVE}) {
        EnableWindow(GetDlgItem(dialog, id), hasEmail);
    }
    EnableWindow(GetDlgItem(dialog, IDC_DRAFT_EMAIL_VIEW), hasEmail && state.draftEmailVisible);
    const bool fields = editing && !custom && !attachments && !recovery && !icons && state.selected && state.draftFieldsReady;
    for (int id : {IDC_USERNAME, IDC_URL}) {
        SendDlgItemMessageW(dialog, id, EM_SETREADONLY, !fields, 0);
    }
    for (int id : {IDC_DRAFT_NOTES, IDC_DRAFT_REPLACE_PASSWORD, IDC_DRAFT_APPLY}) {
        EnableWindow(GetDlgItem(dialog, id), fields);
    }
    const bool replacing = fields && IsDlgButtonChecked(dialog, IDC_DRAFT_REPLACE_PASSWORD) == BST_CHECKED;
    EnableWindow(GetDlgItem(dialog, IDC_DRAFT_PASSWORD), replacing);
    EnableWindow(GetDlgItem(dialog, IDC_DRAFT_GENERATE), replacing);
}

#ifndef COMMONSAFE_PERSISTENT_DRAFT
static void ShowSavedDrafts(HWND dialog, const DialogState& state)
{
    SendDlgItemMessageW(dialog, IDC_DRAFT_LIST, CB_RESETCONTENT, 0, 0);
    LRESULT current = CB_ERR;
    for (size_t i = 0; i < state.drafts.names().size(); ++i) {
        const auto& name = state.drafts.names()[i];
        const auto row = SendDlgItemMessageW(dialog, IDC_DRAFT_LIST, CB_ADDSTRING, 0,
                                           reinterpret_cast<LPARAM>(name.c_str()));
        if (row < 0 || SendDlgItemMessageW(dialog, IDC_DRAFT_LIST, CB_SETITEMDATA,
                                           row, static_cast<LPARAM>(i)) == CB_ERR) {
            SendDlgItemMessageW(dialog, IDC_DRAFT_LIST, CB_RESETCONTENT, 0, 0);
            return;
        }
        if (name == state.draftLabel) current = row;
    }
    SendDlgItemMessageW(dialog, IDC_DRAFT_LIST, CB_SETCURSEL, current, 0);
}

#endif

static void OpenDraft(HWND dialog, DialogState& state, DraftAction action)
{
    if (!state.protectionReady || state.pending || state.passwordPrompt || state.vault->unlocked()) return;
    try {
        auto work = std::make_shared<UnlockWork>();
        work->draftAction = action;
#ifdef COMMONSAFE_PERSISTENT_DRAFT
        wchar_t label[65]{};
        if (GetWindowTextLengthW(GetDlgItem(dialog, IDC_DRAFT_NAME)) >= ARRAYSIZE(label)) return;
        GetDlgItemTextW(dialog, IDC_DRAFT_NAME, label, ARRAYSIZE(label));
        if (!fixture::SelectAppName(label)) {
            SetDlgItemTextW(dialog, IDC_STATUS, L"Use a test vault name with letters, numbers, spaces or hyphens.");
            return;
        }
        work->draftLabel = label;
#else
        DraftSnapshot saved;
        if (action == DraftAction::Create) {
            wchar_t label[65]{};
            if (GetWindowTextLengthW(GetDlgItem(dialog, IDC_DRAFT_NAME)) >= ARRAYSIZE(label)) return;
            GetDlgItemTextW(dialog, IDC_DRAFT_NAME, label, ARRAYSIZE(label));
            if (!state.drafts.canCreate(label)) {
                SetDlgItemTextW(dialog, IDC_STATUS, L"Enter a unique test vault name (64 characters maximum).");
                return;
            }
            work->draftLabel = label;
        } else {
            const auto row = SendDlgItemMessageW(dialog, IDC_DRAFT_LIST, CB_GETCURSEL, 0, 0);
            if (row == CB_ERR) return;
            const auto index = SendDlgItemMessageW(dialog, IDC_DRAFT_LIST, CB_GETITEMDATA, row, 0);
            if (index < 0) return;
            saved = state.drafts.snapshot(static_cast<size_t>(index));
            if (!saved) return;
            work->draftLabel = state.drafts.names()[static_cast<size_t>(index)];
        }
#endif
        UnlockRequest request{*work, state.passwordPrompt};
        const auto result = DialogBoxParamW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(IDD_PASSWORD),
            dialog, PasswordProc, reinterpret_cast<LPARAM>(&request));
        state.passwordPrompt = nullptr;
        if (result != IDOK || GetActiveWindow() != dialog) return;
#ifdef COMMONSAFE_PERSISTENT_DRAFT
        std::thread([work] {
            try {
                if (!work->cancelled.load() && work->keyLength != 0) {
                    const bool creating = work->draftAction == DraftAction::Create;
                    auto store = std::make_shared<fixture::Store>(
                        fixture::Store::OpenApplication(work->draftLabel, creating));
                    auto vault = std::make_unique<Vault>();
                    if (!work->cancelled.load()) {
                        const bool opened = creating
                            ? !store->Load() && vault->createDraft(work->key.data(), work->keyLength)
                            : vault->openOwnedDraft(*store, work->committed,
                                work->key.data(), work->keyLength, &work->cancelled);
                        if (opened && !work->cancelled.load()) {
                            work->store = std::move(store);
                            work->opened = std::move(vault);
                        }
                    }
                }
#else
        std::thread([work, saved] {
            try {
                auto vault = std::make_unique<Vault>();
                if (!work->cancelled.load() &&
                    (saved ? vault->openDraft(saved, work->key.data(), work->keyLength, &work->cancelled)
                           : vault->createDraft(work->key.data(), work->keyLength)) &&
                    !work->cancelled.load()) {
                    work->opened = std::move(vault);
                }
#endif
            } catch (...) {
                // The UI reports a generic failure.
            }
            SecureZeroMemory(work->key.data(), work->key.size());
            work->finished.store(true, std::memory_order_release);
        }).detach();
        state.pending = std::move(work);
        UpdateDraftControls(dialog, state);
        EnableWindow(GetDlgItem(dialog, IDC_OPEN), FALSE);
        SetDlgItemTextW(dialog, IDC_STATUS, L"Opening test vault...");
    } catch (...) {
        SetDlgItemTextW(dialog, IDC_STATUS, L"Could not start the test vault.");
    }
}

static void SaveDraft(HWND dialog, DialogState& state)
{
    const auto editor = state.vault->draftSession();
    if (!editor || state.pending) return;
    try {
        auto work = std::make_shared<UnlockWork>();
        work->draftAction = DraftAction::Save;
        work->draftLabel = state.draftLabel;
#ifdef COMMONSAFE_PERSISTENT_DRAFT
        if (!state.draftStore) return;
        work->store = state.draftStore;
        // Only the currently acknowledged commit is a valid predecessor.
        auto expected = state.draftCommit;
        std::thread([work, editor, expected = std::move(expected)] {
            try {
                const auto sealed = Vault::sealDraft(editor, &work->cancelled);
                const auto bytes = work->cancelled.load() ? fixture::Bytes{} : Vault::sealedTestBytes(sealed);
                if (!bytes.empty()) {
                    work->committed = work->store->Publish(expected, bytes,
                        [&work] { return work->cancelled.load(); }, [](fixture::Checkpoint) {});
                }
#else
        std::thread([work, editor] {
            try {
                work->saved = Vault::sealDraft(editor, &work->cancelled);
#endif
            } catch (...) {
                // Existing encrypted snapshot remains in the library.
            }
            work->finished.store(true, std::memory_order_release);
        }).detach();
        state.pending = std::move(work);
        UpdateDraftControls(dialog, state);
        SetDlgItemTextW(dialog, IDC_STATUS, L"Verifying encrypted test snapshot...");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
        if (state.draftClose.confirming()) ShowDraftCloseChoice(dialog, state);
#endif
    } catch (...) {
        SetDlgItemTextW(dialog, IDC_STATUS, L"Could not start the test save.");
    }
}

#ifdef COMMONSAFE_PERSISTENT_DRAFT
static void FinishPersistentDraftSave(HWND dialog, DialogState& state, UnlockWork& work)
{
    const bool saved = state.vault->draftSession() && work.store == state.draftStore &&
        work.draftLabel == state.draftLabel && work.committed.has_value();
    if (saved) state.draftCommit = std::move(work.committed);
    const bool wasConfirming = state.draftClose.confirming();
    state.draftClose.saveFinished(saved);
    if (wasConfirming) ShowDraftCloseChoice(dialog, state);
    UpdateDraftControls(dialog, state);
    SetDlgItemTextW(dialog, IDC_STATUS, saved ? L"Encrypted test snapshot saved."
        : L"Test save was not acknowledged. Lock and reopen by name to check the saved snapshot.");
}
#endif

using DraftUtf8 = FieldBuffer<char, fieldByteLimit>;

template <size_t Size>
static bool ReadDraftField(HWND dialog, int id, FieldBuffer<char, Size>& output)
{
    FieldBuffer<wchar_t, Size * 2 + 1> input;
    HWND edit = GetDlgItem(dialog, id);
    const int units = GetWindowTextLengthW(edit);
    if (units >= static_cast<int>(input.text.size()) ||
        GetWindowTextW(edit, input.text.data(), static_cast<int>(input.text.size())) != units) return false;
    if (!units) return true;
    for (int index = 0; index < units; ++index) {
        const auto ch = input.text[index];
        if ((id == IDC_DRAFT_NOTES || id == IDC_ORG_DIRECT) && ch == L'\r' &&
            index + 1 < units && input.text[index + 1] == L'\n') continue;
        input.text[input.length++] = ch;
    }
    output.length = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, input.text.data(), input.length,
        output.text.data(), static_cast<int>(output.text.size()), nullptr, nullptr);
    return output.length > 0;
}

struct AttachmentHandleCloser {
    void operator()(void* handle) const { CloseHandle(handle); }
};
using AttachmentHandle = std::unique_ptr<void, AttachmentHandleCloser>;

static bool LocalAttachmentPath(std::wstring_view path)
{
    if (path.size() < 4 || path.size() >= MAX_PATH ||
        !((path[0] >= L'A' && path[0] <= L'Z') || (path[0] >= L'a' && path[0] <= L'z')) ||
        path[1] != L':' || path[2] != L'\\') return false;
    for (size_t start = 3; start < path.size();) {
        const auto end = path.find(L'\\', start);
        const auto part = path.substr(start, end == path.npos ? end : end - start);
        if (part.empty() || part.back() == L'.' || part.back() == L' ' ||
            part.find_first_of(L"/:*?\"<>|") != part.npos ||
            std::any_of(part.begin(), part.end(), [](wchar_t c) { return c < L' '; })) return false;
        if (end == path.npos) return true;
        start = end + 1;
    }
    return false;
}

static AttachmentHandle OpenAttachmentHandle(const std::wstring& path, bool directory,
                                             BY_HANDLE_FILE_INFORMATION& info)
{
    const auto handle = CreateFileW(path.c_str(), directory ? FILE_READ_ATTRIBUTES : GENERIC_READ,
        FILE_SHARE_READ, nullptr, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL |
        (directory ? FILE_FLAG_BACKUP_SEMANTICS : FILE_FLAG_SEQUENTIAL_SCAN), nullptr);
    if (handle == INVALID_HANDLE_VALUE) return {};
    AttachmentHandle opened(handle);
    if (GetFileType(handle) != FILE_TYPE_DISK || !GetFileInformationByHandle(handle, &info) ||
        (info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE)) ||
        (((info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0) != directory) ||
        (!directory && info.nNumberOfLinks != 1)) return {};
    return opened;
}

static std::unique_ptr<AttachmentBytes> ReadAttachmentFile(const std::wstring& path, const std::atomic_bool& cancelled)
{
    if (cancelled.load() || !LocalAttachmentPath(path) ||
        GetDriveTypeW(path.substr(0, 3).c_str()) != DRIVE_FIXED) return {};
    // Check each ancestor without following a reparse point. Keep those
    // handles open without write or delete sharing through leaf validation.
    std::vector<AttachmentHandle> parents;
    BY_HANDLE_FILE_INFORMATION info{};
    for (auto end = path.find(L'\\', 3); end != path.npos; end = path.find(L'\\', end + 1)) {
        if (cancelled.load()) return {};
        auto parent = OpenAttachmentHandle(path.substr(0, end), true, info);
        if (!parent) return {};
        parents.push_back(std::move(parent));
    }
    auto file = OpenAttachmentHandle(path, false, info);
    if (!file || cancelled.load() || info.nFileSizeHigh || info.nFileSizeLow > draftAttachmentLimit) return {};
    wchar_t resolved[MAX_PATH + 8]{};
    constexpr std::wstring_view winPrefix = L"\\\\?\\";
    const DWORD chars = GetFinalPathNameByHandleW(file.get(), resolved, ARRAYSIZE(resolved),
                                                 FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
    if (chars <= winPrefix.size() || chars >= ARRAYSIZE(resolved) ||
        std::wstring_view(resolved, winPrefix.size()) != winPrefix ||
        CompareStringOrdinal(resolved + winPrefix.size(), -1, path.c_str(), -1, TRUE) != CSTR_EQUAL) return {};

    auto bytes = std::make_unique<AttachmentBytes>();
    while (!cancelled.load() && bytes->size < bytes->data.size()) {
        DWORD count = 0;
        if (!ReadFile(file.get(), bytes->data.data() + bytes->size,
                      static_cast<DWORD>(bytes->data.size() - bytes->size), &count, nullptr)) return {};
        if (!count) break;
        bytes->size += count;
    }
    if (cancelled.load() || bytes->size != info.nFileSizeLow || bytes->size > draftAttachmentLimit) return {};
    return bytes;
}

static std::string PickedAttachmentName(const std::wstring& path)
{
    const auto last = path.rfind(L'\\');
    if (last == path.npos) return {};
    const auto* name = path.c_str() + last + 1;
    const auto length = static_cast<int>(path.size() - last - 1);
    std::array<char, 255> utf8{};
    const auto size = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, name, length, utf8.data(),
                                          static_cast<int>(utf8.size()), nullptr, nullptr);
    return size > 0 ? std::string(utf8.data(), static_cast<size_t>(size)) : std::string{};
}

static bool OwnAttachmentPicker(HWND dialog, HWND other)
{
    return other && GetWindowThreadProcessId(other, nullptr) == GetCurrentThreadId() &&
        GetAncestor(other, GA_ROOTOWNER) == dialog;
}

static const DraftAttachment* SelectedDraftAttachment(HWND dialog, const DialogState& state)
{
    const auto row = SendDlgItemMessageW(dialog, IDC_ATTACH_LIST, CB_GETCURSEL, 0, 0);
    if (!state.attachments || row < 0 || static_cast<size_t>(row) >= state.attachments->items.size()) return nullptr;
    return &state.attachments->items[static_cast<size_t>(row)];
}

static bool OpenDraftAttachments(HWND dialog, DialogState& state)
{
    ClearDraftAttachments(dialog, state);
    if (!state.selected || state.pending) return false;
    state.attachments = state.vault->draftAttachments(*state.selected);
    if (!state.attachments) return false;
    size_t index = 0;
    for (const auto& item : state.attachments->items) {
        const auto label = DisplayText(item.name) + L" (" + std::to_wstring(item.bytes) + L" bytes)";
        if (SendDlgItemMessageW(dialog, IDC_ATTACH_LIST, CB_ADDSTRING, 0,
                reinterpret_cast<LPARAM>(label.c_str())) != static_cast<LRESULT>(index++)) {
            ClearDraftAttachments(dialog, state);
            return false;
        }
    }
    return true;
}

static bool AttachmentTargetCurrent(HWND dialog, const DialogState& state, const AttachmentImport& request)
{
    return state.protectionReady && !state.pending && state.attachments &&
        state.attachmentEpoch == request.epoch && state.selected && *state.selected == request.expected.target.entry &&
        GetForegroundWindow() == dialog && state.vault->attachmentsCurrent(request.expected);
}

static void FinishDraftAttachment(HWND dialog, DialogState& state, const AttachmentImport& request)
{
    const bool current = AttachmentTargetCurrent(dialog, state, request);
    const bool applied = current && request.bytes &&
        state.vault->editDraftAttachment(request.expected, request.replacing ? COMMONSAFE_ATTACHMENT_REPLACE :
            COMMONSAFE_ATTACHMENT_ADD, request.name, request.bytes->data.data(), request.bytes->size);
    if (applied) DraftChanged(state);
    if (current) OpenDraftAttachments(dialog, state);
    UpdateDraftControls(dialog, state);
    SetDlgItemTextW(dialog, IDC_STATUS, applied ? L"Attachment applied. Save the test vault."
        : L"Attachment unchanged. Choose a local regular file up to 128 KiB and check the selection.");
}

static void DraftAttachmentCommand(HWND dialog, DialogState& state, int command)
{
    if (!state.protectionReady || state.pending || state.attachmentPicker || !state.selected ||
        !state.vault->draftSession()) return;
    try {
        if (command == IDC_ATTACH_OPEN) {
            if (state.attachments) ClearDraftAttachments(dialog, state);
            else {
                ClearOrganization(dialog, state);
                ClearDraftCustom(dialog, state);
                ClearDraftRecovery(dialog, state);
                ClearDraftIcons(dialog, state);
                RefreshDraftEntryFields(dialog, state);
                ResetDraftPassword(dialog);
                ClearDraftInput(dialog, IDC_DRAFT_TOTP_URI);
                if (!OpenDraftAttachments(dialog, state)) {
                    SetDlgItemTextW(dialog, IDC_STATUS, L"Could not load attachments.");
                }
            }
            UpdateDraftControls(dialog, state);
            return;
        }
        if (!state.attachments) return;
        AttachmentImport request{*state.attachments, {}, state.attachmentEpoch, command == IDC_ATTACH_REPLACE, {}};
        if (command != IDC_ATTACH_ADD) {
            const auto* item = SelectedDraftAttachment(dialog, state);
            if (!item) return;
            request.name = item->name;
        }
        if (!AttachmentTargetCurrent(dialog, state, request)) return;
        if (command == IDC_ATTACH_REMOVE) {
            const bool removed = state.vault->editDraftAttachment(request.expected, COMMONSAFE_ATTACHMENT_REMOVE, request.name);
            if (removed) DraftChanged(state);
            OpenDraftAttachments(dialog, state);
            UpdateDraftControls(dialog, state);
            SetDlgItemTextW(dialog, IDC_STATUS, removed ? L"Attachment removed. Save the test vault."
                : L"Attachment unchanged. Select it again.");
            return;
        }

        wchar_t path[MAX_PATH]{};
        OPENFILENAMEW picker{};
        picker.lStructSize = sizeof(picker);
        picker.hwndOwner = dialog;
        picker.lpstrFilter = L"All files\0*.*\0";
        picker.lpstrFile = path;
        picker.nMaxFile = ARRAYSIZE(path);
        picker.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR |
            OFN_DONTADDTORECENT | OFN_EXPLORER | OFN_NODEREFERENCELINKS | OFN_NONETWORKBUTTON;
        state.attachmentPicker = true;
        const bool chosen = GetOpenFileNameW(&picker) != FALSE;
        state.attachmentPicker = false;
        if (!chosen || !AttachmentTargetCurrent(dialog, state, request)) return;
        std::wstring chosenPath(path);
        if (!LocalAttachmentPath(chosenPath)) {
            SetDlgItemTextW(dialog, IDC_STATUS, L"Choose a regular file on a local fixed drive.");
            return;
        }
        if (!request.replacing) request.name = PickedAttachmentName(chosenPath);
        if (request.name.empty()) return;

        auto work = std::make_shared<UnlockWork>();
        work->draftAction = DraftAction::Attachment;
        work->attachment.emplace(std::move(request));
        std::thread([work, chosenPath = std::move(chosenPath)] {
            try {
                work->attachment->bytes = ReadAttachmentFile(chosenPath, work->cancelled);
            } catch (...) {
                // Keep the file path and contents out of diagnostics.
            }
            work->finished.store(true, std::memory_order_release);
        }).detach();
        state.pending = std::move(work);
        UpdateDraftControls(dialog, state);
        SetDlgItemTextW(dialog, IDC_STATUS, L"Reading the selected file...");
    } catch (...) {
        ClearDraftAttachments(dialog, state);
        UpdateDraftControls(dialog, state);
        if (state.selected) SetDlgItemTextW(dialog, IDC_STATUS, L"Could not apply the attachment.");
    }
}


static bool OpenDraftCustom(HWND dialog, DialogState& state)
{
    ClearDraftCustom(dialog, state);
    if (!state.selected || state.pending) return false;
    state.customFields = state.vault->draftCustomFields(*state.selected);
    if (!state.customFields) return false;
    const HWND list = GetDlgItem(dialog, IDC_CUSTOM_LIST);
    if (SendMessageW(list, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"New field")) != 0) {
        ClearDraftCustom(dialog, state);
        return false;
    }
    size_t index = 0;
    for (const auto& field : state.customFields->fields) {
        const auto label = (field.protectedValue ? L"[Protected] " : L"[Unprotected] ") + DisplayText(field.name);
        if (SendMessageW(list, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(label.c_str())) != static_cast<LRESULT>(++index)) {
            ClearDraftCustom(dialog, state);
            return false;
        }
    }
    SendMessageW(list, CB_SETCURSEL, 0, 0);
    return true;
}

static void SelectDraftCustom(HWND dialog, DialogState& state)
{
    ++state.customSelectionEpoch;
    ResetCustomDraft(dialog, state);
    if (const auto* field = SelectedDraftCustom(dialog, state)) {
        SetDlgItemTextW(dialog, IDC_CUSTOM_NAME, DisplayText(field->name).c_str());
        CheckDlgButton(dialog, IDC_CUSTOM_PROTECT, field->protectedValue ? BST_CHECKED : BST_UNCHECKED);
    }
    UpdateDraftControls(dialog, state);
}

static void DraftCustomCommand(HWND dialog, DialogState& state, int command)
{
    if (!state.protectionReady || state.pending || !state.selected || !state.vault->draftSession()) return;
    if (command == IDC_CUSTOM_SHOW && state.customValueVisible) {
        HideCustomValue(dialog, state);
        return;
    }
    try {
        if (command == IDC_CUSTOM_OPEN) {
            if (state.customFields) ClearDraftCustom(dialog, state);
            else {
                ClearOrganization(dialog, state);
                ClearDraftAttachments(dialog, state);
                ClearDraftRecovery(dialog, state);
                ClearDraftIcons(dialog, state);
                RefreshDraftEntryFields(dialog, state);
                ResetDraftPassword(dialog);
                ClearDraftInput(dialog, IDC_DRAFT_TOTP_URI);
                if (!OpenDraftCustom(dialog, state)) {
                    SetDlgItemTextW(dialog, IDC_STATUS, L"Could not load custom fields.");
                }
            }
            UpdateDraftControls(dialog, state);
            return;
        }
        if (!state.customFields || state.customFields->target.entry != *state.selected) return;
        const auto epoch = state.customSelectionEpoch;
        const auto expected = *state.customFields;
        const auto* selected = SelectedDraftCustom(dialog, state);
        const auto field = selected ? std::optional<DraftCustomField>(*selected) : std::nullopt;
        const auto stillSelected = [&] {
            return state.customSelectionEpoch == epoch && !state.pending &&
                state.selected && *state.selected == expected.target.entry;
        };
        if (command == IDC_CUSTOM_SHOW && field) {
            RevealText result;
            if (stillSelected() && state.vault->revealDraftCustom(expected, field->name, &result, CollectPassword) &&
                result.valid && result.capacity <= fieldByteLimit + 1) {
                // A multiline Windows edit displays CRLF. The borrowed vault bytes remain unchanged.
                FieldBuffer<wchar_t, fieldByteLimit * 2 + 1> display;
                for (size_t i = 0; i + 1 < result.capacity; ++i) {
                    const auto ch = result.text[i];
                    if (ch == L'\n') display.text[display.length++] = L'\r';
                    display.text[display.length++] = ch;
                }
                state.customValueVisible = true;
                if (SetDlgItemTextW(dialog, IDC_CUSTOM_VIEW, display.text.data()) &&
                    stillSelected() && state.customValueVisible) {
                    EnableWindow(GetDlgItem(dialog, IDC_CUSTOM_VIEW), TRUE);
                    SetDlgItemTextW(dialog, IDC_CUSTOM_SHOW, L"Hide value");
                    SetDlgItemTextW(dialog, IDC_STATUS, display.length ? L"Selected value is shown." : L"Selected value is empty.");
                    return;
                }
            }
        } else {
            FieldBuffer<char, 256> name;
            DraftUtf8 value;
            const bool protect = IsDlgButtonChecked(dialog, IDC_CUSTOM_PROTECT) == BST_CHECKED;
            bool changed = false;
            if (command == IDC_CUSTOM_ADD && SendDlgItemMessageW(dialog, IDC_CUSTOM_LIST, CB_GETCURSEL, 0, 0) == 0) {
                changed = ReadDraftField(dialog, IDC_CUSTOM_NAME, name) && name.length > 0 &&
                    ReadDraftField(dialog, IDC_CUSTOM_INPUT, value) && stillSelected() &&
                    state.vault->editDraftCustom(expected, COMMONSAFE_CUSTOM_INSERT,
                        {name.text.data(), static_cast<size_t>(name.length)},
                        {value.text.data(), static_cast<size_t>(value.length)}, protect);
            } else if (command == IDC_CUSTOM_SET && field) {
                changed = ReadDraftField(dialog, IDC_CUSTOM_INPUT, value) && stillSelected() &&
                    state.vault->editDraftCustom(expected, COMMONSAFE_CUSTOM_REPLACE, field->name,
                        {value.text.data(), static_cast<size_t>(value.length)}, protect);
            } else if (command == IDC_CUSTOM_RENAME && field) {
                changed = ReadDraftField(dialog, IDC_CUSTOM_NAME, name) && name.length > 0 && stillSelected() &&
                    state.vault->editDraftCustom(expected, COMMONSAFE_CUSTOM_RENAME, field->name,
                        {name.text.data(), static_cast<size_t>(name.length)}, false);
            } else if (command == IDC_CUSTOM_REMOVE && field) {
                changed = stillSelected() && state.vault->editDraftCustom(expected, COMMONSAFE_CUSTOM_DELETE, field->name, {}, false);
            }
            if (changed) {
                DraftChanged(state);
                RefreshDraftEntryFields(dialog, state);
                OpenDraftCustom(dialog, state);
                UpdateDraftControls(dialog, state);
                SetDlgItemTextW(dialog, IDC_STATUS, L"Custom fields applied. Save the test vault.");
                return;
            }
        }
        if (stillSelected()) OpenDraftCustom(dialog, state);
    } catch (...) {
        ClearDraftCustom(dialog, state);
    }
    UpdateDraftControls(dialog, state);
    if (state.selected) SetDlgItemTextW(dialog, IDC_STATUS,
        L"Custom field unchanged. Check the selection, name and value.");
}


constexpr int64_t windowsEpochOffset = 11644473600;
constexpr uint64_t fileTicksPerSecond = 10000000;

static std::wstring ExpiryText(int64_t seconds)
{
    if (seconds < -windowsEpochOffset || seconds > 253402300799) return {};
    ULARGE_INTEGER value{};
    value.QuadPart = static_cast<uint64_t>(seconds + windowsEpochOffset) * fileTicksPerSecond;
    const FILETIME time{value.LowPart, value.HighPart};
    SYSTEMTIME utc{};
    if (!FileTimeToSystemTime(&time, &utc)) return {};
    wchar_t text[20]{};
    if (std::swprintf(text, std::size(text), L"%04u-%02u-%02u %02u:%02u:%02u",
        static_cast<unsigned>(utc.wYear), static_cast<unsigned>(utc.wMonth), static_cast<unsigned>(utc.wDay),
        static_cast<unsigned>(utc.wHour), static_cast<unsigned>(utc.wMinute),
        static_cast<unsigned>(utc.wSecond)) != 19) return {};
    return text;
}

static std::optional<int64_t> ReadExpiry(HWND dialog)
{
    wchar_t text[20]{};
    const auto edit = GetDlgItem(dialog, IDC_ORG_EXPIRY);
    if (GetWindowTextLengthW(edit) != 19 || GetWindowTextW(edit, text, 20) != 19 ||
        text[4] != L'-' || text[7] != L'-' || text[10] != L' ' ||
        text[13] != L':' || text[16] != L':') return std::nullopt;
    const auto number = [&](int start, int count) {
        unsigned result = 0;
        for (int i = start; i < start + count; ++i) {
            if (text[i] < L'0' || text[i] > L'9') return static_cast<WORD>(65535);
            result = result * 10 + static_cast<unsigned>(text[i] - L'0');
        }
        return static_cast<WORD>(result);
    };
    SYSTEMTIME utc{};
    utc.wYear = number(0, 4);
    utc.wMonth = number(5, 2);
    utc.wDay = number(8, 2);
    utc.wHour = number(11, 2);
    utc.wMinute = number(14, 2);
    utc.wSecond = number(17, 2);
    FILETIME time{};
    if (!SystemTimeToFileTime(&utc, &time)) return std::nullopt;
    ULARGE_INTEGER value{};
    value.LowPart = time.dwLowDateTime;
    value.HighPart = time.dwHighDateTime;
    const auto seconds = static_cast<int64_t>(value.QuadPart / fileTicksPerSecond) - windowsEpochOffset;
    if (ExpiryText(seconds) != text) return std::nullopt;
    return seconds;
}

static void OpenOrganization(HWND dialog, DialogState& state)
{
    ClearOrganization(dialog, state);
    if (!state.selected || state.pending) return;
    state.organization = state.vault->draftOrganization(*state.selected);
    if (!state.organization) return;
    const auto& data = *state.organization;
    std::map<EntryId, std::wstring> paths;
    std::map<std::wstring, unsigned> counts;
    for (const auto& group : data.groups) {
        const auto name = DisplayText(group.name);
        const auto path = group.root ? name : paths.at(group.parent) + L" / " + name;
        paths.emplace(group.id, path);
        ++counts[path];
    }
    const auto combo = GetDlgItem(dialog, IDC_ORG_GROUP);
    for (size_t i = 0; i < data.groups.size(); ++i) {
        const auto& id = data.groups[i].id;
        auto label = paths.at(id);
        if (counts.at(label) > 1) {
            const wchar_t* hex = L"0123456789abcdef";
            label += L" [";
            for (auto byte : id) { label += hex[byte >> 4]; label += hex[byte & 15]; }
            label += L"]";
        }
        const auto row = SendMessageW(combo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(label.c_str()));
        if (row < 0 || SendMessageW(combo, CB_SETITEMDATA, row, static_cast<LPARAM>(i)) == CB_ERR) {
            ClearOrganization(dialog, state);
            return;
        }
        if (id == data.parent) SendMessageW(combo, CB_SETCURSEL, row, 0);
    }
    std::wstring direct, inherited;
    for (const auto& tag : data.direct) {
        if (tag == "Favorite") continue;
        if (!direct.empty()) direct += L"\r\n";
        direct += DisplayText(tag);
    }
    for (const auto& tag : data.inherited) {
        if (!inherited.empty()) inherited += L"\r\n";
        inherited += DisplayText(tag.name) + L" (" + paths.at(tag.source) + L")";
    }
    SetDlgItemTextW(dialog, IDC_ORG_DIRECT, direct.c_str());
    SetDlgItemTextW(dialog, IDC_ORG_INHERITED, inherited.c_str());
    SetDlgItemTextW(dialog, IDC_ORG_EXPIRY, ExpiryText(data.expirySeconds).c_str());
    SetDlgItemTextW(dialog, IDC_ORG_EXPIRY_LABEL, data.expiry == COMMONSAFE_EXPIRY_ENABLED
        ? L"Expiry active (UTC YYYY-MM-DD HH:MM:SS)" : L"Never (retained UTC YYYY-MM-DD HH:MM:SS)");
}

static void OrganizationCommand(HWND dialog, DialogState& state, int command)
{
    if (!state.protectionReady || !state.selected || state.pending || !state.vault->draftSession()) return;
    bool changed = false;
    try {
        if (command == IDC_ORG_OPEN) {
            if (state.organization) ClearOrganization(dialog, state);
            else {
                ClearDraftCustom(dialog, state);
                ClearDraftAttachments(dialog, state);
                ClearDraftRecovery(dialog, state);
                ClearDraftIcons(dialog, state);
                RefreshDraftEntryFields(dialog, state);
                ResetDraftPassword(dialog);
                ClearDraftInput(dialog, IDC_DRAFT_TOTP_URI);
                OpenOrganization(dialog, state);
                if (!state.organization) {
                    SetDlgItemTextW(dialog, IDC_STATUS, L"Could not load organization for the selected entry.");
                }
            }
            UpdateDraftControls(dialog, state);
            return;
        }
        if (!state.organization || state.organization->target.entry != *state.selected) return;
        const auto& expected = *state.organization;
        if (command == IDC_ORG_TAGS) {
            FieldBuffer<char, 4160> input;
            if (ReadDraftField(dialog, IDC_ORG_DIRECT, input)) {
                std::vector<std::string> tags;
                const std::string_view text(input.text.data(), input.length);
                for (size_t start = 0; start < text.size();) {
                    const auto next = text.find('\n', start);
                    tags.emplace_back(text.substr(start, next == std::string_view::npos ? next : next - start));
                    if (next == std::string_view::npos) break;
                    start = next + 1;
                }
                changed = state.vault->editDraftClassification(expected, std::move(tags), COMMONSAFE_EXPIRY_KEEP);
            }
        } else if (command == IDC_ORG_SET || command == IDC_ORG_NEVER) {
            if (command == IDC_ORG_NEVER) {
                changed = state.vault->editDraftClassification(expected, std::nullopt, COMMONSAFE_EXPIRY_DISABLE);
            } else if (const auto time = ReadExpiry(dialog)) {
                changed = state.vault->editDraftClassification(expected, std::nullopt, COMMONSAFE_EXPIRY_SET_ENABLED, *time);
            }
        } else {
            const auto combo = GetDlgItem(dialog, IDC_ORG_GROUP);
            const auto row = SendMessageW(combo, CB_GETCURSEL, 0, 0);
            const auto item = row < 0 ? CB_ERR : SendMessageW(combo, CB_GETITEMDATA, row, 0);
            if (item >= 0 && static_cast<size_t>(item) < expected.groups.size()) {
                const auto& group = expected.groups[static_cast<size_t>(item)];
                if (command == IDC_ORG_MOVE) {
                    changed = state.vault->editDraftGroup(expected, COMMONSAFE_GROUP_MOVE_ENTRY, group.id);
                } else {
                    std::string name;
                    if (ReadQuery(GetDlgItem(dialog, IDC_ORG_NAME), name)) {
                        if (command == IDC_ORG_CREATE) {
                            GUID generated{};
                            EntryId id{};
                            static_assert(sizeof(generated) == sizeof(id));
                            if (SUCCEEDED(CoCreateGuid(&generated))) {
                                std::memcpy(id.data(), &generated, id.size());
                                changed = state.vault->editDraftGroup(expected, COMMONSAFE_GROUP_CREATE, group.id, id, name);
                            }
                        } else if (command == IDC_ORG_RENAME && !group.root) {
                            changed = state.vault->editDraftGroup(expected, COMMONSAFE_GROUP_RENAME, group.id, {}, name);
                        }
                    }
                }
            }
            if (changed) {
                DraftChanged(state);
                RefreshEntries(dialog, state);
            }
        }
        if (state.organization) OpenOrganization(dialog, state);
    } catch (...) {
        ClearOrganization(dialog, state);
    }
    if (state.selected) RefreshDraftEntryFields(dialog, state);
    UpdateDraftControls(dialog, state);
    SetDlgItemTextW(dialog, IDC_STATUS, changed ? L"Organization updated. Save the test vault."
        : L"Organization unchanged. Check the values or select the entry again.");
}


static std::wstring OriginalRecyclePath(const DraftRecycleBin& bin, const DraftRecycledEntry& entry)
{
    auto id = entry.previousParent;
    std::wstring path;
    for (size_t visited = 0; visited < bin.groups.size(); ++visited) {
        const auto group = std::find_if(bin.groups.begin(), bin.groups.end(),
            [&](const auto& item) { return item.id == id; });
        if (group == bin.groups.end()) return {};
        const auto name = group->name.empty() ? L"(Unnamed group)" : DisplayText(group->name);
        path = path.empty() ? name : name + L" / " + path;
        if (group->root) return path;
        id = group->parent;
    }
    return {};
}

static std::optional<size_t> SelectedHistoryPosition(HWND dialog, const DialogState& state)
{
    const auto row = SendDlgItemMessageW(dialog, IDC_REC_HISTORY, CB_GETCURSEL, 0, 0);
    if (!state.recovery || !state.recovery->history || row < 0 ||
        static_cast<size_t>(row) >= state.recovery->history->versions.size()) return std::nullopt;
    return state.recovery->history->versions[static_cast<size_t>(row)].position;
}

static const DraftRecycledEntry* SelectedRecycled(HWND dialog, const DialogState& state)
{
    const auto row = SendDlgItemMessageW(dialog, IDC_REC_BIN, CB_GETCURSEL, 0, 0);
    if (!state.recovery || !state.recovery->bin || row < 0 ||
        static_cast<size_t>(row) >= state.recovery->bin->entries.size()) return nullptr;
    return &state.recovery->bin->entries[static_cast<size_t>(row)];
}

static void UpdateRecoverySelection(HWND dialog, const DialogState& state, bool editing)
{
    const bool open = state.recovery && editing;
    const auto version = open ? SelectedHistoryPosition(dialog, state) : std::nullopt;
    EnableWindow(GetDlgItem(dialog, IDC_REC_RESTORE), version.has_value());
    EnableWindow(GetDlgItem(dialog, IDC_REC_CONFIRM), version.has_value());
    EnableWindow(GetDlgItem(dialog, IDC_REC_REMOVE), version && state.recovery->confirmedRemoval == version);
    const auto* row = open ? SelectedRecycled(dialog, state) : nullptr;
    try {
        const auto path = row ? OriginalRecyclePath(*state.recovery->bin, *row) : std::wstring{};
        const wchar_t* groupLabel = L"";
        if (row) groupLabel = path.empty() ? L"Original group unavailable." : path.c_str();
        else if (open) {
            if (!state.recovery->bin) groupLabel = L"Recycle Bin unavailable.";
            else if (state.recovery->bin->entries.empty()) groupLabel = L"Recycle Bin is empty.";
        }
        SetDlgItemTextW(dialog, IDC_REC_PARENT, groupLabel);
        EnableWindow(GetDlgItem(dialog, IDC_REC_RECOVER), row && !path.empty());
    } catch (...) {
        SetDlgItemTextW(dialog, IDC_REC_PARENT, L"Original group unavailable.");
        EnableWindow(GetDlgItem(dialog, IDC_REC_RECOVER), FALSE);
    }
}

static bool OpenDraftRecovery(HWND dialog, DialogState& state)
{
    ClearDraftRecovery(dialog, state);
    RecoveryPanel panel{};
    if (state.selected) panel.history = state.vault->draftHistory(*state.selected);
    panel.bin = state.vault->draftRecycleBin();
    if (!panel.history && !panel.bin) return false;
    state.recovery.emplace(std::move(panel));
    const auto addLabel = [dialog](int control, const std::wstring& label, size_t index) {
        return SendDlgItemMessageW(dialog, control, CB_ADDSTRING, 0,
            reinterpret_cast<LPARAM>(label.c_str())) == static_cast<LRESULT>(index);
    };
    if (const auto& history = state.recovery->history) {
        auto usage = std::to_wstring(history->versions.size()) + L"/" + std::to_wstring(history->entryLimit) +
            L" entry versions | " + std::to_wstring(history->vaultCount) + L"/" +
            std::to_wstring(history->vaultLimit) + L" vault versions";
        if (!history->captureAvailable) usage += L" | History limit";
        SetDlgItemTextW(dialog, IDC_REC_USAGE, usage.c_str());
        size_t index = 0;
        for (const auto& row : history->versions) {
            const auto date = row.modified ? ExpiryText(*row.modified) : std::wstring{};
            const auto label = L"Version " + std::to_wstring(row.position + 1) +
                (date.empty() ? L" | No displayable date" : L" | " + date);
            if (!addLabel(IDC_REC_HISTORY, label, index++)) {
                ClearDraftRecovery(dialog, state);
                return false;
            }
        }
    } else {
        SetDlgItemTextW(dialog, IDC_REC_USAGE, L"Select a live entry to view its history.");
    }
    if (const auto& bin = state.recovery->bin) {
        size_t index = 0;
        for (const auto& entry : bin->entries) {
            auto label = entry.title.empty() ? L"(Untitled)" : DisplayText(entry.title);
            if (std::count_if(bin->entries.begin(), bin->entries.end(),
                    [&](const auto& row) { return row.title == entry.title; }) > 1) {
                constexpr wchar_t hex[] = L"0123456789abcdef";
                label += L" [";
                for (const auto byte : entry.id) {
                    label += hex[byte >> 4];
                    label += hex[byte & 15];
                }
                label += L"]";
            }
            if (!addLabel(IDC_REC_BIN, label, index++)) {
                ClearDraftRecovery(dialog, state);
                return false;
            }
        }
    }
    return true;
}

static void DraftRecoveryCommand(HWND dialog, DialogState& state, int command)
{
    if (!state.protectionReady || state.pending || !state.vault->draftSession()) return;
    try {
        if (command == IDC_REC_OPEN) {
            if (state.recovery) ClearDraftRecovery(dialog, state);
            else {
                ClearOrganization(dialog, state);
                ClearDraftCustom(dialog, state);
                ClearDraftAttachments(dialog, state);
                ClearDraftIcons(dialog, state);
                RefreshDraftEntryFields(dialog, state);
                ConcealPassword(dialog, state);
                ClearCode(dialog, state);
                ResetDraftPassword(dialog);
                ClearDraftInput(dialog, IDC_DRAFT_TOTP_URI);
                if (!OpenDraftRecovery(dialog, state)) {
                    SetDlgItemTextW(dialog, IDC_STATUS, L"Recovery information is unavailable.");
                }
            }
            UpdateDraftControls(dialog, state);
            return;
        }
        if (!state.recovery) return;
        if (command == IDC_REC_CONFIRM || command == IDC_REC_HISTORY || command == IDC_REC_BIN) {
            if (command == IDC_REC_HISTORY) {
                state.recovery->confirmedRemoval.reset();
                CheckDlgButton(dialog, IDC_REC_CONFIRM, BST_UNCHECKED);
            } else if (command == IDC_REC_CONFIRM) {
                const auto position = SelectedHistoryPosition(dialog, state);
                state.recovery->confirmedRemoval = IsDlgButtonChecked(dialog, IDC_REC_CONFIRM) == BST_CHECKED
                    ? position : std::nullopt;
            }
            UpdateDraftControls(dialog, state);
            return;
        }
        bool changed = false;
        const wchar_t* status = L"Recovery unchanged. Check the selection and history limits.";
        if (command == IDC_REC_RECOVER && state.recovery->bin) {
            const auto* row = SelectedRecycled(dialog, state);
            if (row) {
                changed = state.vault->restoreDraftRecycled(*state.recovery->bin, row->id);
                if (changed) status = L"Entry restored to its original group. Save the test vault.";
            }
        } else if (state.recovery->history && state.selected &&
                   state.recovery->history->target.entry == *state.selected) {
            const auto position = SelectedHistoryPosition(dialog, state);
            const bool remove = command == IDC_REC_REMOVE;
            if (position && (!remove || state.recovery->confirmedRemoval == position)) {
                const auto result = state.vault->editDraftHistory(*state.recovery->history, *position, remove);
                changed = result == COMMONSAFE_HISTORY_RESTORED;
                if (changed) status = remove ? L"One version removed. Save the test vault."
                    : L"Version restored. Previous entry kept in history. Save the test vault.";
                if (result == COMMONSAFE_HISTORY_UNCHANGED) status = L"The selected version already matches.";
            }
        }

        if (changed) {
            DraftChanged(state);
            RefreshEntries(dialog, state);
        }
        OpenDraftRecovery(dialog, state);
        UpdateDraftControls(dialog, state);
        SetDlgItemTextW(dialog, IDC_STATUS, status);
    } catch (...) {
        ClearDraftRecovery(dialog, state);
        UpdateDraftControls(dialog, state);
        SetDlgItemTextW(dialog, IDC_STATUS, L"Could not refresh recovery information.");
    }
}


static std::wstring DraftIconLabel(const DraftIconChoice& choice)
{
    if (choice.kind == COMMONSAFE_ICON_CLEAR) return L"Default icon";
    if (choice.kind == COMMONSAFE_ICON_BUILT_IN) return L"Built-in icon " + std::to_wstring(choice.builtIn);
    constexpr wchar_t hex[] = L"0123456789abcdef";
    std::wstring label = L"Custom icon ";
    for (size_t i = 0; i < choice.custom.size(); ++i) {
        if (i == 4 || i == 6 || i == 8 || i == 10) label += L'-';
        label += hex[choice.custom[i] >> 4];
        label += hex[choice.custom[i] & 15];
    }
    return label;
}

static bool OpenDraftIcons(HWND dialog, DialogState& state)
{
    ClearDraftIcons(dialog, state);
    if (!state.selected) return false;
    state.icons = state.vault->draftIcons(*state.selected);
    if (!state.icons) return false;
    SetDlgItemTextW(dialog, IDC_ICON_CURRENT, DraftIconLabel(state.icons->current).c_str());
    size_t index = 0;
    const auto addChoice = [&](const DraftIconChoice& choice) {
        const auto label = DraftIconLabel(choice);
        return SendDlgItemMessageW(dialog, IDC_ICON_LIST, CB_ADDSTRING, 0,
            reinterpret_cast<LPARAM>(label.c_str())) == static_cast<LRESULT>(index++);
    };
    bool ready = addChoice({});
    for (uint32_t id = 0; ready && id < draftBuiltInIconCount; ++id) {
        ready = addChoice({COMMONSAFE_ICON_BUILT_IN, id, {}});
    }
    for (const auto& custom : state.icons->custom) {
        if (!ready) break;
        ready = addChoice({COMMONSAFE_ICON_CUSTOM, 0, custom});
    }
    if (!ready) ClearDraftIcons(dialog, state);
    return ready;
}

static std::optional<DraftIconChoice> SelectedDraftIcon(HWND dialog, const DialogState& state)
{
    const auto row = SendDlgItemMessageW(dialog, IDC_ICON_LIST, CB_GETCURSEL, 0, 0);
    if (!state.icons || row < 0) return std::nullopt;
    const auto index = static_cast<size_t>(row);
    if (index == 0) return DraftIconChoice{};
    if (index <= draftBuiltInIconCount) {
        return DraftIconChoice{COMMONSAFE_ICON_BUILT_IN, static_cast<uint32_t>(index - 1), {}};
    }
    const auto custom = index - draftBuiltInIconCount - 1;
    if (custom >= state.icons->custom.size()) return std::nullopt;
    return DraftIconChoice{COMMONSAFE_ICON_CUSTOM, 0, state.icons->custom[custom]};
}

static void DraftIconCommand(HWND dialog, DialogState& state, int command)
{
    if (!state.protectionReady || state.pending || !state.selected || !state.vault->draftSession()) return;
    try {
        if (command == IDC_ICON_OPEN) {
            if (state.icons) ClearDraftIcons(dialog, state);
            else {
                ClearOrganization(dialog, state);
                ClearDraftCustom(dialog, state);
                ClearDraftAttachments(dialog, state);
                ClearDraftRecovery(dialog, state);
                RefreshDraftEntryFields(dialog, state);
                ResetDraftPassword(dialog);
                ClearDraftInput(dialog, IDC_DRAFT_TOTP_URI);
                if (!OpenDraftIcons(dialog, state)) {
                    SetDlgItemTextW(dialog, IDC_STATUS, L"Could not load icons for the selected entry.");
                }
            }
        } else {
            const auto choice = SelectedDraftIcon(dialog, state);
            if (!choice || !state.icons || !state.selected || state.icons->target.entry != *state.selected) return;
            const bool same = *choice == state.icons->current;
            const bool applied = state.vault->editDraftIcon(*state.icons, *choice);
            if (applied && !same) DraftChanged(state);
            if (applied) RefreshDraftEntryFields(dialog, state);
            OpenDraftIcons(dialog, state);
            SetDlgItemTextW(dialog, IDC_STATUS, !applied ? L"Icon unchanged. Check the selection and history limits."
                : same ? L"The selected icon is already set." : L"Icon applied. Save the test vault.");
        }
    } catch (...) {
        ClearDraftIcons(dialog, state);
        SetDlgItemTextW(dialog, IDC_STATUS, L"Could not refresh the icon editor.");
    }
    UpdateDraftControls(dialog, state);
}


static void DraftMetadataCommand(HWND dialog, DialogState& state, int command)
{
    if (!state.protectionReady || state.pending || state.customFields || state.attachments || state.recovery || state.icons || !state.selected || !state.draftEntryFields ||
        *state.selected != state.draftEntryFields->entry) return;
    const auto fields = *state.draftEntryFields;
    if (command == IDC_DRAFT_EMAIL_REVEAL && state.draftEmailVisible) {
        HideDraftEmail(dialog, state);
        return;
    }
    if (command == IDC_DRAFT_EMAIL_REVEAL) {
        RevealText result;
        if (state.vault->revealDraftEmail(fields, &result, CollectPassword) && result.valid) {
            state.draftEmailVisible = true;
            if (SetDlgItemTextW(dialog, IDC_DRAFT_EMAIL_VIEW, result.text.get()) &&
                state.draftEmailVisible) {
                EnableWindow(GetDlgItem(dialog, IDC_DRAFT_EMAIL_VIEW), TRUE);
                SetDlgItemTextW(dialog, IDC_DRAFT_EMAIL_REVEAL, L"Hide email");
                return;
            }
        }
        RefreshDraftEntryFields(dialog, state);
        UpdateDraftControls(dialog, state);
        if (state.selected) SetDlgItemTextW(dialog, IDC_STATUS, L"Could not show the selected email.");
        return;
    }

    DraftUtf8 email;
    bool updated = false;
    if (command == IDC_DRAFT_EMAIL_SET) {
        updated = ReadDraftField(dialog, IDC_DRAFT_EMAIL_INPUT, email) && email.length > 0 &&
            state.vault->editDraftEntryFields(fields, std::nullopt, DraftEmailEdit::Set,
                std::string_view(email.text.data(), email.length));
    } else if (command == IDC_DRAFT_EMAIL_REMOVE) {
        updated = fields.state.email_state != 0 &&
            state.vault->editDraftEntryFields(fields, std::nullopt, DraftEmailEdit::Remove);
    } else if (command == IDC_DRAFT_FAVORITE) {
        updated = state.vault->editDraftEntryFields(fields, fields.state.favorite == 0, DraftEmailEdit::Keep);
    }
    if (updated) DraftChanged(state);
    RefreshDraftEntryFields(dialog, state);
    UpdateDraftControls(dialog, state);
    if (state.selected) SetDlgItemTextW(dialog, IDC_STATUS, updated
        ? L"Entry updated. Save the test vault."
        : L"Entry unchanged. Check the email or select the entry again.");
}

static void ApplyDraftFields(HWND dialog, DialogState& state)
{
    if (!state.selected || state.customFields || state.attachments || state.recovery || state.icons || !state.draftFieldsReady || !state.vault->draftSession() || state.pending) return;
    DraftUtf8 username, url, notes, password;
    const bool replace = IsDlgButtonChecked(dialog, IDC_DRAFT_REPLACE_PASSWORD) == BST_CHECKED;
    const auto view = [](const DraftUtf8& value) {
        return std::string_view(value.text.data(), value.length);
    };
    const bool updated = ReadDraftField(dialog, IDC_USERNAME, username) &&
        ReadDraftField(dialog, IDC_URL, url) && ReadDraftField(dialog, IDC_DRAFT_NOTES, notes) &&
        (!replace || ReadDraftField(dialog, IDC_DRAFT_PASSWORD, password)) &&
        state.vault->editDraftFields(*state.selected, view(username), view(url), view(notes),
            replace ? std::optional{view(password)} : std::nullopt);
    if (updated) {
        DraftChanged(state);
        ResetDraftPassword(dialog);
        RefreshDraftEntryFields(dialog, state);
        UpdateDraftControls(dialog, state);
    }
    SetDlgItemTextW(dialog, IDC_STATUS, updated
        ? L"Entry fields applied. Save the test vault."
        : L"Fields were not applied. Check text and the 4096-byte limit.");
}

static void GenerateDraftPassword(HWND dialog, DialogState& state)
{
    if (!state.selected || !state.draftFieldsReady || state.pending ||
        IsDlgButtonChecked(dialog, IDC_DRAFT_REPLACE_PASSWORD) != BST_CHECKED) return;
    FieldBuffer<wchar_t, 129> generated;
    if (state.vault->generateDraftPassword(&generated, [](void* context, const uint8_t* bytes, size_t size) noexcept {
            auto& output = *static_cast<decltype(generated)*>(context);
            if (size >= output.text.size()) return;
            for (size_t index = 0; index < size; ++index) output.text[index] = bytes[index];
            output.length = static_cast<int>(size);
        }) && generated.length) {
        if (SetDlgItemTextW(dialog, IDC_DRAFT_PASSWORD, generated.text.data())) {
            SendDlgItemMessageW(dialog, IDC_DRAFT_PASSWORD, EM_EMPTYUNDOBUFFER, 0, 0);
            SetDlgItemTextW(dialog, IDC_STATUS, L"Generated password ready to apply.");
            return;
        }
    }
    SetDlgItemTextW(dialog, IDC_STATUS, L"Could not generate a password.");
}

static void EditDraftTotp(HWND dialog, DialogState& state, bool remove)
{
    if (!state.selected || state.customFields || state.attachments || state.recovery || state.icons || !state.vault->draftSession() || state.pending) return;
    ClearCode(dialog, state);
    DraftUtf8 uri;
    const bool updated = remove
        ? state.vault->editDraftTotp(*state.selected, std::nullopt)
        : ReadDraftField(dialog, IDC_DRAFT_TOTP_URI, uri) && uri.length > 0 &&
          state.vault->editDraftTotp(*state.selected, std::string_view(uri.text.data(), uri.length));
    ClearDraftInput(dialog, IDC_DRAFT_TOTP_URI);
    if (updated) {
        DraftChanged(state);
        RefreshDraftEntryFields(dialog, state);
        UpdateDraftControls(dialog, state);
    }
    SetDlgItemTextW(dialog, IDC_STATUS, updated
        ? (remove ? L"Two-factor setup removed. Save the test vault."
                  : L"Two-factor setup applied. Save the test vault.")
        : L"Two-factor setup unchanged. Check the setup link.");
}

static void EditDraft(HWND dialog, DialogState& state, int command)
{
    if (!state.vault->draftSession() || state.pending) return;
    bool changed = false;
    if (command == IDC_DRAFT_DELETE) {
        if (!state.selected || !state.recycleConfirmation ||
            *state.selected != state.recycleConfirmation->entry) return;
        const auto target = *state.recycleConfirmation;
        state.recycleConfirmation.reset();
        CheckDlgButton(dialog, IDC_DRAFT_DELETE_CONFIRM, BST_UNCHECKED);
        changed = state.vault->recycleDraftEntry(target);
    } else {
        try {
            std::string title;
            if (ReadQuery(GetDlgItem(dialog, IDC_DRAFT_TITLE), title)) {
                if (command == IDC_DRAFT_ADD) {
                    changed = state.vault->addDraftEntry(title);
                } else if (state.selected) {
                    changed = state.vault->renameDraftEntry(*state.selected, title);
                }
            }
        } catch (...) {
            // The UI reports a generic failure.
        }
    }
    if (changed) {
        DraftChanged(state);
        SetDlgItemTextW(dialog, IDC_DRAFT_TITLE, L"");
        SendDlgItemMessageW(dialog, IDC_DRAFT_TITLE, EM_EMPTYUNDOBUFFER, 0, 0);
        RefreshEntries(dialog, state);
    }
    SetDlgItemTextW(dialog, IDC_STATUS, changed
#ifdef COMMONSAFE_PERSISTENT_DRAFT
        ? L"Test entries changed. Save before locking."
#else
        ? L"Test entries changed. Save in memory before locking."
#endif
        : L"Could not change the selected test entry.");
}
#endif

#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
static void StyleWorkspace(HWND dialog, DialogState& state)
{
    LOGFONTW font{};
    const auto base = reinterpret_cast<HFONT>(SendMessageW(dialog, WM_GETFONT, 0, 0));
    if (!GetObjectW(base, sizeof(font), &font)) return;
    font.lfWeight = FW_SEMIBOLD;
    font.lfHeight = MulDiv(font.lfHeight, 11, 9);
    state.headingFont.reset(CreateFontIndirectW(&font));
    if (!state.headingFont) return;
    const auto headingFontParam = reinterpret_cast<WPARAM>(state.headingFont.get());
    for (int id : {IDC_WORKSPACE_TITLE, IDC_GROUPS_HEADING, IDC_ENTRIES_HEADING, IDC_DETAILS_HEADING}) {
        SendDlgItemMessageW(dialog, id, WM_SETFONT, headingFontParam, TRUE);
    }
    // Use single-height rows so the native tree centers each title and paints
    // selection and focus with the current system colors.
    const HWND tree = GetDlgItem(dialog, IDC_ENTRIES);
    SendMessageW(tree, WM_SETFONT, headingFontParam, FALSE);
    RECT row{0, 0, 0, 26};
    if (MapDialogRect(dialog, &row)) {
        TreeView_SetItemHeight(tree, row.bottom);
        SendDlgItemMessageW(dialog, IDC_GROUP_NAV, LB_SETITEMHEIGHT, 0, TreeView_GetItemHeight(tree));
    }
}
#endif

static INT_PTR CALLBACK DialogProc(HWND dialog, UINT message, WPARAM wParam, LPARAM lParam)
{
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    if (message == WM_GETMINMAXINFO && desktop_layout::minimumWindow(dialog, reinterpret_cast<MINMAXINFO*>(lParam))) return TRUE;
#endif
    if (message == WM_INITDIALOG) {
        SetWindowLongPtrW(dialog, DWLP_USER, lParam);
        auto& state = *reinterpret_cast<DialogState*>(lParam);
        SetWindowDisplayAffinity(dialog, WDA_EXCLUDEFROMCAPTURE);
        state.protectionReady = WTSRegisterSessionNotification(dialog, NOTIFY_FOR_THIS_SESSION) != FALSE;
        if (!SetWindowSubclass(GetDlgItem(dialog, IDC_ENTRY_PASSWORD), ProtectPasswordControl, 2, 0)) {
            state.protectionReady = false;
        }
        if (!SetTimer(dialog, protectionTimer, 200, nullptr)) state.protectionReady = false;
        for (HWND control = GetWindow(dialog, GW_CHILD); control; control = GetWindow(control, GW_HWNDNEXT)) {
            if (!SetWindowSubclass(control, ObserveInput, 1, reinterpret_cast<DWORD_PTR>(&state))) {
                state.protectionReady = false;
            }
        }
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
        for (int id : {IDC_DRAFT_PASSWORD, IDC_DRAFT_NOTES, IDC_DRAFT_TOTP_URI,
                       IDC_DRAFT_EMAIL_VIEW, IDC_DRAFT_EMAIL_INPUT, IDC_CUSTOM_VIEW, IDC_CUSTOM_INPUT}) {
            if (!SetWindowSubclass(GetDlgItem(dialog, id), ProtectPasswordControl, 2, 0)) {
                state.protectionReady = false;
            }
        }
        for (int id : {IDC_USERNAME, IDC_URL, IDC_DRAFT_PASSWORD}) {
            SendDlgItemMessageW(dialog, id, EM_SETLIMITTEXT, fieldByteLimit, 0);
        }
        SendDlgItemMessageW(dialog, IDC_DRAFT_NOTES, EM_SETLIMITTEXT, fieldByteLimit * 2, 0);
        SendDlgItemMessageW(dialog, IDC_DRAFT_TOTP_URI, EM_SETLIMITTEXT, fieldByteLimit, 0);
        SendDlgItemMessageW(dialog, IDC_DRAFT_EMAIL_INPUT, EM_SETLIMITTEXT, fieldByteLimit, 0);
        SendDlgItemMessageW(dialog, IDC_CUSTOM_NAME, EM_SETLIMITTEXT, 512, 0);
        SendDlgItemMessageW(dialog, IDC_CUSTOM_INPUT, EM_SETLIMITTEXT, 8192, 0);
        SendDlgItemMessageW(dialog, IDC_ORG_DIRECT, EM_SETLIMITTEXT, 4160, 0);
        SendDlgItemMessageW(dialog, IDC_ORG_EXPIRY, EM_SETLIMITTEXT, 19, 0);
        SendDlgItemMessageW(dialog, IDC_ORG_NAME, EM_SETLIMITTEXT, 256, 0);
        SendDlgItemMessageW(dialog, IDC_DRAFT_NAME, EM_SETLIMITTEXT, 64, 0);
        SendDlgItemMessageW(dialog, IDC_DRAFT_TITLE, EM_SETLIMITTEXT, 256, 0);
        UpdateDraftControls(dialog, state);
#else
        StyleWorkspace(dialog, state);
        state.appearanceThread.refresh(dialog,state.appearance);
        if (!desktop_layout::installEntryReadKeys(GetDlgItem(dialog,IDC_ENTRIES)))
            SetDlgItemTextW(dialog,IDC_STATUS,L"Entry keyboard navigation unavailable.");
        if (!LayoutOrdinaryPane(dialog,state)) state.protectionReady=false;
        for (int id : {IDC_COPY_VALUE,IDC_COPY_MASTER,IDC_ADD_USERNAME,IDC_ADD_URL,IDC_ADD_PASSWORD}) {
            if (!SetWindowSubclass(GetDlgItem(dialog,id),ProtectPasswordControl,2,0)) state.protectionReady=false;
            SendDlgItemMessageW(dialog,id,EM_SETLIMITTEXT,1024,0);
        }
        SendDlgItemMessageW(dialog,IDC_COPY_FOLDER,EM_SETLIMITTEXT,1024,0);
        SendDlgItemMessageW(dialog,IDC_COPY_NAME,EM_SETLIMITTEXT,64,0);
        for (const auto* label : {L"Title",L"Username",L"URL",L"Password"}) {
            LPARAM data=0;
            static_assert(sizeof(data)==sizeof(label));
            std::memcpy(&data,&label,sizeof(data));
            SendDlgItemMessageW(dialog,IDC_COPY_FIELD,CB_ADDSTRING,0,data);
        }
#endif
        if (!state.protectionReady) {
            EnableWindow(GetDlgItem(dialog, IDC_OPEN), FALSE);
            SetDlgItemTextW(dialog, IDC_STATUS, L"Windows vault lock protection could not start.");
        }
        return TRUE;
    }
    auto* state = reinterpret_cast<DialogState*>(GetWindowLongPtrW(dialog, DWLP_USER));
    if (!state) return FALSE;
    bool deactivated = message == WM_ACTIVATE && LOWORD(wParam) == WA_INACTIVE;
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
    if (deactivated && state->attachmentPicker && OwnAttachmentPicker(dialog, reinterpret_cast<HWND>(lParam))) {
        deactivated = false;
    }
    if (message == WM_ACTIVATEAPP && !wParam && state->attachmentPicker) deactivated = true;
#endif
    if ((deactivated && (state->vault->unlocked() || state->pending)) ||
        (message == WM_SIZE && wParam == SIZE_MINIMIZED) ||
        (message == WM_WTSSESSION_CHANGE &&
         (wParam == WTS_SESSION_LOCK || wParam == WTS_CONSOLE_DISCONNECT ||
          wParam == WTS_REMOTE_DISCONNECT || wParam == WTS_SESSION_LOGOFF)) ||
        (message == WM_POWERBROADCAST && wParam == PBT_APMSUSPEND)) {
        LockVault(dialog, *state);
    }
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
    if (desktop_appearance::changed(message)) state->appearanceThread.refresh(dialog,state->appearance);
    if (const auto brush = desktop_appearance::paint(state->appearance,message,wParam,lParam)) return brush;
    if (message == WM_SIZE && (wParam == SIZE_RESTORED || wParam == SIZE_MAXIMIZED)) {
        if (!LayoutOrdinaryPane(dialog,*state)) { LockVault(dialog,*state); return TRUE; }
        if (state->copyEditing && !PlaceCopyControls(dialog,state->addingEntry)) LockVault(dialog,*state);
        return TRUE;
    }
#endif
    if (message == WM_DESTROY) {
        KillTimer(dialog, protectionTimer);
        WTSUnRegisterSessionNotification(dialog);
    }
    if (message == WM_TIMER && wParam == protectionTimer) {
        if (state->vault->unlocked() && GetTickCount64() >= state->idleDeadline) {
            LockVault(dialog, *state);
        }
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
        if (state->attachmentPicker && state->vault->unlocked() &&
            !OwnAttachmentPicker(dialog, GetForegroundWindow())) {
            LockVault(dialog, *state);
        }
#endif
        if (state->pending && state->pending->finished.load(std::memory_order_acquire)) {
            auto work = std::move(state->pending);
            EnableWindow(GetDlgItem(dialog, IDC_OPEN), state->protectionReady);
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
            if (work->copyEditRequested) {
                const auto visible=!work->cancelled.load() && GetActiveWindow()==dialog;
                LockVault(dialog,*state);
                const wchar_t* result=L"Could not save copy. Original unchanged.";
                if (work->creationResult==creation::Result::created) {
                    result=visible && work->named && registration::finish(*work->named,true) ?
                        L"Encrypted copy saved. Reopen its name to verify." :
                        L"Encrypted copy saved. Add its existing file when ready.";
                } else if (work->creationResult==creation::Result::collision) {
                    result=L"A copy with that name exists. No files changed.";
                } else if (work->creationResult==creation::Result::uncertain) {
                    result=L"Copy could not be confirmed. Check the chosen folder.";
                } else if (work->creationResult==creation::Result::cancelled) {
                    result=L"Copy cancelled. Original unchanged.";
                }
                SetDlgItemTextW(dialog,IDC_STATUS,result);
                return TRUE;
            }
            if (work->creationRequested) {
                FinishOrdinaryCreation(dialog,*state,*work);
                return TRUE;
            }
#endif
            if (work->cancelled.load() || GetActiveWindow() != dialog) {
                LockVault(dialog, *state);
                return TRUE;
            }
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
            if (work->draftAction == DraftAction::Attachment && work->attachment) {
                try {
                    FinishDraftAttachment(dialog, *state, *work->attachment);
                } catch (...) {
                    ClearDraftAttachments(dialog, *state);
                    UpdateDraftControls(dialog, *state);
                    SetDlgItemTextW(dialog, IDC_STATUS, L"Could not refresh the attachment editor.");
                }
                work->attachment.reset();
                return TRUE;
            }
            if (work->draftAction == DraftAction::Save) {
#ifdef COMMONSAFE_PERSISTENT_DRAFT
                FinishPersistentDraftSave(dialog, *state, *work);
#else
                bool saved = false;
                try {
                    saved = state->vault->draftSession() && work->draftLabel == state->draftLabel &&
                        state->drafts.save(work->draftLabel, work->saved);
                } catch (...) {
                    // The preceding snapshot is still available.
                }
                if (saved) ShowSavedDrafts(dialog, *state);
                UpdateDraftControls(dialog, *state);
                SetDlgItemTextW(dialog, IDC_STATUS, saved
                    ? L"Encrypted test snapshot saved in memory."
                    : L"Test save failed. Any prior snapshot was kept.");
#endif
                return TRUE;
            }
            if (work->opened && work->draftAction != DraftAction::None) {
                state->draftLabel = std::move(work->draftLabel);
#ifdef COMMONSAFE_PERSISTENT_DRAFT
                state->draftStore = std::move(work->store);
                state->draftCommit = std::move(work->committed);
#else
                SetDlgItemTextW(dialog, IDC_DRAFT_NAME, L"");
#endif
            }
            UpdateDraftControls(dialog, *state);
#endif
            if (!work->opened) {
#ifdef COMMONSAFE_PERSISTENT_DRAFT
                if (work->draftAction == DraftAction::Create) {
                    SetDlgItemTextW(dialog, IDC_STATUS, L"Could not create test vault. Check for a saved name or unavailable storage.");
                    return TRUE;
                }
#endif
                SetDlgItemTextW(dialog, IDC_STATUS, L"Unlock failed. Check the vault file and master password.");
                return TRUE;
            }
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
            if (work->named && !registration::finish(*work->named,work->opened->readOnlyRegistration())) {
                work->opened->lock();
                SetDlgItemTextW(dialog, IDC_STATUS, L"Could not open this saved name read-only. Choose the file again.");
                return TRUE;
            }
#endif
            state->vault = std::move(work->opened);
            state->idleDeadline = GetTickCount64() + idleMilliseconds;
            SetDlgItemTextW(dialog, IDC_OPEN, L"&Lock vault");
            EnableWindow(GetDlgItem(dialog, IDC_SEARCH), TRUE);
            EnableWindow(GetDlgItem(dialog, IDC_ENTRIES), TRUE);
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
            desktop_appearance::updateEntries(dialog,state->appearance);
#endif
            RefreshEntries(dialog, *state);
#ifdef COMMONSAFE_PERSISTENT_DRAFT
            if (work->draftAction == DraftAction::Create) DraftChanged(*state);
            if (work->draftAction == DraftAction::Reopen) {
                SetDlgItemTextW(dialog, IDC_STATUS, L"Test vault reopened for editing.");
            }
#endif
            SetFocus(GetDlgItem(dialog, IDC_SEARCH));
        }
        return TRUE;
    }
    if (message == WM_TIMECHANGE) ClearCode(dialog, *state);
    if (message == WM_TIMER && wParam == codeTimer) {
        const auto now = std::time(nullptr);
        if (state->expires && (now < 0 || static_cast<uint64_t>(now) < state->sampledAt ||
                               static_cast<uint64_t>(now) >= state->expires)) {
            ClearCode(dialog, *state);
        }
        return TRUE;
    }
    if (message == WM_NOTIFY && wParam == IDC_ENTRIES) {
        auto* event = reinterpret_cast<const NMTREEVIEWW*>(lParam);
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
        if ((event->hdr.code == TVN_DELETEITEMW || event->hdr.code == TVN_DELETEITEMA) &&
            !event->itemOld.lParam) {
            ClearGroupNavigator(dialog);
            return TRUE;
        }
#endif
        if (event->hdr.code == TVN_SELCHANGEDW) {
            if (state->vault->unlocked() && GetTickCount64() >= state->idleDeadline) {
                LockVault(dialog, *state);
                return TRUE;
            }
            ShowEntry(dialog, *state, event->itemNew.lParam);
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
            if (state->selected && event->itemNew.lParam>0)
                NavigateOrdinaryPane(dialog,*state,desktop_layout::ordinary::Pane::detail);
#endif
            return TRUE;
        }
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
        // Enter on the selected row is the keyboard equivalent of opening its details.
        if (event->hdr.code==NM_RETURN && state->selected &&
            state->ordinaryMode==desktop_layout::ordinary::Mode::single) {
            NavigateOrdinaryPane(dialog,*state,desktop_layout::ordinary::Pane::detail);
            return TRUE;
        }
        // A second click on the already-selected row reads it again; it never edits.
        if (event->hdr.code==NM_CLICK && state->selected &&
            state->ordinaryMode==desktop_layout::ordinary::Mode::single &&
            state->ordinaryPane==desktop_layout::ordinary::Pane::entries) {
            const HWND tree=GetDlgItem(dialog,IDC_ENTRIES);
            const auto point=GetMessagePos();
            TVHITTESTINFO hit{{GET_X_LPARAM(point),GET_Y_LPARAM(point)},0,nullptr};
            if (ScreenToClient(tree,&hit.pt)) {
                const auto item=TreeView_HitTest(tree,&hit);
                if (item && item==TreeView_GetSelection(tree) && (hit.flags&TVHT_ONITEM))
                    NavigateOrdinaryPane(dialog,*state,desktop_layout::ordinary::Pane::detail);
            }
        }
#endif
    }
    if (message == WM_COMMAND) {
        if (state->vault->unlocked() && GetTickCount64() >= state->idleDeadline) {
            LockVault(dialog, *state);
            return TRUE;
        }
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
        // A rejected native paste/keystroke must not leave a savable truncated prefix.
        if (state->copyEditing && HIWORD(wParam)==EN_MAXTEXT &&
            (LOWORD(wParam)==IDC_COPY_VALUE || LOWORD(wParam)==IDC_COPY_MASTER ||
             LOWORD(wParam)==IDC_COPY_FOLDER || LOWORD(wParam)==IDC_COPY_NAME ||
             LOWORD(wParam)==IDC_ADD_USERNAME || LOWORD(wParam)==IDC_ADD_URL || LOWORD(wParam)==IDC_ADD_PASSWORD)) {
            EndCopyEdit(dialog,*state);
            SetDlgItemTextW(dialog,IDC_STATUS,L"Copy input exceeds the supported limit. No copy saved.");
            return TRUE;
        }
#endif
        switch (LOWORD(wParam)) {
#ifndef COMMONSAFE_EXPERIMENTAL_DRAFT
        case IDC_COPY_EDIT:
            if (HIWORD(wParam)==BN_CLICKED) BeginCopyEdit(dialog,*state);
            return TRUE;
        case IDC_ADD_ENTRY:
            if (HIWORD(wParam)==BN_CLICKED) BeginCopyEdit(dialog,*state,true);
            return TRUE;
        case IDC_COPY_FIELD:
            if (HIWORD(wParam)==CBN_SELCHANGE && state->copyEditing && !state->addingEntry) {
                ClearCopyField(dialog,IDC_COPY_VALUE);
                const auto choice=SendDlgItemMessageW(dialog,IDC_COPY_FIELD,CB_GETCURSEL,0,0);
                SendDlgItemMessageW(dialog,IDC_COPY_VALUE,EM_SETPASSWORDCHAR,choice==3 ? L'*' : 0,0);
                InvalidateRect(GetDlgItem(dialog,IDC_COPY_VALUE),nullptr,TRUE);
            }
            return TRUE;
        case IDC_COPY_CANCEL:
            if (HIWORD(wParam)==BN_CLICKED && state->copyEditing) {
                const bool adding=state->addingEntry;
                EndCopyEdit(dialog,*state);
                SetDlgItemTextW(dialog,IDC_STATUS,adding ? L"Add cancelled. Original unchanged." :
                    L"Edit cancelled. Original unchanged.");
                SetFocus(GetDlgItem(dialog,adding ? IDC_ADD_ENTRY : IDC_COPY_EDIT));
            }
            return TRUE;
        case IDC_COPY_SAVE:
            if (HIWORD(wParam)==BN_CLICKED) SaveCopyEdit(dialog,*state);
            return TRUE;
        case IDC_PANE_NAV:
            if (HIWORD(wParam)==BN_CLICKED) {
                using enum desktop_layout::ordinary::Pane;
                NavigateOrdinaryPane(dialog,*state,state->ordinaryPane==entries ? groups : entries);
            }
            return TRUE;
        case IDC_GO_TO_GROUP:
            if (HIWORD(wParam) == BN_CLICKED && IsWindowEnabled(GetDlgItem(dialog, IDC_GROUP_NAV))) {
                if (state->ordinaryMode==desktop_layout::ordinary::Mode::single) {
                    NavigateToGroup(dialog);
                    NavigateOrdinaryPane(dialog,*state,desktop_layout::ordinary::Pane::entries);
                } else {
                    SendMessageW(dialog, WM_NEXTDLGCTL,
                        reinterpret_cast<WPARAM>(GetDlgItem(dialog, IDC_GROUP_NAV)), TRUE);
                }
            }
            return TRUE;
        case IDC_GROUP_NAV:
            if (HIWORD(wParam) == LBN_SELCHANGE) NavigateToGroup(dialog);
            if (HIWORD(wParam) == LBN_DBLCLK && state->ordinaryMode==desktop_layout::ordinary::Mode::single)
                NavigateOrdinaryPane(dialog,*state,desktop_layout::ordinary::Pane::entries);
            return TRUE;
#endif
        case IDC_SEARCH:
            if (HIWORD(wParam) == EN_CHANGE && state->vault->unlocked()) RefreshEntries(dialog, *state);
            return TRUE;
        case IDC_REVEAL:
            if (HIWORD(wParam) == BN_CLICKED) TogglePassword(dialog, *state);
            return TRUE;
        case IDC_SHOW_CODE:
            if (HIWORD(wParam) == BN_CLICKED && !state->pending) ShowCode(dialog, *state);
            return TRUE;
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
        case IDC_DRAFT_CREATE:
        case IDC_DRAFT_RESUME:
            if (HIWORD(wParam) == BN_CLICKED) {
                OpenDraft(dialog, *state, LOWORD(wParam) == IDC_DRAFT_CREATE
                    ? DraftAction::Create : DraftAction::Reopen);
            }
            return TRUE;
        case IDC_DRAFT_ADD:
        case IDC_DRAFT_RENAME:
        case IDC_DRAFT_DELETE:
            if (HIWORD(wParam) == BN_CLICKED) EditDraft(dialog, *state, LOWORD(wParam));
            return TRUE;
        case IDC_DRAFT_DELETE_CONFIRM:
            if (HIWORD(wParam) == BN_CLICKED) {
                state->recycleConfirmation = IsDlgButtonChecked(dialog, IDC_DRAFT_DELETE_CONFIRM) == BST_CHECKED
                    ? state->draftEntryFields : std::nullopt;
            }
            return TRUE;
        case IDC_DRAFT_REPLACE_PASSWORD:
            if (HIWORD(wParam) == BN_CLICKED) {
                if (IsDlgButtonChecked(dialog, IDC_DRAFT_REPLACE_PASSWORD) != BST_CHECKED) {
                    ClearDraftInput(dialog, IDC_DRAFT_PASSWORD);
                }
                UpdateDraftControls(dialog, *state);
            }
            return TRUE;
        case IDC_DRAFT_APPLY:
            if (HIWORD(wParam) == BN_CLICKED) ApplyDraftFields(dialog, *state);
            return TRUE;
        case IDC_DRAFT_GENERATE:
            if (HIWORD(wParam) == BN_CLICKED) GenerateDraftPassword(dialog, *state);
            return TRUE;
        case IDC_DRAFT_TOTP_SET:
        case IDC_DRAFT_TOTP_REMOVE:
            if (HIWORD(wParam) == BN_CLICKED) {
                EditDraftTotp(dialog, *state, LOWORD(wParam) == IDC_DRAFT_TOTP_REMOVE);
            }
            return TRUE;
        case IDC_ICON_LIST:
            if (HIWORD(wParam) == CBN_SELCHANGE) UpdateDraftControls(dialog, *state);
            return TRUE;
        case IDC_ICON_OPEN:
        case IDC_ICON_APPLY:
            if (HIWORD(wParam) == BN_CLICKED) DraftIconCommand(dialog, *state, LOWORD(wParam));
            return TRUE;
        case IDC_REC_HISTORY:
        case IDC_REC_BIN:
            if (HIWORD(wParam) == CBN_SELCHANGE) DraftRecoveryCommand(dialog, *state, LOWORD(wParam));
            return TRUE;
        case IDC_REC_OPEN:
        case IDC_REC_CONFIRM:
        case IDC_REC_RESTORE:
        case IDC_REC_REMOVE:
        case IDC_REC_RECOVER:
            if (HIWORD(wParam) == BN_CLICKED) DraftRecoveryCommand(dialog, *state, LOWORD(wParam));
            return TRUE;
        case IDC_ATTACH_LIST:
            if (HIWORD(wParam) == CBN_SELCHANGE) {
                ++state->attachmentEpoch;
                UpdateDraftControls(dialog, *state);
            }
            return TRUE;
        case IDC_ATTACH_OPEN:
        case IDC_ATTACH_ADD:
        case IDC_ATTACH_REPLACE:
        case IDC_ATTACH_REMOVE:
            if (HIWORD(wParam) == BN_CLICKED) DraftAttachmentCommand(dialog, *state, LOWORD(wParam));
            return TRUE;
        case IDC_CUSTOM_LIST:
            if (HIWORD(wParam) == CBN_SELCHANGE) SelectDraftCustom(dialog, *state);
            return TRUE;
        case IDC_CUSTOM_OPEN:
        case IDC_CUSTOM_SHOW:
        case IDC_CUSTOM_ADD:
        case IDC_CUSTOM_SET:
        case IDC_CUSTOM_RENAME:
        case IDC_CUSTOM_REMOVE:
            if (HIWORD(wParam) == BN_CLICKED) DraftCustomCommand(dialog, *state, LOWORD(wParam));
            return TRUE;
        case IDC_ORG_OPEN:
        case IDC_ORG_TAGS:
        case IDC_ORG_SET:
        case IDC_ORG_NEVER:
        case IDC_ORG_MOVE:
        case IDC_ORG_CREATE:
        case IDC_ORG_RENAME:
            if (HIWORD(wParam) == BN_CLICKED) OrganizationCommand(dialog, *state, LOWORD(wParam));
            return TRUE;
        case IDC_DRAFT_EMAIL_REVEAL:
        case IDC_DRAFT_EMAIL_SET:
        case IDC_DRAFT_EMAIL_REMOVE:
        case IDC_DRAFT_FAVORITE:
            if (HIWORD(wParam) == BN_CLICKED) DraftMetadataCommand(dialog, *state, LOWORD(wParam));
            return TRUE;
        case IDC_DRAFT_SAVE:
            if (HIWORD(wParam) == BN_CLICKED) SaveDraft(dialog, *state);
            return TRUE;
#endif
        case IDC_OPEN:
            if (state->vault->unlocked()) {
                LockVault(dialog, *state);
                SendMessageW(dialog, WM_NEXTDLGCTL,
                             reinterpret_cast<WPARAM>(GetDlgItem(dialog, IDC_OPEN)), TRUE);
            } else if (state->protectionReady && !state->pending) {
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
                OpenVault(dialog, *state);
#else
                const auto intent = registration::choose(dialog);
                if (intent && state->protectionReady && !state->pending &&
                    !state->vault->unlocked() && GetActiveWindow() == dialog) {
                    OpenVault(dialog,*state,*intent);
                }
#endif
            }
            return TRUE;
#ifdef COMMONSAFE_PERSISTENT_DRAFT
        case IDC_DRAFT_KEEP_OPEN:
            if (HIWORD(wParam) == BN_CLICKED && state->draftClose.confirming()) {
                state->draftClose.keepOpen();
                ShowDraftCloseChoice(dialog, *state);
            }
            return TRUE;
        case IDC_DRAFT_DISCARD_CLOSE:
            if (HIWORD(wParam) == BN_CLICKED && state->draftClose.canDiscard(DraftSavePending(*state))) {
                LockVault(dialog, *state);
                EndDialog(dialog, 0);
            }
            return TRUE;
#endif
        case IDCANCEL:
#ifdef COMMONSAFE_PERSISTENT_DRAFT
            if (state->draftClose.confirming()) {
                state->draftClose.keepOpen();
                ShowDraftCloseChoice(dialog, *state);
                return TRUE;
            }
#endif
            RequestWindowClose(dialog, *state);
            return TRUE;
        }
    }
    if (message == WM_CLOSE) {
        RequestWindowClose(dialog, *state);
        return TRUE;
    }
    return FALSE;
}

int WINAPI wWinMain(_In_ HINSTANCE instance, _In_opt_ HINSTANCE, _In_ PWSTR, _In_ int)
{
    INITCOMMONCONTROLSEX controls{sizeof(INITCOMMONCONTROLSEX), ICC_TREEVIEW_CLASSES};
    if (!InitCommonControlsEx(&controls)) return 1;
    DialogState state;
    return DialogBoxParamW(instance, MAKEINTRESOURCEW(IDD_MAIN), nullptr, DialogProc,
                           reinterpret_cast<LPARAM>(&state)) == -1;
}
