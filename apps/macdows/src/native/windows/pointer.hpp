// The pointer may be borrowed only for the exact root window physically
// visible on this session's extension. A covered point, changed root, loss
// of the display or a switch of desktop stops the gesture. No window IDs,
// absolute screen positions, or other targets are provided by the peer.
#pragma once

namespace extension {
inline bool inside(MdRect r, POINT p) {
    return p.x >= r.x && p.y >= r.y && p.x < r.x + r.w && p.y < r.y + r.h;
}

inline bool primary(POINT p) {
    return p.x >= 0 && p.y >= 0 && p.x < GetSystemMetrics(SM_CXSCREEN) &&
           p.y < GetSystemMetrics(SM_CYSCREEN);
}

inline bool same(MdSource a, MdSource b) {
    return a.window == b.window && a.pid == b.pid && a.window && a.pid;
}

inline bool atRoot(HWND root, POINT p, MdRect screen) {
    if (!root || !inside(screen, p) || !IsWindowVisible(root) || IsIconic(root))
        return false;
    HWND hit = WindowFromPoint(p);
    if (!hit || !IsWindowEnabled(hit))
        return false;
    HWND surface = GetAncestor(hit, GA_ROOT);
    return surface == root ? IsWindowEnabled(root) : attached::secondary(root, surface);
}

inline INPUT pointer(POINT p, DWORD flags, DWORD data = 0) {
    INPUT e{};
    e.type = INPUT_MOUSE;
    auto &m = e.mi;
    int x = p.x - GetSystemMetrics(SM_XVIRTUALSCREEN), y = p.y - GetSystemMetrics(SM_YVIRTUALSCREEN);
    m.dx = LONG(((int64_t)x * 65536 + 32768) / std::max(1, GetSystemMetrics(SM_CXVIRTUALSCREEN)));
    m.dy = LONG(((int64_t)y * 65536 + 32768) / std::max(1, GetSystemMetrics(SM_CYVIRTUALSCREEN)));
    m.dwFlags = flags | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK | MOUSEEVENTF_MOVE;
    m.mouseData = data;
    return e;
}

constexpr DWORD press[] = {MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_MIDDLEDOWN};
constexpr DWORD lift[] = {MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_MIDDLEUP};

struct Mouse {
    MdSource source{};
    POINT home{}, at{};
    int buttons = 0;
    ULONGLONG last{}, hoverUntil{}, verified{};

    void finish() {
        if (!source.window)
            return;
        POINT p{};
        MdRect slot{};
        bool onScreen = GetCursorPos(&p) && md_windows_slot(&slot) && inside(slot, p);
        if (buttons) {
            // Balance only our own injected presses. Never generate a
            // replacement press on a different window on cancellation.
            INPUT up{};
            up.type = INPUT_MOUSE;
            for (int i = 0; i < 3; i++)
                if (buttons & (1 << i))
                    up.mi.dwFlags |= lift[i];
            if (md_unlocked())
                SendInput(1, &up, sizeof(INPUT));
            if (auto h = checked(source))
                PostMessageW(h, WM_CANCELMODE, 0, 0);
        }
        if (onScreen && primary(home) && md_unlocked())
            SetCursorPos(home.x, home.y);
        *this = {};
    }

    void poll() {
        if (!source.window)
            return;
        const auto now = GetTickCount64();
        auto elapsed = now - last;
        if (!buttons && hoverUntil > now) {
            // A physical movement on this computer wins over a resting
            // remote pointer. A heartbeat cannot start a fresh borrow.
            POINT p{};
            if (elapsed >= 6 && GetCursorPos(&p) && (abs(p.x - at.x) > 2 || abs(p.y - at.y) > 2)) {
                finish();
                return;
            }
            if (now - verified >= 70) {
                MdRect slot{};
                if (!md_windows_slot(&slot) || !atRoot(checked(source), at, slot)) {
                    finish();
                    return;
                }
                verified = now;
            }
            return;
        }
        if ((!buttons && elapsed >= 20) || elapsed > 15000)
            finish();
    }

