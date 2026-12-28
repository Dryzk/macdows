// The strip is an ordinary foreground window while the pointer is abroad.
// Only input delivered to our own windows is forwarded. No global key hooks.
#include "../native.h"
#include <windows.h>
#include <windowsx.h>
#include <mmsystem.h>
#include <imm.h>
#include <dwmapi.h>
#include <algorithm>
#include <atomic>
#include <iterator>
#include <string>
#include <map>
#include "renderer.hpp"
#include "wheel.hpp"
#include "owned_windows.hpp"

namespace {
std::atomic<bool> englishUi{false};
using macdows::Renderer;

struct State {
    HWND pad{}, prev{};
    POINT anchor{};
    POINT drift{};
    bool active = false, focused = false, closing = false, clipped = false;
    bool requested = false, direct = false;
    MdSource source{}, previousSource{}, pointed{};
    ULONGLONG previousUntil{}, recoverAt{}, menuUntil{}, checkMenuAt{};
    bool popupVisible = false, rightDown = false;
    ULONGLONG started{}, interacted{}, lost{};

    struct {
        MdSource pending{};
        ULONGLONG next{};
        unsigned attempt{};
    } keyboard;

    RECT limit{}, sourceLimit{};
    bool confined = false;
    WheelInput wheel;
};

thread_local State st;

struct Surface {
    HWND view{};
    int token = MD_VIEW;
    int phase = MD_TRANSIT;
    MdRect bounds{};
    std::string caption;
    bool iconic = false;
    bool composing = false, cancelling = false;
    POINT insertion{32, 44};
    int lineHeight = 20, caretHeight = 0;
    int held = 0, shape = MD_ARROW;
    wchar_t high = 0;
    Renderer renderer;
};

thread_local Surface standalone;
thread_local std::map<int, Surface> windows;
thread_local Surface *surface = &standalone;

Surface *lookupSurface(HWND h) {
    if (!h)
        return nullptr;
    if (h == standalone.view)
        return &standalone;
    for (auto &entry : windows)
        if (entry.second.view == h)
            return &entry.second;
    return nullptr;
}

// SetForegroundWindow and ShowWindow can synchronously dispatch messages
// to a sibling. Always restore the caller's selected surface on return.
struct DispatchSurface {
    Surface *previous = surface;

    explicit DispatchSurface(HWND h) {
        if (h != st.pad && h != surface->view)
            if (auto *owner = lookupSurface(h))
                surface = owner;
    }

