// In-process input tests. Never register a real device or inspect the desktop.
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <algorithm>
#include <cassert>
#include <cstdio>
#include "../../src/native/native.h"
static const HWND dashboard = (HWND)uintptr_t(1), viewer = (HWND)uintptr_t(2), pad = (HWND)uintptr_t(3);
static RAWINPUTDEVICE registered = {1, 2, RIDEV_DEVNOTIFY, dashboard};
static HWND front = viewer, hit = viewer;
static RAWINPUT mouseReport{};
static int deliveredTo, dy, dx, events;
static unsigned changes;
static DWORD stamp;
static bool fail, queryFailed, shortReport;

static UINT lookupDevices(RAWINPUTDEVICE *out, UINT *count, UINT len) {
    if (queryFailed)
        return UINT(-1);
    assert(*count >= 2 && len == sizeof(registered));
    out[0] = {1, 6, 0, dashboard}; // Keyboard registration must never be touched.
    out[1] = registered;
    return registered.dwFlags == RIDEV_REMOVE ? 1 : 2;
}

static BOOL subscribe(const RAWINPUTDEVICE *r, UINT n, UINT len) {
    assert(n == 1 && len == sizeof(*r) && r->usUsagePage == 1 && r->usUsage == 2);
    assert(r->dwFlags == 0 || r->dwFlags == RIDEV_REMOVE || r->dwFlags == RIDEV_DEVNOTIFY);
    if (fail)
        return FALSE;
    ++changes;
    registered = *r;
    return TRUE;
}

static UINT data(HRAWINPUT, UINT command, void *out, UINT *size, UINT header) {
    assert(command == RID_INPUT && *size >= sizeof(mouseReport) &&
           header == sizeof(mouseReport.header));
    *static_cast<RAWINPUT *>(out) = mouseReport;
    *size = sizeof(mouseReport);
    return shortReport ? sizeof(RAWINPUTHEADER) : *size;
}

static BOOL pointerAt(POINT *p) {
    *p = {200, 120};
    return TRUE;
}

void md_emit(int which, int kind, int y, int x, int px, int py, const char *text) {
    assert(kind == MD_SCROLL && px == 200 && py == 120 && !text);
    deliveredTo = which;
    dy += y;
    dx += x;
    ++events;
}

#define GetRegisteredRawInputDevices lookupDevices
#define RegisterRawInputDevices subscribe
#define GetRawInputData data
#define GetMessageTime() stamp
#define GetTickCount() stamp
#define GetCursorPos pointerAt
#define GetForegroundWindow() front
#define WindowFromPoint(p) hit
#include "../../src/native/windows/wheel.hpp"

