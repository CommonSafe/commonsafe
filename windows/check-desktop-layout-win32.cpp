#include "desktop-layout-win32.h"
#include "desktop-appearance-win32.h"
#include <windowsx.h>
#include <CommCtrl.h>
#include <string>
#include <iostream>
namespace {
constexpr int layoutStudyId=3100;
constexpr int largeStudyId=3101;
INT_PTR CALLBACK studyProc(HWND,UINT,WPARAM,LPARAM) { return FALSE; }
bool clientSized(HWND dialog, RECT expected) {
    if (!AdjustWindowRectEx(&expected,static_cast<DWORD>(GetWindowLongPtrW(dialog,GWL_STYLE)),FALSE,
            static_cast<DWORD>(GetWindowLongPtrW(dialog,GWL_EXSTYLE)))) return false;
    if (!SetWindowPos(dialog,nullptr,0,0,expected.right-expected.left,expected.bottom-expected.top,
        SWP_NOZORDER|SWP_NOACTIVATE)) return false;
    return desktop_layout::resize(dialog);
}
bool sized(HWND dialog, int width, int height) {
    RECT expected{0,0,width,height};
    return MapDialogRect(dialog,&expected) && clientSized(dialog,expected);
}
bool captionFits(HWND dialog, int id, const wchar_t* sample = nullptr) {
    const auto label = GetDlgItem(dialog,id);
    std::array<wchar_t,64> caption{};
    RECT bounds{};
    if (!label || !GetClientRect(label,&bounds) ||
        GetWindowTextLengthW(label) >= static_cast<int>(caption.size()) ||
        !GetWindowTextW(label,caption.data(),static_cast<int>(caption.size()))) return false;
    if (id == IDC_SEARCH) {
        RECT format{};
        Edit_GetRect(label,&format);
        bounds.right = format.right-format.left;
        bounds.bottom = format.bottom-format.top;
    }
    const auto dc = GetDC(label);
    if (!dc) return false;
    const auto previous = SelectObject(dc,GetWindowFont(label));
    RECT text{};
    const auto height = DrawTextW(dc,sample ? sample : caption.data(),-1,&text,DT_CALCRECT | DT_SINGLELINE);
    if (previous) SelectObject(dc,previous);
    ReleaseDC(label,dc);
    std::cout << "Control " << id << " caption " << text.right << "x" << height
              << " in " << bounds.right << "x" << bounds.bottom << " px\n";
    return previous && height > 0 && height <= bounds.bottom && text.right <= bounds.right;
}
bool captionsFit(HWND dialog) {
    for (const int id : {IDC_SEARCH_LABEL, IDC_WORKSPACE_TITLE, IDC_GROUPS_HEADING,
                         IDC_ENTRIES_HEADING, IDC_DETAILS_HEADING, IDC_COPY_EDIT, IDC_ADD_ENTRY}) {
        if (!captionFits(dialog,id)) return false;
    }
    return true;
}
using ClientRects = std::array<RECT,desktop_layout::controlIds.size()>;
bool noOverlap(const ClientRects& measured) {
    for (std::size_t i = 0; i < measured.size(); ++i) {
        for (std::size_t j = 0; j < i; ++j) {
            RECT overlap{};
            if (IntersectRect(&overlap,&measured.at(i),&measured.at(j))) {
                std::cerr << "Overlapping controls " << desktop_layout::controlIds.at(i)
                          << " and " << desktop_layout::controlIds.at(j) << '\n';
                return false;
            }
        }
    }
    return true;
}
bool actual(HWND dialog) {
    RECT client{};
    RECT units{0,0,4,8};
    if (!GetClientRect(dialog,&client) || !MapDialogRect(dialog,&units) || !units.right || !units.bottom) return false;
    const auto expected=desktop_layout::placements(MulDiv(client.right,4,units.right),MulDiv(client.bottom,8,units.bottom));
    ClientRects measured{};
    for (std::size_t i = 0; i < expected.size(); ++i) {
        const auto& p = expected.at(i);
        const auto id=desktop_layout::controlIds.at(i);
        auto child=GetDlgItem(dialog,id);
        RECT want{p.x,p.y,p.x+p.w,p.y+p.h};
        RECT got{};
        if (!child || !MapDialogRect(dialog,&want) || !GetWindowRect(child,&got)) return false;
        std::array<POINT,2> corners{{{got.left,got.top},{got.right,got.bottom}}};
        MapWindowPoints(nullptr,dialog,corners.data(),static_cast<UINT>(corners.size()));
        got = {corners[0].x,corners[0].y,corners[1].x,corners[1].y};
        if (id == IDC_WORKSPACE_HEADER_SEPARATOR || id == IDC_WORKSPACE_FOOTER_SEPARATOR)
            want.right = client.right;
        if (got.left < 0 || got.top < 0 || got.right > client.right || got.bottom > client.bottom) {
            std::cerr << "Out of bounds " << id << " " << got.right << "," << got.bottom << " in " << client.right << "," << client.bottom << std::endl;
            return false;
        }
        measured.at(i) = got;
        if (!EqualRect(&want,&got)) { std::cerr << "Unexpected rectangle for control " << id << '\n'; return false; }
        if (!(GetWindowLongPtrW(child,GWL_STYLE) & WS_VISIBLE)) {
            std::cerr << "Hidden legacy study control " << id << '\n';
            return false;
        }
    }
    return noOverlap(measured);
}
// Exercise the same native row metrics as StyleWorkspace, without activating a window.
constexpr wchar_t groupName[] = L"North Harbor Studios East";
constexpr wchar_t queryText[] = L"North Harbor annual workshop reservations";

bool rowFits(HWND list) {
    RECT client{};
    RECT row{};
    SIZE size{};
    const auto dc = GetDC(list);
    if (!dc) return false;
    const auto previous = SelectObject(dc,GetWindowFont(list));
    const bool measured = GetTextExtentPoint32W(dc,groupName,lstrlenW(groupName),&size) != FALSE;
    if (previous) SelectObject(dc,previous);
    ReleaseDC(list,dc);
    if (!previous || !measured || !GetClientRect(list,&client) ||
        ListBox_GetItemRect(list,1,&row)==LB_ERR || ListBox_GetCurSel(list)!=1) return false;
    std::cout << "Group text " << size.cx << " / " << row.right-row.left
              << " selected bottom " << row.bottom << " / " << client.bottom << '\n';
    return size.cx+4 <= row.right-row.left && row.top >= 0 && row.bottom <= client.bottom &&
        size.cy <= row.bottom-row.top;
}

bool treeFits(HWND tree, HTREEITEM item) {
    RECT label{};
    RECT client{};
    if (!TreeView_GetItemRect(tree,item,&label,TRUE) || !GetClientRect(tree,&client)) return false;
    std::cout << "Tree label " << label.left << "," << label.top << " to " << label.right
              << "," << label.bottom << " in " << client.right << "x" << client.bottom << '\n';
    return label.left >= 0 && label.top >= 0 && label.right > label.left &&
        label.right+2 <= client.right && label.bottom <= client.bottom;
}

bool populateList(HWND dialog, HFONT heading) {
    const auto tree = GetDlgItem(dialog,IDC_ENTRIES);
    const auto list = GetDlgItem(dialog,IDC_GROUP_NAV);
    const auto search = GetDlgItem(dialog,IDC_SEARCH);
    for (int id : {IDC_WORKSPACE_TITLE,IDC_GROUPS_HEADING,IDC_ENTRIES_HEADING,IDC_DETAILS_HEADING,IDC_ENTRIES}) {
        SetWindowFont(GetDlgItem(dialog,id),heading,FALSE);
    }
    RECT row{0,0,0,26};
    if (!MapDialogRect(dialog,&row)) return false;
    TreeView_SetItemHeight(tree,row.bottom);
    if (ListBox_SetItemHeight(list,0,TreeView_GetItemHeight(tree)) == LB_ERR ||
        ListBox_AddString(list,L"Annex") != 0 || ListBox_AddString(list,groupName) != 1 ||
        ListBox_SetCurSel(list,1) != 1 || !SetWindowTextW(search,queryText)) return false;
    // Force a real vertical scrollbar even at the largest rail height.
    for (int i = 0; i < 16; ++i) {
        if (ListBox_AddString(list,L"Annex") < 0) return false;
    }
    return true;
}

struct TreeItems { HTREEITEM root; HTREEITEM child; };
TreeItems populateTree(HWND tree) {
    std::array<wchar_t,64> rootText{};
    if (wcscpy_s(rootText.data(),rootText.size(),groupName)) return {};
    std::wstring childText = L"Workshop reservations";
    TVINSERTSTRUCTW insert{};
    insert.hParent = TVI_ROOT;
    insert.hInsertAfter = TVI_LAST;
    insert.item.mask = TVIF_TEXT | TVIF_STATE;
    insert.item.stateMask = TVIS_BOLD;
    insert.item.state = TVIS_BOLD;
    insert.item.pszText = rootText.data();
    const auto root = TreeView_InsertItem(tree,&insert);
    if (!root) return {};
    insert.hParent = root;
    insert.item.mask = TVIF_TEXT;
    insert.item.pszText = childText.data();
    const auto child = TreeView_InsertItem(tree,&insert);
    if (!child || !TreeView_Expand(tree,root,TVE_EXPAND) || !TreeView_SelectItem(tree,child)) return {};
    // Include enough siblings to require the native vertical scrollbar.
    std::wstring siblingText = L"Workshop";
    insert.item.pszText = siblingText.data();
    for (int i = 0; i < 16; ++i) {
        if (!TreeView_InsertItem(tree,&insert)) return {};
    }
    return {root,child};
}

bool populatedCaptionsFit(HWND dialog, HWND tree, HWND list, TreeItems items) {
    bool passed = true;
    for (int id : {IDC_SEARCH_LABEL,IDC_WORKSPACE_TITLE,IDC_GROUPS_HEADING,IDC_ENTRIES_HEADING,
                   IDC_DETAILS_HEADING,IDC_WORKSPACE_USER_LABEL,IDC_WORKSPACE_URL_LABEL,
                   IDC_GO_TO_GROUP,IDC_OPEN,IDCANCEL,IDC_STATUS,IDC_COPY_EDIT,IDC_ADD_ENTRY}) {
        if (!captionFits(dialog,id)) passed = false;
    }
    if (!captionFits(dialog,IDC_SEARCH)) passed = false;
    if (!captionFits(dialog,IDC_WORKSPACE_PASSWORD_LABEL,L"Password")) passed = false;
    if (!captionFits(dialog,IDC_REVEAL,L"Hide revealed password")) passed = false;
    if (!captionFits(dialog,IDC_SHOW_CODE,L"Show two-factor code")) passed = false;
    if (!captionFits(dialog,IDC_CODE,L"Invalid or unsupported two-factor settings.")) passed = false;
    if (!captionFits(dialog,IDC_CODE,L"Could not show a current two-factor code.")) passed = false;
    if (!captionFits(dialog,IDC_WORKSPACE_TITLE,L"CommonSafe")) passed = false;
    if (!rowFits(list)) passed = false;
    if (!treeFits(tree,items.root)) passed = false;
    if (!treeFits(tree,items.child)) passed = false;
    return passed;
}

bool checkPopulated(HWND dialog, TreeItems items) {
    const auto tree = GetDlgItem(dialog,IDC_ENTRIES);
    const auto list = GetDlgItem(dialog,IDC_GROUP_NAV);
    const auto search = GetDlgItem(dialog,IDC_SEARCH);
    RECT client{};
    if (IsWindowVisible(dialog) || !actual(dialog) || !GetClientRect(dialog,&client)) return false;
    std::cout << "Client " << client.right << "x" << client.bottom << '\n';
    if (std::array<wchar_t,64> query{};
        !(GetWindowLongPtrW(tree,GWL_STYLE) & WS_VSCROLL) ||
        !(GetWindowLongPtrW(list,GWL_STYLE) & WS_VSCROLL) ||
        !GetWindowTextW(search,query.data(),static_cast<int>(query.size())) ||
        lstrcmpW(query.data(),queryText) || TreeView_GetSelection(tree)!=items.child ||
        !(TreeView_GetItemState(tree,items.child,TVIS_SELECTED) & TVIS_SELECTED)) return false;
    return populatedCaptionsFit(dialog,tree,list,items);
}

constexpr std::array<int,11> requestedWidths{554,553,462,461,360,320,300,301,462,554,720};

// Replay the same requests with the hosted client's actual pixel ceiling.
bool hostedSizes(HWND dialog, TreeItems items) {
    constexpr LONG maxWidth = 1028;
    constexpr LONG maxHeight = 749;
    if (!clientSized(dialog,{0,0,maxWidth,maxHeight}) || !checkPopulated(dialog,items)) return false;
    if (RECT capped{}; !GetClientRect(dialog,&capped) || capped.right != maxWidth || capped.bottom != maxHeight) return false;
    for (int width : requestedWidths) {
        RECT size{0,0,width,270};
        if (!MapDialogRect(dialog,&size)) return false;
        if (size.right > maxWidth) size.right = maxWidth;
        if (size.bottom > maxHeight) size.bottom = maxHeight;
        if (!clientSized(dialog,size) || !checkPopulated(dialog,items)) return false;
    }
    return true;
}

bool verifyPaneControl(HWND dialog, RECT client, const desktop_layout::ordinary::Workspace& expected,
                       size_t index) {
    const auto part=desktop_layout::base.at(index).part;
    const auto child=GetDlgItem(dialog,desktop_layout::controlIds.at(index));
    const bool visible=(GetWindowLongPtrW(child,GWL_STYLE)&WS_VISIBLE)!=0;
    if (const auto found=std::ranges::find_if(expected.parts,[part](const auto& p){return p.part==part;});
        visible!=(found!=expected.parts.end())) return false;
    if (!visible) return true;
    RECT bounds{};
    if (!GetWindowRect(child,&bounds)) return false;
    std::array<POINT,2> corners{{{bounds.left,bounds.top},{bounds.right,bounds.bottom}}};
    MapWindowPoints(nullptr,dialog,corners.data(),static_cast<UINT>(corners.size()));
    return corners[0].x>=0 && corners[0].y>=0 && corners[1].x<=client.right && corners[1].y<=client.bottom;
}

bool verifyPaneNavigation(HWND dialog, TreeItems items, const desktop_layout::ordinary::Workspace& expected) {
    const auto nav=GetDlgItem(dialog,IDC_PANE_NAV);
    if (!nav) return false;
    if (const bool navVisible=(GetWindowLongPtrW(nav,GWL_STYLE)&WS_VISIBLE)!=0;
        navVisible!=expected.link.has_value() || (navVisible && !captionFits(dialog,IDC_PANE_NAV))) return false;
    if (!(GetWindowLongPtrW(GetDlgItem(dialog,IDC_OPEN),GWL_STYLE)&WS_VISIBLE) ||
        !(GetWindowLongPtrW(GetDlgItem(dialog,IDCANCEL),GWL_STYLE)&WS_VISIBLE)) return false;
    const auto search=GetDlgItem(dialog,IDC_SEARCH);
    const auto tree=GetDlgItem(dialog,IDC_ENTRIES);
    std::array<wchar_t,64> query{};
    return GetWindowTextW(search,query.data(),static_cast<int>(query.size())) &&
        !lstrcmpW(query.data(),queryText) && TreeView_GetSelection(tree)==items.child;
}

bool verifyPaneAtWidth(HWND dialog, TreeItems items, desktop_layout::ordinary::Pane pane, int width) {
    if (!sized(dialog,width,270)) return false;
    RECT client{};
    RECT units{0,0,4,8};
    if (!GetClientRect(dialog,&client) || !MapDialogRect(dialog,&units)) return false;
    const int w=MulDiv(client.right,4,units.right);
    const int h=MulDiv(client.bottom,8,units.bottom);
    const auto expected=desktop_layout::ordinary::liveCompose(w,h,pane);
    if (const auto actualMode=desktop_layout::presentOrdinary(dialog,pane,false,true);
        !expected || !actualMode || *actualMode!=expected->mode) return false;
    for (size_t i=0;i<desktop_layout::controlIds.size();++i)
        if (!verifyPaneControl(dialog,client,*expected,i)) return false;
    return verifyPaneNavigation(dialog,items,*expected);
}

bool verifyPaneAdapter(HWND dialog,TreeItems items) {
    using enum desktop_layout::ordinary::Pane;
    if (!GetDlgItem(dialog,IDC_PANE_NAV)) return false;
    for (auto pane : {groups,entries,detail}) {
        for (int width : {554,462,461,360,300,554,300})
            if (!verifyPaneAtWidth(dialog,items,pane,width)) return false;
    }
    // The remaining checks measure the original all-control grid in this
    // invisible fixture. A hosted screen may cap 554 requested dialog units
    // below the split-pane threshold; the ordinary adapter must then stay narrow.
    // Restore the fixture's original visibility, not the live app's pane policy.
    if (!sized(dialog,554,270)) return false;
    for (int id : desktop_layout::controlIds) ShowWindow(GetDlgItem(dialog,id),SW_SHOWNA);
    ShowWindow(GetDlgItem(dialog,IDC_PANE_NAV),SW_HIDE);
    return actual(dialog);
}

bool verifyReadKeyRouting(HWND tree) {
    const auto initialEnter=SendMessageW(tree,WM_GETDLGCODE,VK_RETURN,0);
    const auto initialTab=SendMessageW(tree,WM_GETDLGCODE,VK_TAB,0);
    const auto initialEscape=SendMessageW(tree,WM_GETDLGCODE,VK_ESCAPE,0);
    if (!desktop_layout::installEntryReadKeys(tree)) return false;
    const auto enter=SendMessageW(tree,WM_GETDLGCODE,VK_RETURN,0);
    const bool unchanged=SendMessageW(tree,WM_GETDLGCODE,VK_TAB,0)==initialTab &&
        SendMessageW(tree,WM_GETDLGCODE,VK_ESCAPE,0)==initialEscape;
    RemoveWindowSubclass(tree,desktop_layout::entryReadKeys,3);
    std::cout << "Native Enter routing flags " << initialEnter << " -> " << enter << '\n';
    return enter==(initialEnter | DLGC_WANTMESSAGE) && unchanged;
}

struct AppearanceProbeControls {
    HWND dialog;
    HDC dc;
    HWND search = GetDlgItem(dialog,IDC_SEARCH);
    HWND tree = GetDlgItem(dialog,IDC_ENTRIES);
    HWND list = GetDlgItem(dialog,IDC_GROUP_NAV);
    HWND title = GetDlgItem(dialog,IDC_WORKSPACE_TITLE);
    LRESULT caret = SendMessageW(list,LB_GETCARETINDEX,0,0);
    COLORREF defaultBackground = TreeView_GetBkColor(tree);
    COLORREF defaultText = TreeView_GetTextColor(tree);
    TreeItems items;

