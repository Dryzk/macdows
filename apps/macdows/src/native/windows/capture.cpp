// One persistent GPU capture session per transferred HWND.
// The D3D11 staging surface belongs to the capture thread, never the UI thread.
#include "../native.h"
#include <windows.h>
#include <d3d11.h>
#include <dwmapi.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <windows.graphics.capture.interop.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <memory>
#include <vector>
#include <algorithm>
#include "owned_windows.hpp"

namespace {
using namespace winrt;
using namespace winrt::Windows::Graphics;
using namespace winrt::Windows::Graphics::Capture;
using namespace winrt::Windows::Graphics::DirectX;
using namespace winrt::Windows::Graphics::DirectX::Direct3D11;
constexpr auto format = DirectXPixelFormat::B8G8R8A8UIntNormalized;

struct WindowReader {
    HWND window{};
    MdSource owner{};
    HDC memory{};
    HBITMAP bmp{}, old{};
    void *pixels{};
    int dibw{}, dibh{};
    ULONGLONG last{};
    bool gpu = false, preview = false, attempted = false, delivered = false;
    MdPixels latest{};
    bool alpha = false;
    com_ptr<ID3D11Device> device;
    com_ptr<ID3D11DeviceContext> ctx;
    com_ptr<ID3D11Texture2D> staging;
    IDirect3DDevice interop{nullptr};
    GraphicsCaptureItem item{nullptr};
    Direct3D11CaptureFramePool pool{nullptr};
    GraphicsCaptureSession session{nullptr};
    SizeInt32 size{};
    bool mapped = false;

    void start(HWND hwnd) {
        // Each capture thread owns a short-lived WinRT apartment. The default
        // process-wide factory cache can point into an unloaded module after
        // the last camera closes. Resolve factories just for this start.
        auto support =
            try_get_activation_factory<GraphicsCaptureSession, IGraphicsCaptureSessionStatics>();
        auto api = try_get_activation_factory<GraphicsCaptureItem, IGraphicsCaptureItemInterop>();
        auto pools = try_get_activation_factory<Direct3D11CaptureFramePool,
                                                IDirect3D11CaptureFramePoolStatics2>();
        if (!support || !api || !pools || !support.IsSupported())
            throw hresult_error(E_NOTIMPL);
        if (!interop) {
            check_hresult(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr,
                                            D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0,
                                            D3D11_SDK_VERSION, device.put(), nullptr, ctx.put()));
            auto dxgi = device.as<IDXGIDevice>();
            com_ptr<IInspectable> obj;
            check_hresult(CreateDirect3D11DeviceFromDXGIDevice(dxgi.get(), obj.put()));
            interop = obj.as<IDirect3DDevice>();
        }
        check_hresult(api->CreateForWindow(hwnd, guid_of<GraphicsCaptureItem>(), put_abi(item)));
        size = item.Size();
        if (size.Width <= 0 || size.Height <= 0 || size.Width > 16384 || size.Height > 16384)
            throw hresult_error(E_INVALIDARG);
        pool = pools.CreateFreeThreaded(interop, format, 2, size);
        session = pool.CreateCaptureSession(item);
        try {
            session.IsCursorCaptureEnabled(false);
        } catch (const hresult_error &) {
        }
        session.StartCapture();
    }

    void free_bitmap() {
        // An off-screen fallback can replace the latest surface while an
        // older GPU resource remains mapped. Never retain a freed DIB.
        latest = {};
        if (memory && old)
            SelectObject(memory, old);
        if (bmp)
            DeleteObject(bmp);
        if (memory)
            DeleteDC(memory);
        memory = nullptr;
        bmp = nullptr;
        old = nullptr;
        pixels = nullptr;
    }