    ~DispatchSurface() { surface = previous; }
};

// Windows input services can also ask for the focused HWND's system
// caret. Keep it hidden: the frame already contains the real Mac caret.
void forgetCaret() {
    if (surface->caretHeight) {
        DestroyCaret();
        surface->caretHeight = 0;
    }
}

void updateCaret() {
    if (!md_view_focused())
        return;
    if (surface->caretHeight != surface->lineHeight) {
        forgetCaret();
        if (!CreateCaret(surface->view, nullptr, 1, surface->lineHeight))
            return;
        surface->caretHeight = surface->lineHeight;
    }
    SetCaretPos(surface->insertion.x, surface->insertion.y);
}

void cancelComposition() {
    forgetCaret();
    surface->high = 0;
    if (!surface->composing)
        return;
    surface->composing = false;
    surface->cancelling = true;
    if (auto im = ImmGetContext(surface->view)) {
        ImmNotifyIME(im, NI_COMPOSITIONSTR, CPS_CANCEL, 0);
        ImmReleaseContext(surface->view, im);
    }
    surface->cancelling = false;
}

bool original(HWND h) {
    if (!h || !st.source.window || !st.source.pid)
        return false;
    HWND expected = (HWND)(uintptr_t)st.source.window;
    DWORD pid = 0;
    return GetWindowThreadProcessId(expected, &pid) && pid == st.source.pid &&
           (GetAncestor(h, GA_ROOT) == expected || GetAncestor(h, GA_ROOTOWNER) == expected ||
            attached::secondary(expected, h));
}

// XAML menus may never set GUI_INMENUMODE. A transient, owned popup
// must receive its click before the controller regains keyboard focus.
bool ownedMenu(HWND root, bool allowPending = true) {
    auto now = GetTickCount64();
    bool waiting = allowPending && now < st.menuUntil;
    if (now < st.checkMenuAt)
        return st.popupVisible || waiting;
    st.checkMenuAt = now + 24;
    st.popupVisible = false;
    auto item = GetWindow(root, GW_HWNDPREV);
    for (int n = 0; item && n < 96; n++, item = GetWindow(item, GW_HWNDPREV)) {
        if (!attached::secondary(root, item) || !IsWindowVisible(item) || IsIconic(item))
            continue;
        if (!attached::menuClass(item))
            continue;
        DWORD cloaked{};
        if (SUCCEEDED(DwmGetWindowAttribute(item, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) && cloaked)
            continue;
        st.popupVisible = true;
        // Once a real popup has been seen, its dismissal wins immediately
        // over the initial wait for an asynchronous window to appear.
        st.menuUntil = now;
        break;
    }
    return st.popupVisible || waiting;
}

bool sourceMenu() {
    auto h = (HWND)(uintptr_t)st.source.window;
    if (!original(h))
        return false;
    if (ownedMenu(h))
        return true;
    GUITHREADINFO g{sizeof(g)};
    return GetGUIThreadInfo(GetWindowThreadProcessId(h, nullptr), &g) && (g.flags & GUI_INMENUMODE) &&
           g.hwndMenuOwner && original(g.hwndMenuOwner);
}

void positionComposition(HWND hwnd) {
    if (auto im = ImmGetContext(hwnd)) {
        COMPOSITIONFORM f{};
        f.dwStyle = CFS_POINT;
        f.ptCurrentPos = surface->insertion;
        ImmSetCompositionWindow(im, &f);
        CANDIDATEFORM c{};
        c.dwStyle = CFS_CANDIDATEPOS;
        c.ptCurrentPos = surface->insertion;
        c.ptCurrentPos.y += surface->lineHeight;
        ImmSetCandidateWindow(im, &c);
        ImmReleaseContext(hwnd, im);
    }
}

void releaseClip() {
    st.drift = {};
    RECT active{};
    if (st.clipped && GetClipCursor(&active) && EqualRect(&active, &st.limit))
        ClipCursor(nullptr);
    st.clipped = false;
}

void releaseSourceLimit() {
    RECT current{};
    if (st.confined && GetClipCursor(&current) && EqualRect(&current, &st.sourceLimit))
        ClipCursor(nullptr);
    st.confined = false;
}

// Foreground changes can clear a cursor clip. Only replace a missing
// clip, never an unrelated application's restriction.
bool unrestricted(RECT r) {
    const LONG left = GetSystemMetrics(SM_XVIRTUALSCREEN);
    const LONG top = GetSystemMetrics(SM_YVIRTUALSCREEN);
    return r.left == left && r.top == top && r.right == left + GetSystemMetrics(SM_CXVIRTUALSCREEN) &&
           r.bottom == top + GetSystemMetrics(SM_CYVIRTUALSCREEN);
}

void confinePad() {
    RECT current{};
    if (!st.active || st.direct || !GetClipCursor(&current))
        return;
    if (st.clipped && EqualRect(&current, &st.limit))
        return;
    st.clipped = false;
    POINT p{};
    if (unrestricted(current) && GetCursorPos(&p) && PtInRect(&st.limit, p))
        st.clipped = ClipCursor(&st.limit) != 0;
}

bool sourceBounds(MdSource src, MdPoint at, RECT &allowed) {
    MdRect rect{}, slot{};
    if (!md_windows_slot(&slot) || !md_slot_active(slot) || !md_display_source(src) ||
        md_bounds_of(src, &rect) != 1)
        return false;
    RECT frame{rect.x, rect.y, rect.x + rect.w, rect.y + rect.h};
    RECT area{slot.x, slot.y, slot.x + slot.w, slot.y + slot.h};
    if (!IntersectRect(&allowed, &frame, &area) || !PtInRect(&allowed, {at.x, at.y}))
        return false;
    // The corners of a rounded frame can hit the desktop. Keep enough
    // space to cross the viewer's six-pixel exit band on all four sides.
    RECT inside = allowed;
    InflateRect(&inside, -4, -4);
    if (PtInRect(&inside, {at.x, at.y}))
        allowed = inside;
    return true;
}

void checkSourceClip() {
    RECT current{};
    if (!st.confined || !GetClipCursor(&current) || EqualRect(&current, &st.sourceLimit) ||
        !unrestricted(current))
        return;
    POINT p{};
    RECT allowed{};
    if (!GetCursorPos(&p) || !PtInRect(&st.sourceLimit, p))
        return;
    MdPoint at{int(p.x), int(p.y)};
    if (sourceBounds(st.pointed, at, allowed) && EqualRect(&allowed, &st.sourceLimit) &&
        md_over_source(st.pointed, at))
        ClipCursor(&st.sourceLimit);
}

// Activation may complete after SetForegroundWindow returns. Check both
// pieces of state on this thread before advertising or forwarding keys.
bool padHasKeys() {
    return st.active && st.pad && GetForegroundWindow() == st.pad && GetFocus() == st.pad;
}

void pauseKeyboard(ULONGLONG now) {
    if (!st.lost)
        st.lost = now;
    if (!st.focused)
        return;
    // A context menu can own keyboard focus while the pointer is still
    // driving the peer. Only direct entry or stopping the pad releases it.
    st.focused = false;
    InvalidateRect(st.pad, nullptr, FALSE);
    md_emit(MD_PAD, MD_PAUSE_KEYS, 0, 0, 0, 0, nullptr);
}

bool finishKeyboardReturn() {
    if (GetForegroundWindow() != st.pad)
        return false;
    if (st.focused && GetFocus() == st.pad && !st.keyboard.pending.window)
        return true;
    if (GetFocus() != st.pad)
        SetFocus(st.pad);
    if (!padHasKeys())
        return false;
    const auto pending = st.keyboard.pending;
    st.keyboard = {};
    st.lost = 0;
    if (!st.focused) {
        st.focused = true;
        InvalidateRect(st.pad, nullptr, FALSE);
    }
    if (pending.window && pending.window == st.source.window && pending.pid == st.source.pid)
        md_resume_edit(pending);
    return true;
}

// A late activation can arrive from the window the pointer just left.
// Only bridge this short transition for the exact preceding live export.
// Never restore its editor or give a same-process sibling keyboard access.
bool returningFromPrevious(HWND h, ULONGLONG now) {
    const auto old = st.previousSource;
    if (!h || !old.window || h != (HWND)(uintptr_t)old.window || now >= st.previousUntil ||
        !md_display_source(old))
        return false;
    DWORD pid{};
    if (!GetWindowThreadProcessId(h, &pid) || pid != old.pid || !IsWindowVisible(h) || IsIconic(h))
        return false;
    pauseKeyboard(now);
    if (now < st.recoverAt || md_buttons() || !md_unlocked() || GetForegroundWindow() != h)
        return true;
    st.recoverAt = now + 50;
    GUITHREADINFO g{sizeof(g)};
    if (GetGUIThreadInfo(GetWindowThreadProcessId(h, nullptr), &g) && !g.hwndCapture &&
        !(g.flags & (GUI_INMOVESIZE | GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE))) {
        SetForegroundWindow(st.pad);
        finishKeyboardReturn();
    }
    return true;
}

// A click on a transferred application may activate its thread several
// frames after release. Retry without sleeping on the pointer thread.
// A fresh press or a change of source starts a separate handoff.
void resumeKeys(HWND h, ULONGLONG now) {
    static constexpr unsigned delays[] = {12, 24, 48, 90, 160, 280, 460, 0};
    if (!h || h != (HWND)(uintptr_t)st.source.window || !original(h))
        return;
    if (md_buttons()) {
        st.keyboard = {};
        return;
    }
    if (now < st.keyboard.next || st.keyboard.attempt >= std::size(delays))
        return;
    GUITHREADINFO gui{sizeof(gui)};
    if (ownedMenu(h) || !GetGUIThreadInfo(GetWindowThreadProcessId(h, nullptr), &gui) ||
        gui.hwndCapture ||
        (gui.flags & (GUI_INMOVESIZE | GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE))) {
        st.keyboard = {};
        return;
    }
    if (!md_unlocked() || GetForegroundWindow() != h)
        return;
    md_remember_focus(st.source);
    st.keyboard.pending = st.source;
    st.keyboard.next = now + delays[st.keyboard.attempt++];
    SetForegroundWindow(st.pad);
    finishKeyboardReturn();
}

std::wstring utf16(const char *s) {
    if (!s || !*s)
        return L"Macdows";
    int n = MultiByteToWideChar(CP_UTF8, 0, s, -1, nullptr, 0);
    std::wstring t(n, L'\0');
    if (n > 0)
        MultiByteToWideChar(CP_UTF8, 0, s, -1, t.data(), n);
    return t;
}

void drawPad(HWND hwnd, HDC dc) {
    RECT rc{};
    GetClientRect(hwnd, &rc);
    HBRUSH br = CreateSolidBrush(RGB(27, 43, 72));
    FillRect(dc, &rc, br);
    DeleteObject(br);
    HFONT font = CreateFontW(-MulDiv(15, GetDpiForWindow(hwnd), 96), 0, 0, 0, FW_MEDIUM, FALSE, FALSE,
                             FALSE, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, L"Microsoft YaHei UI");
    HGDIOBJ prev = SelectObject(dc, font);
    SetTextColor(dc, RGB(224, 239, 255));
    SetBkMode(dc, TRANSPARENT);
    const auto label = englishUi.load() ? (padHasKeys() ? L"Mac keyboard   ·   Esc to return"
                                                        : L"Windows keyboard   ·   Esc to return")
                                        : (padHasKeys() ? L"键盘在 Mac    ·    Esc 返回"
                                                        : L"键盘在 Windows    ·    Esc 返回");
    DrawTextW(dc, label, -1, &rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    SelectObject(dc, prev);
    DeleteObject(font);
}

bool key(HWND hwnd, UINT message, WPARAM w) {
    const int target = hwnd == st.pad ? MD_PAD : surface->token;
    if (hwnd != surface->view || !md_view_focused())
        return true;
    if (message == WM_CHAR || message == WM_SYSCHAR) {
        if (w < 32 || w == 127 || message == WM_SYSCHAR)
            return true;
        if (w >= 0xd800 && w <= 0xdbff) {
            surface->high = (wchar_t)w;
            return true;
        }
        wchar_t wc[3] = {};
        int n = 0;
        if (w >= 0xdc00 && w <= 0xdfff && surface->high)
            wc[n++] = surface->high;
        surface->high = 0;
        wc[n++] = (wchar_t)w;
        char utf8[12] = {};
        if (WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wc, n, utf8, 11, nullptr, nullptr) > 0)
            md_emit(target, MD_TEXT, 0, 0, 0, 0, utf8);
        return true;
    }
    const bool cmd = GetKeyState(VK_CONTROL) < 0;
    const bool alt = GetKeyState(VK_MENU) < 0;
    int mods = (cmd ? MD_PRIMARY : 0) | (alt ? MD_ALT : 0) | (GetKeyState(VK_SHIFT) < 0 ? MD_SHIFT : 0);
    if (w == VK_ESCAPE) {
        md_emit(target, MD_DISMISS, 0, 0, 0, 0, nullptr);
        return true;
    }
    if (w == VK_F4 && alt)
        return false;
    if ((cmd || alt) && w >= 'A' && w <= 'Z') {
        md_emit(target, MD_KEY, (int)w, mods, 0, 0, nullptr);
        return true;
    }
    if (w == VK_RETURN || w == VK_BACK || w == VK_DELETE || w == VK_TAB ||
        (w >= VK_PRIOR && w <= VK_DOWN) || (w >= VK_F1 && w <= VK_F12)) {
        md_emit(target, MD_KEY, 256 + (int)w, mods, 0, 0, nullptr);
        return true;
    }
    return false;
}

LRESULT CALLBACK windowProc(HWND hwnd, UINT msg, WPARAM w, LPARAM l) {
    DispatchSurface dispatch(hwnd);
    bool pad = hwnd == st.pad;
    int target = pad ? MD_PAD : surface->token;
    if (hwnd != st.pad && hwnd != surface->view)
        return DefWindowProcW(hwnd, msg, w, l);
    if (msg == WM_INPUT) {
        if (pad ? st.active && !st.direct : surface->phase == MD_WINDOW && !surface->iconic)
            st.wheel.input(hwnd, target, reinterpret_cast<HRAWINPUT>(l));
        // Required cleanup for foreground raw-input messages.
        return DefWindowProcW(hwnd, msg, w, l);
    }
    if (msg == WM_CLOSE) {
        md_emit(target, MD_DISMISS, 1, 0, 0, 0, nullptr);
        return 0;
    }
    if (msg == WM_ERASEBKGND)
        return 1;
    if (!pad && msg == WM_IME_STARTCOMPOSITION) {
        if (!md_view_focused())
            return 0;
        surface->high = 0;
        surface->composing = true;
        updateCaret();
        positionComposition(hwnd);
    }
    if (!pad && msg == WM_IME_NOTIFY && w == IMN_OPENCANDIDATE && surface->composing &&
        md_view_focused())
        positionComposition(hwnd);
    if (!pad && msg == WM_IME_ENDCOMPOSITION)
        surface->composing = false;
    if (!pad && msg == WM_IME_COMPOSITION && (l & GCS_RESULTSTR)) {
        if (!md_view_focused()) {
            surface->composing = false;
            surface->high = 0;
            return 0;
        }
        // Consume the committed string once. DefWindowProc would otherwise
        // turn the same result into a second WM_IME_CHAR / WM_CHAR sequence.
        if (auto im = ImmGetContext(hwnd)) {
            const LONG n = ImmGetCompositionStringW(im, GCS_RESULTSTR, nullptr, 0);
            if (n > 0 && n <= 512 && n % 2 == 0) {
                wchar_t result[256]{};
                if (ImmGetCompositionStringW(im, GCS_RESULTSTR, result, n) == n) {
                    char text[1025]{};
                    if (WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, result, n / 2, text, 1024,
                                            nullptr, nullptr) > 0 &&
                        md_view_focused())
                        md_emit(surface->token, MD_TEXT, 0, 0, 0, 0, text);
                }
            }
            ImmReleaseContext(hwnd, im);
        }
        l &= ~(GCS_RESULTSTR | GCS_RESULTCLAUSE | GCS_RESULTREADSTR | GCS_RESULTREADCLAUSE);
        if (!l)
            return 0;
    }
    if (!pad && surface->composing && (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN))
        return DefWindowProcW(hwnd, msg, w, l);
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps{};
        auto dc = BeginPaint(hwnd, &ps);
        if (pad)
            drawPad(hwnd, dc);
        else
            surface->renderer.paint(hwnd);
        EndPaint(hwnd, &ps);
        return 0;
    }
    if (msg == WM_NCHITTEST && !pad && surface->phase == MD_TRANSIT)
        return HTTRANSPARENT;
    if (msg == WM_MOUSEACTIVATE && !pad && surface->phase == MD_TRANSIT)
        return MA_NOACTIVATE;
    if (msg == WM_SETCURSOR && LOWORD(l) == HTCLIENT) {
        HCURSOR shape = LoadCursorW(nullptr, IDC_ARROW);
        if (pad && st.active)
            shape = nullptr;
        else if (!pad) {
            if (surface->shape == MD_IBEAM)
                shape = LoadCursorW(nullptr, IDC_IBEAM);
            if (surface->shape == MD_HAND)
                shape = LoadCursorW(nullptr, IDC_HAND);
            if (surface->shape == MD_CROSS)
                shape = LoadCursorW(nullptr, IDC_CROSS);
            POINT p{};
            GetCursorPos(&p);
            ScreenToClient(hwnd, &p);
            RECT rc{};
            GetClientRect(hwnd, &rc);
            int border = MulDiv(5, GetDpiForWindow(hwnd), 96);
            bool left = p.x < border, right = p.x >= rc.right - border;
            bool top = p.y < border, bottom = p.y >= rc.bottom - border;
            if ((right && bottom) || (left && top))
                shape = LoadCursorW(nullptr, IDC_SIZENWSE);
            else if ((left && bottom) || (right && top))
                shape = LoadCursorW(nullptr, IDC_SIZENESW);
            else if (left || right)
                shape = LoadCursorW(nullptr, IDC_SIZEWE);
            else if (top || bottom)
                shape = LoadCursorW(nullptr, IDC_SIZENS);
        }
        SetCursor(shape);
        return TRUE;
    }
    if (msg == WM_SIZE && !pad && surface->phase == MD_WINDOW) {
        const bool wasMinimized = surface->iconic;
        surface->iconic = w == SIZE_MINIMIZED;
        if (surface->iconic)
            cancelComposition();
        if (wasMinimized != surface->iconic) {
            md_emit(surface->token, MD_MINIMIZED, surface->iconic, 0, 0, 0, nullptr);
            if (!surface->iconic)
                surface->renderer.restore(hwnd);
        }
    }
    if (msg == WM_SETFOCUS) {
        if (!pad && surface->phase != MD_TRANSIT)
            md_emit(surface->token, MD_ACTIVATE, 0, 0, 0, 0, nullptr);
    }
    if (msg == WM_KILLFOCUS && !st.closing) {
        if (!pad) {
            cancelComposition();
            md_emit(target, MD_BLUR, 0, 0, 0, 0, nullptr);
        } else if (st.active) {
            pauseKeyboard(GetTickCount64());
        }
    }
    if ((pad && !st.active) || (!pad && surface->phase == MD_TRANSIT))
        return DefWindowProcW(hwnd, msg, w, l);
    if (pad && st.direct && msg >= WM_MOUSEFIRST && msg <= WM_MOUSELAST)
        return 0;
    if (pad && !st.focused) {
        if (msg == WM_MOUSEACTIVATE)
            return MA_ACTIVATE;
        if (msg == WM_MOUSEMOVE && !st.requested && !st.lost) {
            st.requested = true;
            SetForegroundWindow(hwnd);
        }
    }
    if (pad) {
        const bool down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        if (down || msg == WM_KEYUP || msg == WM_SYSKEYUP) {
            if (w == VK_ESCAPE) {
                if (down)
                    md_emit(MD_PAD, MD_DISMISS, 0, 0, 0, 0, nullptr);
                return 0;
            }
            if ((w == VK_F4 || w == VK_TAB) && (l & (1u << 29)))
                return DefWindowProcW(hwnd, msg, w, l);
            // Forward make/break positions before local IME translation. No
            // process-global hook, and only the foreground control owns them.
            const int scan = int((l >> 16) & 0x1ff);
            if (scan && padHasKeys())
                md_emit(MD_PAD, MD_PHYSICAL, scan, down ? 1 : 0, 0, 0, nullptr);
            return 0;
        }
        if (msg == WM_CHAR || msg == WM_SYSCHAR || msg == WM_DEADCHAR || msg == WM_IME_CHAR)
            return 0;
    }
    if (msg == WM_CHAR || msg == WM_SYSCHAR || msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) {
        if (key(hwnd, msg, w))
            return 0;
    }
    if (msg == WM_MOUSEWHEEL || msg == WM_MOUSEHWHEEL) {
        POINT p{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
        if (WindowFromPoint(p) == hwnd)
            st.wheel.deliver(hwnd, target, false, msg == WM_MOUSEHWHEEL, GET_WHEEL_DELTA_WPARAM(w), p);
        return 0;
    }
    if (pad && msg >= WM_LBUTTONDOWN && msg <= WM_MBUTTONDBLCLK) {
        if (GetMessageExtraInfo() == static_cast<LPARAM>(MD_OWN_POINTER))
            return 0;
        const int index = (msg - WM_LBUTTONDOWN) / 3;
        const bool pressed = (msg - WM_LBUTTONDOWN) % 3 != 1;
        md_emit(MD_PAD, MD_BUTTON, index, pressed ? 1 : 0, 0, 0, nullptr);
        return 0;
    }
    if (!pad) {
        POINT p{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
        ClientToScreen(hwnd, &p);
        if (msg == WM_MOUSEMOVE) {
            md_emit(surface->token, MD_MOVE, 0, 0, p.x, p.y, nullptr);
            return 0;
        }
        if (msg >= WM_LBUTTONDOWN && msg <= WM_MBUTTONDBLCLK) {
            const int button = (msg - WM_LBUTTONDOWN) / 3;
            const int i = (msg - WM_LBUTTONDOWN) % 3;
            if (i == 1) {
                surface->held &= ~(1 << button);
                if (surface->held == 0 && GetCapture() == hwnd)
                    ReleaseCapture();
            } else {
                cancelComposition();
                surface->insertion = {GET_X_LPARAM(l), GET_Y_LPARAM(l)};
                surface->lineHeight = 20;
                surface->held |= 1 << button;
                SetCapture(hwnd);
            }
            bool relay = GetMessageExtraInfo() == static_cast<LPARAM>(MD_OWN_POINTER);
            md_emit(surface->token, relay ? MD_RELAY_BUTTON : MD_BUTTON, button,
                    i == 1   ? 0
                    : i == 2 ? 2
                             : 1,
                    p.x, p.y, nullptr);
            return 0;
        }
        if (msg == WM_CAPTURECHANGED && surface->held) {
            surface->held = 0;
            md_emit(surface->token, MD_BLUR, 0, 0, 0, 0, nullptr);
        }
        if (msg == WM_SYSCOMMAND && (w & 0xfff0) == SC_MAXIMIZE) {
            md_emit(surface->token, MD_ZOOM, 1, 0, 0, 0, nullptr);
            return 0;
        }
        if (msg == WM_SYSCOMMAND && (w & 0xfff0) == SC_RESTORE && !IsIconic(hwnd) && !IsZoomed(hwnd)) {
            md_emit(surface->token, MD_ZOOM, 2, 0, 0, 0, nullptr);
            return 0;
        }
    }
    return DefWindowProcW(hwnd, msg, w, l);
}

void makeWindows() {
    if (st.pad && surface->view)
        return;
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.hInstance = GetModuleHandle(nullptr);
    wc.lpfnWndProc = windowProc;
    wc.style = CS_DBLCLKS;
    wc.lpszClassName = L"MacdowsDesktopSurface";
    wc.hIcon = LoadIconW(wc.hInstance, MAKEINTRESOURCE(1));
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    RegisterClassExW(&wc);
    if (!st.pad)
        st.pad = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, wc.lpszClassName, L"Macdows · Esc",
                                 WS_POPUP, 0, 0, 100, 40, nullptr, nullptr, wc.hInstance, nullptr);
    // Local IME remains intact for the dashboard and the imported window.
    if (st.pad)
        ImmAssociateContext(st.pad, nullptr);
    surface->view = CreateWindowExW(WS_EX_APPWINDOW, wc.lpszClassName, L"Macdows",
                                    WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX, 0, 0, 400,
                                    300, nullptr, nullptr, wc.hInstance, nullptr);
    for (auto h : {st.pad, surface->view}) {
        BOOL skip = TRUE;
        DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &skip, sizeof skip);
        int corner = 2;
        DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &corner, sizeof corner);
    }
}
} // namespace

