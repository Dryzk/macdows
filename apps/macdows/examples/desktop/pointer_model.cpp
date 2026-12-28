// A deterministic Win32 model for the two native input paths.
// All interactive APIs below are replaced before including production code.
// No window is created and no input can be delivered to a real application.
// cl /std:c++20 /EHsc /DNOMINMAX /DUNICODE /D_UNICODE pointer_model.cpp user32.lib
#include <windows.h>
#include <cassert>
#include <algorithm>
#include <cstdio>
#include <vector>
#include "../../src/native/native.h"

namespace {
constexpr MdSource fixture{10, 101}, sibling{11, 202};
HWND siblingRoot = (HWND)(uintptr_t)sibling.window;
constexpr MdRect desktop{-2560, 0, 2560, 1440};
constexpr RECT rectangle{-2050, 200, -1050, 1000};
HWND fixtureRoot = (HWND)(uintptr_t)fixture.window;
HWND other = (HWND)(uintptr_t)12;
HWND hostedControl = (HWND)(uintptr_t)13;
HWND front = fixtureRoot, hitRoot = fixtureRoot;
bool desktopVisible = true, live = true, driving = false;
RECT clip{-2560, 0, 2560, 1440};
int clicks = 0, typed = 0, post = 0, fallbacks = 0, pressed = 0, penCount = 0, seenUps = 0;
DWORD tick = 100;
DWORD_PTR zone = HTCAPTION;
unsigned titleChecks = 0;
unsigned editOn = 0, editOff = 0;
bool chromium = true, exported = true, refuseActivation = false;

LRESULT hitTest(HWND h, UINT msg, WPARAM w, LPARAM xy, UINT, UINT timeout, PDWORD_PTR out) {
    if (msg == WM_ACTIVATE) {
        assert(h == fixtureRoot && xy == 0 && timeout <= 32);
        if (refuseActivation)
            return 0;
        if (w == WA_ACTIVE)
            editOn++;
        else {
            assert(w == WA_INACTIVE);
            editOff++;
        }
        return 1;
    }
    assert(h == fixtureRoot && msg == WM_NCHITTEST && timeout <= 15);
    POINT p{SHORT(LOWORD(xy)), SHORT(HIWORD(xy))};
    assert(PtInRect(&rectangle, p));
    assert(p.x == rectangle.left + 120 && p.y == rectangle.top + 21);
    titleChecks++;
    *out = zone;
    return zone != HTERROR;
}

BOOL windowDetails(HWND h, PWINDOWINFO info) {
    assert(h == fixtureRoot && info->cbSize == sizeof(WINDOWINFO));
    info->rcClient = rectangle;
    info->rcClient.top += 38;
    return TRUE;
}

POINT cursor{200, 320}, home{};
int starts = 0, finishes = 0;
bool interrupted = false;
std::vector<INPUT> mouseEvents;
std::vector<POINTER_TYPE_INFO> penEvents;

HWND checked(MdSource src) {
    if (src.window == sibling.window && src.pid == sibling.pid)
        return siblingRoot;
    return src.window == fixture.window && src.pid == fixture.pid ? fixtureRoot : nullptr;
}

RECT bounds(HWND) {
    return rectangle;
}

int metric(int n) {
    switch (n) {
        case SM_XVIRTUALSCREEN:
            return -2560;
        case SM_YVIRTUALSCREEN:
            return 0;
        case SM_CXVIRTUALSCREEN:
            return 5120;
        case SM_CYVIRTUALSCREEN:
            return 1440;
        case SM_CXSCREEN:
            return 2560;
        case SM_CYSCREEN:
            return 1440;
    }
    return 0;
}

UINT fakeBatch(UINT n, INPUT *events, int) {
    if (interrupted && n == 2)
        n = 1;
    for (unsigned i = 0; i < n; i++) {
        auto &event = events[i];
        assert(event.type == INPUT_MOUSE);
        mouseEvents.push_back(event);
        auto &m = event.mi;
        if (m.dwFlags & MOUSEEVENTF_MOVE) {
            assert(m.dwFlags & MOUSEEVENTF_ABSOLUTE);
            assert(m.dwFlags & MOUSEEVENTF_VIRTUALDESK);
            cursor = {LONG(m.dx * 5120 / 65536 - 2560), LONG(m.dy * 1440 / 65536)};
            assert(PtInRect(&rectangle, cursor));
        }
        if (m.dwFlags & (MOUSEEVENTF_LEFTDOWN | MOUSEEVENTF_RIGHTDOWN | MOUSEEVENTF_MIDDLEDOWN))
            clicks++;
        if (m.dwFlags & (MOUSEEVENTF_LEFTUP | MOUSEEVENTF_RIGHTUP | MOUSEEVENTF_MIDDLEUP))
            seenUps++;
    }
    return n;
}

BOOL touch(HSYNTHETICPOINTERDEVICE, const POINTER_TYPE_INFO *items, UINT n) {
    assert(n == 1 && items->type == PT_PEN);
    assert(PtInRect(&rectangle, items->penInfo.pointerInfo.ptPixelLocation));
    penEvents.push_back(*items);
    return TRUE;
}
} // namespace