    // DWM can stop emitting frames when a window is fully off-screen.
    // Ask that exact application to paint into a reusable DIB. Never capture
    // desktop pixels or another window when a source stops supplying frames.
    int paint(MdPixels *out) {
        RECT outer{}, frame{};
        if (!GetWindowRect(window, &outer) || IsIconic(window) || IsHungAppWindow(window))
            return -1;
        if (FAILED(DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, &frame, sizeof frame)))
            frame = outer;
        const int w = outer.right - outer.left, h = outer.bottom - outer.top;
        if (w <= 0 || h <= 0 || w > 16384 || h > 16384 || (int64_t)w * h > 50000000)
            return -1;
        if (!pixels || w != dibw || h != dibh) {
            free_bitmap();
            memory = CreateCompatibleDC(nullptr);
            if (!memory)
                return -1;
            BITMAPINFO info{};
            auto &i = info.bmiHeader;
            i.biSize = sizeof(i);
            i.biWidth = w;
            i.biHeight = -h;
            i.biPlanes = 1;
            i.biBitCount = 32;
            i.biCompression = BI_RGB;
            bmp = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &pixels, nullptr, 0);
            if (!bmp || !pixels)
                return -1;
            old = (HBITMAP)SelectObject(memory, bmp);
            dibw = w;
            dibh = h;
        }
        if (!PrintWindow(window, memory, PW_RENDERFULLCONTENT))
            return -1;
        GdiFlush();
        int left = std::clamp<int>(frame.left - outer.left, 0, w - 1);
        int top = std::clamp<int>(frame.top - outer.top, 0, h - 1);
        int width = std::min<int>(w - left, frame.right - frame.left);
        int height = std::min<int>(h - top, frame.bottom - frame.top);
        if (width <= 0 || height <= 0)
            return 0;
        // A GDI DIB is normally BGRX. Its unused byte can be zero even
        // when the menu is opaque. Only WGC guarantees premultiplied BGRA.
        alpha = false;
        *out = {static_cast<uint8_t *>(pixels) + (top * w + left) * 4, width, height, w * 4};
        return 1;
    }

    int refresh() {
        MdPixels frame{};
        int result = readSurface(&frame);
        if (result > 0)
            latest = frame;
        return result;
    }

    int readSurface(MdPixels *out) {
        DWORD pid = 0;
        if (!GetWindowThreadProcessId(window, &pid) || pid != owner.pid)
            return -1;
        if (IsIconic(window) || !IsWindowVisible(window))
            return 0;
        RECT r{};
        GetWindowRect(window, &r);
        const bool gone = MonitorFromRect(&r, MONITOR_DEFAULTTONULL) == nullptr;
        if (!preview || gone) {
            // Give the first slice a frame before D3D device setup. Once
            // fully parked, never interleave stale DWM frames with fresh GDI
            // paints: alternating producers can make text appear to blink.
            preview = true;
            last = GetTickCount64();
            if (paint(out) == 1)
                return 1;
        }
        if (!attempted) {
            attempted = true;
            try {
                start(window);
                gpu = true;
            } catch (...) {
                gpu = false;
            }
        }
        if (gpu) {
            try {
                if (next(out) == 1) {
                    last = GetTickCount64();
                    delivered = true;
                    return 1;
                }
            } catch (...) {
                gpu = false;
            }
        }
        auto now = GetTickCount64();
        // A stationary window can legitimately produce no new GPU frames.
        // Replacing its last good frame with PrintWindow every 110 ms
        // makes modern GPU-backed apps go blank or blink while idle.
        if (!gpu || ((!delivered || gone) && now - last >= (gone ? 16u : 110u))) {
            last = now;
            return paint(out);
        }
        return 0;
    }

    void unmap() {
        if (mapped) {
            ctx->Unmap(staging.get(), 0);
            mapped = false;
            latest = {};
        }
    }

    int next(MdPixels *out) {
        // The previously returned image is still needed when a menu opens
        // or closes over a stationary window. Retain its mapping until a
        // replacement is available instead of copying every normal frame.
        auto frame = pool.TryGetNextFrame();
        if (!frame)
            return 0;
        auto sz = frame.ContentSize();
        if (sz.Width < 1 || sz.Height < 1 || sz.Width > 16384 || sz.Height > 16384)
            return -1;
        if (sz.Width != size.Width || sz.Height != size.Height) {
            frame.Close();
            unmap();
            staging = nullptr;
            size = sz;
            pool.Recreate(interop, format, 2, size);
            return 0;
        }
        auto access = frame.Surface()
                          .as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
        com_ptr<ID3D11Texture2D> tex;
        check_hresult(access->GetInterface(__uuidof(ID3D11Texture2D), tex.put_void()));
        D3D11_TEXTURE2D_DESC desc{};
        tex->GetDesc(&desc);
        if (!staging) {
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
            desc.MiscFlags = 0;
            check_hresult(device->CreateTexture2D(&desc, nullptr, staging.put()));
        }
        unmap();
        ctx->CopyResource(staging.get(), tex.get());
        frame.Close();
        D3D11_MAPPED_SUBRESOURCE data{};
        check_hresult(ctx->Map(staging.get(), 0, D3D11_MAP_READ, 0, &data));
        mapped = true;
        alpha = true;
        *out = {static_cast<const uint8_t *>(data.pData), std::min(size.Width, (int)desc.Width),
                std::min(size.Height, (int)desc.Height), (int)data.RowPitch};
        return 1;
    }

    ~WindowReader() {
        free_bitmap();
        if (mapped)
            ctx->Unmap(staging.get(), 0);
        try {
            if (session)
                session.Close();
        } catch (...) {
        }
        try {
            if (pool)
                pool.Close();
        } catch (...) {
        }
    }
};

#include "popup_capture.hpp"
} // namespace

void *md_camera(MdSource src) {
    // Extended DWM bounds are physical pixels. Without a matching DPI
    // context, GetWindowRect can report logical coordinates on this worker.
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    auto hwnd = (HWND)(uintptr_t)src.window;
    DWORD owner = 0;
    if (!src.window || !src.pid || !GetWindowThreadProcessId(hwnd, &owner) || owner != src.pid)
        return nullptr;
    try {
        winrt::init_apartment(winrt::apartment_type::multi_threaded);
    } catch (...) {
        return nullptr;
    }
    try {
        auto cap = std::make_unique<Camera>();
        cap->window = hwnd;
        cap->owner = src;
        return cap.release();
    } catch (...) {
        winrt::uninit_apartment();
        return nullptr;
    }
}

#ifdef MD_DESKTOP_TEST
extern "C" int md_test_popup_state(void *camera) {
    auto &c = *static_cast<Camera *>(camera);
    if (c.owner.pid != GetCurrentProcessId())
        return -1;
    int state = int(c.gpu) + 2 * int(!c.layers.empty()) + 4 * int(c.showing);
    if (c.layers.size() == 1) {
        const RECT base = Camera::visibleFrame(c.window), menu = c.layers.front().frame;
        RECT visible{};
        POINT at{(menu.left + menu.right) / 2, (menu.top + menu.bottom) / 2};
        if (IntersectRect(&visible, &menu, &base) && EqualRect(&visible, &menu))
            state |= 8;
        if (attached::secondary(c.window, GetAncestor(WindowFromPoint(at), GA_ROOT)))
            state |= 16;
    }
    return state;
}
#endif

int md_next_frame(void *camera, MdPixels *frame) {
    try {
        return static_cast<Camera *>(camera)->read(frame);
    } catch (...) {
        return -1;
    }
}

void md_close_camera(void *camera) {
    if (camera) {
        delete static_cast<Camera *>(camera);
        winrt::uninit_apartment();
    }
}
