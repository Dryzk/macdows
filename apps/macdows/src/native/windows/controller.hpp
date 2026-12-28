// The physical Windows mouse stays on our own foreground controller while
// driving the Mac. A projected click must not start a local IME composition
// under the parked window. Never identify a field by its text or app name.
#pragma once

namespace controller {
enum class Path { Reject, Window, Pointer, Hosted };

// An ApplicationFrameWindow and its CoreWindow can belong to different
// processes. Only the exact child hit inside that frame can receive a
// projected hover or wheel. Its buttons still go through a native pointer.
inline bool hosted(HWND root, HWND childWindow) {
    return childWindow && GetAncestor(childWindow, GA_ROOT) == root && IsChild(root, childWindow) &&
           controls::modern(childWindow);
}

inline void leave(Route &route) {
    HWND root = route.root;
    if (owned(root, route.hover) || hosted(root, route.hover))
        PostMessageW(route.hover, WM_MOUSELEAVE, 0, 0);
    route.hover = nullptr;
}

inline void cancel(Route &route) {
    HWND root = route.root;
    if (owned(root, route.grab))
        PostMessageW(route.grab, WM_CANCELMODE, 0, 0);
    route.grab = nullptr;
    route.projected = false;
    leave(route);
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
    if (owned(root, hit))
        return Path::Window;
    return (kind == MD_SCROLL || kind == MD_MOVE) && hosted(root, hit) ? Path::Hosted : Path::Reject;
}
} // namespace controller

void md_hover_state(MdSource s, int keep) {
    extension::mouse.hover(s, keep != 0);
    auto *route = findRoute(s);
    if (!keep && route && route->root == checked(s) && !route->grab)
        controller::leave(*route);
}