void md_select_view(int token) {
    if (token <= MD_VIEW) {
        surface = &standalone;
        return;
    }
    surface = &windows[token];
    surface->token = token;
    if (!surface->view)
        makeWindows();
}

void md_init() {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    timeBeginPeriod(1);
    makeWindows();
}

void md_language(int english) {
    englishUi.store(english != 0);
}

void md_poll() {
    static thread_local bool previous = false;
    if (previous != englishUi.load()) {
        previous = !previous;
        if (st.pad)
            InvalidateRect(st.pad, nullptr, FALSE);
    }
    md_poll_pointer();
    HWND active = GetForegroundWindow();
    auto *hovered = lookupSurface(active);
    bool own = active && ((active == st.pad && st.active && !st.direct) ||
                          (hovered && hovered->phase == MD_WINDOW && !hovered->iconic));
    st.wheel.focus(own ? active : nullptr);
    MSG m{};
    for (int n = 0; n < 400 && PeekMessageW(&m, nullptr, 0, 0, PM_REMOVE); n++) {
        if (m.hwnd != st.pad)
            TranslateMessage(&m);
        DispatchMessageW(&m);
    }
}

void md_expect_menu() {
    if (!st.active || !st.source.window)
        return;
    const auto now = GetTickCount64();
    // The shell may not create its popup until well after button-up.
    st.menuUntil = now + 420;
    st.checkMenuAt = 0;
    POINT at{};
    if (st.confined && GetCursorPos(&at) && PtInRect(&st.sourceLimit, at))
        md_menu_point(st.source, {int(at.x), int(at.y)});
}