int md_unlocked() {
    return desktopVisible;
}

namespace attached {
bool secondary(HWND, HWND) {
    return false;
}
} // namespace attached

int md_pad_active() {
    return driving;
}

int md_windows_slot(MdRect *out) {
    *out = desktop;
    return live;
}

int md_slot_active(MdRect) {
    return live;
}

int md_buttons() {
    return pressed;
}

static int menuRequests = 0;
static bool nativeClient = false;

int md_native_content(MdSource) {
    return nativeClient;
}

void md_expect_menu() {
    ++menuRequests;
}

int md_direct_active() {
    return starts != finishes;
}

int md_direct_begin(MdSource src, MdPoint at) {
    if (!driving || pressed || !checked(src) || !desktopVisible || !live || hitRoot != fixtureRoot)
        return 0;
    home = cursor;
    cursor = {at.x, at.y};
    starts++;
    return 1;
}

int md_direct_end() {
    cursor = home;
    finishes++;
    return 1;
}

int md_target(MdSource, MdPoint, int, int, int, int, const char *) {
    ++fallbacks;
    return 1;
}

void md_shortcut(int, int) {
    ++typed;
}

#undef PostMessageW
#define PostMessageW(...) (++post)
#define GetSystemMetrics metric
#define WindowFromPoint(...) hitRoot
#define GetAncestor(window, ...) ((window) == hostedControl ? fixtureRoot : (window))
#define IsChild(root, h) ((root) == fixtureRoot && (h) == hostedControl)
#define IsWindowVisible(...) TRUE
#define IsIconic(...) FALSE
#define IsWindowEnabled(...) TRUE
#define GetForegroundWindow() front
#define GetWindowThreadProcessId(...) (1u)
#define GetGUIThreadInfo(n, gui) ((gui)->hwndFocus = front, TRUE)
#define GetCursorPos(p) (*(p) = cursor, TRUE)
#define GetClipCursor(p) (*(p) = clip, TRUE)
#define SetCursorPos(x, y) (cursor = POINT{x, y}, TRUE)
#define GetTickCount64() (tick)
#define GetDpiForWindow(h) ((void)(h), 120u)
#define SendMessageTimeoutW hitTest
#define GetWindowInfo windowDetails
#define SendInput fakeBatch
#define CreateSyntheticPointerDevice(...) ((HSYNTHETICPOINTERDEVICE)(uintptr_t)(++penCount))
#define DestroySyntheticPointerDevice(...) ((void)0)
#define InjectSyntheticPointerInput touch

bool exposeSource(MdSource, POINT, MdRect, bool) {
    return true;
}

#include "../../src/native/windows/pointer.hpp"

int md_pad_owns_source(MdSource s) {
    return driving && front == other && checked(s);
}

void md_menu_point(MdSource, MdPoint) {
}

int md_display_source(MdSource s) {
    return exported && checked(s);
}

bool owned(HWND root, HWND ch) {
    return root == fixtureRoot && ch == root;
}

int testClass(HWND h, wchar_t *buf, int n) {
    assert(h == fixtureRoot);
    return swprintf_s(buf, n, L"%s", chromium ? L"Chrome_WidgetWin_1" : L"Edit");
}

#define GetClassNameW testClass
#include "../../src/native/windows/edit_focus.hpp"

struct Route {
    HWND root{}, hover{}, grab{};
    bool projected{};
} testRoute;

Route *findRoute(MdSource s) {
    return checked(s) == testRoute.root ? &testRoute : nullptr;
}

namespace controls {
bool island = false;

bool modern(HWND) {
    return island;
}
} // namespace controls

#include "../../src/native/windows/controller.hpp"

