// Offline Win32 viewer model. Run the real window procedure and placement
// code against a fake HWND. The test creates no window and sends no input.
#include <windows.h>
#include <windowsx.h>
#include <mmsystem.h>
#include <imm.h>
#include <d2d1_1.h>
#include <dwmapi.h>
#include <algorithm>
#include <cassert>
#include <cstdio>
#include <string>
#include <cwchar>
#include <vector>
#include "../../src/native/native.h"

namespace model {
const HWND viewer = reinterpret_cast<HWND>(uintptr_t(0x5050));
const HWND pad = reinterpret_cast<HWND>(uintptr_t(0x6060));
const HWND origin = reinterpret_cast<HWND>(uintptr_t(0x7070));
const HWND menuPopup = reinterpret_cast<HWND>(uintptr_t(0x7071));
const HWND sibling = reinterpret_cast<HWND>(uintptr_t(0x7072));
HWND foreground = pad;
HWND focus{};
unsigned committed = 0, discarded = 0;
unsigned resumedEditing = 0;
POINT composingAt{}, candidatesAt{};
int caretSize = 0;
POINT systemCaret{};

BOOL startCaret(HWND h, HBITMAP, int width, int height) {
    assert(h == viewer && width == 1 && height > 0 && focus == viewer && foreground == viewer &&
           !caretSize);
    caretSize = height;
    return TRUE;
}

BOOL moveCaret(int x, int y) {
    assert(caretSize && focus == viewer && foreground == viewer);
    systemCaret = {x, y};
    return TRUE;
}

BOOL stopCaret() {
    assert(caretSize);
    caretSize = 0;
    return TRUE;
}

HIMC context(HWND h) {
    assert(h == viewer);
    return reinterpret_cast<HIMC>(h);
}

LONG composition(HIMC im, DWORD kind, void *out, DWORD capacity) {
    const wchar_t value[] = L"窗口🙂";
    constexpr DWORD n = sizeof(value) - sizeof(wchar_t);
    assert(im == context(viewer) && kind == GCS_RESULTSTR);
    if (out) {
        assert(capacity == n);
        memcpy(out, value, n);
    }
    return n;
}

BOOL discard(HIMC im, DWORD action, DWORD type, DWORD) {
    assert(im == context(viewer) && action == NI_COMPOSITIONSTR && type == CPS_CANCEL);
    ++discarded;
    return TRUE;
}

HWND captured{};
bool menu = false, xamlPopup = false;

HWND relativeWindow(HWND w, UINT kind) {
    if (kind == GW_OWNER && w == menuPopup)
        return origin;
    return (xamlPopup && kind == GW_HWNDPREV && w == origin) ? menuPopup : nullptr;
}

int windowClass(HWND w, wchar_t *name, int size) {
    assert(w == menuPopup && size > 40);
    return swprintf_s(name, size, L"Xaml_WindowedPopupClass");
}

bool busy = false, denied = false, locked = false, noFocus = false;
int buttons = 0;
unsigned remembered = 0;

BOOL guiInfo(DWORD thread, LPGUITHREADINFO info) {
    assert(thread == 1 && info);
    if (menu) {
        info->flags = GUI_INMENUMODE;
        info->hwndMenuOwner = origin;
    }
    if (busy)
        info->hwndCapture = origin;
    return TRUE;
}

LPARAM extra{};
POINT position{};
ULONGLONG tick = 4000;
unsigned rebases = 0;

SHORT keyState(int key) {
    assert(key == VK_ESCAPE);
    return 0;
}

constexpr RECT entire{-2560, 0, 2560, 1440};
RECT clippedArea = entire;

BOOL clip(const RECT *r) {
    clippedArea = r ? *r : entire;
    // Reproduce the Windows rule that confinement moves a cursor that
    // was outside the requested rectangle to the closest point inside.
    if (r) {
        position.x = std::clamp(position.x, r->left, r->right - 1);
        position.y = std::clamp(position.y, r->top, r->bottom - 1);
    }
    return TRUE;
}

LONG_PTR styleOf(HWND w, int index) {
    return (w == menuPopup && index == GWL_STYLE) ? WS_POPUP : 0;
}

DWORD owner(HWND w, LPDWORD pid) {
    if (pid)
        *pid = (w == origin || w == menuPopup || w == sibling) ? 23 : 54;
    return 1;
}

bool visible = false, minimized = false, topmost = false;
unsigned titles = 0, full = 0, fast = 0, front = 0, raised = 0, wakes = 0;
MdRect current{};

struct Note {
    int kind, value;
};

std::vector<Note> events;

BOOL text(HWND h, const wchar_t *s) {
    assert(h == viewer && s && *s);
    titles++;
    return TRUE;
}

BOOL place(HWND h, HWND z, int x, int y, int w, int hgt, UINT flags) {
    assert(h == viewer && (flags & SWP_NOACTIVATE) && (flags & SWP_NOOWNERZORDER));
    if (flags & SWP_NOSIZE) {
        assert(visible && !minimized && (flags & SWP_NOZORDER) && (flags & SWP_NOSENDCHANGING));
        ++fast;
    } else {
        assert(w > 0 && hgt > 0);
        current.w = w;
        current.h = hgt;
        if (!(flags & SWP_NOZORDER)) {
            assert(z == HWND_TOPMOST || z == HWND_NOTOPMOST);
            topmost = z == HWND_TOPMOST;
        }
        ++full;
    }
    current.x = x;
    current.y = y;
    if (flags & SWP_SHOWWINDOW)
        visible = true;
    return TRUE;
}

BOOL show(HWND h, int how) {
    assert(h == viewer);
    if (how == SW_MINIMIZE)
        minimized = true;
    else if (how == SW_SHOWNOACTIVATE) {
        minimized = false;
        ++wakes;
    } else if (how == SW_HIDE)
        visible = false;
    else
        assert(false);
    return TRUE;
}

BOOL bring(HWND h) {
    assert(h == viewer);
    raised++;
    return TRUE;
}

unsigned restoredPad = 0;

BOOL activate(HWND h) {
    if (h == pad) {
        restoredPad++;
        if (denied)
            return FALSE;
        foreground = pad;
        return TRUE;
    }
    assert(h == viewer);
    front++;
    return TRUE;
}

LRESULT fallback(HWND, UINT, WPARAM, LPARAM) {
    return 32;
}

BOOL toScreen(HWND, LPPOINT) {
    return TRUE;
}
} // namespace model