void md_interacting(MdSource s) {
    if (s.window != st.source.window || s.pid != st.source.pid) {
        st.previousSource = s.window ? st.source : MdSource{};
        st.previousUntil = GetTickCount64() + 650;
        st.menuUntil = st.checkMenuAt = st.recoverAt = 0;
        st.popupVisible = false;
        if (st.source.window)
            md_end_edit(st.source);
        st.keyboard = {};
    }
    st.source = s;
    st.interacted = s.window ? GetTickCount64() : 0;
}

void md_end_interaction(MdSource s) {
    if (s.window == st.pointed.window && s.pid == st.pointed.pid)
        st.pointed = {};
    if (s.window == st.source.window && s.pid == st.source.pid)
        md_interacting({});
}

// Browser and editor fields normally preserve the controller's keyboard.
// Switch just the verified native menu to real hover while it is visible.
int md_pad_menu(MdSource s) {
    if (!st.active || !s.window || !s.pid || s.window != st.source.window || s.pid != st.source.pid ||
        (!st.popupVisible && (!st.menuUntil || GetTickCount64() > st.menuUntil + 1000)))
        return 0;
    return ownedMenu((HWND)(uintptr_t)s.window, false);
}

int md_context_active(MdSource s) {
    if (!st.active || !st.direct || !st.confined || !s.window || !s.pid || !st.menuUntil ||
        st.pointed.window != s.window || st.pointed.pid != s.pid || st.source.window != s.window ||
        st.source.pid != s.pid)
        return 0;
    return sourceMenu();
}

