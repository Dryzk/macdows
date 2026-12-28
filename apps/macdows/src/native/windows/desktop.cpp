// Win32 integration for user-initiated title-bar drags. Hardware-style
// pointer delivery is confined to the leased extension and checked root.
#include "../native.h"
#include <windows.h>
#include <windowsx.h>
#include <dwmapi.h>
#include <oleacc.h>
#include <algorithm>
#include <atomic>
#include <mutex>
#include <unordered_set>
#include <unordered_map>
#include "owned_windows.hpp"
#include "parking.hpp"
#include <string>
#include <cwchar>
#include <vector>

namespace {
// Capture workers also verify membership before sampling caret geometry.
std::mutex placedLock;
std::unordered_set<uint64_t> placedSources;

// Only the most recent context request can justify moving a detached menu.
// The capture worker never samples the pointer on another user's desktop.
struct {
    uint64_t source{};
    MdPoint point{};
    ULONGLONG until{};
} contextRequest;

uint64_t identity(MdSource s) {
    return (uint64_t(s.pid) << 32) | s.window;
}

HWND checked(MdSource src) {
    HWND hwnd = (HWND)(uintptr_t)src.window;
    DWORD pid = 0;
    if (!hwnd || !src.pid || !GetWindowThreadProcessId(hwnd, &pid) || pid != src.pid ||
        GetAncestor(hwnd, GA_ROOT) != hwnd)
        return nullptr;
    return hwnd;
}

RECT bounds(HWND w) {
    RECT r{};
    if (FAILED(DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &r, sizeof r)) ||
        r.right <= r.left || r.bottom <= r.top)
        GetWindowRect(w, &r);
    return r;
}

MdRect rect(RECT r) {
    return {(int)r.left, (int)r.top, int(r.right - r.left), int(r.bottom - r.top)};
}

std::wstring wide(const char *s) {
    if (!s || !*s)
        return {};
    int n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, s, -1, nullptr, 0);
    if (n < 2 || n > 4096)
        return {};
    std::wstring w(n, L'\0');
    MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, s, -1, w.data(), n);
    w.pop_back();
    return w;
}

bool owned(HWND root, HWND candidate) {
    if (!candidate)
        return false;
    DWORD pid = 0, other = 0;
    GetWindowThreadProcessId(root, &pid);
    GetWindowThreadProcessId(candidate, &other);
    return pid == other && (candidate == root || IsChild(root, candidate));
}

HWND child(HWND root, POINT screen) {
    HWND target = root;
    for (int i = 0; i < 24; i++) {
        POINT p = screen;
        ScreenToClient(target, &p);
        HWND next = ChildWindowFromPointEx(target, p,
                                           CWP_SKIPDISABLED | CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT);
        if (!next || next == target || !owned(root, next))
            break;
        target = next;
    }
    return target;
}

UINT winKey(int v) {
    if (v >= 0x20 && v <= 0x7e)
        return static_cast<UINT>(toupper(v));
    return v >= 256 && v < 512 ? static_cast<UINT>(v - 256) : 0;
}
} // namespace

MdScreen md_display() {
    POINT p{};
    MONITORINFO info{sizeof(info)};
    GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY), &info);
    return {GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN),
            int((GetDpiForSystem() * 1000 + 48) / 96), rect(info.rcWork)};
}

MdPoint md_pointer() {
    POINT p{};
    GetCursorPos(&p);
    return {(int)p.x, (int)p.y};
}

int md_buttons() {
    return (GetAsyncKeyState(VK_LBUTTON) < 0 ? MD_LEFT : 0) |
           (GetAsyncKeyState(VK_RBUTTON) < 0 ? MD_RIGHT : 0) |
           (GetAsyncKeyState(VK_MBUTTON) < 0 ? MD_MIDDLE : 0);
}

void md_place_cursor(MdPoint p) {
    SetCursorPos(p.x, p.y);
}

void md_mouse(MdPoint p, int kind, int a, int b, int) {
    INPUT ev{};
    ev.type = INPUT_MOUSE;
    auto &m = ev.mi;
    if (kind == MD_MOVE) {
        // Center the indicated physical pixel in the normalized virtual desktop.
        int x = p.x - GetSystemMetrics(SM_XVIRTUALSCREEN);
        int y = p.y - GetSystemMetrics(SM_YVIRTUALSCREEN);
        m.dx = LONG(((int64_t)x * 65536 + 32768) / std::max(1, GetSystemMetrics(SM_CXVIRTUALSCREEN)));
        m.dy = LONG(((int64_t)y * 65536 + 32768) / std::max(1, GetSystemMetrics(SM_CYVIRTUALSCREEN)));
        m.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    } else if (kind == MD_BUTTON) {
        m.dwExtraInfo = static_cast<ULONG_PTR>(MD_OWN_POINTER);
        if (a == 0)
            m.dwFlags = b ? MOUSEEVENTF_LEFTDOWN : MOUSEEVENTF_LEFTUP;
        else if (a == 1)
            m.dwFlags = b ? MOUSEEVENTF_RIGHTDOWN : MOUSEEVENTF_RIGHTUP;
        else if (a == 2)
            m.dwFlags = b ? MOUSEEVENTF_MIDDLEDOWN : MOUSEEVENTF_MIDDLEUP;
        else
            return;
    } else if (kind == MD_SCROLL) {
        m.dwFlags = a ? MOUSEEVENTF_WHEEL : MOUSEEVENTF_HWHEEL;
        m.mouseData = (DWORD)(a ? a : b);
    } else
        return;
    SendInput(1, &ev, sizeof(ev));
}