    void hover(MdSource s, bool keep) {
        if (!same(s, source) || !hoverUntil)
            return;
        if (!keep) {
            hoverUntil = 0;
            if (!buttons)
                finish();
        } else if (hoverUntil > GetTickCount64())
            hoverUntil = GetTickCount64() + 740;
    }

    int send(MdSource s, HWND root, POINT p, MdRect screen, int kind, int a, int b) {
        if (buttons && !same(s, source))
            return 0;
        bool active = same(s, source) && buttons;
        bool hoverMove = !active && kind == MD_MOVE;
        if (!active && kind == MD_BUTTON && !b)
            return -1;
        if (kind == MD_BUTTON && (a < 0 || a > 2))
            return 0;
        if (!active && md_buttons() != 0)
            return 0;
        if (!active && (!hoverMove || !same(s, source) || !hoverUntil) && !md_slot_active(screen))
            return 0;
        if (!md_unlocked() || !atRoot(root, p, screen)) {
            finish();
            return 0;
        }
        RECT limit{};
        GUITHREADINFO thread{sizeof(thread)};
        if (!GetClipCursor(&limit) || !PtInRect(&limit, p) ||
            (GetGUIThreadInfo(0, &thread) && thread.hwndCapture &&
             GetAncestor(thread.hwndCapture, GA_ROOT) != root)) {
            if (active)
                finish();
            return 0;
        }
        POINT here{};
        if (!GetCursorPos(&here))
            return 0;
        if (!active && !same(s, source) && inside(screen, here)) {
            // A press on B can outrun the leave notification from A. Transfer
            // only an idle borrow, and keep its original physical return point.
            const auto now = GetTickCount64();
            if (!source.window || !primary(home) || (now >= hoverUntil && now - last >= 20) ||
                abs(here.x - at.x) > 2 || abs(here.y - at.y) > 2)
                return 0;
        } else if (!active && !inside(screen, here)) {
            if (!primary(here))
                return 0;
            home = here;
        }
        if (active && !inside(screen, here) && GetTickCount64() - last > 20) {
            finish();
            return 0;
        }
        // The absolute movement and its button transition are atomic in one
        // call. A mouse move from the desk cannot separate the two events.
        INPUT batch[3]{};
        unsigned n = 0;
        batch[n++] = pointer(p, 0);
        if (kind == MD_BUTTON)
            batch[n++] = pointer(p, b ? press[a] : lift[a]);
        if (kind == MD_SCROLL) {
            if (a)
                batch[n++] = pointer(p, MOUSEEVENTF_WHEEL, DWORD(a));
            if (b)
                batch[n++] = pointer(p, MOUSEEVENTF_HWHEEL, DWORD(b));
        }
        if (checked(s) != root || !atRoot(root, p, screen)) {
            if (active)
                finish();
            return 0;
        }
        if (!same(s, source))
            hoverUntil = 0;
        source = s;
        at = p;
        last = GetTickCount64();
        if (SendInput(n, batch, sizeof(INPUT)) != n) {
            finish();
            return 0;
        }
        if (hoverMove) {
            hoverUntil = last + 740;
            verified = last;
        }
        if (kind == MD_BUTTON) {
            if (b)
                buttons |= 1 << a;
            else
                buttons &= ~(1 << a);
        }
        return 1;
    }
};

thread_local Mouse mouse;

// A press can outrun the first report identifying a viewer. Defer the
// short click until the physical button is up, then deliver one balanced
// batch to the verified window. A drag on the caption stays on the viewer.
// Native client drags that started before handoff continue via contact.
inline int startClientDrag(MdSource, HWND, POINT, POINT, MdRect, int);

struct DeferredClick {
    MdSource source{};
    RECT frame{};
    POINT start{};
    int button = -1;
    bool cancelled = false, client = false;
    ULONGLONG began{};

    void clear() { *this = {}; }

    static int scaled(HWND root, int value) {
        auto dpi = GetDpiForWindow(root);
        return MulDiv(value, dpi ? int(dpi) : 96, 96);
    }