static void testController() {
    using controller::Path;
    POINT p{rectangle.left + 126, rectangle.top + 215};
    auto click = [&](int which = 0) {
        return controller::path(fixture, fixtureRoot, p, desktop, MD_BUTTON, which, 1);
    };
    driving = true;
    front = other;
    hitRoot = fixtureRoot;
    for (bool web : {false, true}) {
        chromium = web;
        assert(click() == Path::Window && front == other);
        assert(click(1) == Path::Pointer);
    }
    controls::island = true;
    assert(click() == Path::Pointer);
    hitRoot = hostedControl;
    assert(click() == Path::Pointer);
    auto wheel = [&] { return controller::path(fixture, fixtureRoot, p, desktop, MD_SCROLL, 120, 0); };
    assert(wheel() == Path::Hosted);
    controls::island = false;
    assert(wheel() == Path::Reject);
    hitRoot = other;
    assert(click() == Path::Reject);
    hitRoot = fixtureRoot;
    exported = false;
    assert(click() == Path::Reject);
    exported = true;
    desktopVisible = false;
    assert(click() == Path::Reject);
    desktopVisible = true;
    front = fixtureRoot;
    assert(click() == Path::Reject);
    testRoute = {fixtureRoot, fixtureRoot, fixtureRoot, true};
    auto messages = post;
    md_hover_state(fixture, 0);
    assert(post == messages);
    controller::cancel(testRoute);
    assert(!testRoute.grab && !testRoute.hover && !testRoute.projected && post == messages + 2);
    puts("Controller: generic and web clicks preserve focus, native menus, cancellation and unrelated "
         "targets passed");
}

static void testEditing() {
    auto &b = edit::browser;
    auto ready = [&] { return b.ready(fixture, fixtureRoot, fixtureRoot); };
    front = other;
    driving = true;
    desktopVisible = true;
    live = true;
    assert(!b.ready(fixture, fixtureRoot, other));
    assert(!b.ready({10, 102}, fixtureRoot, fixtureRoot));
    chromium = false;
    assert(!ready());
    chromium = true;
    driving = false;
    assert(!ready());
    driving = true;
    exported = false;
    assert(!ready());
    exported = true;
    desktopVisible = false;
    assert(!ready());
    desktopVisible = true;
    live = false;
    assert(!ready());
    live = true;
    refuseActivation = true;
    assert(!ready());
    refuseActivation = false;
    assert(!editOn && !editOff);
    for (int i = 0; i < 80; i++)
        assert(ready());
    assert(editOn == 1 && editOff == 0 && front == other);
    b.end({10, 102});
    assert(!editOff);
    b.end(fixture);
    b.end(fixture);
    assert(editOff == 1);
    assert(ready() && editOn == 2);
    front = fixtureRoot;
    b.acquired(fixture);
    b.end(fixture);
    assert(editOff == 1 && !b.matches(fixture));
    puts("Chromium: one activation per edit interval, exact source only, real focus and duplicate blur "
         "handled");
}

