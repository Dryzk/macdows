// The shell icon belongs to the dashboard HWND, never to a transferred
// window. Windows can restart Explorer without restarting the application.
#include "../native.h"
#include <windows.h>
#include <commctrl.h>
#include <shellapi.h>
#include <atomic>
#include <string>
#include <vector>

namespace {
constexpr UINT message = WM_APP + 0x3a1;
constexpr UINT_PTR subclassId = 0x4d44;
constexpr wchar_t property[] = L"Macdows.Dashboard.1";
constexpr int openDashboard = 1;

struct Entry {
    std::wstring text;
    int action;
    UINT flags;
};

NOTIFYICONDATAW icon{};
std::vector<Entry> entries;
MdTrayCallback notify;
const void *context;
UINT taskbarCreated, reopen;
bool added;
std::atomic<HWND> hidden;
constexpr UINT_PTR pairingTimer = 0x4d4450;

std::wstring wide(const char *text) {
    int n = MultiByteToWideChar(CP_UTF8, 0, text, -1, nullptr, 0);
    if (!n)
        return {};
    std::wstring value(n, L'\0');
    MultiByteToWideChar(CP_UTF8, 0, text, -1, value.data(), n);
    value.pop_back();
    return value;
}

bool install() {
    added = Shell_NotifyIconW(NIM_ADD, &icon) != FALSE;
    if (added) {
        icon.uVersion = NOTIFYICON_VERSION_4;
        if (!Shell_NotifyIconW(NIM_SETVERSION, &icon)) {
            Shell_NotifyIconW(NIM_DELETE, &icon);
            added = false;
        }
    }
    return added;
}

void menu(HWND owner, POINT at) {
    HMENU popup = CreatePopupMenu();
    if (!popup)
        return;
    for (const auto &e : entries)
        AppendMenuW(popup, e.action ? e.flags : MF_SEPARATOR, e.action, e.text.c_str());
    SetForegroundWindow(owner);
    if (at.x == -1 && at.y == -1)
        GetCursorPos(&at);
    const auto choice = TrackPopupMenuEx(popup, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x,
                                         at.y, owner, nullptr);
    DestroyMenu(popup);
    PostMessageW(owner, WM_NULL, 0, 0);
    if (choice && notify)
        notify(context, choice);
}

LRESULT CALLBACK events(HWND hwnd, UINT msg, WPARAM w, LPARAM l, UINT_PTR, DWORD_PTR) {
    if (msg == WM_TIMER && w == pairingTimer) {
        KillTimer(hwnd, pairingTimer);
        md_tray_wake();
        return 0;
    }
    if (msg == message && HIWORD(l) == icon.uID) {
        switch (LOWORD(l)) {
            case NIN_SELECT:
            case NIN_KEYSELECT:
                notify(context, openDashboard);
                break;
            case WM_CONTEXTMENU:
                menu(hwnd, {short(LOWORD(w)), short(HIWORD(w))});
                break;
        }
        return 0;
    }
    if (msg == taskbarCreated && msg) {
        if (!install())
            notify(context, openDashboard);
        return 0;
    }
    if (msg == reopen && msg) {
        notify(context, openDashboard);
        return 0;
    }
    if (msg == WM_NCDESTROY)
        md_tray_stop();
    return DefSubclassProc(hwnd, msg, w, l);
}

BOOL CALLBACK findDashboard(HWND hwnd, LPARAM arg) {
    if (!GetPropW(hwnd, property))
        return TRUE;
    *reinterpret_cast<HWND *>(arg) = hwnd;
    return FALSE;
}
} // namespace

// RedrawWindow ignores invisible windows. An explicit event lets the
// normal winit loop drain menu and disconnect requests without showing
// the window or running the desktop session on the message thread.
void md_tray_wake() {
    if (auto hwnd = hidden.load())
        PostMessageW(hwnd, WM_PAINT, 0, 0);
}

void md_tray_pairing_tick() {
    if (auto hwnd = hidden.load())
        SetTimer(hwnd, pairingTimer, 85, nullptr);
}