MdSource md_pick(MdPoint p) {
    HWND hwnd = GetAncestor(WindowFromPoint({p.x, p.y}), GA_ROOT);
    GUITHREADINFO moving{sizeof(moving)};
    if ((md_buttons() & MD_LEFT) && GetGUIThreadInfo(0, &moving) && (moving.flags & GUI_INMOVESIZE) &&
        moving.hwndMoveSize && GetAncestor(moving.hwndMoveSize, GA_ROOT) == moving.hwndMoveSize) {
        RECT frame = bounds(moving.hwndMoveSize);
        if (PtInRect(&frame, {p.x, p.y}))
            hwnd = moving.hwndMoveSize;
    }
    if (!hwnd || hwnd == GetDesktopWindow() || hwnd == GetShellWindow() || !IsWindowVisible(hwnd) ||
        IsIconic(hwnd))
        return {};
    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);
    if (!pid || pid == GetCurrentProcessId())
        return {};
    const LONG_PTR style = GetWindowLongPtrW(hwnd, GWL_STYLE);
    if ((style & WS_CHILD) || (!(style & WS_CAPTION) && !(style & WS_THICKFRAME)))
        return {};
    if (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW))
        return {};
    BOOL cloaked = FALSE;
    DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &cloaked, sizeof cloaked);
    if (cloaked)
        return {};
    auto r = bounds(hwnd);
    if (r.right - r.left < 120 || r.bottom - r.top < 64)
        return {};
    const int maxHeight = MulDiv(75, GetDpiForWindow(hwnd), 96);
    if (p.y < r.top || p.y > r.top + maxHeight)
        return {};
    DWORD_PTR part = 0;
    if (SendMessageTimeoutW(hwnd, WM_NCHITTEST, 0, MAKELPARAM(p.x, p.y), SMTO_BLOCK | SMTO_ABORTIFHUNG,
                            15, &part)) {
        if ((part >= HTLEFT && part <= HTBOTTOMRIGHT) || part == HTCLOSE || part == HTMINBUTTON ||
            part == HTMAXBUTTON)
            return {};
    }
    return {(uint32_t)(uintptr_t)hwnd, (uint32_t)pid};
}

int md_moving(MdSource s) {
    auto h = checked(s);
    if (!h)
        return 0;
    GUITHREADINFO info{sizeof(info)};
    return GetGUIThreadInfo(GetWindowThreadProcessId(h, nullptr), &info) && info.hwndMoveSize == h &&
           (info.flags & GUI_INMOVESIZE);
}

int md_bounds_of(MdSource s, MdRect *out) {
    HWND h = checked(s);
    if (!h)
        return 0;
    *out = rect(bounds(h));
    return (IsIconic(h) || !IsWindowVisible(h)) ? -1 : 1;
}

int md_source_state(MdSource s) {
    HWND w = checked(s);
    return !w ? -1 : (IsIconic(w) || !IsWindowVisible(w) ? 1 : 0);
}

int md_minimize_source(MdSource s) {
    HWND w = checked(s);
    if (!w || !IsWindowEnabled(w) || !IsWindowVisible(w))
        return 0;
    if (IsIconic(w))
        return 1;
    if (!(GetWindowLongPtrW(w, GWL_STYLE) & WS_MINIMIZEBOX))
        return 0;
    return ShowWindowAsync(w, SW_SHOWMINNOACTIVE) != FALSE;
}

int md_close_source(MdSource s) {
    HWND w = checked(s);
    if (!w || !IsWindowEnabled(w) || !IsWindowVisible(w))
        return 0;
    // Let the application show its own save prompt, veto or defer closing.
    return PostMessageW(w, WM_SYSCOMMAND, SC_CLOSE, 0) != FALSE;
}

// Packaged apps may keep the original frame object after accepting Close.
// Only an explicit close request can treat a hidden frame as retired.
int md_closed_frame(MdSource s) {
    auto h = checked(s);
    if (!h || IsIconic(h) || !IsWindowEnabled(h))
        return 0;
    if (!IsWindowVisible(h))
        return 1;
    DWORD cloak{};
    return SUCCEEDED(DwmGetWindowAttribute(h, DWMWA_CLOAKED, &cloak, sizeof cloak)) &&
           (cloak & DWM_CLOAKED_APP);
}

