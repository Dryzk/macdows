// Connection-scoped support for an already installed ZakoVDD adapter.
// The published IOCTL commands are documented in qiin2333/zako-vdd.
// No driver installation, service, display preset or registry writes.
#pragma once
#include <windows.h>
#include <cfgmgr32.h>
#include <winioctl.h>
#include <cstdio>
#include <cwchar>
#include <vector>

namespace md_vdd {
constexpr DWORD command = CTL_CODE(FILE_DEVICE_UNKNOWN, 0x800, METHOD_BUFFERED, FILE_WRITE_DATA);
constexpr DWORD ping = CTL_CODE(FILE_DEVICE_UNKNOWN, 0x801, METHOD_BUFFERED, FILE_READ_ACCESS);

struct Handle {
    HANDLE h{INVALID_HANDLE_VALUE};

    ~Handle() {
        if (h && h != INVALID_HANDLE_VALUE)
            CloseHandle(h);
    }
};

struct Layout {
    RECT primary{}, temporary{};
    unsigned active{}, zako{}, present{};
    bool valid{};
    wchar_t name[32]{}, id[128]{};
};

bool samePrimary(const Layout &a, const Layout &b) {
    return a.valid && b.valid && EqualRect(&a.primary, &b.primary);
}

bool restored(const Layout &a, const Layout &b) {
    return samePrimary(a, b) && a.active == b.active && b.zako == 0 && b.present == 0;
}

BOOL CALLBACK monitor(HMONITOR m, HDC, LPRECT, LPARAM param) {
    MONITORINFOEXW d{};
    d.cbSize = sizeof(d);
    auto &s = *reinterpret_cast<Layout *>(param);
    if (!GetMonitorInfoW(m, &d)) {
        s.valid = false;
        return FALSE;
    }
    s.active++;
    if (d.dwFlags & MONITORINFOF_PRIMARY)
        s.primary = d.rcMonitor;
    for (DWORD index = 0;; ++index) {
        DISPLAY_DEVICEW target{};
        target.cb = sizeof(target);
        if (!EnumDisplayDevicesW(d.szDevice, index, &target, EDD_GET_DEVICE_INTERFACE_NAME))
            break;
        if (wcsstr(target.DeviceID, L"ZAK2333") && (target.StateFlags & DISPLAY_DEVICE_ACTIVE)) {
            s.zako++;
            s.temporary = d.rcMonitor;
            wcscpy_s(s.name, d.szDevice);
            wcsncpy_s(s.id, target.DeviceID, _TRUNCATE);
        }
    }
    return TRUE;
}

Layout read() {
    Layout s{};
    ULONG n = 0;
    if (CM_Get_Device_ID_List_SizeW(&n, L"DISPLAY",
                                    CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT) !=
            CR_SUCCESS ||
        n < 2)
        return s;
    std::vector<WCHAR> ids(n, 0);
    if (CM_Get_Device_ID_ListW(L"DISPLAY", ids.data(), n,
                               CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT) !=
        CR_SUCCESS)
        return s;
    for (auto p = ids.data(); *p; p += wcslen(p) + 1)
        if (!_wcsnicmp(p, L"DISPLAY\\ZAK2333\\", 16))
            s.present++;
    s.valid = true;
    if (!EnumDisplayMonitors(nullptr, nullptr, monitor, (LPARAM)&s) || IsRectEmpty(&s.primary))
        s.valid = false;
    return s;
}

bool standalone(const Layout &s) {
    return s.valid && s.active == 1 && !s.present && !s.zako;
}

bool extended(const Layout &a, const Layout &b) {
    RECT overlap{};
    return samePrimary(a, b) && b.zako == 1 && b.present == 1 && b.active == a.active + 1 &&
           !IsRectEmpty(&b.temporary) && !IntersectRect(&overlap, &a.primary, &b.temporary);
}

void report(const Layout &s) {
    printf("valid=%d screens=%u Zako=%u present=%u primary=%ldx%ld virtual=(%ld,%ld) %ldx%ld\n",
           int(s.valid), s.active, s.zako, s.present, s.primary.right, s.primary.bottom,
           s.temporary.left, s.temporary.top, s.temporary.right - s.temporary.left,
           s.temporary.bottom - s.temporary.top);
    fflush(stdout);
}

// There is no per-display remove operation in this driver. Never proceed
// with a pre-existing virtual target, including a disconnected display.
struct Lease {
    Handle device;
    bool created = false;
    wchar_t observed[128]{};

    void remember(const Layout &s) {
        if (created && s.zako == 1 && s.present == 1 && s.id[0])
            wcscpy_s(observed, s.id);
    }

    static int interfacePath(std::vector<WCHAR> &path) {
        GUID iface{0xDA9F8C2B, 0x7E4F, 0x49A1, {0x9D, 0x4E, 0x6F, 0x2B, 0x0E, 0x1A, 0x0C, 0x4D}};
        ULONG length = 0;
        if (CM_Get_Device_Interface_List_SizeW(&length, &iface, nullptr,
                                               CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS ||
            length < 2)
            return 12;
        path.assign(length, 0);
        if (CM_Get_Device_Interface_ListW(&iface, nullptr, path.data(), length,
                                          CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS ||
            !path.front() || wcslen(path.data()) + 2 != length)
            return 13;
        return 0;
    }

    int open() {
        std::vector<WCHAR> path;
        if (int error = interfacePath(path))
            return error;
        device.h = CreateFileW(path.data(), GENERIC_READ | GENERIC_WRITE,
                               FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, 0, nullptr);
        if (device.h == INVALID_HANDLE_VALUE)
            return GetLastError() == ERROR_ACCESS_DENIED ? 14 : 15;
        DWORD n = 0;
        return DeviceIoControl(device.h, ping, nullptr, 0, nullptr, 0, &n, nullptr) ? 0 : 16;
    }

    bool send(const wchar_t *s) {
        DWORD n = 0;
        return DeviceIoControl(device.h, command, const_cast<wchar_t *>(s),
                               DWORD((wcslen(s) + 1) * sizeof(wchar_t)), nullptr, 0, &n,
                               nullptr) != FALSE;
    }

    bool attach() {
        if (created || !standalone(read()))
            return false;
        created = send(L"CREATEMONITOR {2233C3E4-9376-4F8B-9CE9-8A46EF52D5AC}");
        return created;
    }

    bool detach() {
        if (!created)
            return true;
        const auto now = read();
        // The adapter command removes all targets. Refuse to issue it if
        // another stream has created a monitor or replaced this target.
        if (!now.valid || now.present > 1 || now.zako > 1)
            return false;
        if (observed[0] && now.id[0] && _wcsicmp(observed, now.id))
            return false;
        if (!send(L"DESTROYMONITOR"))
            return false;
        created = false;
        return true;
    }

    ~Lease() { detach(); }
};
} // namespace md_vdd
