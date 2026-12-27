// The viewing machine owns composition. A Chromium text field also needs
// the activation state of its own window when it receives WM_CHAR. Mirror
// one focus interval, without moving the Windows foreground or synthesizing
// desktop keyboard input. This never discovers, opens or reads a document.
namespace edit {
struct BrowserFocus {
    MdSource source{};

    bool matches(MdSource s) const { return extension::same(source, s); }

    static bool supported(HWND h) {
        wchar_t name[64]{};
        if (!h || !GetClassNameW(h, name, 64))
            return false;
        return wcscmp(name, L"Chrome_WidgetWin_1") == 0;
    }

    static bool notify(HWND h, WPARAM state) {
        DWORD_PTR ignored{};
        return SendMessageTimeoutW(h, WM_ACTIVATE, state, 0,
                                   SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT, 32, &ignored) != 0;
    }

    void end(MdSource s) {
        if (!matches(s))
            return;
        source = {};
        HWND root = checked(s);
        if (root && GetForegroundWindow() != root && supported(root))
            notify(root, WA_INACTIVE);
    }

    void acquired(MdSource s) {
        // A real click made the source foreground. Windows will supply its
        // own deactivation notification on the handoff back to the pad.
        if (matches(s) && GetForegroundWindow() == checked(s))
            source = {};
    }

    bool ready(MdSource s, HWND root, HWND observed) {
        if (!root || !observed || !owned(root, observed) || !IsWindowVisible(observed) ||
            !IsWindowEnabled(observed) || !supported(root) || root != checked(s) ||
            !md_pad_owns_source(s) || !md_display_source(s) || IsIconic(root))
            return false;
        MdRect slot{};
        RECT r = bounds(root);
        if (!md_windows_slot(&slot) ||
            !extension::inside(slot, {r.left + (r.right - r.left) / 2, r.top + (r.bottom - r.top) / 2}))
            return false;
        if (matches(s))
            return true;
        if (source.window)
            end(source);
        GUITHREADINFO gui{sizeof(gui)};
        if (!GetGUIThreadInfo(GetWindowThreadProcessId(root, nullptr), &gui) || gui.hwndCapture ||
            (gui.flags & (GUI_INMENUMODE | GUI_INMOVESIZE | GUI_SYSTEMMENUMODE | GUI_POPUPMENUMODE)) ||
            !md_unlocked() || !md_pad_owns_source(s) || root != checked(s))
            return false;
        if (!notify(root, WA_ACTIVE))
            return false;
        source = s;
        if (!md_pad_owns_source(s) || checked(s) != root) {
            end(s);
            return false;
        }
        return true;
    }
};

thread_local BrowserFocus browser;
} // namespace edit