int md_reopen_source(MdSource s) {
    HWND w = checked(s);
    if (!w)
        return 0;
    if (!IsIconic(w) && IsWindowVisible(w))
        return 1;
    // Keep the source on its assigned monitor. The viewer gets the focus.
    return ShowWindowAsync(w, SW_SHOWNOACTIVATE) != FALSE;
}

int md_source_scale(MdSource s) {
    HWND w = checked(s);
    unsigned dpi = w ? GetDpiForWindow(w) : 0;
    return dpi ? int((dpi * 1000 + 48) / 96) : 0;
}

int md_caption(MdSource s, char *out, int size) {
    auto h = checked(s);
    if (!h || size < 2)
        return 0;
    wchar_t buf[180]{};
    int n = GetWindowTextW(h, buf, 180);
    return n > 0 ? WideCharToMultiByte(CP_UTF8, 0, buf, n, out, size - 1, nullptr, nullptr) : 0;
}

void md_end_drag(MdSource s) {
    auto h = checked(s);
    if (!h)
        return;
    DWORD_PTR unused = 0;
    SendMessageTimeoutW(h, WM_CANCELMODE, 0, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK, 35, &unused);
}

// WINDOWPLACEMENT uses workspace coordinates for normal top-level windows.
// Set both its saved normal bounds and the current position. In particular
// never use the -32000,-32000 minimized icon as a border measurement.
static bool restoreWindow(HWND h, MdRect r, bool background = false) {
    WINDOWPLACEMENT wp{sizeof(wp)};
    if (!GetWindowPlacement(h, &wp))
        return false;
    const bool special = IsIconic(h) || IsZoomed(h) || !IsWindowVisible(h);
    RECT raw{}, frame{};
    if (!special && GetWindowRect(h, &raw))
        frame = bounds(h);
    int x = r.x + raw.left - frame.left, y = r.y + raw.top - frame.top;
    int w = r.w + raw.right - raw.left - frame.right + frame.left;
    int height = r.h + raw.bottom - raw.top - frame.bottom + frame.top;
    if (w <= 0 || height <= 0 || w > 32768 || height > 32768)
        return false;
    MONITORINFO mi{sizeof(mi)};
    if (!GetMonitorInfoW(MonitorFromPoint({r.x, r.y}, MONITOR_DEFAULTTONEAREST), &mi))
        return false;
    const bool tool = (GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TOOLWINDOW) != 0;
    int a = x - (tool ? 0 : mi.rcWork.left - mi.rcMonitor.left);
    int b = y - (tool ? 0 : mi.rcWork.top - mi.rcMonitor.top);
    wp.rcNormalPosition = {a, b, a + w, b + height};
    const bool keepHidden = background && !IsWindowVisible(h);
    wp.showCmd = keepHidden ? SW_HIDE : SW_SHOWNOACTIVATE;
    wp.flags = WPF_ASYNCWINDOWPLACEMENT;
    if (!SetWindowPlacement(h, &wp))
        return false;
    SetWindowPos(h, HWND_TOP, x, y, w, height,
                 SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS |
                     (background ? SWP_NOZORDER : 0));
    if (!background && !(GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_NOACTIVATE))
        SetForegroundWindow(h);
    return true;
}

int md_display_source(MdSource s) {
    std::lock_guard lock(placedLock);
    return s.pid && s.window && placedSources.contains(identity(s));
}

void md_menu_point(MdSource s, MdPoint point) {
    std::lock_guard lock(placedLock);
    if (placedSources.contains(identity(s)))
        contextRequest = {identity(s), point, GetTickCount64() + 1200};
}

int md_menu_origin(MdSource s, MdPoint *point) {
    std::lock_guard lock(placedLock);
    if (!point || contextRequest.source != identity(s) || GetTickCount64() >= contextRequest.until ||
        !placedSources.contains(identity(s)))
        return 0;
    *point = contextRequest.point;
    return 1;
}

static void setPlaced(MdSource s, bool present) {
    std::lock_guard lock(placedLock);
    if (present)
        placedSources.insert(identity(s));
    else {
        if (contextRequest.source == identity(s))
            contextRequest = {};
        placedSources.erase(identity(s));
    }
}

static std::vector<MdRect> occupiedByPeers(MdSource current, MdRect work) {
    std::vector<MdSource> peers;
    {
        // Do not hold the capture membership lock across window-server calls.
        std::lock_guard lock(placedLock);
        for (auto key : placedSources) {
            if (key != identity(current))
                peers.push_back({uint32_t(key), uint32_t(key >> 32)});
        }
    }
    std::vector<MdRect> taken;
    for (auto source : peers) {
        HWND h = checked(source);
        if (!h || IsIconic(h) || !IsWindowVisible(h))
            continue;
        auto frame = rect(bounds(h));
        if (parking::overlap(frame, work))
            taken.push_back(frame);
    }
    return taken;
}

