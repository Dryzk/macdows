// Standalone test of release display setup. Not shipped and never
// starts a network client. Only our own non-activating test popup is used.
// Build with MSVC /std:c++20 /EHsc /O2 /MT /DUNICODE /D_UNICODE /DNOMINMAX
// and user32.lib cfgmgr32.lib ole32.lib shell32.lib
#include "../../src/native/windows/display.cpp"

namespace {
bool hit(const RECT &s) {
    const int x = s.left + 50, y = s.top + 72;
    if (s.right - s.left < 300 || s.bottom - s.top < 250)
        return false;
    HWND test =
        CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, L"STATIC", L"Macdows test",
                        WS_POPUP | WS_VISIBLE, x, y, 240, 120, nullptr, nullptr, nullptr, nullptr);
    if (!test)
        return false;
    HWND button = CreateWindowExW(0, L"BUTTON", L"Test", WS_CHILD | WS_VISIBLE, 20, 20, 145, 50, test,
                                  nullptr, nullptr, nullptr);
    RECT r{};
    GetWindowRect(test, &r);
    bool ok = button && WindowFromPoint(POINT{x + 65, y + 48}) == button && r.left == x && r.top == y;
    DestroyWindow(test);
    return ok;
}
} // namespace

int wmain(int argc, wchar_t **argv) {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if (argc == 4 && !wcscmp(argv[1], L"--display-lease"))
        return md_run_lease(wcstoul(argv[2], nullptr, 10), argv[3]);
    auto before = read();
    report(before);
    if (argc == 1)
        return hasDriver() ? 0 : 1;
    if (argc != 2 || wcscmp(argv[1], L"--temporary-left") || !standalone(before))
        return 9;
    if (!md_lease_prepare())
        return 10;
    MdRect r{};
    int attached = md_arrange(MD_WEST, 1838, 1195, &r);
    auto s = read();
    report(s);
    bool ok = attached && md_slot_active(r) && extended(before, s) && placed(s, MD_WEST) &&
              md_is_zako(r.x + 2, r.y + 2) && hit(s.temporary);
    printf("approved=%d attached=%d position_mode_hit=%d\n", 1, attached, int(ok));
    fflush(stdout);
    if (attached)
        Sleep(1600);
    md_close_slot();
    md_lease_stop();
    auto after = read();
    report(after);
    return restored(before, after) ? (ok ? 0 : 12) : 13;
}
