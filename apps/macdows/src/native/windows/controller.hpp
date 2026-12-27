// The physical Windows mouse stays on our own foreground controller while
// driving the Mac. A projected click must not start a local IME composition
// under the parked window. Never identify a field by its text or app name.
#pragma once

namespace controller {
enum class Path { Reject, Window, Pointer };

inline void leave(HWND root) {
    if (owned(root, route.hover))
        PostMessageW(route.hover, WM_MOUSELEAVE, 0, 0);
    route.hover = nullptr;
}

inline void cancel(HWND root) {
    if (owned(root, route.grab))
        PostMessageW(route.grab, WM_CANCELMODE, 0, 0);
    route.grab = nullptr;
    route.projected = false;
    leave(root);
}

inline Path path(MdSource s, HWND root, POINT p, MdRect slot, int kind, int button, int down) {
    if (!md_display_source(s) || !extension::inside(slot, p) || !IsWindowEnabled(root))
        return Path::Reject;
    HWND hit = WindowFromPoint(p);
    if (!hit || !IsWindowEnabled(hit))
        return Path::Reject;
    HWND top = GetAncestor(hit, GA_ROOT);
    if (top != root)
        return attached::secondary(root, top) && kind == MD_BUTTON ? Path::Pointer : Path::Reject;
    if (kind == MD_BUTTON) {
        if (!down || !md_unlocked() || !md_slot_active(slot) || !md_pad_owns_source(s))
            return Path::Reject;
        // XAML input islands use native pointer contacts. Right-clicks also
        // need a real pointer for app-owned menus outside the client area.
        if (button == 1 || controls::modern(hit) || controls::modern(root))
            return Path::Pointer;
    }
    return owned(root, hit) ? Path::Window : Path::Reject;
}
} // namespace controller

void md_hover_state(MdSource s, int keep) {
    extension::mouse.hover(s, keep != 0);
    if (!keep && route.root && route.root == checked(s) && !route.grab)
        controller::leave(route.root);
}
