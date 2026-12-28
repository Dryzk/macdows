// The elevated mode is restricted to one create/remove lease. It cannot
// receive window handles, coordinates, input, driver commands or data from
// a peer. Arrangement and input stay in the ordinary desktop process.
#include "../native.h"
#include "display.hpp"
#include <shellapi.h>
#include <algorithm>
#include <memory>
#include <mutex>
#include <string>

namespace {
using namespace md_vdd;

struct Broker {
    Handle process, start, stop, ready;

    ~Broker() {
        if (stop.h && stop.h != INVALID_HANDLE_VALUE)
            SetEvent(stop.h);
        if (process.h && process.h != INVALID_HANDLE_VALUE)
            WaitForSingleObject(process.h, 2600);
    }

    bool alive() const {
        return process.h && process.h != INVALID_HANDLE_VALUE &&
               WaitForSingleObject(process.h, 0) == WAIT_TIMEOUT;
    }
};

std::unique_ptr<Broker> broker;
thread_local Layout slot;

// The manual recovery panel runs on the UI thread. It can inspect a copy
// of our own display identity but cannot borrow another thread's broker.
std::mutex leaseLock;
Layout recoveryDisplay;

void publishDisplay(Layout current) {
    std::lock_guard lock(leaseLock);
    recoveryDisplay = current;
}

bool pathOf(HANDLE process, std::wstring &name) {
    name.resize(32768);
    DWORD n = DWORD(name.size());
    if (!QueryFullProcessImageNameW(process, 0, name.data(), &n) || !n)
        return false;
    name.resize(n);
    return true;
}

std::wstring eventName(const wchar_t *guid, const wchar_t *event) {
    return std::wstring(L"Local\\Macdows.Screen.") + guid + L"." + event;
}

bool fresh(Handle &event, const wchar_t *guid, const wchar_t *kind) {
    event.h = CreateEventW(nullptr, TRUE, FALSE, eventName(guid, kind).c_str());
    return event.h && GetLastError() != ERROR_ALREADY_EXISTS;
}

bool hasDriver() {
    std::vector<WCHAR> path;
    return Lease::interfacePath(path) == 0 && standalone(read());
}

bool sameScreen(const Layout &a, const Layout &b) {
    return a.valid && b.valid && samePrimary(a, b) && b.active == 2 && b.zako == 1 && b.present == 1 &&
           a.id[0] && !_wcsicmp(a.id, b.id) && !wcscmp(a.name, b.name);
}

MdRect area(const Layout &s) {
    auto r = s.temporary;
    return {int(r.left), int(r.top), int(r.right - r.left), int(r.bottom - r.top)};
}

bool placed(const Layout &s, int side) {
    auto r = s.temporary;
    switch (side) {
        case MD_WEST:
            return !r.top && !r.right;
        case MD_EAST:
            return !r.top && r.left == s.primary.right;
        case MD_NORTH:
            return !r.left && !r.bottom;
        case MD_SOUTH:
            return !r.left && r.top == s.primary.bottom;
    }
    return false;
}

POINTL origin(const Layout &s, int side, int w, int h) {
    switch (side) {
        case MD_WEST:
            return {-w, 0};
        case MD_EAST:
            return {s.primary.right, 0};
        case MD_NORTH:
            return {0, -h};
        case MD_SOUTH:
            return {0, s.primary.bottom};
    }
    return {};
}

// Use a mode supported by the virtual display. Prefer a desktop large
// enough for a restored window, with a continuous edge to the main screen.
bool chooseMode(const Layout &s, int w, int h, DEVMODEW &out) {
    long long best = LLONG_MAX;
    int wantedW = std::clamp(std::max(w, int(s.primary.right)), 1280, 3840);
    int wantedH = std::clamp(std::max(h, int(s.primary.bottom)), 800, 2160);
    for (DWORD i = 0; i < 4096; i++) {
        DEVMODEW m{};
        m.dmSize = sizeof(m);
        if (!EnumDisplaySettingsExW(s.name, i, &m, 0))
            break;
        int x = int(m.dmPelsWidth), y = int(m.dmPelsHeight);
        if (x < 1280 || y < 720 || x > 4096 || y > 2560 || m.dmBitsPerPel < 32 ||
            m.dmDisplayFrequency < 50 || m.dmDisplayFrequency > 144 ||
            (m.dmDisplayFlags & DM_INTERLACED))
            continue;
        long long weight = 4LL * abs(x - wantedW) + 5LL * abs(y - wantedH) +
                           5LL * abs(int(m.dmDisplayFrequency) - 60) + 8LL * std::max(0, wantedW - x) +
                           10LL * std::max(0, wantedH - y) + abs(1000LL * x / y - 1000LL * w / h) / 2;
        if (weight < best) {
            best = weight;
            out = m;
        }
    }
    return best != LLONG_MAX;
}

// Some indirect adapters accept size changes but ignore DM_POSITION.
// Re-submit the active paths, altering just the verified extension origin.
bool moveExtension(const Layout &s, int side) {
    UINT32 count = 0, n = 0;
    if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &count, &n) != ERROR_SUCCESS || count != 2 ||
        n > 64)
        return false;
    std::vector<DISPLAYCONFIG_PATH_INFO> paths(count);
    std::vector<DISPLAYCONFIG_MODE_INFO> modes(n);
    if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &count, paths.data(), &n, modes.data(), nullptr) !=
            ERROR_SUCCESS ||
        count != 2)
        return false;
    bool found = false;
    for (auto &path : paths) {
        DISPLAYCONFIG_SOURCE_DEVICE_NAME name{};
        name.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        name.header.size = sizeof(name);
        name.header.adapterId = path.sourceInfo.adapterId;
        name.header.id = path.sourceInfo.id;
        if (DisplayConfigGetDeviceInfo(&name.header) != ERROR_SUCCESS)
            return false;
        if (wcscmp(name.viewGdiDeviceName, s.name))
            continue;
        UINT32 idx = path.sourceInfo.modeInfoIdx;
        if (found || idx >= n || modes[idx].infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE)
            return false;
        auto &src = modes[idx].sourceMode;
        src.position = origin(s, side, int(src.width), int(src.height));
        found = true;
    }
    if (!found || !sameScreen(s, read()))
        return false;
    auto apply = [&](UINT32 flags) {
        return SetDisplayConfig(count, paths.data(), n, modes.data(),
                                SDC_USE_SUPPLIED_DISPLAY_CONFIG | flags) == ERROR_SUCCESS;
    };
    return apply(SDC_VALIDATE) && apply(SDC_APPLY);
}

