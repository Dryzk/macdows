// Read and commit under OpenClipboard. Never hold it during image conversion
// or a network operation. The message-only owner publishes immediate formats.
#include "../native.h"
#include <windows.h>
#include <cstring>
#include <string>

namespace {
struct Lock {
    HWND owner;
    bool open;

    explicit Lock(bool writing)
        : owner(writing ? CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr,
                                          GetModuleHandleW(nullptr), nullptr)
                        : nullptr),
          open((!writing || owner) && OpenClipboard(owner)) {}

    ~Lock() {
        if (open)
            CloseClipboard();
        if (owner)
            DestroyWindow(owner);
    }
};

struct View {
    HGLOBAL handle;
    size_t size;
    const uint8_t *bytes;

    explicit View(UINT fmt)
        : handle(GetClipboardData(fmt)), size(handle ? GlobalSize(handle) : 0),
          bytes(size ? static_cast<const uint8_t *>(GlobalLock(handle)) : nullptr) {}

    ~View() {
        if (bytes)
            GlobalUnlock(handle);
    }
};

struct Buffer {
    HGLOBAL handle = nullptr;

    ~Buffer() {
        if (handle)
            GlobalFree(handle);
    }

    bool prepare(const void *source, size_t n) {
        if (!n || !source)
            return false;
        handle = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, n);
        if (!handle)
            return false;
        void *to = GlobalLock(handle);
        if (!to)
            return false;
        std::memcpy(to, source, n);
        GlobalUnlock(handle);
        return true;
    }

    bool transfer(UINT format) {
        if (!format || !handle || !SetClipboardData(format, handle))
            return false;
        handle = nullptr;
        return true;
    }
};

UINT marker() {
    static UINT id = RegisterClipboardFormatW(L"Macdows.RemoteClipboard");
    return id;
}

UINT png() {
    static UINT id = RegisterClipboardFormatW(L"PNG");
    return id;
}

bool privateItem() {
    if (IsClipboardFormatAvailable(CF_HDROP) || IsClipboardFormatAvailable(marker()) ||
        IsClipboardFormatAvailable(
            RegisterClipboardFormatW(L"ExcludeClipboardContentFromMonitorProcessing")) ||
        IsClipboardFormatAvailable(RegisterClipboardFormatW(L"FileGroupDescriptorW")))
        return true;
    for (auto name : {L"CanUploadToCloudClipboard", L"CanIncludeInClipboardHistory"}) {
        UINT f = RegisterClipboardFormatW(name);
        if (!IsClipboardFormatAvailable(f))
            continue;
        View flag(f);
        DWORD value = 0;
        if (flag.bytes && flag.size >= sizeof value)
            std::memcpy(&value, flag.bytes, sizeof value);
        if (value != 1)
            return true;
    }
    return false;
}
} // namespace

uint64_t md_clip_revision() {
    return static_cast<uint64_t>(GetClipboardSequenceNumber()) + 1;
}

int md_clip_read(uint64_t expected, void *context, MdClipReceiver receive) {
    Lock lock(false);
    if (!lock.open || md_clip_revision() != expected)
        return 0;
    if (privateItem())
        return 1;
    if (IsClipboardFormatAvailable(CF_UNICODETEXT) && !IsClipboardFormatAvailable(png())) {
        View value(CF_UNICODETEXT);
        if (!value.bytes)
            return 0;
        auto *wide = reinterpret_cast<const wchar_t *>(value.bytes);
        size_t capacity = value.size / sizeof(wchar_t);
        size_t n = wcsnlen_s(wide, capacity > 1048577 ? 1048577 : capacity);
        if (n > 1048576)
            return -1;
        if (!n || n >= capacity)
            return 1;
        int count = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, int(n), nullptr, 0,
                                        nullptr, nullptr);
        if (count > 1048576)
            return -1;
        if (count <= 0)
            return 1;
        std::string bytes(count, '\0');
        if (WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, int(n), bytes.data(), count,
                                nullptr, nullptr) == count)
            receive(context, MD_CLIP_TEXT, reinterpret_cast<const uint8_t *>(bytes.data()),
                    bytes.size());
        return 1;
    }
    for (UINT fmt : {png(), UINT(CF_DIB), UINT(CF_DIBV5)}) {
        if (!fmt || !IsClipboardFormatAvailable(fmt))
            continue;
        View value(fmt);
        if (!value.bytes)
            continue;
        receive(context, fmt == png() ? MD_CLIP_PNG : MD_CLIP_DIB, value.bytes, value.size);
        return 1;
    }
    return 1;
}

uint64_t md_clip_write(uint64_t expected, int kind, const uint8_t *data, size_t len,
                       const uint8_t *bitmap, size_t size) {
    Buffer primary, extra, origin;
    const DWORD fromPeer = 1;
    if (!len || len > 20 * 1024 * 1024 || !origin.prepare(&fromPeer, sizeof fromPeer))
        return 0;
    UINT format = 0;
    if (kind == MD_CLIP_TEXT) {
        auto *utf8 = reinterpret_cast<const char *>(data);
        int n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, utf8, int(len), nullptr, 0);
        if (n <= 0)
            return 0;
        std::wstring wide(n, L'\0');
        if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, utf8, int(len), wide.data(), n) != n ||
            !primary.prepare(wide.c_str(), (wide.size() + 1) * sizeof(wchar_t)))
            return 0;
        format = CF_UNICODETEXT;
    } else if (kind == MD_CLIP_PNG) {
        if (!primary.prepare(bitmap, size) || !extra.prepare(data, len))
            return 0;
        format = CF_DIBV5;
    } else
        return 0;
    Lock lock(true);
    if (!lock.open || md_clip_revision() != expected || !md_unlocked() || !EmptyClipboard())
        return 0;
    if (!primary.transfer(format))
        return 0;
    if (kind == MD_CLIP_PNG)
        extra.transfer(png());
    origin.transfer(marker());
    return md_clip_revision();
}