static int expectedViewer = MD_VIEW;

void md_emit(int which, int kind, int value, int, int, int, const char *valueText) {
    if (kind == MD_TEXT) {
        assert(which == MD_VIEW && valueText && std::string(valueText) == "窗口🙂");
        ++model::committed;
    } else if (kind == MD_PHYSICAL || kind == MD_PAUSE_KEYS)
        assert(which == MD_PAD);
    else
        assert(which == expectedViewer);
    model::events.push_back({kind, value});
}

static unsigned unexpectedCalls = 0;

void md_poll_pointer() {
    ++unexpectedCalls;
}

void md_place_cursor(MdPoint) {
    ++unexpectedCalls;
}

int md_unlocked() {
    return !model::locked;
}

int md_windows_slot(MdRect *r) {
    *r = {-2560, 0, 2560, 1440};
    return 1;
}

int md_slot_active(MdRect) {
    return 1;
}

void md_menu_point(MdSource, MdPoint) {
}

int md_display_source(MdSource src) {
    return src.pid == 23 && src.window == 0x7070;
}

int md_bounds_of(MdSource src, MdRect *r) {
    *r = {-1900, 310, 1000, 780};
    return md_display_source(src);
}

int md_over_source(MdSource, MdPoint) {
    ++unexpectedCalls;
    return 1;
}