int md_pad_active() {
    return st.active;
}

int md_pad_owns_source(MdSource s) {
    return s.pid && s.pid == st.source.pid && s.window && s.window == st.source.window && padHasKeys();
}

int md_view_motion(uint32_t age) {
    if (surface->phase != MD_WINDOW || surface->iconic)
        return -1;
    return st.wheel.localMotion(surface->view, age);
}

int md_direct_active() {
    return st.direct;
}

int md_direct_begin(MdSource src, MdPoint at) {
    if (!st.active || st.direct || md_buttons() || !md_unlocked() || !md_over_source(src, at))
        return 0;
    RECT allowed{}, current{};
    if (!sourceBounds(src, at, allowed))
        return 0;
    releaseClip();
    if (!GetClipCursor(&current) || !unrestricted(current)) {
        confinePad();
        return 0;
    }
    st.sourceLimit = allowed;
    // Limit a fast physical movement to the verified window until the next
    // sample can return to the controller. A sibling is never a drop target.
    if (!SetCursorPos(at.x, at.y) || !ClipCursor(&st.sourceLimit)) {
        SetCursorPos(st.anchor.x, st.anchor.y);
        confinePad();
        return 0;
    }
    st.rightDown = false;
    st.direct = st.confined = true;
    POINT p{};
    if (!GetCursorPos(&p) || abs(p.x - at.x) > 2 || abs(p.y - at.y) > 2 || !md_over_source(src, at)) {
        st.direct = false;
        releaseSourceLimit();
        SetCursorPos(st.anchor.x, st.anchor.y);
        confinePad();
        return 0;
    }
    // A hover over another exported window must not detach an editor or
    // change the owner of a composition already in progress on the viewer.
    st.pointed = src;
    return 1;
}

