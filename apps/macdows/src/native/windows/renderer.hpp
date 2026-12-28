#pragma once
#include "../native.h"
#include <windows.h>
#include <d2d1_1.h>
#include <vector>

// The window thread owns the render target. Resize or device loss invalidates
// the bitmap, so only upload a patch when the preceding frame is available.
namespace macdows {
template <typename T> void release(T *&p) {
    if (p) {
        p->Release();
        p = nullptr;
    }
}

struct Renderer {
    ID2D1Factory *factory{};
    ID2D1HwndRenderTarget *target{};
    ID2D1Bitmap *bitmap{};
    ID2D1DeviceContext *advanced{};
    int w{}, h{};
    std::vector<uint8_t> minimized;
    int savedWidth{}, savedHeight{};

    void clear() {
        release(bitmap);
        release(advanced);
        release(target);
        w = 0;
        h = 0;
        minimized.clear();
        savedWidth = savedHeight = 0;
    }

    void close() {
        clear();
        release(factory);
    }

    bool ensure(HWND hwnd) {
        if (!factory && FAILED(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, &factory)))
            return false;
        RECT r{};
        GetClientRect(hwnd, &r);
        if (r.right <= 0 || r.bottom <= 0)
            return false;
        auto size = D2D1::SizeU(r.right, r.bottom);
        if (!target) {
            auto props = D2D1::RenderTargetProperties();
            props.dpiX = 96;
            props.dpiY = 96;
            auto wp = D2D1::HwndRenderTargetProperties(hwnd, size, D2D1_PRESENT_OPTIONS_IMMEDIATELY);
            if (FAILED(factory->CreateHwndRenderTarget(props, wp, &target)))
                return false;
            target->QueryInterface(IID_PPV_ARGS(&advanced));
        }
        auto cur = target->GetPixelSize();
        if ((size.width != cur.width || size.height != cur.height) && FAILED(target->Resize(size))) {
            clear();
            return false;
        }
        return true;
    }

    bool paint(HWND hwnd) {
        if (!ensure(hwnd))
            return false;
        target->BeginDraw();
        if (bitmap) {
            auto size = target->GetSize();
            auto dest = D2D1::RectF(0, 0, size.width, size.height);
            if (advanced && (size.width != w || size.height != h)) {
                advanced->DrawBitmap(bitmap, &dest, 1.f, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                     nullptr, nullptr);
            } else
                target->DrawBitmap(bitmap, dest, 1.0f, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
        } else
            target->Clear(D2D1::ColorF(0x1c2c4c));
        if (FAILED(target->EndDraw())) {
            clear();
            return false;
        }
        return true;
    }

    void put(HWND hwnd, const uint8_t *pixels, int width, int height, MdRect dirty = {}) {
        if (IsIconic(hwnd)) {
            // Keep only the latest complete frame while the client area is
            // zero-sized. A static app may not redraw after taskbar restore.
            minimized.assign(pixels, pixels + size_t(width) * height * 4);
            savedWidth = width;
            savedHeight = height;
            return;
        }
        if (!ensure(hwnd))
            return;
        if (w != width || h != height || !bitmap) {
            release(bitmap);
            w = width;
            h = height;
            auto props = D2D1::BitmapProperties(
                D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_IGNORE));
            if (FAILED(target->CreateBitmap(D2D1::SizeU(w, h), pixels, w * 4, props, &bitmap))) {
                clear();
                return;
            }
        } else {
            // Direct2D accepts a cropped destination and the original
            // pitch. A blinking caret only needs its own pixels uploaded.
            D2D1_RECT_U region{};
            const D2D1_RECT_U *area = nullptr;
            if (dirty.w > 0 && dirty.h > 0 && dirty.x >= 0 && dirty.y >= 0 && dirty.x <= w - dirty.w &&
                dirty.y <= h - dirty.h) {
                region = D2D1::RectU(dirty.x, dirty.y, dirty.x + dirty.w, dirty.y + dirty.h);
                area = &region;
                pixels += 4 * (dirty.y * w + dirty.x);
            }
            if (FAILED(bitmap->CopyFromMemory(area, pixels, w * 4))) {
                clear();
                return;
            }
        }
        paint(hwnd);
    }

    void restore(HWND hwnd) {
        if (IsIconic(hwnd))
            return;
        if (!minimized.empty()) {
            std::vector<uint8_t> pixels;
            pixels.swap(minimized);
            put(hwnd, pixels.data(), savedWidth, savedHeight);
        } else
            paint(hwnd);
    }
};
} // namespace macdows