int md_buttons() {
    return model::buttons;
}

void md_remember_focus(MdSource s) {
    assert(s.window == 0x7070 && s.pid == 23 && model::foreground == model::origin);
    ++model::remembered;
}

void md_resume_edit(MdSource s) {
    assert(s.window == 0x7070 && s.pid == 23 && model::foreground == model::pad);
    ++model::resumedEditing;
}

void md_end_edit(MdSource) {
}

MdScreen md_display() {
    return {2560, 1440, 1250, {0, 0, 2560, 1380}};
}

#define SetWindowTextW model::text
#define SetWindowPos model::place
#define IsIconic(h) (model::minimized)
#define IsWindowVisible(h) (model::visible)
#define IsZoomed(h) FALSE
#define ShowWindow model::show
#define SetForegroundWindow model::activate
#define BringWindowToTop model::bring
#define DefWindowProcW model::fallback
#define ClientToScreen model::toScreen
#define D2D1CreateFactory(...) E_FAIL
#define GetCapture() model::captured
#define SetCapture(hwnd) (model::captured = (hwnd))
#define ReleaseCapture() (model::captured = nullptr)
#define GetMessageExtraInfo() model::extra
#define GetForegroundWindow() model::foreground
#define GetFocus() model::focus
#define CreateCaret model::startCaret
#define SetCaretPos model::moveCaret
#define DestroyCaret model::stopCaret
#define ImmGetContext model::context
#define ImmReleaseContext(...) TRUE
#define ImmSetCompositionWindow(im, f) ((void)(model::composingAt = (f)->ptCurrentPos))
#define ImmSetCandidateWindow(im, c) ((void)(model::candidatesAt = (c)->ptCurrentPos))
#define ImmGetCompositionStringW model::composition
#define ImmNotifyIME model::discard
#define GetWindowThreadProcessId model::owner
#define GetGUIThreadInfo model::guiInfo
#define GetWindowLongPtrW model::styleOf
#define GetWindow model::relativeWindow
#define GetClassNameW model::windowClass

static HRESULT popupAttributes(HWND h, DWORD tag, PVOID, DWORD) {
    assert(h == model::menuPopup && tag == DWMWA_CLOAKED);
    return E_FAIL;
}

#define DwmGetWindowAttribute popupAttributes
#define GetAncestor(w, kind) (w)
#define GetTickCount64() model::tick
#define GetCursorPos(p) (*(p) = model::position, TRUE)
#define SetCursorPos(x, y) (model::rebases++, model::position = POINT{x, y}, TRUE)
#define ClipCursor model::clip
#define GetSystemMetrics(i)                                                                            \
    ((i) == SM_XVIRTUALSCREEN    ? model::entire.left                                                  \
     : (i) == SM_YVIRTUALSCREEN  ? model::entire.top                                                   \
     : (i) == SM_CXVIRTUALSCREEN ? model::entire.right - model::entire.left                            \
                                 : model::entire.bottom - model::entire.top)
#define GetClipCursor(p) (*(p) = model::clippedArea, TRUE)
#define SetFocus(h) (model::noFocus ? nullptr : (model::focus = (h)))
#define InvalidateRect(...) TRUE
#define GetAsyncKeyState model::keyState
#include "../../src/native/windows/surface.cpp"

static void testButtonOrigin() {
    using namespace model;
    const LPARAM point = MAKELPARAM(170, 125);
    assert(surface->phase == MD_WINDOW && !captured && events.empty());
    for (auto marker : {LPARAM(0), LPARAM(MD_OWN_POINTER), LPARAM(33)}) {
        extra = marker;
        int expected = marker == MD_OWN_POINTER ? MD_RELAY_BUTTON : MD_BUTTON;
        for (auto down : {WM_LBUTTONDOWN, WM_LBUTTONDBLCLK, WM_RBUTTONDOWN, WM_MBUTTONDOWN}) {
            int index = (down - WM_LBUTTONDOWN) / 3;
            windowProc(viewer, down, 0, point);
            assert(captured == viewer && surface->held == (1 << index));
            windowProc(viewer, WM_LBUTTONUP + 3 * index, 0, point);
            assert(!captured && !surface->held && events.size() == 2);
            for (auto e : events)
                assert(e.kind == expected && e.value == index);
            events.clear();
        }
    }
    extra = 0;
    puts(
        "Win viewer: local and returned clicks, double clicks, right and middle buttons distinguished");
}