int md_direct_end() {
    if (!st.active)
        return 0;
    if (!st.direct)
        return 1;
    releaseSourceLimit();
    st.pointed = {};
    st.direct = false;
    st.requested = false;
    st.lost = 0;
    st.started = GetTickCount64();
    // Focus can follow the last click after the mouse has left the source,
    // even when the user spent several minutes in that window.
    if (st.source.window)
        st.interacted = st.started;
    if (!md_unlocked() || !SetCursorPos(st.anchor.x, st.anchor.y))
        return 0;
    confinePad();
    auto foreground = GetForegroundWindow();
    if (foreground != st.pad) {
        pauseKeyboard(st.started);
        if (original(foreground))
            resumeKeys(foreground, st.started);
        else if (!foreground && !sourceMenu())
            SetForegroundWindow(st.pad);
    }
    if (!finishKeyboardReturn())
        pauseKeyboard(st.started);
    SetCursor(nullptr);
    InvalidateRect(st.pad, nullptr, FALSE);
    return 1;
}

int md_start_pad() {
    if (!st.pad || st.active)
        return 0;
    if (GetCapture() == surface->view) {
        surface->held = 0;
        ReleaseCapture();
    }
    auto s = md_display();
    int w = 238 * s.scale / 1000, h = 54 * s.scale / 1000;
    int x = s.work.x + (s.work.w - w) / 2, y = s.work.y + s.work.h - h - 18;
    st.prev = GetForegroundWindow();
    st.focused = false;
    st.requested = false;
    st.started = GetTickCount64();
    st.interacted = st.lost = 0;
    st.source = st.previousSource = st.pointed = {};
    st.previousUntil = st.menuUntil = st.checkMenuAt = st.recoverAt = 0;
    st.popupVisible = false;
    st.active = true;
    st.direct = false;
    st.keyboard = {};
    st.anchor = {x + w / 2, y + h / 2};
    const int margin = std::max(6, 8 * s.scale / 1000);
    st.limit = {x + margin, y + margin, x + w - margin, y + h - margin};
    if (!SetWindowPos(st.pad, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW) ||
        !SetCursorPos(st.anchor.x, st.anchor.y)) {
        st.active = false;
        ShowWindow(st.pad, SW_HIDE);
        return 0;
    }
    SetForegroundWindow(st.pad);
    finishKeyboardReturn();
    UpdateWindow(st.pad);
    if (!IsWindowVisible(st.pad)) {
        st.active = false;
        st.focused = false;
        releaseClip();
        return 0;
    }
    confinePad();
    SetCursor(nullptr);
    return 1;
}

void md_stop_pad(MdPoint p) {
    if (!st.active)
        return;
    st.closing = true;
    const bool wasActive = GetForegroundWindow() == st.pad;
    md_end_edit(st.source);
    st.active = false;
    st.direct = false;
    releaseSourceLimit();
    releaseClip();
    st.lost = st.interacted = 0;
    st.source = st.previousSource = st.pointed = {};
    st.keyboard = {};
    SetCursor(LoadCursorW(nullptr, IDC_ARROW));
    ShowWindow(st.pad, SW_HIDE);
    if (wasActive && st.prev && IsWindowVisible(st.prev) && !IsIconic(st.prev)) {
        RECT r{};
        GetWindowRect(st.prev, &r);
        auto main = md_display();
        RECT primary{0, 0, main.w, main.h}, overlap{};
        if (IntersectRect(&overlap, &r, &primary))
            SetForegroundWindow(st.prev);
    }
    md_place_cursor(p);
    st.closing = false;
}

