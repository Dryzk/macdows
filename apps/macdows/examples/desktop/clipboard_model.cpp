// Use real Windows text conversions and global memory with a private clipboard.
#include <windows.h>
#include <cassert>
#include <cstring>
#include <unordered_map>
#include <string>
#include <vector>

namespace fixture {
std::unordered_map<UINT, HGLOBAL> data;
std::unordered_map<std::wstring, UINT> formats;
DWORD revision = 2;
bool busy = false, unlocked = true, opened = false;

UINT format(const wchar_t *s) {
    return formats.try_emplace(s, UINT(0xc000 + formats.size())).first->second;
}

bool clear() {
    assert(opened);
    for (auto [_, mem] : data)
        GlobalFree(mem);
    data.clear();
    ++revision;
    return true;
}

HANDLE set(UINT fmt, HGLOBAL mem) {
    assert(opened && !data.contains(fmt));
    data[fmt] = mem;
    ++revision;
    return mem;
}
} // namespace fixture

#undef CreateWindowExW
#define CreateWindowExW(...) ((HWND)1)
#define DestroyWindow(h) ((void)0)
#define OpenClipboard(h) (fixture::opened = !fixture::busy)
#define CloseClipboard() (fixture::opened = false)
#define GetClipboardSequenceNumber() fixture::revision
#define GetClipboardData(f) fixture::data.at(f)
#define SetClipboardData(f, m) fixture::set(f, m)
#define EmptyClipboard() fixture::clear()
#define IsClipboardFormatAvailable(f) fixture::data.contains(f)
#define RegisterClipboardFormatW(s) fixture::format(s)
#include "../../src/native/windows/clipboard.cpp"

int md_unlocked() {
    return fixture::unlocked;
}

static int calls;
static std::string last;

static void collect(void *expected, int kind, const uint8_t *data, size_t n) {
    assert(*static_cast<int *>(expected) == kind);
    last.assign(reinterpret_cast<const char *>(data), n);
    ++calls;
}

int main() {
    std::string sample = "Windows\r\n山海 😀";
    auto *raw = reinterpret_cast<const uint8_t *>(sample.data());
    auto rev = md_clip_revision();
    int kind = MD_CLIP_TEXT;
    fixture::busy = true;
    assert(!md_clip_read(rev, &kind, collect));
    fixture::busy = false;
    fixture::unlocked = false;
    assert(!md_clip_write(rev, kind, raw, sample.size(), nullptr, 0));
    fixture::unlocked = true;
    uint64_t written = md_clip_write(rev, kind, raw, sample.size(), nullptr, 0);
    assert(written && written != rev && md_clip_read(written, &kind, collect) == 1 && calls == 0);
    assert(!md_clip_write(rev, kind, raw, sample.size(), nullptr, 0));
    GlobalFree(fixture::data.extract(marker()).mapped());
    assert(md_clip_read(written, &kind, collect) == 1 && calls == 1 && last == sample);
    fixture::data[fixture::format(L"CanUploadToCloudClipboard")] =
        GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, sizeof(DWORD));
    assert(md_clip_read(written, &kind, collect) == 1 && calls == 1);
    kind = MD_CLIP_PNG;
    uint8_t dib[128] = {124};
    written = md_clip_write(written, kind, raw, sample.size(), dib, sizeof dib);
    assert(written && fixture::data.contains(CF_DIBV5) && fixture::data.contains(png()));
    GlobalFree(fixture::data.extract(marker()).mapped());
    assert(md_clip_read(written, &kind, collect) == 1 && calls == 2 &&
           last.substr(0, sample.size()) == sample);
    {
        Lock lock(false);
        fixture::clear();
    }
    puts("Win private clipboard: Unicode, exclusion, busy, lock, stale writes, PNG, DIB and echo "
         "passed");
}