static void testFocusReturn() {
    using namespace model;
    st.pad = pad;
    st.active = true;
    st.focused = true;
    st.started = 1;
    st.anchor = {1280, 1300};
    st.limit = {1135, 1270, 1425, 1330};
    st.source = {0x7070, 23};
    for (auto p : {POINT{-1900, 500}, POINT{3077, 311}, POINT{1130, -615}, POINT{210, 2140}}) {
        st.interacted = tick;
        st.lost = tick;
        st.focused = false;
        st.clipped = false;
        clippedArea = entire;
        foreground = origin;
        position = p;
        auto delta = md_delta();
        assert(!delta.x && !delta.y);
        foreground = pad;
        position = p;
        tick += 12;
        delta = md_delta();
        assert(!delta.x && !delta.y && st.clipped);
        assert(position.x == st.anchor.x && position.y == st.anchor.y);
        for (int sign : {-1, 1}) {
            position.x += 3 * sign;
            position.y -= 5 * sign;
            tick += 4;
            delta = md_delta();
            assert(delta.x == 3 * sign && delta.y == -5 * sign);
        }
        tick += 2500;
    }
    assert(rebases == 8);
    unsigned before = rebases;
    for (int n = 0; n < 1000; n++) {
        int dx = n < 500 ? 1 : -1;
        position.x += dx;
        position.y += (n % 2 ? 1 : -1);
        auto delta = md_delta();
        assert(delta.x == dx && delta.y == (n % 2 ? 1 : -1));
    }
    assert(rebases - before <= 15);
    printf("1000 small moves, exact deltas, %u cursor recenters\n", rebases - before);
    puts("Win control focus: four virtual display directions, zero false travel, eight exact following "
         "moves");
    assert(original(origin) && original(menuPopup) && !original(sibling));
    foreground = menuPopup;
    st.focused = false;
    st.clipped = false;
    clippedArea = entire;
    st.interacted = st.lost = tick;
    st.requested = false;
    menu = true;
    for (int i = 0; i < 40; i++) {
        tick += 35;
        auto d = md_delta();
        assert(!d.x && !d.y && !restoredPad && st.active && !st.focused);
    }
    menu = false;
    foreground = origin;
    md_delta();
    assert(restoredPad == 1 && foreground == pad);
    md_delta();
    assert(st.focused && st.clipped && !st.lost);
    extra = MD_OWN_POINTER;
    for (auto msg : {WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP}) {
        assert(windowProc(pad, msg, 0, 0) == 0);
    }
    extra = 0;
    puts("Win source: verified owner popups keep focus, unrelated siblings excluded, no duplicate "
         "button events");
}

