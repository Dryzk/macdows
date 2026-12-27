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

// WGC can composite menus clipped to the selected window starting with
// Windows 11 24H2. Never expand the capture to the entire display. Inspect
// only covering popup ownership; no text or pixels are read from siblings.
bool ownedPopup(HWND root) {
    RECT frame{};
    if (!GetWindowRect(root, &frame))
        return false;
    bool found = false;
    HWND prior = GetWindow(root, GW_HWNDPREV);
    for (int n = 0; prior && n < 256; n++, prior = GetWindow(prior, GW_HWNDPREV)) {
        if (!IsWindowVisible(prior) || IsIconic(prior))
            continue;
        RECT r{}, overlap{};
        if (!GetWindowRect(prior, &r) || !IntersectRect(&overlap, &r, &frame))
            continue;
        DWORD cloaked{};
        if (SUCCEEDED(DwmGetWindowAttribute(prior, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) &&
            cloaked)
            continue;
        if (!attached::secondary(root, prior))
            return false;
        found = true;
    }
    return found && !prior;
}

template <class T> bool configureSecondary(T const &s, bool enable) {
    if constexpr (requires { s.IncludeSecondaryWindows(enable); }) {
        try {
            s.IncludeSecondaryWindows(enable);
            return true;
        } catch (...) {
        }
    }
    return false;
}

struct Camera {
    HWND window{};
    MdSource owner{};
    HDC memory{};
    HBITMAP bmp{}, old{};
    void *pixels{};
    int dibw{}, dibh{};
    ULONGLONG last{};
    bool gpu = false, preview = false, attempted = false, delivered = false;
    bool secondary = false, unsupported = false;
    ULONGLONG checkedPopup = 0;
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
        if (!GraphicsCaptureSession::IsSupported())
            throw hresult_error(E_NOTIMPL);
        check_hresult(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr,
                                        D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0, D3D11_SDK_VERSION,
                                        device.put(), nullptr, ctx.put()));
        auto dxgi = device.as<IDXGIDevice>();
        com_ptr<IInspectable> obj;
        check_hresult(CreateDirect3D11DeviceFromDXGIDevice(dxgi.get(), obj.put()));
        interop = obj.as<IDirect3DDevice>();
        auto api = get_activation_factory<GraphicsCaptureItem, IGraphicsCaptureItemInterop>();
        check_hresult(api->CreateForWindow(hwnd, guid_of<GraphicsCaptureItem>(), put_abi(item)));
        size = item.Size();
        if (size.Width <= 0 || size.Height <= 0 || size.Width > 16384 || size.Height > 16384)
            throw hresult_error(E_INVALIDARG);
        pool = Direct3D11CaptureFramePool::CreateFreeThreaded(interop, format, 2, size);
        session = pool.CreateCaptureSession(item);
        try {
            session.IsCursorCaptureEnabled(false);
        } catch (const hresult_error &) {
        }
        session.StartCapture();
    }

    void free_bitmap() {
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
        *out = {static_cast<uint8_t *>(pixels) + (top * w + left) * 4, width, height, w * 4};
        return 1;
    }

    int read(MdPixels *out) {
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
                const bool parked = md_display_source(owner) != 0;
                ULONGLONG check = GetTickCount64();
                if (!unsupported && ((parked && check - checkedPopup >= 55) || secondary)) {
                    checkedPopup = check;
                    bool needed = parked && ownedPopup(window);
                    if (secondary != needed) {
                        if (!configureSecondary(session, needed)) {
                            if (secondary)
                                return -1;
                            unsupported = true;
                        } else {
                            secondary = needed;
                            // Discard frames queued with the previous scope.
                            for (int n = 0; n < 2; n++) {
                                auto oldFrame = pool.TryGetNextFrame();
                                if (!oldFrame)
                                    break;
                                oldFrame.Close();
                            }
                        }
                    }
                }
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

    int next(MdPixels *out) {
        if (mapped) {
            ctx->Unmap(staging.get(), 0);
            mapped = false;
        }
        auto frame = pool.TryGetNextFrame();
        if (!frame)
            return 0;
        auto sz = frame.ContentSize();
        if (sz.Width < 1 || sz.Height < 1 || sz.Width > 16384 || sz.Height > 16384)
            return -1;
        if (sz.Width != size.Width || sz.Height != size.Height) {
            frame.Close();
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
        ctx->CopyResource(staging.get(), tex.get());
        frame.Close();
        D3D11_MAPPED_SUBRESOURCE data{};
        check_hresult(ctx->Map(staging.get(), 0, D3D11_MAP_READ, 0, &data));
        mapped = true;
        *out = {static_cast<const uint8_t *>(data.pData), std::min(size.Width, (int)desc.Width),
                std::min(size.Height, (int)desc.Height), (int)data.RowPitch};
        return 1;
    }

    ~Camera() {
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
