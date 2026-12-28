// A menu can be a separate top-level window. Composite only surfaces
// attributable to this exact owner, never a crop of the Windows desktop.
// Included after WindowReader in the camera worker's translation unit.
#pragma once

struct Camera : WindowReader {
    struct Layer {
        std::unique_ptr<WindowReader> reader;
        RECT frame{};
    };

    std::vector<Layer> layers;
    std::vector<uint8_t> composed;
    ULONGLONG inspectAt{};
    bool showing = false;
    HWND positioned{};

    static RECT visibleFrame(HWND h) {
        RECT r{};
        if (FAILED(DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &r, sizeof r)) ||
            IsRectEmpty(&r))
            GetWindowRect(h, &r);
        return r;
    }

    bool eligible(HWND popup) const {
        if (!attached::secondary(window, popup) || !IsWindowVisible(popup) || IsIconic(popup))
            return false;
        DWORD flags{};
        if (GetWindowDisplayAffinity(popup, &flags) && flags)
            return false;
        DWORD cloaked{};
        return FAILED(DwmGetWindowAttribute(popup, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) ||
               !cloaked;
    }

    // Keep a newly opened context menu inside the viewer so the painted
    // items and the native click targets remain at the same coordinates.
    // Never move dialogs, independent tool windows or a menu on mere hover.
    void fitMenu(HWND popup, RECT base, RECT menu) {
        MdPoint click{};
        if (positioned || !attached::menuClass(popup) || !md_menu_origin(owner, &click) ||
            !PtInRect(&base, {click.x, click.y}))
            return;
        int dpi = int(GetDpiForWindow(window));
        auto px = [dpi](int value) { return MulDiv(value, dpi ? dpi : 96, 96); };
        RECT safe{base.left + px(11), base.top + px(42), base.right - px(11), base.bottom - px(11)};
        const LONG width = menu.right - menu.left, height = menu.bottom - menu.top;
        if (width <= 0 || height <= 0 || IsRectEmpty(&safe))
            return;
        if (menu.left >= safe.left && menu.top >= safe.top && menu.right <= safe.right &&
            menu.bottom <= safe.bottom)
            return;
        auto choose = [](LONG at, LONG length, LONG start, LONG end) {
            LONG from = at + length <= end ? at : at - length;
            return std::clamp(from, start, std::max(start, end - length));
        };
        LONG x = choose(click.x, width, safe.left, safe.right);
        LONG y = choose(click.y, height, safe.top, safe.bottom);
        RECT outer{};
        if (!GetWindowRect(popup, &outer) || !eligible(popup) || !md_display_source(owner))
            return;
        positioned = popup;
        SetWindowPos(popup, nullptr, outer.left + x - menu.left, outer.top + y - menu.top, 0, 0,
                     SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER |
                         SWP_ASYNCWINDOWPOS);
    }

    // The owner and any layered menus share the same device and thread.
    // Keep their staging resources separate. A closed menu must never be
    // mistaken for a same-process sibling or leave a mark on a still frame.
    bool update(RECT base, ULONGLONG now) {
        bool changed = false;
        size_t index = 0;
        if (positioned && !eligible(positioned))
            positioned = nullptr;
        auto popup = GetWindow(window, GW_HWNDPREV);
        for (int n = 0; popup && n < 256 && index < 6; n++, popup = GetWindow(popup, GW_HWNDPREV)) {
            if (!eligible(popup))
                continue;
            const RECT area = visibleFrame(popup);
            fitMenu(popup, base, area);
            RECT overlap{};
            if (!IntersectRect(&overlap, &area, &base))
                continue;
            if (index == layers.size() || layers[index].reader->window != popup) {
                auto prior =
                    std::find_if(layers.begin() + index, layers.end(),
                                 [popup](const Layer &l) { return l.reader->window == popup; });
                if (prior == layers.end()) {
                    auto v = std::make_unique<WindowReader>();
                    v->window = popup;
                    v->owner = {uint32_t(uintptr_t(popup)), owner.pid};
                    v->device = device;
                    v->ctx = ctx;
                    v->interop = interop;
                    // A layered menu painted with GDI can be an opaque
                    // black rectangle for one frame. Start WGC immediately
                    // and allow the normal fallback only if it stays silent.
                    v->preview = true;
                    v->last = now;
                    layers.insert(layers.begin() + index, Layer{std::move(v), area});
                } else {
                    std::iter_swap(layers.begin() + index, prior);
                }
                changed = true;
            }
            auto &current = layers[index++];
            if (!EqualRect(&area, &current.frame)) {
                current.frame = area;
                changed = true;
            }
        }
        if (index != layers.size()) {
            layers.resize(index);
            changed = true;
        }
        inspectAt = now + (layers.empty() ? 45 : 16);
        return changed;
    }

    // The encoder and the peer consume an opaque image. Flatten the
    // premultiplied shadow onto the application before dropping alpha.
    // Compute from the clean base every frame so a shadow never accumulates.
    static void blend(uint8_t *dst, const uint8_t *src, int count, bool alpha) {
        if (!alpha) {
            memcpy(dst, src, size_t(count) * 4);
            return;
        }
        for (int i = 0; i < count; ++i, dst += 4, src += 4) {
            const int a = src[3];
            if (!a)
                continue;
            if (a == 255) {
                memcpy(dst, src, 4);
                continue;
            }
            for (int c = 0; c < 3; ++c)
                dst[c] = uint8_t(std::min(255, int(src[c]) + (dst[c] * (255 - a) + 127) / 255));
            dst[3] = 255;
        }
    }

    void composite(MdPixels base, RECT frame, MdPixels *out) {
        const int pitch = base.w * 4;
        composed.resize(size_t(pitch) * base.h);
        for (int y = 0; y < base.h; y++)
            memcpy(composed.data() + size_t(y) * pitch, base.pixels + size_t(y) * base.stride, pitch);
        // Back to front, in the same physical coordinate space as hit testing.
        for (const auto &layer : layers) {
            const auto &item = *layer.reader;
            const MdPixels src = item.latest;
            if (!src.pixels || !eligible(item.window))
                continue;
            const RECT r = visibleFrame(item.window);
            RECT area{};
            if (!EqualRect(&r, &layer.frame) || !IntersectRect(&area, &r, &frame))
                continue;
            const int x = area.left - frame.left, y = area.top - frame.top;
            const int u = area.left - r.left, v = area.top - r.top;
            const int w = std::min<int>({int(area.right - area.left), base.w - x, src.w - u});
            const int h = std::min<int>({int(area.bottom - area.top), base.h - y, src.h - v});
            if (w <= 0 || h <= 0)
                continue;
            for (int row = 0; row < h; row++)
                blend(composed.data() + size_t(row + y) * pitch + x * 4,
                      src.pixels + size_t(row + v) * src.stride + u * 4, w, item.alpha);
        }
        *out = {composed.data(), base.w, base.h, pitch};
    }

    int read(MdPixels *out) {
        int fresh = refresh();
        if (fresh < 0 || !latest.pixels)
            return fresh < 0 ? fresh : 0;
        const auto now = GetTickCount64();
        const bool parked = md_display_source(owner) != 0;
        const bool inspect = parked && now >= inspectAt;
        if (!inspect && layers.empty() && !showing) {
            *out = latest;
            return fresh;
        }
        bool dirty = fresh == 1;
        RECT area{};
        if (parked) {
            area = visibleFrame(window);
            if (inspect)
                dirty |= update(area, now);
            for (auto &layer : layers) {
                auto &item = *layer.reader;
                if (!eligible(item.window)) {
                    item.latest = {};
                    inspectAt = 0;
                    dirty = true;
                    continue;
                }
                int result = item.refresh();
                if (result < 0)
                    item.latest = {};
                dirty |= result != 0;
            }
        } else {
            layers.clear();
        }
        if (layers.empty()) {
            *out = latest;
            if (showing) {
                showing = false;
                std::vector<uint8_t>().swap(composed);
                return 1;
            }
            return fresh;
        }
        if (!dirty || int64_t(latest.w) * latest.h > 50000000) {
            *out = latest;
            return fresh;
        }
        composite(latest, area, out);
        showing = true;
        return 1;
    }
};