static void testViewerIme() {
    using namespace model;
    foreground = focus = viewer;
    assert(md_view_focused());
    md_view_caret({70, 105, 1, 23});
    assert(caretSize == 23 && systemCaret.x == 70 && systemCaret.y == 105);
    windowProc(viewer, WM_IME_STARTCOMPOSITION, 0, 0);
    assert(composingAt.x == 70 && composingAt.y == 105 && candidatesAt.x == 70 &&
           candidatesAt.y == 128);
    md_view_caret({30, 142, 1, 26});
    assert(caretSize == 26 && systemCaret.x == 30 && systemCaret.y == 142);
    windowProc(viewer, WM_IME_NOTIFY, IMN_OPENCANDIDATE, 0);
    assert(surface->composing && composingAt.x == 30 && composingAt.y == 142 && candidatesAt.y == 168);
    md_view_caret({-1, 32, 1, 9});
    md_view_caret({8000, 84, 1, 21});
    assert(candidatesAt.y == 168 && candidatesAt.x == 30);
    windowProc(viewer, WM_IME_COMPOSITION, 0, GCS_COMPSTR);
    assert(surface->composing && !committed && events.empty());
    assert(!windowProc(viewer, WM_IME_COMPOSITION, 0, GCS_RESULTSTR));
    windowProc(viewer, WM_IME_ENDCOMPOSITION, 0, 0);
    assert(!surface->composing && committed == 1 && events.size() == 1);
    windowProc(viewer, WM_IME_STARTCOMPOSITION, 0, 0);
    focus = nullptr;
    windowProc(viewer, WM_KILLFOCUS, 0, 0);
    assert(!md_view_focused() && !surface->composing && discarded == 1);
    md_view_caret({129, 20, 1, 23});
    assert(!caretSize && surface->insertion.x == 30 && surface->insertion.y == 142);
    windowProc(viewer, WM_IME_COMPOSITION, 0, GCS_RESULTSTR);
    windowProc(viewer, WM_CHAR, 'x', 0);
    foreground = pad;
    focus = viewer;
    windowProc(viewer, WM_IME_COMPOSITION, 0, GCS_RESULTSTR);
    assert(committed == 1 && events.size() == 2 && events.back().kind == MD_BLUR);
    events.clear();
    puts("Win IME: pending composition private, Unicode committed once, late text after blur rejected");
}

static void testDirectKeyboard() {
    using namespace model;
    st.direct = true;
    st.clipped = false;
    st.focused = false;
    foreground = origin;
    position = {-1600, 740};
    unsigned prior = restoredPad, oldWarps = rebases;
    remembered = resumedEditing = 0;
    buttons = 1;
    md_delta();
    buttons = 0;
    busy = true;
    md_delta();
    busy = false;
    menu = true;
    md_delta();
    menu = false;
    locked = true;
    md_delta();
    locked = false;
    foreground = menuPopup;
    md_delta();
    assert(!remembered && !resumedEditing && restoredPad == prior);
    foreground = origin;
    md_delta();
    md_delta();
    assert(remembered == 1 && restoredPad == prior + 1 && foreground == pad && st.focused);
    assert(resumedEditing == 1);
    assert(st.direct && !st.clipped && oldWarps == rebases && position.x == -1600 && position.y == 740);
    foreground = origin;
    st.focused = false;
    denied = true;
    for (int i = 0; i < 200; i++) {
        tick += 10;
        md_delta();
    }
    assert(st.direct && !st.clipped && oldWarps == rebases && restoredPad == prior + 9 && !st.focused);
    assert(resumedEditing == 1);
    denied = false;
    buttons = 1;
    md_delta();
    buttons = 0;
    md_delta();
    md_delta();
    assert(st.focused && foreground == pad && remembered == 10 && !st.clipped);
    assert(resumedEditing == 2);
    events.clear();
    windowProc(pad, WM_KEYDOWN, 'N', 0x31 << 16);
    windowProc(pad, WM_CHAR, 'n', 0);
    windowProc(pad, WM_KEYUP, 'N', 0x31 << 16);
    assert(events.size() == 2 && events[0].kind == MD_PHYSICAL && events[1].kind == MD_PHYSICAL);
    assert(events[0].value == 0x31 && events[1].value == 0x31 && committed == 1);
    puts("Win direct keyboard: verified release only, no rebase or clip, bounded foreground retries");
}