MdPoint md_delta() {
    if (!st.active)
        return {};
    if (st.direct) {
        checkSourceClip();
        HWND h = GetForegroundWindow();
        const auto now = GetTickCount64();
        const auto buttons = md_buttons();
        if (st.pointed.window &&
            (buttons || (h == (HWND)(uintptr_t)st.pointed.window && h != st.prev)) &&
            (st.source.window != st.pointed.window || st.source.pid != st.pointed.pid) &&
            md_display_source(st.pointed))
            md_interacting(st.pointed);
        bool right = (buttons & MD_RIGHT) != 0;
        if (right != st.rightDown) {
            st.rightDown = right;
            if (st.pointed.window && st.source.window == st.pointed.window &&
                st.source.pid == st.pointed.pid)
                md_expect_menu();
        }
        if (h != st.pad)
            pauseKeyboard(now);
        if (GetAsyncKeyState(VK_ESCAPE) < 0)
            md_emit(MD_PAD, MD_DISMISS, 0, 0, 0, 0, nullptr);
        else if (h == st.pad) {
            if (!finishKeyboardReturn())
                pauseKeyboard(now);
        } else if (original(h)) {
            resumeKeys(h, now);
        } else if (h && h != st.prev && !returningFromPrevious(h, now))
            md_emit(MD_PAD, MD_BLUR, 1, 0, 0, 0, nullptr);
        return {};
    }
    // Foreground activation may finish asynchronously. Never confuse a
    // pending request with a real focus loss. The mouse can always return
    // even if activation is deferred until the first natural click.
    auto foreground = GetForegroundWindow();
    auto now = GetTickCount64();
    bool returning = st.interacted && now - st.interacted < 150;
    if (foreground == st.pad) {
        // ClipCursor snaps a point from the virtual display to the nearest
        // corner of the pad. Rebase it before the clip, or that snap looks
        // like a deliberate fast move across the seam.
        if (!st.clipped && (returning || st.lost)) {
            POINT position{};
            if (GetCursorPos(&position) && !PtInRect(&st.limit, position) &&
                !SetCursorPos(st.anchor.x, st.anchor.y)) {
                md_emit(MD_PAD, MD_WATCHDOG, 0, 0, 0, 0, nullptr);
                return {};
            }
        }
        if (!finishKeyboardReturn())
            pauseKeyboard(now);
        confinePad();
    }
    if (GetAsyncKeyState(VK_ESCAPE) < 0) {
        md_emit(MD_PAD, MD_DISMISS, 0, 0, 0, 0, nullptr);
        return {};
    }
    if (foreground != st.pad && !st.focused && !st.lost && !st.interacted && foreground &&
        foreground == st.prev && now - st.started < 450 && now >= st.keyboard.next && !md_buttons() &&
        md_unlocked() && GetForegroundWindow() == foreground) {
        // The first activation can be deferred until a native title drag
        // finishes. Retry only against the original pre-crossing foreground.
        st.keyboard.next = now + 55;
        SetForegroundWindow(st.pad);
        finishKeyboardReturn();
    } else if (foreground != st.pad &&
               (st.focused || st.lost || (st.interacted && original(foreground)))) {
        pauseKeyboard(now);
        // A click on the actual transferred window can transiently move
        // foreground ownership. This isn't a keyboard shortcut or a local
        // takeover. A switch to any unrelated app still ends the handoff.
        bool self = original(foreground) && st.interacted && st.lost <= st.interacted + 850;
        returning |= self;
        bool starting = foreground == st.prev && now - st.started < 180;
        if (self || starting) {
            confinePad();
            if (now - st.lost >= 30 && !sourceMenu()) {
                if (self)
                    resumeKeys(foreground, now);
                else if (!st.requested) {
                    st.requested = true;
                    SetForegroundWindow(st.pad);
                }
            }
        } else if (returningFromPrevious(foreground, now)) {
            returning = true;
        } else if (foreground || now - st.lost > 90) {
            md_emit(MD_PAD, MD_BLUR, foreground ? 2 : 3, 0, 0, 0, nullptr);
            return {};
        }
    } else if (st.focused) {
        st.requested = false;
    }
    POINT p{};
    if (!GetCursorPos(&p)) {
        md_emit(MD_PAD, MD_WATCHDOG, 0, 0, 0, 0, nullptr);
        return {};
    }
    int offsetX = p.x - st.anchor.x, offsetY = p.y - st.anchor.y;
    int dx = offsetX - st.drift.x, dy = offsetY - st.drift.y;
    bool snapped = p.x == st.limit.left || p.x == st.limit.right - 1 || p.y == st.limit.top ||
                   p.y == st.limit.bottom - 1;
    if (now - st.started < 65 && snapped && (abs(dx) > 94 || abs(dy) > 22)) {
        st.drift = {};
        if (!SetCursorPos(st.anchor.x, st.anchor.y))
            md_emit(MD_PAD, MD_WATCHDOG, 0, 0, 0, 0, nullptr);
        return {};
    }
    // Snap may restore the pre-drag pointer after WM_CANCELMODE. Never
    // interpret a warp across a whole screen as an immediate reversal.
    if ((returning || now - st.started < 150) && !PtInRect(&st.limit, p) &&
        (abs(dx) > 300 || abs(dy) > 160)) {
        st.drift = {};
        if (!SetCursorPos(st.anchor.x, st.anchor.y))
            md_emit(MD_PAD, MD_WATCHDOG, 0, 0, 0, 0, nullptr);
        return {};
    }
    // Use the OS-accelerated movement between samples. Recenter only as
    // we approach the clip boundary, not for every one-pixel report.
    if (st.clipped && abs(offsetX) < (st.limit.right - st.limit.left) / 4 &&
        abs(offsetY) < (st.limit.bottom - st.limit.top) / 4) {
        st.drift = {offsetX, offsetY};
    } else if (dx || dy || st.drift.x || st.drift.y) {
        st.drift = {};
        if (!SetCursorPos(st.anchor.x, st.anchor.y))
            md_emit(MD_PAD, MD_WATCHDOG, 0, 0, 0, 0, nullptr);
    }
    return {dx, dy};
}