    bool intact() const {
        std::array<wchar_t,64> query{};
        return SendMessageW(list,LB_GETCARETINDEX,0,0) == caret && !IsWindowVisible(dialog) &&
            GetWindowTextW(search,query.data(),static_cast<int>(query.size())) &&
            !lstrcmpW(query.data(),queryText) && TreeView_GetSelection(tree) == items.child &&
            ListBox_GetCurSel(list) == 1;
    }

    bool defaultsRestored() const {
        return TreeView_GetBkColor(tree) == defaultBackground && TreeView_GetTextColor(tree) == defaultText;
    }

    INT_PTR response(desktop_appearance::Theme mode, UINT message, HWND child) const {
        return desktop_appearance::paint(mode,message,std::bit_cast<WPARAM>(dc),std::bit_cast<LPARAM>(child));
    }
};

bool verifyRealAppearanceRefresh(const AppearanceProbeControls& controls,
                                 const desktop_appearance::UiThreadAppearance& appearance) {
    using namespace desktop_appearance;
    bool passed = true;
    // Real UISettings calls, not injected colors. The old apartment teardown
    // crashed on the second query, including across consecutive fixture dialogs.
    Theme observed = Theme::system;
    int fallbackCount = 0;
    for (int pass = 0; pass < 32; ++pass) {
        appearance.refresh(controls.dialog,observed);
        if (observed == Theme::system) ++fallbackCount;
        HIGHCONTRASTW contrast{};
        contrast.cbSize = sizeof(contrast);
        if (SystemParametersInfoW(SPI_GETHIGHCONTRAST,contrast.cbSize,&contrast,0) &&
            (contrast.dwFlags & HCF_HIGHCONTRASTON) && observed != Theme::system) passed = false;
        if (!controls.intact()) passed = false;
        const auto pair = colors(observed,IDC_ENTRIES,true);
        if (pair) {
            if (TreeView_GetBkColor(controls.tree) != colorRef(pair->background) ||
                TreeView_GetTextColor(controls.tree) != colorRef(pair->foreground)) passed = false;
        } else if (!controls.defaultsRestored()) passed = false;
    }
    std::cout << "32 real appearance refreshes, system fallback count " << fallbackCount << '\n';
    return passed;
}

bool verifyModeColors(const AppearanceProbeControls& controls, desktop_appearance::Theme mode) {
    using namespace desktop_appearance;
    const auto& palette = mode == Theme::dark ? darkPalette : lightPalette;
    if (mode == Theme::system) {
        return !controls.response(mode,WM_CTLCOLORDLG,controls.dialog) &&
            !controls.response(mode,WM_CTLCOLOREDIT,controls.search) &&
            !controls.response(mode,WM_CTLCOLORSTATIC,controls.title) &&
            !controls.response(mode,WM_CTLCOLORLISTBOX,controls.list) && controls.defaultsRestored();
    }
    return controls.response(mode,WM_CTLCOLORDLG,controls.dialog) &&
        GetDCBrushColor(controls.dc) == colorRef(palette.frame) &&
        controls.response(mode,WM_CTLCOLORLISTBOX,controls.list) &&
        GetTextColor(controls.dc) == colorRef(palette.text) && GetBkColor(controls.dc) == colorRef(palette.frame) &&
        GetDCBrushColor(controls.dc) == colorRef(palette.frame) &&
        TreeView_GetBkColor(controls.tree) == colorRef(palette.entries) &&
        TreeView_GetTextColor(controls.tree) == colorRef(palette.text) &&
        controls.response(mode,WM_CTLCOLORSTATIC,controls.title) &&
        GetTextColor(controls.dc) == colorRef(palette.emphasis) &&
        controls.response(mode,WM_CTLCOLOREDIT,controls.search) &&
        GetTextColor(controls.dc) == colorRef(palette.text) && GetBkColor(controls.dc) == colorRef(palette.input) &&
        GetDCBrushColor(controls.dc) == colorRef(palette.input);
}

bool verifyModeControls(const AppearanceProbeControls& controls, desktop_appearance::Theme mode) {
    using namespace desktop_appearance;
    updateEntries(controls.dialog,mode);
    bool passed = verifyModeColors(controls,mode);
    if (controls.response(mode,WM_CTLCOLORLISTBOX,controls.search) ||
        controls.response(mode,WM_CTLCOLORSTATIC,controls.list) ||
        controls.response(mode,WM_CTLCOLORSTATIC,controls.tree) || !controls.intact()) passed = false;
    EnableWindow(controls.tree,FALSE);
    EnableWindow(controls.list,FALSE);
    updateEntries(controls.dialog,mode);
    if (!controls.defaultsRestored() || controls.response(mode,WM_CTLCOLORLISTBOX,controls.list) ||
        !controls.intact()) passed = false;
    EnableWindow(controls.tree,TRUE);
    EnableWindow(controls.list,TRUE);
    updateEntries(controls.dialog,mode);
    if (!controls.intact()) passed = false;
    return passed;
}

// Probe the production color response on inert controls without changing OS preferences.
bool appearanceProbe(HWND dialog, TreeItems items, const desktop_appearance::UiThreadAppearance& appearance) {
    using namespace desktop_appearance;
    using enum Theme;
    if (!changed(WM_THEMECHANGED) || !changed(WM_SYSCOLORCHANGE) ||
        !changed(WM_SETTINGCHANGE) || changed(WM_SIZE)) return false;
    const auto dc = CreateCompatibleDC(nullptr);
    if (!dc) return false;
    const AppearanceProbeControls controls{.dialog=dialog,.dc=dc,.items=items};
    bool passed = !(GetWindowLongPtrW(controls.list,GWL_STYLE) & (LBS_OWNERDRAWFIXED | LBS_OWNERDRAWVARIABLE));
    if (!verifyRealAppearanceRefresh(controls,appearance)) passed = false;
    for (auto mode : {light,dark,system,light}) {
        if (!verifyModeControls(controls,mode)) passed = false;
    }
    DeleteDC(dc);
    return passed;
}

bool probe(HWND dialog, HFONT heading, const desktop_appearance::UiThreadAppearance& appearance) {
    const auto tree = GetDlgItem(dialog,IDC_ENTRIES);
    if (!verifyReadKeyRouting(tree) || !populateList(dialog,heading)) return false;
    const auto items = populateTree(tree);
    if (!items.root || !items.child) return false;
    if (!appearanceProbe(dialog,items,appearance)) { std::cerr << "FAIL native color transitions\n"; return false; }
    if (!verifyPaneAdapter(dialog,items)) { std::cerr << "FAIL actual native pane adapter\n"; return false; }
    bool passed = true;
    for (int width : requestedWidths) {
        if (!sized(dialog,width,270) || !checkPopulated(dialog,items)) passed = false;
    }
    if (!hostedSizes(dialog,items)) passed = false;
    for (int width : {300,301,320,360,461,462,553,554,720}) {
        if (!sized(dialog,width,187) || !checkPopulated(dialog,items)) passed = false;
    }
    if (!sized(dialog,554,270) || !checkPopulated(dialog,items)) passed = false;
    return passed;
}

bool readability(int resource, const desktop_appearance::UiThreadAppearance& appearance) {
    const auto dialog = CreateDialogParamW(GetModuleHandleW(nullptr),MAKEINTRESOURCEW(resource),
        nullptr,studyProc,0);
    if (!dialog) return false;
    LOGFONTW font{};
    if (!GetObjectW(GetWindowFont(dialog),sizeof(font),&font)) {
        DestroyWindow(dialog);
        return false;
    }
    std::cout << "Study " << resource << " font height " << font.lfHeight << '\n';
    font.lfWeight = FW_SEMIBOLD;
    font.lfHeight = MulDiv(font.lfHeight,11,9);
    const auto heading = CreateFontIndirectW(&font);
    const bool ok = heading && probe(dialog,heading,appearance);
    DestroyWindow(dialog);
    if (heading) DeleteObject(heading);
    return ok;
}


int study(int resource, RECT& units) {
    const auto dialog=CreateDialogParamW(GetModuleHandleW(nullptr),MAKEINTRESOURCEW(resource),
        nullptr,studyProc,0);
    if (!dialog) return 1;
    units = {0,0,4,8};
    if (!MapDialogRect(dialog,&units)) { DestroyWindow(dialog); return 1; }
    std::cout << "Resource " << resource << " base units " << units.right << "x" << units.bottom << " px\n";
    if (MINMAXINFO bounds{}; !desktop_layout::minimumWindow(dialog,&bounds) || bounds.ptMinTrackSize.x<=0 || bounds.ptMinTrackSize.y<=0) {
        DestroyWindow(dialog); return 1;
    }
    const auto search=GetDlgItem(dialog,IDC_SEARCH);
    const auto list=GetDlgItem(dialog,IDC_ENTRIES);
    if (!search || !list || !SetWindowTextW(search,L"Workshop")) { DestroyWindow(dialog); return 1; }
    ListBox_AddString(list,L"Notes");
    ListBox_AddString(list,L"Calendar");
    SendMessageW(list,LB_SETCURSEL,1,0);
    constexpr std::array<int,14> widths{554,720,1100,520,462,461,300,360,461,462,553,554,720,554};
    constexpr std::array<int,14> heights{270,340,650,340,270,270,270,490,650,340,650,340,340,270};
    for (std::size_t i=0;i<widths.size();++i) {
        std::array<wchar_t,32> query{};
        if (!sized(dialog,widths.at(i),heights.at(i)) || !actual(dialog) || !captionsFit(dialog) ||
            GetWindowTextW(search,query.data(),static_cast<int>(query.size()))!=8 ||
            lstrcmpW(query.data(),L"Workshop")!=0 || SendMessageW(list,LB_GETCURSEL,0,0)!=1) {
            std::cerr << "FAIL Win32 presentation adapter size " << widths.at(i) << '\n';
            DestroyWindow(dialog); return 1;
        }
    }
    DestroyWindow(dialog);
    return 0;
}
}
int main() {
    const desktop_appearance::UiThreadAppearance appearance;
    RECT normal{};
    RECT large{};
    if (study(layoutStudyId,normal) || study(largeStudyId,large)) return 1;
    if (large.right <= normal.right || large.bottom <= normal.bottom) {
        std::cerr << "FAIL larger font did not increase dialog base units\n";
        return 1;
    }
    std::cout << "PASS 14 native adapter transitions per font, 7 captions fit, all 28 positions and fictional state preserved\n";
    if (const INITCOMMONCONTROLSEX controls{sizeof(INITCOMMONCONTROLSEX),ICC_TREEVIEW_CLASSES};
        !InitCommonControlsEx(&controls)) return 1;
    bool ok = true;
    for (int resource : {3110,3111,3112,3113}) {
        if (!readability(resource,appearance)) ok = false;
    }
    if (!ok) return 1;
    std::cout << "PASS inert workspace brush, text and system fallback transitions at four font sizes\n";
    std::cout << "PASS native group and selected tree rows, captions and query at four font sizes\n";
}