static void testInitialKeyboard() {
    using namespace model;
    // The foreground request at the seam can still be pending when the
    // first mouse-down arrives. Do not depend on a prior WM_KILLFOCUS.
    st.direct = false;
    st.focused = false;
    st.clipped = false;
    st.keyboard = {};
    st.lost = 0;
    st.started = st.interacted = tick;
    st.source = {0x7070, 23};
    position = st.anchor;
    foreground = focus = origin;
    const auto prior = restoredPad;
    buttons = 1;
    md_delta();
    tick += 70;
    md_delta();
    assert(!st.focused && restoredPad == prior);
    buttons = 0;
    md_delta();
    assert(padHasKeys() && st.focused && restoredPad == prior + 1);
    assert(!st.lost && !st.keyboard.pending.window);
    st.direct = true;
    puts("Win first click: keyboard acquired on release before any prior foreground notification");
}

static void testDelayedKeyboard() {
    using namespace model;
    const unsigned initial = resumedEditing, moved = rebases;
    const auto before = restoredPad;
    events.clear();
    foreground = focus = origin;
    windowProc(pad, WM_KILLFOCUS, WPARAM(origin), 0);
    assert(!st.focused && events.size() == 1 && events.back().kind == MD_PAUSE_KEYS);
    denied = true;
    for (int i = 0; i < 22; ++i) {
        tick += 10;
        md_delta();
    }
    assert(restoredPad > before + 3 && !st.focused && resumedEditing == initial);
    denied = false;
    noFocus = true;
    tick += 280;
    md_delta();
    assert(foreground == pad && !st.focused && resumedEditing == initial);
    windowProc(pad, WM_KEYDOWN, 'N', 0x31 << 16);
    assert(events.size() == 1);
    noFocus = false;
    md_delta();
    md_delta();
    assert(st.focused && padHasKeys() && resumedEditing == initial + 1);
    assert(st.direct && !st.clipped && rebases == moved);

    // A late activation needs to finish even when no further mouse input arrives.
    foreground = focus = origin;
    denied = true;
    md_delta();
    foreground = focus = pad;
    denied = false;
    md_delta();
    assert(st.focused && resumedEditing == initial + 2);

    // A late notification for an ended transfer cannot resume the next field.
    foreground = focus = origin;
    denied = true;
    md_delta();
    assert(st.keyboard.pending.window);
    md_interacting({});
    foreground = focus = pad;
    denied = false;
    md_delta();
    assert(!st.keyboard.pending.window && resumedEditing == initial + 2);
    puts("Win delayed keyboard: foreground and focus verified independently, late and stale returns "
         "passed");
}

static void testSiblingReturn() {
    using namespace model;
    events.clear();
    st.direct = st.active = true;
    foreground = focus = origin;
    const MdSource src{0x7070, 23};
    tick += 1100;
    st.keyboard = {};
    md_interacting(src);
    const auto before = restoredPad;
    st.pointed = src;
    buttons = MD_RIGHT;
    assert(!st.confined);
    md_delta();
    buttons = 0;
    tick += 105;
    md_delta();
    assert(!md_pad_menu(src));
    assert(foreground == origin && restoredPad == before);
    xamlPopup = true;
    tick += 200;
    md_delta();
    assert(md_pad_menu(src) && !md_pad_menu({0x7072, 23}));
    assert(foreground == origin && restoredPad == before);
    xamlPopup = false;
    tick += 50;
    md_delta();
    assert(!md_pad_menu(src));
    assert(foreground == pad && restoredPad == before + 1);
    st.pointed = {};
    md_interacting({0x7072, 23});
    const auto previousEdits = resumedEditing;
    foreground = origin;
    md_delta();
    assert(foreground == pad && restoredPad == before + 2);
    assert(resumedEditing == previousEdits);
    for (auto e : events)
        assert(e.kind != MD_BLUR);
    tick += 720;
    foreground = origin;
    expectedViewer = MD_PAD;
    md_delta();
    expectedViewer = MD_VIEW;
    assert(!events.empty() && events.back().kind == MD_BLUR);
    foreground = pad;
    events.clear();
    st.direct = false;
    md_interacting(src);
    puts("Win focus: delayed sibling activation, expired owner and asynchronous XAML menu passed");
}