bool arrange(Layout &s, int side, int width, int height) {
    if (side < MD_WEST || side > MD_SOUTH || width < 480 || height < 480 || width > 4096 ||
        height > 4096)
        return false;
    DEVMODEW mode{};
    if (!chooseMode(s, width, height, mode))
        return false;
    mode.dmFields = DM_POSITION | DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY | DM_BITSPERPEL;
    mode.dmPosition = origin(s, side, int(mode.dmPelsWidth), int(mode.dmPelsHeight));
    if (!sameScreen(s, read()))
        return false;
    auto change = [&](DWORD flags) {
        return ChangeDisplaySettingsExW(s.name, &mode, nullptr, flags, nullptr) ==
               DISP_CHANGE_SUCCESSFUL;
    };
    if (!change(CDS_TEST) || !change(0)) {
        // Some adapters do not allow a mode and position in one call.
        mode.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY | DM_BITSPERPEL;
        if (!sameScreen(s, read()) || !change(CDS_TEST) || !change(0))
            return false;
    }
    for (int i = 0; i < 25; i++) {
        auto now = read();
        if (sameScreen(s, now)) {
            if (placed(now, side) && area(now).w >= 1280 && area(now).h >= 720) {
                s = now;
                return true;
            }
            if (i == 3)
                moveExtension(now, side);
        }
        Sleep(40);
    }
    return false;
}
} // namespace