static void testHeader() {
    auto &header = extension::deferred;
    POINT at{rectangle.left + 120, rectangle.top + 21};
    auto verified = [&](POINT point, int b, int down) {
        MdPoint held{};
        int sent = header.route(fixture, fixtureRoot, point, desktop, MD_BUTTON, b, down,
                                b == 1 && !down ? &held : nullptr);
        if (sent != MD_CONTEXT_HELD)
            return sent;
        assert(b == 1 && !down && md_direct_active());
        assert(held.x == point.x && held.y == point.y);
        return md_direct_end();
    };
    auto tap = [&](int b, int down) { return verified(at, b, down); };
    auto count = mouseEvents.size();
    auto pens = penEvents.size();
    assert(tap(0, 1) == -1); // Local Mac touchpad still uses the existing path.
    driving = true;
    assert(header.route(fixture, fixtureRoot, {at.x, at.y + 101}, desktop, MD_BUTTON, 0, 1) == -1);
    for (int i = 0; i < 128; i++) {
        int b = i % 2;
        pressed = 1 << b;
        assert(tap(b, 1) == 1 && header.button == b && starts == i);
        assert(header.route(fixture, fixtureRoot, at, desktop, MD_MOVE, 0, 0) == 1);
        assert(mouseEvents.size() == count && cursor.x == 200 && cursor.y == 320);
        pressed = 0;
        assert(tap(b, 0) == 1 && header.button < 0 && starts == finishes && finishes == i + 1);
        assert(mouseEvents.size() == count + 2 && penEvents.size() == pens);
        assert(mouseEvents[count].mi.dwFlags & extension::press[b]);
        assert(mouseEvents[count + 1].mi.dwFlags & extension::lift[b]);
        assert(mouseEvents[count].mi.dwExtraInfo == MD_OWN_POINTER);
        assert(mouseEvents[count + 1].mi.dwExtraInfo == MD_OWN_POINTER);
        assert(cursor.x == 200 && cursor.y == 320);
        count += 2;
    }
    zone = HTCAPTION;
    assert(tap(0, 1) == 1 && tap(0, 0) == 1 && mouseEvents.size() == count);
    zone = HTCLIENT;
    assert(tap(1, 1) == 1);
    hitRoot = other;
    assert(tap(1, 0) == 1 && mouseEvents.size() == count);
    hitRoot = fixtureRoot;
    assert(tap(1, 1) == 1);
    assert(header.route(fixture, fixtureRoot, {at.x + 21, at.y}, desktop, MD_MOVE, 0, 0) == 1);
    assert(tap(1, 0) == 1 && mouseEvents.size() == count);
    assert(tap(1, 1) == 1);
    pressed = MD_RIGHT;
    assert(tap(1, 0) == 0 && mouseEvents.size() == count);
    pressed = 0;
    assert(tap(0, 1) == 1);
    live = false;
    assert(tap(0, 0) == 0 && mouseEvents.size() == count);
    live = true;
    assert(tap(1, 1) == 1);
    tick += 16000;
    assert(tap(1, 0) == 1 && mouseEvents.size() == count);
    interrupted = true;
    assert(tap(0, 1) == 1 && tap(0, 0) == 0);
    interrupted = false;
    assert(mouseEvents.size() == count + 2 && clicks == seenUps && starts == finishes);
    assert(cursor.x == 200 && cursor.y == 320 && header.button < 0);
    assert(tap(1, 1) == 1);
    extension::cancel();
    assert(header.button < 0 && starts == finishes && mouseEvents.size() == count + 2);
    POINT content{at.x, at.y + 140};
    auto send = [&](int button, int down) { return verified(content, button, down); };
    const auto menus = menuRequests;
    const auto base = mouseEvents.size();
    assert(send(0, 1) == -1);
    assert(send(1, 1) == 1 && send(1, 0) == 1 && menuRequests == menus + 1);
    nativeClient = true;
    assert(send(0, 1) == 1 && send(0, 0) == 1 && mouseEvents.size() == base + 4);
    assert(send(0, 1) == 1);
    POINT motion{content.x + 23, content.y};
    assert(header.route(fixture, fixtureRoot, motion, desktop, MD_MOVE, 0, 0) == 1);
    assert(header.button < 0 && extension::pen.button == 0);
    assert(extension::pen.route(fixture, fixtureRoot, motion, desktop, MD_BUTTON, 0, 0) == 1);
    assert(!extension::contact() && mouseEvents.size() == base + 4 && starts == finishes);
    // The app can read GetCursorPos much later than SendInput. A controller
    // that verified its viewer must leave an open menu at that exact point.
    MdPoint handoff{};
    assert(send(1, 1) == 1);
    assert(header.route(fixture, fixtureRoot, content, desktop, MD_BUTTON, 1, 0, &handoff) ==
           MD_CONTEXT_HELD);
    assert(md_direct_active() && cursor.x == content.x && cursor.y == content.y);
    tick += 210;
    assert(cursor.x == handoff.x && cursor.y == handoff.y);
    assert(md_direct_end() && starts == finishes && cursor.x == 200 && cursor.y == 320);
    assert(mouseEvents.size() == base + 6);
    assert(send(1, 1) == 1);
    hitRoot = other;
    assert(header.route(fixture, fixtureRoot, content, desktop, MD_BUTTON, 1, 0, &handoff) == 1);
    hitRoot = fixtureRoot;
    assert(!md_direct_active() && mouseEvents.size() == base + 6);
    // The source is still hittable in Windows, but another window may
    // have covered its viewer on the Mac before the release arrived.
    const auto before = starts;
    assert(send(1, 1) == 1);
    assert(header.route(fixture, fixtureRoot, content, desktop, MD_BUTTON, 1, 0) == 1);
    assert(header.button < 0 && starts == before && mouseEvents.size() == base + 6);
    assert(!md_direct_active() && cursor.x == 200 && cursor.y == 320);
    puts("Delayed context menu retained its source, cancelled clicks never acquired the cursor");
    nativeClient = false;
    puts("Controller: first client click, right-click menu and early drag passed");
    puts("Header: 128 deferred left/right clicks, no pen, exact returns, occlusion, cancellation and "
         "partial sends passed");
}

