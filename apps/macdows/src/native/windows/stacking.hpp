// Keep input confined to the requested export on the session's private display.
// This file is included by desktop.cpp after the HWND and lease helpers.
#pragma once

namespace stacking {
inline bool onDisplay(RECT frame, MdRect slot) {
    const LONG x = frame.left + (frame.right - frame.left) / 2;
    const LONG y = frame.top + (frame.bottom - frame.top) / 2;
    return x >= slot.x && x < slot.x + slot.w && y >= slot.y && y < slot.y + slot.h;
}

inline bool movable(HWND h, MdSource source, MdRect slot, POINT at) {
    if (!h || checked(source) != h || !md_display_source(source) || !IsWindowVisible(h) ||
        !IsWindowEnabled(h) || IsIconic(h) || GetWindow(h, GW_OWNER) || IsHungAppWindow(h))
        return false;
    RECT frame = bounds(h);
    if (!PtInRect(&frame, at) || !onDisplay(frame, slot))
        return false;
    GUITHREADINFO info{sizeof(info)};
    return GetGUIThreadInfo(GetWindowThreadProcessId(h, nullptr), &info) && !info.hwndCapture &&
           !(info.flags & (GUI_INMENUMODE | GUI_INMOVESIZE));
}

// HWND_TOP with SWP_NOACTIVATE cannot reliably raise a window over a
// foreground window on a different input queue. Put the covering sibling
// immediately after our target instead. Never activate or make it topmost.
// A queued SetWindowPos is not an acknowledgement: only a fresh hit is.
inline bool reveal(MdSource source, HWND root, POINT at, MdRect slot, bool urgent,
                   int (*active)(MdRect)) {
    const auto deadline = GetTickCount64() + 32;
    HWND pending{};
    int attempts = 0;
    unsigned yields = 0;
    bool verified = false;
    for (;;) {
        HWND cover = GetAncestor(WindowFromPoint(at), GA_ROOT);
        if (cover == root || attached::secondary(root, cover))
            return checked(source) == root;
        if (!cover || GetTickCount64() >= deadline)
            return false;
        if (cover != pending) {
            DWORD pid{};
            GetWindowThreadProcessId(cover, &pid);
            MdSource other{(uint32_t)(uintptr_t)cover, pid};
            if (++attempts > 6 || !movable(cover, other, slot, at) ||
                !movable(root, source, slot, at) ||
                ((GetWindowLongPtrW(root, GWL_EXSTYLE) ^ GetWindowLongPtrW(cover, GWL_EXSTYLE)) &
                 WS_EX_TOPMOST))
                return false;
            if (!verified && (!md_unlocked() || !active(slot)))
                return false;
            verified = true;
            if (checked(source) != root || checked(other) != cover ||
                !SetWindowPos(cover, root, 0, 0, 0, 0,
                              SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOOWNERZORDER |
                                  SWP_NOSENDCHANGING | SWP_ASYNCWINDOWPOS))
                return false;
            pending = cover;
            yields = 0;
        } else if (!urgent) {
            return false;
        }
        // Hover never sleeps. A press can be the first event over a viewer;
        // give the other UI thread a bounded chance to apply the change.
        if (++yields <= 8)
            SwitchToThread();
        else
            Sleep(1);
    }
}
} // namespace stacking

static bool exposeSource(MdSource source, POINT at, MdRect slot, bool urgent) {
    HWND root = checked(source);
    if (!root || !md_display_source(source) || at.x < slot.x || at.y < slot.y ||
        at.x >= slot.x + slot.w || at.y >= slot.y + slot.h)
        return false;
    return stacking::reveal(source, root, at, slot, urgent, md_slot_active);
}