int md_place(MdSource s, MdRect r, int mode) {
    auto h = checked(s);
    if (!h)
        return 0;
    if (mode == MD_RESTORE || mode == MD_FOLLOW)
        setPlaced(s, false);
    if (mode == MD_RESTORE)
        return restoreWindow(h, r);
    if (IsIconic(h))
        return 0;
    if (IsZoomed(h)) {
        if (mode != MD_PARK && mode != MD_FOLLOW)
            return 0;
        // Snap can re-maximize the window as the old move loop exits.
        ShowWindowAsync(h, SW_SHOWNOACTIVATE);
        if (IsZoomed(h))
            return 0;
    }
    RECT raw{};
    if (!GetWindowRect(h, &raw))
        return 0;
    RECT visible = bounds(h);
    int x = r.x, y = r.y;
    MdRect aux{};
    const bool live = (mode == MD_PARK || mode == MD_RESIZE) && md_windows_slot(&aux);
    if (live) {
        if (!md_slot_active(aux))
            return 0;
        MONITORINFO info{sizeof(info)};
        if (!GetMonitorInfoW(MonitorFromPoint({aux.x + 1, aux.y + 1}, MONITOR_DEFAULTTONULL), &info))
            return 0;
        auto work = rect(info.rcWork);
        if (work.w < 300 || work.h < 200)
            return 0;
        if (mode == MD_PARK) {
            r.x = work.x;
            r.y = work.y;
        }
        r = parking::choose(work, r, occupiedByPeers(s, work));
        x = r.x;
        y = r.y;
    } else if (mode == MD_PARK) {
        // Compatibility mode if the user declined the optional driver.
        x = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 48;
        y = std::max(10, GetSystemMetrics(SM_YVIRTUALSCREEN) + 20);
    }
    UINT flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    // During resize the original app must receive WM_WINDOWPOSCHANGING,
    // apply its own size constraints and lay out real content.
    if (mode != MD_RESIZE)
        flags |= SWP_NOSENDCHANGING;
    if (mode != MD_PARK)
        flags |= SWP_NOZORDER;
    if (mode != MD_RESIZE && !live)
        flags |= SWP_NOSIZE;
    int width = r.w + (raw.right - raw.left) - (visible.right - visible.left);
    int height = r.h + (raw.bottom - raw.top) - (visible.bottom - visible.top);
    // A hung application must not block the control thread or retain the cursor.
    if (IsHungAppWindow(h) || mode == MD_FOLLOW || mode == MD_RESIZE)
        flags |= SWP_ASYNCWINDOWPOS;
    if (!SetWindowPos(h, mode == MD_PARK && !live ? HWND_BOTTOM : HWND_TOP, x + raw.left - visible.left,
                      y + raw.top - visible.top, width, height, flags))
        return 0;
    if (live && mode == MD_PARK)
        setPlaced(s, true);
    return 1;
}

#include "stacking.hpp"
#include "controls.hpp"
#include "pointer.hpp"
#include "edit_focus.hpp"

namespace {
// A viewer can keep its caret while the pointer hovers over a sibling.
// The fallback worker, mouse grab and keyboard must all share one lifetime.
struct Route {
    HWND root{}, lastClick{}, grab{}, hover{};
    HWND keyboard{}, keyboardRoot{};
    bool projected = false;
    DWORD lastTime{};
    MdPoint down{};
    int lastButton{-1};
    controls::Controller bridge;
};

thread_local std::unordered_map<uint64_t, Route> routes;

Route *findRoute(MdSource source) {
    auto i = routes.find(identity(source));
    return i == routes.end() ? nullptr : &i->second;
}

Route &routeFor(MdSource source, HWND root) {
    auto &route = routes[identity(source)];
    route.root = root;
    return route;
}
} // namespace

#include "controller.hpp"

// Some input hosts require the real cursor and a native mouse contact.
// Use the already validated window tree, independent of executable names.
int md_native_content(MdSource s) {
    auto root = checked(s);
    if (!root || !md_display_source(s))
        return 0;
    auto &bridge = routeFor(s, root).bridge;
    bridge.bind(s, root);
    return bridge.host.content != 0 || md_pad_menu(s);
}

#ifdef MD_DESKTOP_TEST
extern "C" int md_test_control_fallbacks(MdSource s) {
    auto *route = findRoute(s);
    return route && route->bridge.pending ? route->bridge.pending->fallbackCount.load() : -1;
}