static void testMultipleSources() {
    driving = false;
    hitRoot = front = fixtureRoot;
    cursor = {200, 320};
    const int initialDown = clicks, initialUp = seenUps;
    auto send = [](MdSource s, int kind, int a, int b) {
        return md_local_target(s, {231, 185}, kind, a, b, 0, "");
    };
    for (int i = 0; i < 80; ++i) {
        hitRoot = fixtureRoot;
        assert(send(fixture, MD_MOVE, 0, 0));
        hitRoot = siblingRoot;
        // B's first event can be a click or a wheel before A's late leave.
        if (i % 2)
            assert(send(sibling, MD_SCROLL, 120, 0));
        assert(send(sibling, MD_BUTTON, 0, 1));
        md_hover_state(fixture, 0);
        extension::cancelSource(fixture);
        assert(extension::mouse.buttons == 1 && extension::same(extension::mouse.source, sibling));
        assert(!send(fixture, MD_BUTTON, 1, 1));
        assert(send(sibling, MD_BUTTON, 0, 0));
        extension::cancelSource(sibling);
        assert(!md_borrowing_pointer() && cursor.x == 200 && cursor.y == 320);
        tick += 4;
    }
    assert(clicks == initialDown + 80 && seenUps == initialUp + 80);
    hitRoot = fixtureRoot;
    assert(send(fixture, MD_MOVE, 0, 0));
    cursor.x += 50;
    hitRoot = siblingRoot;
    assert(!send(sibling, MD_BUTTON, 0, 1));
    extension::cancelSource(fixture);
    assert(clicks == initialDown + 80);
    hitRoot = fixtureRoot;
    driving = true;
    assert(extension::pen.route(fixture, fixtureRoot, {-1600, 320}, desktop, MD_BUTTON, 0, 1) == 1);
    extension::cancelSource(sibling);
    assert(extension::busyOther(sibling) && !extension::busyOther(fixture));
    extension::cancelSource(fixture);
    assert(!extension::contact());
    puts("Two source windows: first press, wheel, drag, late leave and scoped teardown passed");
}