int md_tray_reopen() {
    HWND existing = nullptr;
    EnumWindows(findDashboard, reinterpret_cast<LPARAM>(&existing));
    if (!existing || IsHungAppWindow(existing))
        return 0;
    DWORD pid = 0;
    GetWindowThreadProcessId(existing, &pid);
    if (pid)
        AllowSetForegroundWindow(pid);
    UINT request = RegisterWindowMessageW(property);
    return request && PostMessageW(existing, request, 0, 0);
}

int md_tray_start(void *window, const void *ctx, MdTrayCallback callback) {
    auto hwnd = static_cast<HWND>(window);
    if (!hwnd || icon.hWnd)
        return 0;
    taskbarCreated = RegisterWindowMessageW(L"TaskbarCreated");
    reopen = RegisterWindowMessageW(property);
    if (!taskbarCreated || !reopen || !SetWindowSubclass(hwnd, events, subclassId, 0))
        return 0;
    context = ctx;
    notify = callback;
    icon.cbSize = sizeof(icon);
    icon.hWnd = hwnd;
    icon.uID = 1;
    icon.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    icon.uCallbackMessage = message;
    wcscpy_s(icon.szTip, L"Macdows");
    icon.hIcon = static_cast<HICON>(LoadImageW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(1),
                                               IMAGE_ICON, GetSystemMetrics(SM_CXSMICON),
                                               GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR));
    if (!icon.hIcon)
        icon.hIcon = CopyIcon(LoadIconW(nullptr, IDI_APPLICATION));
    if (!icon.hIcon || !install()) {
        md_tray_stop();
        return 0;
    }
    SetPropW(hwnd, property, reinterpret_cast<HANDLE>(1));
    return 1;
}

void md_tray_update(const char *tip, const MdTrayItem *items, size_t count) {
    if (!icon.hWnd)
        return;
    entries.clear();
    for (size_t i = 0; i < count; ++i) {
        const auto &item = items[i];
        const UINT flags =
            (item.enabled ? MF_ENABLED : MF_GRAYED) | (item.checked ? MF_CHECKED : MF_UNCHECKED);
        entries.push_back({wide(item.label), item.action, flags});
    }
    wcsncpy_s(icon.szTip, wide(tip).c_str(), _TRUNCATE);
    if (added)
        Shell_NotifyIconW(NIM_MODIFY, &icon);
}

int md_tray_show(int visible) {
    HWND hwnd = icon.hWnd;
    if (!hwnd)
        return 1;
    if (!visible && (added || install())) {
        hidden.store(hwnd);
        ShowWindow(hwnd, SW_HIDE);
        if (!IsWindowVisible(hwnd))
            return 0;
    }
    hidden.store(nullptr);
    ShowWindow(hwnd, IsIconic(hwnd) ? SW_RESTORE : SW_SHOW);
    SetForegroundWindow(hwnd);
    RedrawWindow(hwnd, nullptr, nullptr, RDW_INVALIDATE);
    return 1;
}

void md_tray_stop() {
    if (!icon.hWnd)
        return;
    hidden.store(nullptr);
    KillTimer(icon.hWnd, pairingTimer);
    RemovePropW(icon.hWnd, property);
    RemoveWindowSubclass(icon.hWnd, events, subclassId);
    if (added)
        Shell_NotifyIconW(NIM_DELETE, &icon);
    if (icon.hIcon)
        DestroyIcon(icon.hIcon);
    icon = {};
    added = false;
    notify = nullptr;
    context = nullptr;
    entries.clear();
}

#ifdef MD_DESKTOP_TEST
static void CALLBACK testAction(HWND hwnd, UINT, UINT_PTR id, DWORD) {
    KillTimer(hwnd, id);
    if (hwnd != icon.hWnd || !notify)
        return;
    int action = int(id - 0x6010);
    if (action == 0) {
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
    } else if (action == openDashboard) {
        PostMessageW(hwnd, message, 0, MAKELPARAM(NIN_SELECT, icon.uID));
    } else {
        for (const auto &entry : entries)
            if (entry.action == action && !(entry.flags & MF_GRAYED)) {
                notify(context, action);
                break;
            }
    }
}

extern "C" void md_test_tray_schedule(int action) {
    SetTimer(icon.hWnd, 0x6010 + action, 320, testAction);
}

extern "C" int md_test_tray_visible() {
    return IsWindowVisible(icon.hWnd);
}
#endif