int main() {
    WheelInput::Burst axis;
    assert(axis.consume(true, 120, 10) == 120);
    for (int t = 0; t < 10; t++)
        assert(!axis.consume(false, 12, 10 + 16 * t));
    assert(axis.consume(false, -12, 171) == -12);
    assert(axis.consume(true, -120, 172) == -108);
    for (int t = 0; t < 9; t++)
        assert(!axis.consume(false, -12, 180 + 14 * t));
    assert(axis.consume(true, -120, 305) == -120);
    assert(axis.consume(false, -120, 530) == -120);
    assert(axis.consume(true, 120, 0xfffffff0u) == 120);
    assert(!axis.consume(false, 120, 8));
    WheelInput router;
    router.focus(viewer);
    router.focus(viewer);
    assert(changes == 1 && registered.hwndTarget == viewer && registered.dwFlags == 0);
    mouseReport.header.dwType = RIM_TYPEMOUSE;
    mouseReport.header.hDevice = (HANDLE)uintptr_t(4);
    auto physical = [&](int d, bool horizontal = false) {
        mouseReport.data.mouse.usButtonFlags = horizontal ? RI_MOUSE_HWHEEL : RI_MOUSE_WHEEL;
        mouseReport.data.mouse.usButtonData = USHORT(d);
        router.input(viewer, MD_VIEW, nullptr);
    };
    for (int i = 0; i < 1000; i++) {
        stamp = DWORD(i * 2);
        physical(12);
        router.deliver(viewer, MD_VIEW, false, false, 12, {200, 120});
    }
    assert(events == 1000 && dy == 12000 && dx == 0 && deliveredTo == MD_VIEW);
    stamp += 2;
    router.deliver(viewer, MD_VIEW, false, false, -120, {200, 120});
    physical(-120);
    assert(events == 1001 && dy == 11880);
    physical(-120, true);
    router.deliver(viewer, MD_VIEW, false, true, -120, {200, 120});
    assert(events == 1002 && dx == -120);
    hit = dashboard;
    physical(120);
    hit = viewer;
    front = dashboard;
    physical(120);
    front = viewer;
    shortReport = true;
    physical(120);
    shortReport = false;
    front = viewer;
    mouseReport.header.hDevice = nullptr;
    physical(120);
    mouseReport.header.hDevice = (HANDLE)uintptr_t(4);
    mouseReport.header.dwType = RIM_TYPEKEYBOARD;
    physical(120);
    mouseReport.header.dwType = RIM_TYPEMOUSE;
    physical(0);
    mouseReport.data.mouse.usButtonFlags = RI_MOUSE_LEFT_BUTTON_DOWN;
    router.input(viewer, MD_VIEW, nullptr);
    assert(events == 1002);
    assert(router.localMotion(viewer, 80) == 0);
    mouseReport.data.mouse.usButtonFlags = 0;
    mouseReport.data.mouse.lLastX = 71;
    mouseReport.data.mouse.usFlags = MOUSE_MOVE_ABSOLUTE;
    router.input(viewer, MD_VIEW, nullptr);
    assert(router.localMotion(viewer, 80) == 0);
    mouseReport.header.hDevice = nullptr;
    mouseReport.data.mouse.usFlags = 0;
    router.input(viewer, MD_VIEW, nullptr);
    assert(router.localMotion(viewer, 80) == 0);
    mouseReport.header.hDevice = (HANDLE)uintptr_t(4);
    stamp = 0xfffffff0;
    router.input(viewer, MD_VIEW, nullptr);
    stamp = 8;
    assert(router.localMotion(viewer, 40) == 1 && router.localMotion(viewer, 20) == 0);
    front = dashboard;
    assert(router.localMotion(viewer, 40) == -1);
    front = viewer;
    stamp = 170;
    assert(router.localMotion(viewer, 500) == 0);
    mouseReport.data.mouse.lLastX = 0;
    assert(events == 1002);
    printf("Viewer: relative mouse motion, expiry, inactive and absolute corrections passed\n");
    router.focus(pad);
    front = hit = pad;
    assert(changes == 3 && registered.hwndTarget == pad);
    mouseReport.data.mouse.usButtonFlags = RI_MOUSE_WHEEL;
    mouseReport.data.mouse.usButtonData = 120;
    router.input(pad, MD_PAD, nullptr);
    router.deliver(pad, MD_PAD, false, false, 120, {200, 120});
    assert(deliveredTo == MD_PAD && events == 1003 && dy == 12000);
    queryFailed = true;
    router.focus(nullptr);
    assert(changes == 3 && registered.hwndTarget == pad);
    queryFailed = false;
    router.focus(nullptr);
    assert(changes == 4 && registered.hwndTarget == dashboard && registered.dwFlags == RIDEV_DEVNOTIFY);
    fail = true;
    router.focus(pad);
    router.deliver(pad, MD_PAD, false, false, 120, {200, 120});
    assert(events == 1004 && dy == 12120 && changes == 4);
    router.focus(nullptr);
    fail = false;
    registered = {1, 2, RIDEV_INPUTSINK, dashboard};
    router.focus(viewer);
    assert(changes == 4 && registered.hwndTarget == dashboard);
    router.focus(nullptr);
    registered = {1, 2, RIDEV_REMOVE, nullptr};
    router.focus(viewer);
    router.focus(nullptr);
    assert(changes == 6 && registered.dwFlags == RIDEV_REMOVE && !registered.hwndTarget);
    router.focus(viewer);
    registered = {1, 2, 0, dashboard};
    router.focus(nullptr);
    assert(changes == 7 && registered.hwndTarget == dashboard);
    printf(
        "Wheel: 1000 paired reports emitted once, precision, sign, ownership and restoration passed\n");
}
