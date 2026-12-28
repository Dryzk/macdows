// Driver-free regression tests for the release display lease and arrangement.
// Replace all monitor, IOCTL, launch and display-configuration functions below.
// No driver is opened, no display is created and no UAC prompt can be raised.
// Compile using windows-tests.ps1 in an x64 MSVC developer shell.
#include <windows.h>
#include <cfgmgr32.h>
#include <winioctl.h>
#include <shellapi.h>
#include <cassert>
#include <cstdio>
#include <cwchar>
#include <vector>
#include <algorithm>
#include <memory>
#include <string>
#include "../../src/native/native.h"
#ifdef NDEBUG
#error "This program needs active assertions"
#endif
namespace fake {
constexpr wchar_t primary[] = L"FAKE_PRIMARY";
constexpr wchar_t vdd[] = L"FAKE_ZAKO";
constexpr wchar_t prefix[] = L"DISPLAY\\ZAK2333\\";
constexpr byte ordinal = 43;
enum class Mode { Normal, RequireSeparateOrigin, IgnoreOrigin, Reject, NoResolution };

struct Model {
    unsigned listed = 0, creates = 0, destroys = 0, changes = 0, moves = 0;
    bool active = false, other = false, present = true, replaced = false, failValidate = false;
    Mode policy = Mode::Normal;
    RECT main{0, 0, 2560, 1440}, screen{2560, 0, 3360, 600};
} world;

HMONITOR monitor(int i) {
    return reinterpret_cast<HMONITOR>(static_cast<uintptr_t>(i));
}

std::wstring devices() {
    std::wstring names(L"DISPLAY\\REAL\\ONE");
    names += L'\0';
    for (unsigned i = 0; i < world.listed; i++) {
        names += prefix;
        names += std::to_wstring(i);
        names += L'\0';
    }
    names += L'\0';
    return names;
}

CONFIGRET idLength(ULONG *n, const wchar_t *name, ULONG flags) {
    assert(!wcscmp(name, L"DISPLAY"));
    assert(flags == (CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT));
    *n = static_cast<ULONG>(devices().size());
    return world.present ? CR_SUCCESS : CR_FAILURE;
}

CONFIGRET idList(const wchar_t *, WCHAR *out, ULONG n, ULONG) {
    auto list = devices();
    if (n < list.size())
        return CR_BUFFER_SMALL;
    std::copy(list.begin(), list.end(), out);
    return CR_SUCCESS;
}

BOOL enumerate(HDC, RECT *, MONITORENUMPROC fn, LPARAM l) {
    if (!fn(monitor(1), nullptr, nullptr, l))
        return FALSE;
    if (world.active && !fn(monitor(2), nullptr, nullptr, l))
        return FALSE;
    if (world.other && !fn(monitor(3), nullptr, nullptr, l))
        return FALSE;
    return TRUE;
}

BOOL info(HMONITOR m, MONITORINFOEXW *out) {
    assert(out->cbSize == sizeof(*out));
    if (m == monitor(1)) {
        out->dwFlags = MONITORINFOF_PRIMARY;
        out->rcMonitor = world.main;
        wcscpy_s(out->szDevice, primary);
    } else if (m == monitor(2)) {
        out->rcMonitor = world.screen;
        wcscpy_s(out->szDevice, vdd);
    } else {
        out->rcMonitor = {0, -900, 1440, 0};
        wcscpy_s(out->szDevice, L"FAKE_OTHER");
    }
    return TRUE;
}

BOOL display(const wchar_t *name, DWORD index, DISPLAY_DEVICEW *out, DWORD flags) {
    assert(flags == EDD_GET_DEVICE_INTERFACE_NAME);
    if (index)
        return FALSE;
    out->StateFlags = DISPLAY_DEVICE_ACTIVE;
    if (!wcscmp(name, vdd))
        wcscpy_s(out->DeviceID, world.replaced ? L"DISPLAY#ZAK2333#foreign" : L"DISPLAY#ZAK2333#ours");
    else
        wcscpy_s(out->DeviceID, L"DISPLAY#OTHER");
    return TRUE;
}

BOOL ioctl(HANDLE h, DWORD type, void *data, DWORD len, void *, DWORD, DWORD *written, OVERLAPPED *) {
    assert(h == INVALID_HANDLE_VALUE);
    assert(type == CTL_CODE(FILE_DEVICE_UNKNOWN, 0x800, METHOD_BUFFERED, FILE_WRITE_DATA));
    auto arg = static_cast<const wchar_t *>(data);
    assert(len == (wcslen(arg) + 1) * sizeof(wchar_t));
    if (!wcscmp(arg, L"CREATEMONITOR {2233C3E4-9376-4F8B-9CE9-8A46EF52D5AC}")) {
        assert(!world.active && !world.listed && !world.other);
        world.creates++;
        world.active = true;
        world.listed = 1;
    } else {
        assert(!wcscmp(arg, L"DESTROYMONITOR"));
        assert(world.listed <= 1 && !world.replaced && world.creates == world.destroys + 1);
        world.destroys++;
        world.active = false;
        world.listed = 0;
    }
    *written = 0;
    return TRUE;
}

BOOL modeList(const wchar_t *name, DWORD i, DEVMODEW *m, DWORD) {
    assert(!wcscmp(name, vdd));

    struct Format {
        DWORD w, h, hz, bpp, flags;
    };

    static constexpr Format modes[] = {{800, 600, 60, 32, 0},   {2560, 1440, 165, 32, 0},
                                       {2560, 1440, 60, 16, 0}, {2560, 1440, 60, 32, DM_INTERLACED},
                                       {1920, 1080, 60, 32, 0}, {2560, 1440, 120, 32, 0},
                                       {3840, 2160, 60, 32, 0}, {2560, 1440, 60, 32, 0}};
    if (i >= sizeof(modes) / sizeof(modes[0]) || (i >= 4 && world.policy == Mode::NoResolution))
        return FALSE;
    const auto &f = modes[i];
    m->dmPelsWidth = f.w;
    m->dmPelsHeight = f.h;
    m->dmDisplayFrequency = f.hz;
    m->dmBitsPerPel = f.bpp;
    m->dmDisplayFlags = f.flags;
    return TRUE;
}

LONG adjust(const wchar_t *name, DEVMODEW *m, HWND, DWORD flags, void *) {
    assert(!wcscmp(name, vdd) && world.active && world.listed == 1);
    assert(flags == CDS_TEST || flags == 0);
    assert(m->dmPelsWidth == 2560 && m->dmPelsHeight == 1440 && m->dmDisplayFrequency == 60);
    assert(!(m->dmDisplayFlags & DM_INTERLACED) && m->dmBitsPerPel == 32);
    bool move = (m->dmFields & DM_POSITION) != 0;
    if (world.policy == Mode::Reject || (move && world.policy == Mode::RequireSeparateOrigin))
        return DISP_CHANGE_BADMODE;
    if (!flags) {
        if (move && world.policy == Mode::Normal) {
            world.screen.left = m->dmPosition.x;
            world.screen.top = m->dmPosition.y;
        }
        world.screen.right = world.screen.left + LONG(m->dmPelsWidth);
        world.screen.bottom = world.screen.top + LONG(m->dmPelsHeight);
        world.changes++;
    }
    return DISP_CHANGE_SUCCESSFUL;
}

LONG sizes(UINT32 flags, UINT32 *n, UINT32 *m) {
    assert(flags == QDC_ONLY_ACTIVE_PATHS);
    *n = world.other ? 3 : 2;
    *m = *n;
    return ERROR_SUCCESS;
}

LONG query(UINT32 flags, UINT32 *n, DISPLAYCONFIG_PATH_INFO *paths, UINT32 *m,
           DISPLAYCONFIG_MODE_INFO *modes, DISPLAYCONFIG_TOPOLOGY_ID *t) {
    assert(flags == QDC_ONLY_ACTIVE_PATHS && *n == 2 && *m == 2 && !t);
    // Put the virtual path first to catch code that assumes primary first.
    for (unsigned i = 0; i < 2; i++) {
        unsigned idx = 1 - i;
        paths[i].sourceInfo.modeInfoIdx = idx;
        paths[i].sourceInfo.id = ordinal + idx;
        auto &info = modes[idx];
        info.infoType = DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE;
        info.id = ordinal + idx;
        const RECT &r = idx ? world.screen : world.main;
        info.sourceMode.position = {r.left, r.top};
        info.sourceMode.width = r.right - r.left;
        info.sourceMode.height = r.bottom - r.top;
    }
    return ERROR_SUCCESS;
}

LONG device(DISPLAYCONFIG_DEVICE_INFO_HEADER *head) {
    assert(head->type == DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME);
    auto *name = reinterpret_cast<DISPLAYCONFIG_SOURCE_DEVICE_NAME *>(head);
    wcscpy_s(name->viewGdiDeviceName, head->id == ordinal ? primary : vdd);
    return ERROR_SUCCESS;
}

LONG apply(UINT32 count, DISPLAYCONFIG_PATH_INFO *paths, UINT32 n, DISPLAYCONFIG_MODE_INFO *modes,
           UINT32 flags) {
    assert(count == 2 && n == 2 && paths[0].sourceInfo.id == ordinal + 1 &&
           paths[1].sourceInfo.id == ordinal);
    assert(flags == (SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_VALIDATE) ||
           flags == (SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_APPLY));
    auto &main = modes[0].sourceMode;
    assert(main.position.x == 0 && main.position.y == 0 && main.width == 2560 && main.height == 1440);
    if (world.failValidate)
        return ERROR_INVALID_PARAMETER;
    if (flags & SDC_APPLY) {
        const auto &r = modes[1].sourceMode;
        assert(r.width == 2560 && r.height == 1440);
        world.screen = {r.position.x, r.position.y, r.position.x + LONG(r.width),
                        r.position.y + LONG(r.height)};
        world.moves++;
    }
    return ERROR_SUCCESS;
}

bool installed = true;
CONFIGRET interfaceSize(ULONG *size, const GUID *, const wchar_t *, ULONG) {
    *size = installed ? 3 : 1;
    return CR_SUCCESS;
}

CONFIGRET interfaceList(const GUID *, const wchar_t *, wchar_t *path, ULONG size, ULONG) {
    assert(installed && size == 3);
    path[0] = L'X';
    path[1] = path[2] = 0;
    return CR_SUCCESS;
}

BOOL noLaunch() {
    return FALSE;
}

HMONITOR at(POINT point, DWORD flags) {
    assert(flags == MONITOR_DEFAULTTONULL);
    if (PtInRect(&world.main, point))
        return monitor(1);
    if (world.active && PtInRect(&world.screen, point))
        return monitor(2);
    return nullptr;
}

void noCursor(int, int) {
    assert(false);
}
} // namespace fake