// Let the disposable menu fixture exercise the same camera path without
// attaching a virtual display or modifying the user's display layout.
extern "C" int md_test_popup_owner(MdSource s) {
    auto root = checked(s);
    if (!root || s.pid != GetCurrentProcessId() ||
        !(GetWindowLongPtrW(root, GWL_EXSTYLE) & WS_EX_NOACTIVATE))
        return 0;
    setPlaced(s, true);
    return 1;
}

// Inspect the real Win32 stack only for this test process's own blank panels.
// No display configuration, input injection or focus changes are required.
extern "C" int md_test_stack_target(MdSource s, MdRect slot, MdPoint point, int urgent) {
    HWND root = checked(s);
    if (!root || s.pid != GetCurrentProcessId() || !md_is_zako(point.x, point.y) ||
        !(GetWindowLongPtrW(root, GWL_EXSTYLE) & WS_EX_NOACTIVATE))
        return -1;
    setPlaced(s, true);
    POINT p{point.x, point.y};
    auto testDisplay = [](MdRect r) { return md_is_zako(r.x + 1, r.y + 1); };
    if (urgent >= 0 && !stacking::reveal(s, root, p, slot, urgent != 0, testDisplay))
        return 0;
    return extension::atRoot(root, p, slot);
}
#endif

void md_end_edit(MdSource s) {
    edit::browser.end(s);
    if (auto *route = findRoute(s); route && route->projected && route->root == checked(s))
        controller::cancel(*route);
}

// Runs on the geometry worker, never on the input pump. GetGUIThreadInfo
// covers native controls. Chromium exposes OBJID_CARET on the exact browser
// window even when it has no Win32 caret. Never query the desktop, inspect
// document contents or keep accessibility objects between samples.
int md_read_caret(MdSource s, MdRect *out) {
    HWND root = checked(s);
    if (!out || !root || !md_display_source(s) || !IsWindowVisible(root) || IsIconic(root))
        return 0;
    GUITHREADINFO gui{sizeof(gui)};
    if (!GetGUIThreadInfo(GetWindowThreadProcessId(root, nullptr), &gui) || !gui.hwndFocus ||
        GetAncestor(gui.hwndFocus, GA_ROOT) != root ||
        (gui.flags & (GUI_INMOVESIZE | GUI_INMENUMODE | GUI_SYSTEMMENUMODE | GUI_POPUPMENUMODE)))
        return 0;
    POINT at{};
    LONG height = 0;
    if (gui.hwndCaret && GetAncestor(gui.hwndCaret, GA_ROOT) == root) {
        at = {gui.rcCaret.left, gui.rcCaret.top};
        height = gui.rcCaret.bottom - gui.rcCaret.top;
        if (!ClientToScreen(gui.hwndCaret, &at))
            return 0;
    } else if (edit::BrowserFocus::supported(root)) {
        struct Apartment {
            HRESULT status = CoInitializeEx(nullptr, COINIT_MULTITHREADED);

            ~Apartment() {
                if (SUCCEEDED(status))
                    CoUninitialize();
            }
        };

        static thread_local Apartment apartment;
        if (FAILED(apartment.status))
            return 0;
        Microsoft::WRL::ComPtr<IAccessible> obj;
        if (AccessibleObjectFromWindow(root, static_cast<DWORD>(OBJID_CARET), IID_PPV_ARGS(&obj)) !=
                S_OK ||
            !obj)
            return 0;
        VARIANT self{};
        self.vt = VT_I4;
        self.lVal = CHILDID_SELF;
        LONG width{};
        if (obj->accLocation(&at.x, &at.y, &width, &height, self) != S_OK || width < 0)
            return 0;
    } else
        return 0;
    if (height < 2 || height > 1024 || checked(s) != root || !md_display_source(s) || IsIconic(root))
        return 0;
    RECT window = bounds(root);
    if (!PtInRect(&window, at))
        return 0;
    *out = {int(at.x - window.left), int(at.y - window.top), 1, int(height)};
    return 1;
}

int md_shape(MdSource s, MdPoint pos) {
    HWND root = checked(s);
    if (!root)
        return MD_ARROW;
    RECT r = bounds(root);
    POINT p{r.left + pos.x, r.top + pos.y};
    if (!PtInRect(&r, p))
        return MD_ARROW;
    CURSORINFO info{sizeof(info)};
    if (GetCursorInfo(&info) && abs(info.ptScreenPos.x - p.x) <= 3 &&
        abs(info.ptScreenPos.y - p.y) <= 3 && GetAncestor(WindowFromPoint(p), GA_ROOT) == root) {
        if (info.hCursor == LoadCursorW(nullptr, IDC_IBEAM))
            return MD_IBEAM;
        if (info.hCursor == LoadCursorW(nullptr, IDC_HAND))
            return MD_HAND;
        if (info.hCursor == LoadCursorW(nullptr, IDC_CROSS))
            return MD_CROSS;
    }
    auto target = child(root, p);
    wchar_t name[64]{};
    GetClassNameW(target, name, 64);
    if (!_wcsicmp(name, L"Edit") || !_wcsnicmp(name, L"RichEdit", 8))
        return MD_IBEAM;
    if (!_wcsicmp(name, L"SysLink"))
        return MD_HAND;
    return MD_ARROW;
}