    int click(MdSource s, HWND root, POINT p, MdRect slot, int which, MdPoint *handoff) {
        // A deferred press has sent nothing yet. If the session cannot
        // confirm the viewer on release, consume it without injecting a
        // click or briefly moving the pointer onto a hidden source.
        if (which == 1 && !handoff)
            return 1;
        if (!md_pad_active() || md_buttons() || !md_unlocked() || !md_slot_active(slot) ||
            checked(s) != root || !atRoot(root, p, slot))
            return 0;
        GUITHREADINFO thread{sizeof(thread)};
        if (GetGUIThreadInfo(0, &thread) && thread.hwndCapture) {
            HWND capture = GetAncestor(thread.hwndCapture, GA_ROOT);
            if (capture != root && !attached::secondary(root, capture))
                return 0;
        }
        RECT initial = bounds(root);
        if (!md_direct_begin(s, {int(p.x), int(p.y)}))
            return 0;
        int result = 0;
        // Hit-test again now that GetCursorPos also reflects this point.
        // Some custom frames use the current cursor instead of lParam.
        RECT r = bounds(root);
        bool frameOnly = which == 0 && md_frame_hit(s, {int(p.x - r.left), int(p.y - r.top)});
        POINT actual{};
        if (frameOnly)
            result = 1;
        else if (EqualRect(&initial, &r) && checked(s) == root && GetCursorPos(&actual) &&
                 abs(actual.x - p.x) <= 2 && abs(actual.y - p.y) <= 2 && !md_buttons() &&
                 md_unlocked() && atRoot(root, p, slot)) {
            INPUT pair[] = {pointer(p, press[which]), pointer(p, lift[which])};
            for (auto &e : pair)
                e.mi.dwExtraInfo = static_cast<ULONG_PTR>(MD_OWN_POINTER);
            auto sent = SendInput(2, pair, sizeof(INPUT));
            if (sent == 1) {
                // Release only the button this batch actually put down.
                pair[1].mi.dwFlags = lift[which];
                SendInput(1, pair + 1, sizeof(INPUT));
            }
            result = sent == 2;
            if (result && which == 1) {
                md_expect_menu();
                // SendInput only enqueues the contact. A menu implementation
                // may read the cursor later, after processing WM_RBUTTONUP.
                // Pass the existing confinement to the verified session.
                *handoff = {int(p.x), int(p.y)};
                return MD_CONTEXT_HELD;
            }
        }
        if (!md_direct_end())
            return 0;
        return result;
    }

    int route(MdSource s, HWND root, POINT p, MdRect slot, int kind, int a, int b,
              MdPoint *handoff = nullptr) {
        if (button < 0) {
            if (kind != MD_BUTTON || !b || a < 0 || a > 1 || !md_pad_active())
                return -1;
            auto r = bounds(root);
            if (!PtInRect(&r, p))
                return -1;
            const bool inBody = p.y - r.top >= scaled(root, 37);
            if (inBody && a != 1 && !md_native_content(s))
                return -1;
            if (!md_unlocked() || !atRoot(root, p, slot))
                return 0;
            source = s;
            button = a;
            client = inBody;
            start = p;
            frame = r;
            began = GetTickCount64();
            return 1;
        }
        if (!same(s, source) || !md_pad_active()) {
            clear();
            return 0;
        }
        auto now = bounds(root);
        int slop = scaled(root, 5);
        if (!EqualRect(&now, &frame) || !atRoot(root, p, slot) || GetTickCount64() - began > 15000)
            cancelled = true;
        if (abs(p.x - start.x) > slop || abs(p.y - start.y) > slop) {
            if (!cancelled && client && kind == MD_MOVE && atRoot(root, start, slot)) {
                const POINT from = start;
                const int which = button;
                clear();
                return startClientDrag(s, root, from, p, slot, which);
            }
            cancelled = true;
        }
        if (kind == MD_MOVE)
            return 1;
        if (kind == MD_SCROLL)
            return -1;
        if (kind != MD_BUTTON || a != button || b) {
            cancelled = true;
            return 0;
        }
        bool dropped = cancelled;
        POINT at = start;
        clear();
        if (dropped)
            return 1;
        return click(s, root, at, slot, a, handoff);
    }
};

thread_local DeferredClick deferred;

// When the Windows mouse itself is controlling the Mac, it is already
// occupied. A separate system pointer delivers a real pen contact instead
// of recentering the mouse underneath a physical press.
struct Pen {
    HSYNTHETICPOINTERDEVICE device{};
    MdSource source{};
    int button = -1;
    POINT at{};
    ULONGLONG last{};

