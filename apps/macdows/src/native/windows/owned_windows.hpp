// A classic popup menu or owned modal may have its own top-level HWND.
// Keep these inside the exact transferred root. Do not follow process-wide
// siblings or independent windows that merely share a title or executable.
#pragma once

namespace attached {
inline bool secondary(HWND root, HWND h) {
    if (!root || !h || root == h)
        return false;
    DWORD owner = 0, pid = 0;
    DWORD thread = GetWindowThreadProcessId(root, &owner);
    if (!thread || !GetWindowThreadProcessId(h, &pid) || pid != owner)
        return false;
    if (!(GetWindowLongPtrW(h, GWL_STYLE) & WS_POPUP) &&
        !(GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TOOLWINDOW))
        return false;
    auto parent = GetWindow(h, GW_OWNER);
    for (int n = 0; parent && n < 8; n++) {
        if (parent == root)
            return true;
        DWORD other{};
        if (!GetWindowThreadProcessId(parent, &other) || other != owner)
            return false;
        parent = GetWindow(parent, GW_OWNER);
    }
    wchar_t name[64]{};
    GetClassNameW(h, name, 64);
    if (wcscmp(name, L"#32768") || thread != GetWindowThreadProcessId(h, nullptr))
        return false;
    GUITHREADINFO gui{sizeof(gui)};
    return GetGUIThreadInfo(thread, &gui) && (gui.flags & GUI_INMENUMODE) && gui.hwndMenuOwner &&
           GetAncestor(gui.hwndMenuOwner, GA_ROOT) == root;
}

inline bool menuClass(HWND item) {
    wchar_t name[128]{};
    GetClassNameW(item, name, 128);
    return !wcscmp(name, L"#32768") || !_wcsicmp(name, L"Xaml_WindowedPopupClass") ||
           !_wcsicmp(name, L"Microsoft.UI.Content.PopupWindowSiteBridge");
}
} // namespace attached