// The control bar may take keyboard focus back while the real mouse stays
// over the source. Save only a verified HWND, never a control's contents.
void md_remember_focus(MdSource s) {
    HWND root = checked(s);
    if (!root || GetForegroundWindow() != root)
        return;
    edit::browser.acquired(s);
    auto &route = routeFor(s, root);
    route.bridge.bind(s, root);
    HWND content = route.bridge.keyboardRoot(root);
    GUITHREADINFO g{sizeof(g)};
    route.keyboardRoot = content;
    route.keyboard = nullptr;
    if (GetGUIThreadInfo(GetWindowThreadProcessId(content, nullptr), &g) &&
        owned(content, g.hwndFocus) && GetForegroundWindow() == root)
        route.keyboard = g.hwndFocus;
}

// Keep the clicked field visually focused as soon as the keyboard returns
// to the pad, before any IME composition or first WM_CHAR. Only the verified
// focus from that handoff is eligible. The desktop focus stays on the pad.
void md_resume_edit(MdSource s) {
    auto root = checked(s);
    auto *saved = findRoute(s);
    if (root && saved && saved->root == root && saved->keyboardRoot == root && saved->keyboard &&
        md_pad_owns_source(s))
        edit::browser.ready(s, root, saved->keyboard);
}

static int dispatchTarget(MdSource s, MdPoint pos, int kind, int a, int b, int held, const char *utf8,
                          MdPoint *handoff) {
    HWND root = checked(s);
    if (!root || !IsWindowVisible(root) || IsIconic(root))
        return 0;
    auto &route = routeFor(s, root);
    RECT r = bounds(root);
    const bool pointer = kind == MD_MOVE || kind == MD_BUTTON || kind == MD_SCROLL;
    if (pointer && (pos.x < 0 || pos.y < 0 || pos.x >= r.right - r.left || pos.y >= r.bottom - r.top))
        return 0;
    POINT p{r.left + pos.x, r.top + pos.y};
    MdRect aux{};
    bool live = md_windows_slot(&aux) != 0;
    if (live && pointer) {
        if (extension::busyOther(s))
            return 0;
        if (!route.grab && !extension::contact() && !exposeSource(s, p, aux, kind != MD_MOVE))
            return 0;
    }
    if (kind != MD_MOVE && kind != MD_SCROLL && md_pad_active())
        md_interacting(s);
    int handled = -1;
    bool projected = route.projected && route.grab && pointer;
    bool hosted = false;
    if (projected &&
        (!live || !owned(root, route.grab) || !md_display_source(s) || !extension::inside(aux, p))) {
        controller::cancel(route);
        return 0;
    }
    // A projected drag stays with its original child, even if the cursor
    // crosses a native input island. Never send a second press on release.
    if (live && pointer && !projected) {
        if (extension::mouse.buttons) {
            handled = extension::mouse.send(s, root, p, aux, kind, a, b);
        } else if (md_pad_active() || extension::pen.button >= 0) {
            if (extension::pen.button < 0) {
                bool finishing = extension::deferred.button >= 0 && kind == MD_BUTTON && !b;
                handled = extension::deferred.route(s, root, p, aux, kind, a, b, handoff);
                if (finishing)
                    md_emit(MD_PAD, MD_DEFERRED_RESULT, handled > 0, 0, 0, 0, nullptr);
            }
            if (handled < 0) {
                if (extension::pen.button < 0) {
                    auto path = controller::path(s, root, p, aux, kind, a, b);
                    if (path == controller::Path::Reject)
                        return 0;
                    hosted = path == controller::Path::Hosted;
                    projected = path == controller::Path::Window || hosted;
                }
                if (!projected)
                    handled = extension::pen.route(s, root, p, aux, kind, a, b);
            }
        }
    } else if (!live) {
        handled = route.bridge.route(s, root, p, kind, a, b);
    }
    if (handled >= 0)
        return handled;
    if (kind == MD_KEY || kind == MD_TEXT) {
        // Hover and scrolling do not move the caret. Do not use the child at
        // the pointer as a keyboard fallback, even when the original lost focus.
        route.bridge.bind(s, root);
        HWND content = route.bridge.keyboardRoot(root);
        HWND target = nullptr;
        GUITHREADINFO info{sizeof(info)};
        if (GetGUIThreadInfo(GetWindowThreadProcessId(content, nullptr), &info) &&
            owned(content, info.hwndFocus))
            target = info.hwndFocus;
        else if (route.keyboardRoot == content)
            target = route.keyboard;
        else if (owned(content, route.lastClick))
            target = route.lastClick;
        if (!owned(content, target) || !IsWindowEnabled(target) || !IsWindowVisible(target) ||
            checked(s) != root)
            return 0;
        if (live && md_pad_active() && GetForegroundWindow() != root &&
            edit::BrowserFocus::supported(root)) {
            if (route.keyboardRoot != root || !edit::browser.ready(s, root, route.keyboard))
                return 0;
            target = route.keyboard;
        }
        if (kind == MD_TEXT) {
            auto text = wide(utf8);
            if (text.empty())
                return 0;
            // A standard edit supports selection replacement even when the
            // original window cannot become foreground on the driving PC.
            wchar_t name[64]{};
            GetClassNameW(target, name, 64);
            if (IsWindowUnicode(target) &&
                (_wcsicmp(name, L"Edit") == 0 || _wcsnicmp(name, L"RichEdit", 8) == 0)) {
                DWORD_PTR ignored = 0;
                return SendMessageTimeoutW(target, EM_REPLACESEL, TRUE, (LPARAM)text.c_str(),
                                           SMTO_BLOCK | SMTO_ABORTIFHUNG, 45, &ignored) != 0;
            }
            for (wchar_t ch : text)
                if (!PostMessageW(target, WM_CHAR, ch, 1))
                    return 0;
            return 1;
        }
        const UINT key = winKey(a);
        if (!key)
            return 0;
        if (b & MD_PRIMARY) {
            switch (key) {
                case 'A':
                    return PostMessageW(target, EM_SETSEL, 0, -1);
                case 'C':
                    return PostMessageW(target, WM_COPY, 0, 0);
                case 'V':
                    return PostMessageW(target, WM_PASTE, 0, 0);
                case 'X':
                    return PostMessageW(target, WM_CUT, 0, 0);
                case 'Z':
                    return PostMessageW(target, WM_UNDO, 0, 0);
                default:
                    return 0;
            }
        }
        LPARAM params = 1 | (MapVirtualKeyW(key, MAPVK_VK_TO_VSC) << 16);
        return PostMessageW(target, WM_KEYDOWN, key, params) &&
               PostMessageW(target, WM_KEYUP, key, params | 0xc0000000);
    }
    const bool browser = projected && edit::BrowserFocus::supported(root);
    HWND target = hosted                    ? WindowFromPoint(p)
                  : owned(root, route.grab) ? route.grab
                                            : (browser ? root : child(root, p));
    int flags = ((held & MD_LEFT) ? MK_LBUTTON : 0) | ((held & MD_RIGHT) ? MK_RBUTTON : 0) |
                ((held & MD_MIDDLE) ? MK_MBUTTON : 0);
    if (!(hosted ? controller::hosted(root, target) : owned(root, target)) || !IsWindowEnabled(target))
        return 0;
    // The captured frame uses DWM physical pixels. lParam is expressed in
    // the receiving window's DPI context, including on a 125% display.
    POINT logical = p, origin{};
    if (!ClientToScreen(target, &origin))
        return 0;
    if (!PhysicalToLogicalPointForPerMonitorDPI(target, &logical) ||
        !PhysicalToLogicalPointForPerMonitorDPI(target, &origin)) {
        logical = p;
        origin = {};
        if (!ClientToScreen(target, &origin))
            return 0;
    }
    if (kind == MD_SCROLL) {
        const auto at = MAKELPARAM(logical.x, logical.y);
        if (a && !PostMessageW(target, WM_MOUSEWHEEL, MAKEWPARAM(flags, (short)a), at))
            return 0;
        return !b || PostMessageW(target, WM_MOUSEHWHEEL, MAKEWPARAM(flags, (short)b), at);
    }
    POINT client{logical.x - origin.x, logical.y - origin.y};
    auto xy = MAKELPARAM(client.x, client.y);
    if (kind == MD_MOVE) {
        if (route.hover != target)
            controller::leave(route);
        route.hover = target;
        return PostMessageW(target, WM_MOUSEMOVE, flags, xy);
    }
    if (kind != MD_BUTTON || a < 0 || a > 2)
        return 0;
    static constexpr UINT down[] = {WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN};
    static constexpr UINT up[] = {WM_LBUTTONUP, WM_RBUTTONUP, WM_MBUTTONUP};
    static constexpr UINT dbl[] = {WM_LBUTTONDBLCLK, WM_RBUTTONDBLCLK, WM_MBUTTONDBLCLK};
    UINT msg = b ? down[a] : up[a];
    if (b) {
        // A browser can draw every field inside one top-level HWND. Prime
        // its visual activation without transferring the OS foreground.
        if (browser && a == 0 && !edit::browser.ready(s, root, root))
            return 0;
        // Some custom-drawn controls build their hover state before down.
        if (route.hover != target)
            controller::leave(route);
        route.hover = target;
        const int mask = a == 0 ? MK_LBUTTON : a == 1 ? MK_RBUTTON : MK_MBUTTON;
        if (!PostMessageW(target, WM_MOUSEMOVE, flags & ~mask, xy))
            return 0;
        const DWORD when = GetTickCount();
        if (route.lastClick == target && route.lastButton == a &&
            when - route.lastTime < GetDoubleClickTime() &&
            abs(pos.x - route.down.x) < GetSystemMetrics(SM_CXDOUBLECLK) &&
            abs(pos.y - route.down.y) < GetSystemMetrics(SM_CYDOUBLECLK) &&
            (GetClassLongPtrW(target, GCL_STYLE) & CS_DBLCLKS))
            msg = dbl[a];
        route.keyboard = route.keyboardRoot = browser ? root : nullptr;
        route.grab = target;
        route.projected = projected;
        route.lastClick = target;
        route.down = pos;
        route.lastButton = a;
        route.lastTime = msg == dbl[a] ? 0 : when;
    } else if (!held) {
        route.grab = nullptr;
        route.projected = false;
    }
    if (PostMessageW(target, msg, flags, xy))
        return 1;
    if (projected)
        controller::cancel(route);
    return 0;
}

