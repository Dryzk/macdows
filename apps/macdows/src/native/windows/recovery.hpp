// Private-display recovery, manual repair, and the exact-HWND crash guard.
// Include from desktop.cpp after the common window and placement helpers.
#pragma once
#include "recovery_policy.hpp"

namespace {
struct LostWindow {
    MdSource src;
    MdRect r;
    wchar_t program[96];
};

struct Candidates {
    LostWindow *list;
    int count, limit;
    MdRect leased;
};

constexpr auto ticketName = L"Macdows.Transfer.Home.v1";

bool hasGuard(HWND h) {
    DWORD pid = (DWORD)(uintptr_t)GetPropW(h, ticketName);
    if (!pid)
        return false;
    HANDLE proc = OpenProcess(SYNCHRONIZE, FALSE, pid);
    if (!proc)
        return GetLastError() != ERROR_INVALID_PARAMETER;
    bool live = WaitForSingleObject(proc, 0) == WAIT_TIMEOUT;
    CloseHandle(proc);
    return live;
}

bool outside(HWND h, LostWindow &out, MdRect leased) {
    DWORD pid = 0;
    if (!GetWindowThreadProcessId(h, &pid) || pid == GetCurrentProcessId() ||
        GetAncestor(h, GA_ROOT) != h || hasGuard(h))
        return false;
    auto style = GetWindowLongPtrW(h, GWL_STYLE);
    if ((style & WS_CHILD) || !(style & (WS_CAPTION | WS_THICKFRAME)) ||
        (GetWindowLongPtrW(h, GWL_EXSTYLE) & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)))
        return false;
    RECT r = bounds(h);
    if (IsIconic(h)) {
        WINDOWPLACEMENT wp{sizeof(wp)};
        if (!GetWindowPlacement(h, &wp))
            return false;
        r = wp.rcNormalPosition;
        MONITORINFO mi{sizeof(mi)};
        if (GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mi))
            OffsetRect(&r, mi.rcWork.left - mi.rcMonitor.left, mi.rcWork.top - mi.rcMonitor.top);
    }
    if (r.right - r.left < 120 || r.bottom - r.top < 64 ||
        (MonitorFromRect(&r, MONITOR_DEFAULTTONULL) &&
         (!recovery::contained(rect(r), leased) || GetWindow(h, GW_OWNER) ||
          md_display_source({(uint32_t)(uintptr_t)h, pid}) || !IsWindowVisible(h))))
        return false;
    if (!IsWindowVisible(h) && abs(r.left - GetSystemMetrics(SM_XVIRTUALSCREEN) -
                                   GetSystemMetrics(SM_CXVIRTUALSCREEN) - 48) > 20)
        return false;
    DWORD cloaked = 0;
    DwmGetWindowAttribute(h, DWMWA_CLOAKED, &cloaked, sizeof cloaked);
    if (cloaked)
        return false;
    out.src = {(uint32_t)(uintptr_t)h, pid};
    out.r = rect(r);
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!process)
        return false;
    wchar_t path[1024]{};
    DWORD size = 1024;
    bool ok = QueryFullProcessImageNameW(process, 0, path, &size) != 0;
    CloseHandle(process);
    if (!ok)
        return false;
    auto name = wcsrchr(path, L'\\');
    wcsncpy_s(out.program, name ? name + 1 : path, _TRUNCATE);
    return true;
}

BOOL CALLBACK candidate(HWND h, LPARAM data) {
    auto &c = *(Candidates *)data;
    if (outside(h, c.list[c.count], c.leased))
        c.count++;
    return c.count < c.limit;
}
} // namespace

extern "C" int md_offscreen(LostWindow *items, int limit) {
    if (!items || limit <= 0)
        return 0;
    Candidates c{items, 0, limit, {}};
    md_recovery_slot(&c.leased);
    EnumWindows(candidate, (LPARAM)&c);
    return c.count;
}

extern "C" int md_recover(const LostWindow *saved) {
    if (!saved)
        return 0;
    HWND h = checked(saved->src);
    LostWindow item{};
    MdRect leased{};
    md_recovery_slot(&leased);
    if (!h || !outside(h, item, leased) || wcscmp(item.program, saved->program) != 0)
        return 0;
    return restoreWindow(h, recovery::centered(item.r, md_display().work));
}

// Only the short-lived helper named on this exact HWND can recover it.
// Properties disappear when the window is destroyed, unlike a reused HWND.
extern "C" int md_guard_start(MdSource s, uint32_t guard) {
    HWND h = checked(s);
    if (!h || !guard || hasGuard(h))
        return 0;
    return SetPropW(h, ticketName, (HANDLE)(uintptr_t)guard);
}

extern "C" void md_guard_clear(MdSource s, uint32_t guard) {
    HWND h = checked(s);
    if (h && GetPropW(h, ticketName) == (HANDLE)(uintptr_t)guard)
        RemovePropW(h, ticketName);
}