static void testConfinedContent() {
    using namespace model;
    foreground = focus = pad;
    st.focused = st.active = true;
    st.clipped = st.direct = false;
    st.anchor = {1280, 1300};
    clippedArea = entire;
    const MdSource src{0x7070, 23};
    md_interacting({0x7072, 23});
    assert(md_direct_begin(src, {-1600, 740}));
    md_delta();
    assert(st.pointed.window == src.window && st.source.window == 0x7072);
    buttons = MD_LEFT;
    md_delta();
    assert(st.source.window == src.window);
    buttons = 0;
    md_delta();
    assert(md_direct_end() && !st.pointed.window);
    puts("Win hover: retained editor through hover, activated new source only at press");
    assert(md_direct_begin(src, {-1600, 740}));
    buttons = MD_RIGHT;
    foreground = focus = origin;
    md_delta();
    tick += 710;
    buttons = 0;
    md_delta();
    tick += 240;
    md_delta();
    assert(foreground == origin && md_context_active(src));
    assert(!md_context_active({0x7072, 23}));
    xamlPopup = true;
    tick += 60;
    md_delta();
    assert(foreground == origin && md_context_active(src));
    tick += 600;
    assert(md_context_active(src));
    xamlPopup = false;
    tick += 30;
    md_delta();
    assert(foreground == pad && !md_context_active(src));
    assert(md_direct_end() && !md_context_active(src));
    // A delayed menu can take keyboard focus after we left the source.
    // The physical pointer must still be on the controller at this point.
    assert(st.clipped && EqualRect(&clippedArea, &st.limit));
    foreground = focus = origin;
    menu = true;
    windowProc(pad, WM_KILLFOCUS, 0, 0);
    assert(st.clipped && EqualRect(&clippedArea, &st.limit));
    clippedArea = entire;
    md_delta();
    assert(EqualRect(&clippedArea, &st.limit));
    menu = false;
    foreground = focus = pad;
    md_delta();
    assert(st.focused && st.clipped);
    assert(md_direct_begin(src, {-1600, 740}));
    clippedArea = entire;
    md_delta();
    assert(EqualRect(&clippedArea, &st.sourceLimit));
    assert(md_direct_end());
    releaseClip();
    puts("Win menu: controller and source confinement survived delayed activation");
    puts("Win menu: long right press, delayed appearance, exact owner and dismissal passed");
    for (int i = 0; i < 64; i++) {
        assert(md_direct_begin(src, {-1600, 740}));
        assert(st.confined && md_direct_active());
        assert(position.x == -1600 && position.y == 740);
        assert(clippedArea.left == -1896 && clippedArea.right == -904);
        assert(clippedArea.top == 314 && clippedArea.bottom == 1086);
        auto delta = md_delta();
        assert(delta.x == 0 && delta.y == 0 && position.x == -1600);
        assert(md_direct_end());
        assert(!st.confined && !md_direct_active() && st.clipped && EqualRect(&clippedArea, &st.limit));
        assert(position.x == 1280 && position.y == 1300);
    }
    const auto before = rebases;
    assert(!md_direct_begin(src, {12, 14}));
    assert(rebases == before);
    assert(!st.confined && !st.direct && position.x == 1280);
    assert(md_direct_begin(src, {-1600, 740}));
    RECT foreign = {-1780, 600, -1100, 920};
    clippedArea = foreign;
    assert(md_direct_end());
    assert(EqualRect(&clippedArea, &foreign));
    clippedArea = entire;
    puts("Win native pointer: 64 hover visits, clip bounds, no jump and foreign clip preserved");
}