int md_target(MdSource s, MdPoint pos, int kind, int a, int b, int held, const char *utf8) {
    return dispatchTarget(s, pos, kind, a, b, held, utf8, nullptr);
}

int md_context_release(MdSource s, MdPoint local, MdPoint *at) {
    return dispatchTarget(s, local, MD_BUTTON, 1, 0, 0, nullptr, at);
}

void md_forget(MdSource s) {
    md_end_edit(s);
    if (md_display_source(s))
        setPlaced(s, false);
    extension::cancelSource(s);
    md_end_interaction(s);
    if (auto *route = findRoute(s); route && route->root == checked(s))
        controller::cancel(*route);
    routes.erase(identity(s));
}

int md_unlocked() {
    HDESK desk = OpenInputDesktop(0, FALSE, DESKTOP_READOBJECTS);
    if (!desk)
        return 0;
    wchar_t name[128]{};
    DWORD len = 0;
    const bool ok = GetUserObjectInformationW(desk, UOI_NAME, name, sizeof name, &len) != FALSE;
    CloseDesktop(desk);
    return ok && _wcsicmp(name, L"Default") == 0;
}

void md_shortcut(int key, int mods) {
    std::vector<INPUT> list;
    auto add = [&](WORD vk, WORD scan, DWORD flags) {
        INPUT in{};
        in.type = INPUT_KEYBOARD;
        in.ki.wVk = vk;
        in.ki.wScan = scan;
        in.ki.dwFlags = flags;
        list.push_back(in);
    };
    if (key) {
        auto vk = (WORD)winKey(key);
        if (!vk)
            return;
        WORD control = (mods & (MD_PRIMARY | MD_CTRL)) ? VK_CONTROL : 0;
        WORD shift = (mods & MD_SHIFT) ? VK_SHIFT : 0;
        WORD alt = (mods & MD_ALT) ? VK_MENU : 0;
        auto send = [&](WORD k, DWORD flag) {
            if (k)
                add(k, (WORD)MapVirtualKeyW(k, MAPVK_VK_TO_VSC),
                    flag | ((k >= VK_PRIOR && k <= VK_DELETE) ? KEYEVENTF_EXTENDEDKEY : 0));
        };
        send(control, 0);
        send(alt, 0);
        send(shift, 0);
        send(vk, 0);
        send(vk, KEYEVENTF_KEYUP);
        send(shift, KEYEVENTF_KEYUP);
        send(alt, KEYEVENTF_KEYUP);
        send(control, KEYEVENTF_KEYUP);
    }
    if (!list.empty())
        SendInput((UINT)list.size(), list.data(), sizeof(INPUT));
}

#include "recovery.hpp"

// Send scan codes to the active input desktop. Let Windows choose the
// foreground application's keyboard layout, IME, candidate window and repeat.
void md_physical(int code, int down) {
    if (code <= 1 || code >= 0x200)
        return;
    // Command is the primary editing modifier on the Mac keyboard.
    if (code == 0x15b || code == 0x15c)
        code = code == 0x15b ? 0x1d : 0x11d;
    INPUT e{};
    e.type = INPUT_KEYBOARD;
    e.ki.wScan = WORD(code & 255);
    e.ki.dwFlags =
        KEYEVENTF_SCANCODE | ((code & 256) ? KEYEVENTF_EXTENDEDKEY : 0) | (down ? 0 : KEYEVENTF_KEYUP);
    SendInput(1, &e, sizeof e);
}
