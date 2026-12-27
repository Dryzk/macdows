// Foreground mouse only. Keep the dashboard's winit registration intact
// outside the controller/viewer, and never register keyboards or use a sink.
#pragma once

struct WheelInput {
    struct Burst {
        DWORD stamp{};
        int unmatched{};
        bool raw{};

        int consume(bool physical, int delta, DWORD now) {
            // One raw detent can match many smaller legacy reports. Match
            // travel, not packet counts, and never hold a packet for a timer.
            if ((unmatched < 0) != (delta < 0) || now - stamp > 120)
                unmatched = 0;
            stamp = now;
            if (unmatched && physical != raw) {
                int paired = std::min(abs(unmatched), abs(delta)) * (delta < 0 ? -1 : 1);
                unmatched -= paired;
                delta -= paired;
                if (!delta)
                    return 0;
            }
            raw = physical;
            unmatched = std::clamp(unmatched + delta, -3840, 3840);
            return delta;
        }
    } axes[2];

    HWND attempted{}, target{};
    RAWINPUTDEVICE previous{};
    // Evidence of movement from a real mouse while this viewer is in the
    // foreground. No raw position, displacement or device ID is retained.
    bool moved{};
    DWORD lastMotion{};

    int localMotion(HWND window, DWORD age) const {
        if (!window || target != window || GetForegroundWindow() != window)
            return -1;
        // GetMessageTime and GetTickCount share the system tick clock.
        // Restrict evidence to the current remote sample and a short tail.
        return moved && DWORD(GetTickCount() - lastMotion) <= std::min<DWORD>(age, 140);
    }

    static bool registration(RAWINPUTDEVICE &mouse) {
        RAWINPUTDEVICE devices[64]{};
        UINT count = 64;
        auto n = GetRegisteredRawInputDevices(devices, &count, sizeof(RAWINPUTDEVICE));
        if (n == UINT(-1) || n > 64)
            return false;
        mouse = {1, 2, RIDEV_REMOVE, nullptr};
        for (UINT i = 0; i < n; i++) {
            if (devices[i].usUsagePage == 1 && devices[i].usUsage == 2) {
                mouse = devices[i];
                break;
            }
        }
        return true;
    }

    void focus(HWND next) {
        if (next == attempted)
            return;
        if (target) {
            RAWINPUTDEVICE current{};
            // A transient query failure must not discard the registration
            // we still need to restore when the next poll succeeds.
            if (!registration(current))
                return;
            if (current.hwndTarget == target && current.dwFlags == 0) {
                if (!RegisterRawInputDevices(&previous, 1, sizeof(previous)))
                    return;
            }
        }
        attempted = next;
        target = nullptr;
        moved = false;
        axes[0] = {};
        axes[1] = {};
        if (!next || !registration(previous))
            return;
        // Leave unusual capture, background or no-legacy registrations alone.
        if (previous.dwFlags != RIDEV_REMOVE && (previous.dwFlags & ~DWORD(RIDEV_DEVNOTIFY)))
            return;
        RAWINPUTDEVICE mouse{1, 2, 0, next};
        if (RegisterRawInputDevices(&mouse, 1, sizeof(mouse)))
            target = next;
    }

    void deliver(HWND window, int endpoint, bool raw, bool horizontal, int delta, POINT p) {
        if (!delta || !window)
            return;
        if (raw && window != target)
            return;
        if (window == target)
            delta = axes[horizontal].consume(raw, delta, DWORD(GetMessageTime()));
        if (!delta)
            return;
        md_emit(endpoint, MD_SCROLL, horizontal ? 0 : delta, horizontal ? delta : 0, p.x, p.y, nullptr);
    }

    void input(HWND window, int endpoint, HRAWINPUT handle) {
        if (!target || target != window || GetForegroundWindow() != target)
            return;
        RAWINPUT packet{};
        UINT size = sizeof(packet);
        UINT received = GetRawInputData(handle, RID_INPUT, &packet, &size, sizeof(RAWINPUTHEADER));
        if (received == UINT(-1) || received < sizeof(RAWINPUTHEADER) + sizeof(RAWMOUSE) ||
            packet.header.dwType != RIM_TYPEMOUSE || !packet.header.hDevice)
            return;
        auto &mouse = packet.data.mouse;
        if (endpoint >= MD_VIEW && !(mouse.usFlags & MOUSE_MOVE_ABSOLUTE) &&
            (mouse.lLastX || mouse.lLastY)) {
            moved = true;
            lastMotion = DWORD(GetMessageTime());
        }
        auto flags = mouse.usButtonFlags;
        if (!(flags & (RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL)))
            return;
        POINT p{};
        if (!GetCursorPos(&p) || WindowFromPoint(p) != target)
            return;
        deliver(window, endpoint, true, (flags & RI_MOUSE_HWHEEL) != 0, SHORT(mouse.usButtonData), p);
    }
};