    bool send(POINT p, POINTER_FLAGS flags) {
        if (!device)
            device = CreateSyntheticPointerDevice(PT_PEN, 1, POINTER_FEEDBACK_NONE);
        if (!device)
            return false;
        POINTER_TYPE_INFO event{};
        event.type = PT_PEN;
        auto &pen = event.penInfo;
        auto &info = pen.pointerInfo;
        info.pointerType = PT_PEN;
        info.pointerId = 1;
        info.ptPixelLocation = p;
        info.pointerFlags = flags;
        if (flags & POINTER_FLAG_INCONTACT) {
            info.pointerFlags |= button == 1 ? POINTER_FLAG_SECONDBUTTON : POINTER_FLAG_FIRSTBUTTON;
            pen.penMask = PEN_MASK_PRESSURE;
            pen.pressure = 600;
        }
        if (button == 1)
            pen.penFlags = PEN_FLAG_BARREL;
        for (int retry = 0; retry < 3; retry++) {
            if (InjectSyntheticPointerInput(device, &event, 1)) {
                at = p;
                last = GetTickCount64();
                return true;
            }
            if (GetLastError() != ERROR_NOT_READY)
                break;
            Sleep(1);
        }
        return false;
    }

    void finish() {
        if (button >= 0 && device)
            send(at, POINTER_FLAG_CANCELED | POINTER_FLAG_UP);
        if (device)
            DestroySyntheticPointerDevice(device);
        source = {};
        button = -1;
        device = nullptr;
        last = 0;
    }

    ~Pen() { finish(); }

    int route(MdSource s, HWND root, POINT p, MdRect screen, int kind, int a, int b) {
        if (button < 0) {
            if (kind != MD_BUTTON || !b || a < 0 || a > 1)
                return -1;
            if (!md_pad_active() || !md_slot_active(screen) || !md_unlocked() ||
                !atRoot(root, p, screen))
                return 0;
            source = s;
            button = a;
            if (!send(p, POINTER_FLAG_DOWN | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT)) {
                button = -1;
                finish();
                return -1;
            }
            return 1;
        }
        if (!same(s, source) || !atRoot(root, p, screen)) {
            finish();
            return 0;
        }
        if (kind == MD_SCROLL)
            return -1;
        if (kind == MD_BUTTON && (a != button || b))
            return 0;
        if ((p.x != at.x || p.y != at.y) &&
            !send(p, POINTER_FLAG_UPDATE | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT)) {
            finish();
            return 0;
        }
        if (kind == MD_BUTTON) {
            if (!send(p, POINTER_FLAG_UP)) {
                finish();
                return 0;
            }
            source = {};
            button = -1;
        }
        return 1;
    }
};

thread_local Pen pen;

inline int startClientDrag(MdSource s, HWND root, POINT from, POINT to, MdRect slot, int button) {
    if (pen.button >= 0 || pen.route(s, root, from, slot, MD_BUTTON, button, 1) != 1)
        return 0;
    return pen.route(s, root, to, slot, MD_MOVE, 0, 0);
}

inline bool contact() {
    return mouse.buttons || pen.button >= 0 || deferred.button >= 0;
}

inline bool busyOther(MdSource s) {
    return (mouse.buttons && !same(s, mouse.source)) || (pen.button >= 0 && !same(s, pen.source)) ||
           (deferred.button >= 0 && !same(s, deferred.source));
}

inline void cancelSource(MdSource s) {
    if (same(s, deferred.source))
        deferred.clear();
    if (same(s, mouse.source))
        mouse.finish();
    if (same(s, pen.source))
        pen.finish();
}

void cancel() {
    deferred.clear();
    mouse.finish();
    pen.finish();
}
} // namespace extension