void md_view_position(MdRect r, int phase, const char *name) {
    auto h = surface->view;
    if (!h)
        return;
    auto prev = surface->phase;
    surface->phase = phase;
    if (phase == MD_TRANSIT)
        cancelComposition();
    if (name && *name && surface->caption != name && SetWindowTextW(h, utf16(name).c_str()))
        surface->caption = name;
    // Moving a slice must not change Z order, re-run sizing handlers or
    // resize the render target for every pointer sample.
    if (prev == phase && phase != MD_DROP && r.w == surface->bounds.w && r.h == surface->bounds.h &&
        IsWindowVisible(h) && !IsIconic(h) &&
        SetWindowPos(h, nullptr, r.x, r.y, 0, 0,
                     SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER |
                         SWP_NOSENDCHANGING)) {
        surface->bounds = r;
        return;
    }
    if ((phase == MD_DROP || (prev == MD_TRANSIT && phase == MD_TRANSIT)) && IsIconic(h))
        ShowWindow(h, SW_SHOWNOACTIVATE);
    const bool top = phase == MD_TRANSIT;
    UINT mask = SWP_NOOWNERZORDER | SWP_SHOWWINDOW | SWP_NOACTIVATE;
    if (prev == MD_WINDOW && phase == MD_WINDOW)
        mask |= SWP_NOZORDER;
    if (SetWindowPos(h, top ? HWND_TOPMOST : HWND_NOTOPMOST, r.x, r.y, r.w, r.h, mask))
        surface->bounds = r;
    else
        surface->bounds = {};
    if (phase == MD_DROP) {
        surface->phase = MD_WINDOW;
        BringWindowToTop(h);
        SetForegroundWindow(h);
        surface->iconic = false;
        surface->renderer.restore(h);
    }
}

void md_view_pixels(const uint8_t *pixels, int width, int height) {
    if (surface->view)
        surface->renderer.put(surface->view, pixels, width, height);
}

void md_view_patch(const uint8_t *pixels, int width, int height, MdRect dirty) {
    if (surface->view)
        surface->renderer.put(surface->view, pixels, width, height, dirty);
}

int md_view_at(MdPoint p) {
    return surface->view && surface->phase != MD_TRANSIT &&
           WindowFromPoint(POINT{p.x, p.y}) == surface->view;
}

void md_view_shape(int shape) {
    surface->shape = shape;
    POINT p{};
    if (surface->view && surface->phase == MD_WINDOW && GetCursorPos(&p) &&
        WindowFromPoint(p) == surface->view)
        SendMessageW(surface->view, WM_SETCURSOR, (WPARAM)surface->view,
                     MAKELPARAM(HTCLIENT, WM_MOUSEMOVE));
}

void md_view_hide() {
    if (surface->view) {
        cancelComposition();
        surface->held = 0;
        if (GetCapture() == surface->view)
            ReleaseCapture();
        ShowWindow(surface->view, SW_HIDE);
        surface->phase = MD_TRANSIT;
        surface->renderer.clear();
    }
    if (surface != &standalone) {
        int token = surface->token;
        surface->renderer.close();
        if (surface->view)
            DestroyWindow(surface->view);
        surface = &standalone;
        windows.erase(token);
    }
}

void md_view_focus(MdPoint p) {
    if (!surface->view || surface->phase != MD_WINDOW || IsIconic(surface->view))
        return;
    cancelComposition();
    surface->insertion = {p.x, p.y};
    ScreenToClient(surface->view, &surface->insertion);
    surface->lineHeight = 20;
    if (GetForegroundWindow() != surface->view)
        SetForegroundWindow(surface->view);
    if (GetForegroundWindow() == surface->view)
        SetFocus(surface->view);
}

void md_view_caret(MdRect r) {
    if (!md_view_focused() || r.x < 0 || r.y < 0 || r.h < 1 || r.h > 1024 || r.x >= surface->bounds.w ||
        r.y + r.h > surface->bounds.h)
        return;
    surface->insertion = {r.x, r.y};
    surface->lineHeight = r.h;
    updateCaret();
    if (surface->composing)
        positionComposition(surface->view);
}

int md_view_focused() {
    return surface->view && surface->phase == MD_WINDOW && !surface->iconic && !st.closing &&
           !surface->cancelling && IsWindowVisible(surface->view) && !IsIconic(surface->view) &&
           GetForegroundWindow() == surface->view && GetFocus() == surface->view;
}

void md_view_minimize() {
    if (surface->view)
        ShowWindow(surface->view, SW_MINIMIZE);
}
#ifdef MD_DESKTOP_TEST
extern "C" MdSource md_lab_view() {
    if (!surface->view || !IsWindowVisible(surface->view) ||
        (GetWindowLongPtrW(surface->view, GWL_STYLE) & WS_CAPTION))
        return {};
    return {(uint32_t)(uintptr_t)surface->view, GetCurrentProcessId()};
}
#endif
void md_view_conceal() {
    if (surface->view) {
        surface->phase = MD_TRANSIT;
        surface->held = 0;
        cancelComposition();
        if (GetCapture() == surface->view)
            ReleaseCapture();
        ShowWindow(surface->view, SW_HIDE);
    }
}

void md_shutdown() {
    st.wheel.focus(nullptr);
    md_stop_pad({md_display().w / 2, md_display().h / 2});
    st.closing = true;
    while (!windows.empty()) {
        surface = &windows.begin()->second;
        md_view_hide();
    }
    surface = &standalone;
    forgetCaret();
    surface->renderer.close();
    if (surface->view)
        DestroyWindow(surface->view);
    if (st.pad)
        DestroyWindow(st.pad);
    standalone.view = nullptr;
    st = State{};
    timeEndPeriod(1);
}
