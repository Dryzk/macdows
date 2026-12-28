// Read-only fallback for a disabled Zako adapter. An installed driver with
// no live interface cannot host a temporary display. Never enable it here.
#include <windows.h>
#include <cfgmgr32.h>
#include <cwchar>
#include <vector>

extern "C" int md_zako_present() {
    constexpr wchar_t display[] = L"{4d36e968-e325-11ce-bfc1-08002be10318}";
    constexpr ULONG flags = CM_GETIDLIST_FILTER_CLASS | CM_GETIDLIST_FILTER_PRESENT;
    ULONG size = 0;
    if (CM_Get_Device_ID_List_SizeW(&size, display, flags) != CR_SUCCESS)
        return -1;
    std::vector<wchar_t> ids(size + 2);
    if (CM_Get_Device_ID_ListW(display, ids.data(), size, flags) != CR_SUCCESS)
        return -1;
    bool incomplete = false;
    for (auto p = ids.data(); *p; p += wcslen(p) + 1) {
        DEVINST node;
        wchar_t hardware[1026]{};
        ULONG bytes = 1024 * sizeof(wchar_t);
        if (CM_Locate_DevNodeW(&node, p, CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS ||
            CM_Get_DevNode_Registry_PropertyW(node, CM_DRP_HARDWAREID, nullptr, hardware, &bytes, 0) !=
                CR_SUCCESS) {
            incomplete = true;
            continue;
        }
        for (auto id = hardware; *id; id += wcslen(id) + 1) {
            if (!_wcsicmp(id, L"Root\\ZakoVDD"))
                return 1;
        }
    }
    return incomplete ? -1 : 0;
}