static bool accessible(RECT r) {
    r.bottom = std::min<LONG>(r.bottom, r.top + 36);
    if (r.right - r.left > 120) {
        r.left += 48;
        r.right -= 48;
    }
    return r.bottom > r.top && MonitorFromRect(&r, MONITOR_DEFAULTTONULL) != nullptr &&
           !md_is_zako(r.left + (r.right - r.left) / 2, r.top + (r.bottom - r.top) / 2);
}

extern "C" int md_guard_check(MdSource s, MdRect home) {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    HWND h = checked(s);
    if (!h || GetPropW(h, ticketName) != (HANDLE)(uintptr_t)GetCurrentProcessId())
        return 0;
    WINDOWPLACEMENT wp{sizeof(wp)};
    if (!GetWindowPlacement(h, &wp))
        return 0;
    auto normal = wp.rcNormalPosition;
    MONITORINFO mi{sizeof(mi)};
    if (GetMonitorInfoW(MonitorFromRect(&normal, MONITOR_DEFAULTTONEAREST), &mi))
        OffsetRect(&normal, mi.rcWork.left - mi.rcMonitor.left, mi.rcWork.top - mi.rcMonitor.top);
    if (accessible(normal) && (IsIconic(h) || accessible(bounds(h))))
        return 1;
    auto w = md_display().work;
    home.w = std::min(home.w, w.w);
    home.h = std::min(home.h, w.h);
    home.x = std::clamp(home.x, w.x, w.x + w.w - home.w);
    home.y = std::clamp(home.y, w.y, w.y + w.h - home.h);
    if (checked(s) == h)
        restoreWindow(h, home, true);
    return 2;
}

namespace recovery {
// Windows may reopen a new frame at the previous window's saved position.
// Only an ordinary, untracked frame entirely on our private screen qualifies.
// This scan never queries titles, process names, input fields or pixels.
inline bool eligible(HWND h, MdRect slot, MdSource &source, Sample &sample) {
    if (!IsWindowVisible(h) || IsIconic(h) || GetWindow(h, GW_OWNER))
        return false;
    RECT raw{};
    if (!GetWindowRect(h, &raw) || !stacking::onDisplay(raw, slot))
        return false;
    DWORD pid{};
    DWORD tid = GetWindowThreadProcessId(h, &pid);
    if (!tid || !pid || pid == GetCurrentProcessId())
        return false;
    source = {(uint32_t)(uintptr_t)h, pid};
    auto style = GetWindowLongPtrW(h, GWL_STYLE);
    if ((style & WS_CHILD) || !(style & (WS_CAPTION | WS_THICKFRAME)) ||
        (GetWindowLongPtrW(h, GWL_EXSTYLE) & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)) ||
        checked(source) != h || md_display_source(source) || hasGuard(h) || !IsWindowEnabled(h) ||
        IsHungAppWindow(h))
        return false;
    auto popup = GetLastActivePopup(h);
    if (popup && popup != h && IsWindowVisible(popup))
        return false;
    DWORD cloak = 0;
    if (FAILED(DwmGetWindowAttribute(h, DWMWA_CLOAKED, &cloak, sizeof cloak)) || cloak)
        return false;
    GUITHREADINFO info{sizeof(info)};
    if (!GetGUIThreadInfo(tid, &info) || info.hwndCapture ||
        (info.flags & (GUI_INMENUMODE | GUI_INMOVESIZE)))
        return false;
    sample = {rect(bounds(h)), tid};
    return contained(sample.rect, slot);
}

struct Scan {
    Watch watch;
    MdRect slot{};
    uint64_t now{};

    struct Ready {
        MdSource source;
        Sample sample;
    };

    std::vector<Ready> ready;

    void inspect(HWND h) {
        MdSource source{};
        Sample sample{};
        if (eligible(h, slot, source, sample) && watch.stable(identity(source), sample, now))
            ready.push_back({source, sample});
    }

    bool bringBack(Ready item) const {
        HWND h = checked(item.source);
        MdSource current{};
        Sample latest{};
        if (!h || !eligible(h, slot, current, latest) || !latest.matches(item.sample) ||
            identity(current) != identity(item.source))
            return false;
        auto work = md_display().work;
        if (work.w < 120 || work.h < 64)
            return false;
        return restoreWindow(h, centered(latest.rect, work), true);
    }
};

thread_local Scan scan;

BOOL CALLBACK inspectWindow(HWND h, LPARAM) {
    scan.inspect(h);
    return TRUE;
}
} // namespace recovery

void md_recovery_poll() {
    auto &scan = recovery::scan;
    const auto now = GetTickCount64();
    if (now - scan.now < 250 || !md_windows_slot(&scan.slot))
        return;
    scan.now = now;
    if (md_buttons() || extension::contact() || !md_unlocked()) {
        scan.watch.reset();
        return;
    }
    scan.ready.clear();
    EnumWindows(recovery::inspectWindow, 0);
    scan.watch.finish(now);
    // Make a fresh, full topology check only when a move is imminent.
    for (auto &item : scan.ready) {
        if (!md_slot_active(scan.slot) || md_buttons() || !md_unlocked())
            break;
        scan.bringBack(item);
    }
}

void md_recovery_stop() {
    recovery::scan = {};
}