#define CM_Get_Device_ID_List_SizeW fake::idLength
#define CM_Get_Device_ID_ListW fake::idList
#define CM_Get_Device_Interface_List_SizeW fake::interfaceSize
#define CM_Get_Device_Interface_ListW fake::interfaceList
#define EnumDisplayMonitors fake::enumerate
#define GetMonitorInfoW fake::info
#define EnumDisplayDevicesW fake::display
#define DeviceIoControl fake::ioctl
#define CreateFileW(...) INVALID_HANDLE_VALUE
#define ShellExecuteExW(...) fake::noLaunch()
#define Sleep(...) ((void)0)
#define EnumDisplaySettingsExW fake::modeList
#define ChangeDisplaySettingsExW fake::adjust
#define GetDisplayConfigBufferSizes fake::sizes
#define QueryDisplayConfig fake::query
#define DisplayConfigGetDeviceInfo fake::device
#define SetDisplayConfig fake::apply
#define MonitorFromPoint fake::at
#define SetCursorPos fake::noCursor
#include "../../src/native/windows/display.cpp"

int main() {
    using fake::Mode;
    using fake::world;
    fake::installed = false;
    assert(md_display_state() == 0);
    fake::installed = true;
    assert(md_display_state() == 1);
    world.other = true;
    assert(md_display_state() == 3);
    world.listed = 1;
    assert(md_display_state() == 2);
    world.present = false;
    assert(md_display_state() == -1);
    assert(!world.creates && !world.destroys && !world.changes && !world.moves);
    fake::installed = false;
    for (int edge : {MD_WEST, MD_EAST, MD_NORTH, MD_SOUTH}) {
        for (auto mode : {Mode::Normal, Mode::RequireSeparateOrigin, Mode::IgnoreOrigin, Mode::Reject,
                          Mode::NoResolution}) {
            world = {};
            world.policy = mode;
            auto initial = read();
            assert(standalone(initial));
            Lease lease;
            assert(lease.attach() && !lease.attach());
            auto setup = read();
            assert(extended(initial, setup));
            lease.remember(setup);
            bool success = arrange(setup, edge, 1838, 1195);
            bool supported = mode != Mode::Reject && mode != Mode::NoResolution;
            assert(success == supported);
            if (success) {
                assert(placed(read(), edge) && sameScreen(setup, read()));
                auto r = area(setup);
                assert(r.w == 2560 && r.h == 1440);
                assert(md_is_zako(r.x, r.y) && md_is_zako(r.x + r.w - 1, r.y + r.h - 1));
                assert(!md_is_zako(0, 0) && !md_is_zako(2559, 1439) && !md_is_zako(12800, 12600));
                assert(r.x == (edge == MD_WEST ? -2560 : edge == MD_EAST ? 2560 : 0));
                assert(r.y == (edge == MD_NORTH ? -1440 : edge == MD_SOUTH ? 1440 : 0));
                assert(world.changes == 1);
                assert(world.moves == unsigned(mode != Mode::Normal && edge != MD_EAST));
            } else
                assert(world.changes == 0 && world.moves == 0);
            assert(lease.detach() && lease.detach());
            assert(world.creates == 1 && world.destroys == 1 && restored(initial, read()));
        }
    }
    world = {};
    {
        Lease lease;
        world.other = true;
        assert(!lease.attach());
        world.other = false;
        world.listed = 1;
        assert(!lease.attach());
        world.listed = 0;
        world.present = false;
        assert(!lease.attach());
        world.present = true;
        assert(!world.creates && lease.attach());
        auto s = read();
        lease.remember(s);
        world.listed = 2;
        assert(!lease.detach() && !arrange(s, MD_WEST, 1838, 1195));
        world.listed = 1;
        world.replaced = true;
        assert(!lease.detach() && !arrange(s, MD_WEST, 1838, 1195));
        world.replaced = false;
        world.present = false;
        assert(!lease.detach());
        world.present = true;
        world.other = true;
        assert(!arrange(s, MD_WEST, 1838, 1195));
        world.other = false;
        world.main.right = 1920;
        assert(!arrange(s, MD_WEST, 1838, 1195));
        world.main.right = 2560;
        assert(!arrange(s, -1, 1838, 1195) && !arrange(s, 4, 1838, 1195));
        assert(!arrange(s, MD_WEST, 0, 1195) && !arrange(s, MD_WEST, 1838, 8192));
        assert(!world.changes && !world.destroys);
        world.policy = Mode::IgnoreOrigin;
        world.failValidate = true;
        assert(!arrange(s, MD_WEST, 1838, 1195) && world.changes == 1 && !world.moves);
    }
    assert(world.creates == 1 && world.destroys == 1);
    world = {};
    {
        Lease lease;
        assert(lease.attach());
        lease.remember(read());
        world.listed = 2;
    }
    assert(!world.destroys);
    puts("20 side/mode combinations, topology changes, validation, cleanup and foreign target "
         "protection passed");
}