// The status row must never open the control device or attach a screen.
// The caller probes the PnP adapter separately if no interface is enabled.
extern "C" int md_display_state() {
    std::vector<WCHAR> path;
    const int result = Lease::interfacePath(path);
    if (result == 12)
        return 0;
    if (result)
        return -1;
    const auto layout = read();
    if (!layout.valid)
        return -1;
    if (layout.present || layout.zako)
        return 2;
    return standalone(layout) ? 1 : 3;
}

extern "C" void md_lease_stop() {
    publishDisplay({});
    broker.reset();
}

extern "C" int md_lease_prepare() {
    if (broker && broker->alive())
        return 1;
    broker.reset();
    if (!hasDriver())
        return 0;
    GUID id{};
    wchar_t guid[40]{};
    if (FAILED(CoCreateGuid(&id)) || !StringFromGUID2(id, guid, 40))
        return 0;
    auto b = std::make_unique<Broker>();
    if (!fresh(b->start, guid, L"start") || !fresh(b->stop, guid, L"stop") ||
        !fresh(b->ready, guid, L"ready"))
        return 0;
    std::wstring file;
    if (!pathOf(GetCurrentProcess(), file))
        return 0;
    std::wstring cmd = L"--display-lease " + std::to_wstring(GetCurrentProcessId()) + L" " + guid;
    SHELLEXECUTEINFOW launch{sizeof(launch)};
    launch.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    launch.lpVerb = L"runas";
    launch.lpFile = file.c_str();
    launch.lpParameters = cmd.c_str();
    launch.nShow = SW_HIDE;
    if (!ShellExecuteExW(&launch) || !launch.hProcess)
        return 0;
    b->process.h = launch.hProcess;
    broker = std::move(b);
    return 1;
}

// The GUID is only a per-launch event suffix. All command contents and the
// target device class are constant. The caller cannot supply a path.
extern "C" int md_run_lease(uint32_t parent, const wchar_t *guid) {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if (!parent || parent == GetCurrentProcessId() || !guid || wcslen(guid) != 38 || guid[0] != L'{' ||
        guid[37] != L'}')
        return 2;
    GUID parsed{};
    if (FAILED(IIDFromString(guid, &parsed)))
        return 2;
    Handle owner, start, stop, ready, exclusive;
    owner.h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, FALSE, parent);
    DWORD session = 0, us = 0;
    std::wstring file, original;
    if (!owner.h || !ProcessIdToSessionId(parent, &session) ||
        !ProcessIdToSessionId(GetCurrentProcessId(), &us) || us != session ||
        !pathOf(owner.h, original) || !pathOf(GetCurrentProcess(), file) ||
        _wcsicmp(original.c_str(), file.c_str()))
        return 3;
    start.h = OpenEventW(SYNCHRONIZE, FALSE, eventName(guid, L"start").c_str());
    stop.h = OpenEventW(SYNCHRONIZE, FALSE, eventName(guid, L"stop").c_str());
    ready.h = OpenEventW(EVENT_MODIFY_STATE, FALSE, eventName(guid, L"ready").c_str());
    if (!start.h || !stop.h || !ready.h)
        return 4;
    HANDLE wait[] = {owner.h, stop.h, start.h};
    if (WaitForMultipleObjects(3, wait, FALSE, 180000) != WAIT_OBJECT_0 + 2)
        return 5;
    exclusive.h = CreateMutexW(nullptr, FALSE, L"Local\\Macdows.LocalDisplayCheck");
    if (!exclusive.h || GetLastError() == ERROR_ALREADY_EXISTS)
        return 10;
    Layout before = read();
    if (!standalone(before))
        return 11;
    Lease l;
    if (int failure = l.open())
        return failure;
    if (!l.attach())
        return 17;
    int result = 18;
    for (int i = 0; i < 75; i++) {
        if (WaitForMultipleObjects(2, wait, FALSE, 70) != WAIT_TIMEOUT)
            break;
        auto now = read();
        if (!now.valid)
            continue;
        if (!samePrimary(before, now) || now.active > 2 || now.present > 1)
            break;
        if (extended(before, now)) {
            l.remember(now);
            if (!SetEvent(ready.h))
                break;
            result = 0;
            DWORD reason = WaitForMultipleObjects(2, wait, FALSE, INFINITE);
            if (reason == WAIT_OBJECT_0)
                Sleep(420); // independent guard restores a crashed client
            break;
        }
    }
    for (int i = 0; i < 12 && !l.detach(); ++i)
        Sleep(90);
    if (l.created)
        return 20;
    for (int i = 0; i < 40; i++) {
        if (restored(before, read()))
            return result;
        Sleep(65);
    }
    return 21;
}