int main() {
    using namespace model;
    surface->view = viewer;
    const char *title = "Blank";
    md_view_position({-300, 55, 700, 460}, MD_TRANSIT, title);
    assert(visible && topmost && !front && !raised && full == 1);
    assert(windowProc(viewer, WM_NCHITTEST, 0, 0) == HTTRANSPARENT);
    assert(windowProc(viewer, WM_MOUSEACTIVATE, 0, 0) == MA_NOACTIVATE);
    for (int i = 1; i <= 256; i++)
        md_view_position({i - 300, 55, 700, 460}, MD_TRANSIT, title);
    assert(fast == 256 && full == 1 && titles == 1 && current.x == -44);
    md_view_position({180, 55, 700, 460}, MD_DROP, title);
    assert(!topmost && surface->phase == MD_WINDOW && raised == 1 && front == 1 && full == 2);
    for (int i = 1; i <= 256; i++)
        md_view_position({i + 180, 55, 700, 460}, MD_WINDOW, title);
    assert(fast == 512 && raised == 1 && front == 1 && titles == 1);
    testButtonOrigin();
    testViewerIme();
    md_view_position({450, 55, 810, 510}, MD_WINDOW, title);
    assert(current.w == 810 && current.h == 510 && full == 3 && front == 1);
    md_view_minimize();
    assert(minimized);
    windowProc(viewer, WM_SIZE, SIZE_MINIMIZED, 0);
    windowProc(viewer, WM_SIZE, SIZE_MINIMIZED, 0);
    assert(events.size() == 1 && events[0].kind == MD_MINIMIZED && events[0].value == 1);
    unsigned char frame[16] = {};
    md_view_pixels(frame, 2, 2);
    frame[0] = 95;
    md_view_pixels(frame, 2, 2);
    assert(surface->renderer.minimized.size() == sizeof(frame) &&
           surface->renderer.minimized.front() == 95);
    assert(windowProc(viewer, WM_SYSCOMMAND, SC_MAXIMIZE, 0) == 0);
    assert(events.size() == 2 && events[1].kind == MD_ZOOM && events[1].value == 1);
    md_view_position({0, 0, 2560, 1380}, MD_DROP, title);
    assert(!minimized && wakes == 1 && !surface->iconic && surface->renderer.minimized.empty());
    assert(windowProc(viewer, WM_SYSCOMMAND, SC_RESTORE, 0) == 0);
    assert(events.size() == 3 && events.back().kind == MD_ZOOM && events.back().value == 2);
    md_view_minimize();
    windowProc(viewer, WM_SIZE, SIZE_MINIMIZED, 0);
    minimized = false;
    windowProc(viewer, WM_SIZE, SIZE_RESTORED, 0);
    windowProc(viewer, WM_SIZE, SIZE_RESTORED, 0);
    assert(events.size() == 5 && events.back().kind == MD_MINIMIZED && !events.back().value);
    md_view_hide();
    assert(!visible);
    md_view_position({100, 90, 2560, 1380}, MD_TRANSIT, "Next");
    assert(visible && topmost && titles == 2 && full == 5 && !unexpectedCalls);
    printf("Win viewer: 512 position-only moves, one caption, drop, minimize, maximize, taskbar "
           "restore and new view passed\n");
    testFocusReturn();
    testDirectKeyboard();
    testInitialKeyboard();
    testDelayedKeyboard();
    testConfinedContent();
    testSiblingReturn();

    // A nested message may belong to a sibling HWND. Its event must carry
    // its own transfer number and must not change the caller's selection.
    HWND otherView = reinterpret_cast<HWND>(uintptr_t(0x7070));
    windows[8].view = otherView;
    windows[8].token = 8;
    expectedViewer = 8;
    auto *selected = surface;
    assert(windowProc(otherView, WM_CLOSE, 0, 0) == 0);
    assert(events.back().kind == MD_DISMISS && surface == selected);
    expectedViewer = MD_VIEW;
    windows.erase(8);
    printf("Win viewer: sibling events retain their own token and restore selection\n");
}