int md_borrowing_pointer() {
    return extension::mouse.source.window != 0;
}

int md_over_source(MdSource s, MdPoint p) {
    MdRect slot{};
    if (!md_windows_slot(&slot))
        return 0;
    if (!md_display_source(s) || extension::busyOther(s) ||
        (!md_direct_active() && !extension::contact() && !exposeSource(s, {p.x, p.y}, slot, false)))
        return 0;
    return extension::atRoot(checked(s), {p.x, p.y}, slot);
}

// The viewer already owns title drags, double clicks, sizing and caption
// buttons. A second physical press on the source frame starts a native
// move/size loop on the hidden desktop. Keep real client tabs clickable.
int md_frame_hit(MdSource s, MdPoint local) {
    HWND root = checked(s);
    if (!root)
        return 0;
    RECT r = bounds(root);
    POINT p{r.left + local.x, r.top + local.y};
    if (!PtInRect(&r, p))
        return 0;
    int dpi = GetDpiForWindow(root);
    int unit = dpi > 0 ? dpi : 96;
    int edge = MulDiv(10, unit, 96);
    if (local.y > MulDiv(48, unit, 96) && local.x > edge && r.right - p.x > edge &&
        r.bottom - p.y > edge)
        return 0;
    if (attached::secondary(root, GetAncestor(WindowFromPoint(p), GA_ROOT)))
        return 0;
    DWORD_PTR part = 0;
    if (!SendMessageTimeoutW(root, WM_NCHITTEST, 0, MAKELPARAM(p.x, p.y), SMTO_BLOCK | SMTO_ABORTIFHUNG,
                             15, &part)) {
        WINDOWINFO wi{};
        wi.cbSize = sizeof(wi);
        return GetWindowInfo(root, &wi) && !PtInRect(&wi.rcClient, p);
    }
    return part == HTCAPTION || (part >= HTLEFT && part <= HTBORDER) || part == HTCLOSE ||
           part == HTMINBUTTON || part == HTMAXBUTTON || part == HTSYSMENU;
}

void md_poll_pointer() {
    extension::mouse.poll();
    auto &deferred = extension::deferred;
    if (deferred.button >= 0 && (!md_pad_active() || GetTickCount64() - deferred.began > 15000))
        deferred.clear();
    auto &pen = extension::pen;
    if (pen.button >= 0 && GetTickCount64() - pen.last > 15000)
        pen.finish();
}

int md_local_target(MdSource s, MdPoint pos, int kind, int a, int b, int held, const char *text) {
    HWND root = checked(s);
    if (!root)
        return 0;
    MdRect slot{};
    if (md_windows_slot(&slot)) {
        if (kind == MD_BUTTON || kind == MD_MOVE || kind == MD_SCROLL) {
            RECT r = bounds(root);
            POINT p{r.left + pos.x, r.top + pos.y};
            if (!PtInRect(&r, p))
                return 0;
            if (extension::busyOther(s) ||
                (!extension::contact() && !exposeSource(s, p, slot, kind != MD_MOVE)))
                return 0;
            int ret = extension::mouse.send(s, root, p, slot, kind, a, b);
            if (ret == 1 && kind == MD_BUTTON && a == 1)
                md_menu_point(s, {int(p.x), int(p.y)});
            if (ret >= 0)
                return ret;
        } else if (kind == MD_KEY && GetForegroundWindow() == root && md_unlocked()) {
            RECT r = bounds(root);
            GUITHREADINFO gui{sizeof(gui)};
            if (extension::inside(slot,
                                  {r.left + (r.right - r.left) / 2, r.top + (r.bottom - r.top) / 2}) &&
                GetGUIThreadInfo(GetWindowThreadProcessId(root, nullptr), &gui) && gui.hwndFocus &&
                GetAncestor(gui.hwndFocus, GA_ROOT) == root && checked(s) == root &&
                GetForegroundWindow() == root) {
                md_shortcut(a, b);
                return 1;
            }
        }
    }
    return md_target(s, pos, kind, a, b, held, text);
}