int md_arrange(int edge, int width, int height, MdRect *out) {
    if (!broker || !broker->alive() || !out)
        return 0;
    HANDLE waits[] = {broker->process.h, broker->ready.h};
    if (!SetEvent(broker->start.h) ||
        WaitForMultipleObjects(2, waits, FALSE, 6000) != WAIT_OBJECT_0 + 1) {
        SetEvent(broker->stop.h);
        return 0;
    }
    auto s = read();
    if (s.valid && s.active == 2 && s.present == 1 && s.zako == 1 && s.id[0] &&
        arrange(s, edge, width, height)) {
        slot = s;
        publishDisplay(s);
        *out = area(s);
        return 1;
    }
    SetEvent(broker->stop.h);
    return 0;
}

int md_is_zako(int x, int y) {
    HMONITOR mon = MonitorFromPoint({x, y}, MONITOR_DEFAULTTONULL);
    MONITORINFOEXW m{};
    m.cbSize = sizeof(m);
    if (!mon || !GetMonitorInfoW(mon, &m) || m.dwFlags & MONITORINFOF_PRIMARY)
        return 0;
    for (DWORD i = 0;; i++) {
        DISPLAY_DEVICEW d{};
        d.cb = sizeof(d);
        if (!EnumDisplayDevicesW(m.szDevice, i, &d, EDD_GET_DEVICE_INTERFACE_NAME))
            break;
        if ((d.StateFlags & DISPLAY_DEVICE_ACTIVE) && wcsstr(d.DeviceID, L"ZAK2333"))
            return 1;
    }
    return 0;
}

int md_slot_active(MdRect expected) {
    if (!slot.valid || !broker || !broker->alive())
        return 0;
    const auto now = read();
    auto r = area(now);
    return sameScreen(slot, now) && r.x == expected.x && r.y == expected.y && r.w == expected.w &&
           r.h == expected.h;
}

#ifdef MD_DESKTOP_TEST
extern "C" int md_test_extension(MdRect *out) {
    auto current = read();
    if (!out || !current.valid || current.active != 2 || current.zako != 1 || current.present != 1)
        return 0;
    *out = area(current);
    return 1;
}
#endif

int md_windows_slot(MdRect *out) {
    if (!slot.valid || !out)
        return 0;
    *out = area(slot);
    return 1;
}

int md_recovery_slot(MdRect *out) {
    Layout leased;
    {
        std::lock_guard lock(leaseLock);
        leased = recoveryDisplay;
    }
    if (!leased.valid || !out)
        return 0;
    auto current = read();
    if (!sameScreen(leased, current) || !EqualRect(&leased.temporary, &current.temporary))
        return 0;
    *out = area(leased);
    return 1;
}

void md_close_slot() {
    publishDisplay({});
    slot = {};
}

void md_return_cursor(MdPoint p) {
    SetCursorPos(p.x, p.y);
}