int main() {
    for (int hit :
         {HTCAPTION, HTTOPLEFT, HTTOP, HTTOPRIGHT, HTCLOSE, HTMAXBUTTON, HTMINBUTTON, HTERROR}) {
        zone = static_cast<DWORD_PTR>(hit);
        assert(md_frame_hit(fixture, {120, 21}));
    }
    zone = HTCLIENT;
    assert(!md_frame_hit(fixture, {120, 21})); // Browser tab on a custom frame.
    assert(!md_frame_hit(fixture, {120, 180}) && !md_frame_hit(fixture, {-1, 21}));
    assert(!md_frame_hit({10, 102}, {120, 21}) && titleChecks == 9);
    assert(mouseEvents.empty() && penEvents.empty() && !post);
    puts("Caption and resize borders recognized at negative X, custom tabs remain interactive");
    MdPoint location{120, 150};
    auto local = [&](int kind, int a, int b) {
        return md_local_target(fixture, location, kind, a, b, 0, "test");
    };
    assert(local(MD_BUTTON, 0, 1) && md_borrowing_pointer());
    assert(cursor.x == -1930 && cursor.y == 350);
    location = {420, 460};
    assert(local(MD_MOVE, 0, 0) && cursor.x == -1630 && cursor.y == 660);
    assert(local(MD_BUTTON, 0, 0));
    tick += 25;
    md_poll_pointer();
    assert(!md_borrowing_pointer() && clicks == 1 && seenUps == 1 && cursor.x == 200 &&
           cursor.y == 320);
    assert(local(MD_SCROLL, 120, -90));
    assert(mouseEvents.back().mi.dwFlags & MOUSEEVENTF_HWHEEL);
    assert(int(mouseEvents.back().mi.mouseData) == -90);
    tick += 23;
    md_poll_pointer();
    assert(local(MD_TEXT, 0, 0) && typed == 0 && fallbacks == 1);
    assert(local(MD_KEY, 65, 2) && typed == 1);
    front = other;
    assert(local(MD_TEXT, 0, 0) && typed == 1 && fallbacks == 2);
    front = fixtureRoot;
    hitRoot = other;
    assert(!local(MD_BUTTON, 0, 1));
    hitRoot = fixtureRoot;
    desktopVisible = false;
    assert(!local(MD_BUTTON, 0, 1));
    desktopVisible = true;
    pressed = 1;
    assert(!local(MD_BUTTON, 0, 1));
    pressed = 0;
    clip.left = 0;
    assert(!local(MD_BUTTON, 0, 1));
    clip.left = -2560;
    location = {-10, 90};
    assert(!local(MD_BUTTON, 1, 1));
    location = {680, 350};
    assert(clicks == 1 && !md_borrowing_pointer());
    assert(local(MD_BUTTON, 1, 1));
    hitRoot = other;
    assert(!local(MD_MOVE, 0, 0));
    hitRoot = fixtureRoot;
    assert(!md_borrowing_pointer() && clicks == 2 && seenUps == 2 && post == 1);
    assert(local(MD_BUTTON, 2, 1));
    extension::cancel();
    assert(clicks == 3 && seenUps == 3 && !md_borrowing_pointer());
    driving = true;
    auto &pen = extension::pen;
    for (int b : {0, 1}) {
        assert(pen.route(fixture, fixtureRoot, {-1600, 320}, desktop, MD_BUTTON, b, 1) == 1);
        assert(pen.route(fixture, fixtureRoot, {-1500, 403}, desktop, MD_MOVE, 0, 0) == 1);
        assert(pen.route(fixture, fixtureRoot, {-1460, 483}, desktop, MD_BUTTON, b, 0) == 1);
        assert(penEvents.size() == 4);
        auto &first = penEvents.front().penInfo;
        assert(first.pointerInfo.pointerFlags & POINTER_FLAG_DOWN);
        assert((first.penFlags & PEN_FLAG_BARREL) == unsigned(b ? PEN_FLAG_BARREL : 0));
        assert(penEvents[1].penInfo.pointerInfo.pointerFlags & POINTER_FLAG_UPDATE);
        assert(penEvents[3].penInfo.pointerInfo.pointerFlags & POINTER_FLAG_UP);
        penEvents.clear();
    }
    assert(pen.route(fixture, fixtureRoot, {-1710, 435}, desktop, MD_BUTTON, 0, 1) == 1);
    hitRoot = other;
    assert(pen.route(fixture, fixtureRoot, {-1700, 440}, desktop, MD_MOVE, 0, 0) == 0);
    assert(penEvents.back().penInfo.pointerInfo.pointerFlags & POINTER_FLAG_CANCELED);
    assert(cursor.x == 200 && cursor.y == 320);
    driving = false;
    hitRoot = fixtureRoot;
    location = {140, 155};
    assert(local(MD_MOVE, 0, 0) && md_borrowing_pointer());
    assert(cursor.x == -1910 && cursor.y == 355);
    auto sent = mouseEvents.size();
    for (int i = 0; i < 7; i++) {
        tick += 220;
        md_poll_pointer();
        assert(md_borrowing_pointer());
        md_hover_state(fixture, 1);
    }
    assert(mouseEvents.size() == sent);
    md_hover_state({fixture.window, 79}, 0);
    assert(md_borrowing_pointer());
    md_hover_state(fixture, 0);
    assert(!md_borrowing_pointer() && cursor.x == 200 && cursor.y == 320);
    assert(local(MD_MOVE, 0, 0));
    cursor.y += 7;
    tick += 10;
    md_poll_pointer();
    md_hover_state(fixture, 1);
    assert(!md_borrowing_pointer() && cursor.x == 200 && cursor.y == 320);
    assert(local(MD_MOVE, 0, 0));
    hitRoot = other;
    tick += 110;
    md_poll_pointer();
    assert(!md_borrowing_pointer());
    hitRoot = fixtureRoot;
    assert(local(MD_MOVE, 0, 0));
    tick += 810;
    md_poll_pointer();
    assert(!md_borrowing_pointer() && cursor.x == 200 && cursor.y == 320);
    assert(local(MD_MOVE, 0, 0));
    assert(local(MD_BUTTON, 0, 1));
    md_hover_state(fixture, 0);
    assert(md_borrowing_pointer());
    location = {320, 215};
    assert(local(MD_MOVE, 0, 0) && local(MD_BUTTON, 0, 0));
    tick += 25;
    md_poll_pointer();
    assert(!md_borrowing_pointer() && clicks == 4 && seenUps == 4);
    puts("native hover, dwell, leave, physical takeover, occlusion, expiry and drag balance passed");
    printf("virtual mouse, wheel, text, pen, held-button cleanup, occlusion and rejected targets "
           "passed\n");
    testHeader();
    testEditing();
    testController();
    testMultipleSources();
}
