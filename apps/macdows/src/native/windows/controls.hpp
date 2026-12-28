// XAML controls in Windows apps need not respond to legacy WM_LBUTTON* messages.
// Use the provider of the transferred window. Never search the desktop by
// screen coordinate, inspect control names or synthesize a desktop click.
#pragma once
#include <UIAutomation.h>
#include <wrl/client.h>
#include <atomic>
#include <mutex>
#include <memory>
#include <deque>
#include <thread>
#include <condition_variable>
#include <cmath>

namespace controls {
using Microsoft::WRL::ComPtr;
using Element = ComPtr<IUIAutomationElement>;

struct Host {
    MdSource source{};
    DWORD content{};
    HWND island{};
};

inline bool modern(HWND h) {
    wchar_t cls[128]{};
    GetClassNameW(h, cls, 128);
    return !_wcsicmp(cls, L"ApplicationFrameWindow") || !_wcsicmp(cls, L"Windows.UI.Core.CoreWindow") ||
           !_wcsicmp(cls, L"WinUIDesktopWin32WindowClass") ||
           !_wcsicmp(cls, L"Microsoft.UI.Content.DesktopChildSiteBridge") ||
           !_wcsicmp(cls, L"Windows.UI.Input.InputSite.WindowClass") ||
           !_wcsicmp(cls, L"Windows.UI.Composition.DesktopWindowContentBridge");
}

inline BOOL CALLBACK checkChild(HWND h, LPARAM data) {
    auto &host = *reinterpret_cast<Host *>(data);
    DWORD pid{};
    if (GetWindowThreadProcessId(h, &pid) && modern(h)) {
        if (pid == host.source.pid || !host.content)
            host.content = pid;
        if (pid != host.source.pid) {
            // A hosted CoreWindow is allowed only while still a descendant
            // of this exact frame. Never use a same-process sibling.
            host.content = pid;
            host.island = h;
            return FALSE;
        }
    }
    return TRUE;
}

inline Host identify(MdSource s, HWND root) {
    Host host{s, 0, nullptr};
    wchar_t cls[128]{};
    GetClassNameW(root, cls, 128);
    if (!_wcsnicmp(cls, L"Chrome_WidgetWin_", 17) || !_wcsicmp(cls, L"MozillaWindowClass"))
        return host;
    if (modern(root) || !_wcsicmp(cls, L"CabinetWClass") || !_wcsicmp(cls, L"ExploreWClass"))
        host.content = s.pid;
    EnumChildWindows(root, checkChild, reinterpret_cast<LPARAM>(&host));
#ifdef MD_DESKTOP_TEST
    if (s.pid == GetCurrentProcessId() && GetPropW(root, L"Macdows.Test.Controls") &&
        !MonitorFromWindow(root, MONITOR_DEFAULTTONULL))
        host.content = s.pid;
#endif
    return host;
}

struct Request {
    POINT start, at;
    int vertical, horizontal;
    ULONGLONG stamp;
};

struct Queue {
    Host host;
    std::atomic<bool> cancelled{false};
    std::mutex lock;
    std::condition_variable ready;
    std::deque<Request> items;
#ifdef MD_DESKTOP_TEST
    std::atomic<int> fallbackCount{0};
#endif
    bool current(const Request &r) const {
        HWND root = checked(host.source);
        if (!root || cancelled || GetTickCount64() - r.stamp > 800 || !IsWindowVisible(root) ||
            IsIconic(root))
            return false;
        DWORD owner{};
        if (host.island && (!IsChild(root, host.island) ||
                            !GetWindowThreadProcessId(host.island, &owner) || owner != host.content))
            return false;
        RECT box = bounds(root);
        return !MonitorFromRect(&box, MONITOR_DEFAULTTONULL) && PtInRect(&box, r.start) &&
               PtInRect(&box, r.at);
    }
};

struct Hit {
    Element node;
    int role;
    RECT box;
    bool enabled;

    int64_t area() const { return int64_t(box.right - box.left) * (box.bottom - box.top); }
};

template <class T> inline ComPtr<T> pattern(IUIAutomationElement *e, PATTERNID id) {
    ComPtr<T> obj;
    e->GetCurrentPatternAs(id, IID_PPV_ARGS(obj.GetAddressOf()));
    return obj;
}

struct Controls {
    Element selection;
    POINT selectionPoint{};
    ULONGLONG selectedAt{};
    ComPtr<IUIAutomation> client;
    ComPtr<IUIAutomationCacheRequest> cache;
    ComPtr<IUIAutomationCondition> all;

    bool init() {
        // The first two workers can start together. Serialize only COM
        // provider creation; a slow app must not stall another app's actions.
        static std::mutex startup;
        std::lock_guard lock(startup);
        ComPtr<IUIAutomation2> api;
        if (FAILED(CoCreateInstance(__uuidof(CUIAutomation8), nullptr, CLSCTX_INPROC_SERVER,
                                    IID_PPV_ARGS(api.GetAddressOf()))))
            return false;
        api->put_ConnectionTimeout(220);
        api->put_TransactionTimeout(260);
        client = api;
        if (FAILED(client->CreateCacheRequest(cache.GetAddressOf())) ||
            FAILED(client->CreateTrueCondition(all.GetAddressOf())))
            return false;
        for (PROPERTYID id :
             {UIA_BoundingRectanglePropertyId, UIA_ProcessIdPropertyId, UIA_ControlTypePropertyId,
              UIA_NativeWindowHandlePropertyId, UIA_IsEnabledPropertyId}) {
            if (FAILED(cache->AddProperty(id)))
                return false;
        }
        return true;
    }

    std::vector<Hit> under(const Queue &q, const Request &r) {
        std::vector<Hit> hits;
        HWND root = checked(q.host.source);
        Element window;
        ComPtr<IUIAutomationElementArray> nodes;
        if (!root || FAILED(client->ElementFromHandle(root, window.GetAddressOf())) || !window ||
            FAILED(window->FindAllBuildCache(TreeScope_Descendants, all.Get(), cache.Get(),
                                             nodes.GetAddressOf())) ||
            !nodes)
            return hits;
        int count{};
        if (FAILED(nodes->get_Length(&count)) || count > 8192)
            return hits;
        for (int i = 0; i < count && !q.cancelled; i++) {
            Hit hit{};
            if (FAILED(nodes->GetElement(i, hit.node.GetAddressOf())) || !hit.node)
                continue;
            auto e = hit.node.Get();
            int pid{};
            UIA_HWND native{};
            BOOL enabled{};
            if (FAILED(e->get_CachedBoundingRectangle(&hit.box)) || !PtInRect(&hit.box, r.start) ||
                !PtInRect(&hit.box, r.at) || FAILED(e->get_CachedProcessId(&pid)) ||
                (DWORD(pid) != q.host.content && DWORD(pid) != q.host.source.pid) ||
                FAILED(e->get_CachedNativeWindowHandle(&native)) ||
                (native && reinterpret_cast<HWND>(native) != root &&
                 !IsChild(root, reinterpret_cast<HWND>(native))) ||
                FAILED(e->get_CachedControlType(&hit.role)) || FAILED(e->get_CachedIsEnabled(&enabled)))
                continue;
            hit.enabled = enabled != FALSE;
            hits.push_back(std::move(hit));
        }
        std::stable_sort(hits.begin(), hits.end(),
                         [](auto &a, auto &b) { return a.area() < b.area(); });
        return hits;
    }

    static ScrollAmount amount(int n) {
        return n > 0   ? ScrollAmount_SmallIncrement
               : n < 0 ? ScrollAmount_SmallDecrement
                       : ScrollAmount_NoAmount;
    }

    // Return false only when there was no compatible pattern. Once a provider
    // accepted an action it must not be repeated via a second input path.
    bool act(Queue &q, const Request &r) {
        if (!q.current(r))
            return true;
        auto hits = under(q, r);
        const bool dragged = abs(r.start.x - r.at.x) > 6 || abs(r.start.y - r.at.y) > 6;
        for (auto &hit : hits) {
            if (!q.current(r))
                return true;
            auto e = hit.node.Get();
            if (!hit.enabled)
                return true;
            auto current = [&]() {
                RECT box{};
                return SUCCEEDED(e->get_CurrentBoundingRectangle(&box)) && PtInRect(&box, r.start) &&
                       PtInRect(&box, r.at) && q.current(r);
            };
            if (r.vertical || r.horizontal) {
                if (auto p = pattern<IUIAutomationScrollPattern>(e, UIA_ScrollPatternId)) {
                    BOOL x{}, y{};
                    p->get_CurrentHorizontallyScrollable(&x);
                    p->get_CurrentVerticallyScrollable(&y);
                    int dx = x ? r.horizontal : 0, dy = y ? -r.vertical : 0;
                    if (!dx && !dy)
                        continue;
                    int steps = std::clamp((std::max(abs(dx), abs(dy)) + 60) / 120, 1, 5);
                    while (steps-- > 0 && current() && SUCCEEDED(p->Scroll(amount(dx), amount(dy)))) {
                    }
                    return true;
                }
                continue;
            }
            if (hit.role == UIA_SliderControlTypeId) {
                auto p = pattern<IUIAutomationRangeValuePattern>(e, UIA_RangeValuePatternId);
                double lo{}, hi{};
                BOOL ro{};
                if (p && SUCCEEDED(p->get_CurrentIsReadOnly(&ro)) && !ro &&
                    SUCCEEDED(p->get_CurrentMinimum(&lo)) && SUCCEEDED(p->get_CurrentMaximum(&hi)) &&
                    lo < hi) {
                    const auto &b = hit.box;
                    double t = (b.right - b.left > b.bottom - b.top)
                                   ? double(r.at.x - b.left) / (b.right - b.left)
                                   : double(b.bottom - r.at.y) / (b.bottom - b.top);
                    if (current())
                        p->SetValue(lo + (hi - lo) * std::clamp(t, 0., 1.));
                    return true;
                }
            }
            if (dragged)
                continue;
            if (hit.role == UIA_EditControlTypeId) {
                if (current())
                    e->SetFocus();
                return true;
            }
            // In compatibility mode a single file click selects the item.
            // An invocation belongs only to a double-click on the same
            // live element. Never open a different item after a list refresh.
            if (hit.role == UIA_ListItemControlTypeId || hit.role == UIA_DataItemControlTypeId ||
                hit.role == UIA_TreeItemControlTypeId) {
                if (auto select =
                        pattern<IUIAutomationSelectionItemPattern>(e, UIA_SelectionItemPatternId)) {
                    BOOL same = FALSE, selected = FALSE;
                    if (selection && r.stamp - selectedAt < GetDoubleClickTime() &&
                        abs(selectionPoint.x - r.at.x) < GetSystemMetrics(SM_CXDOUBLECLK) &&
                        abs(selectionPoint.y - r.at.y) < GetSystemMetrics(SM_CYDOUBLECLK) &&
                        SUCCEEDED(client->CompareElements(selection.Get(), e, &same)) && same &&
                        SUCCEEDED(select->get_CurrentIsSelected(&selected)) && selected) {
                        selection.Reset();
                        if (auto invoke = pattern<IUIAutomationInvokePattern>(e, UIA_InvokePatternId)) {
                            if (current())
                                invoke->Invoke();
                            return true;
                        }
                    }
                    if (current() && SUCCEEDED(select->Select())) {
                        selection = hit.node;
                        selectionPoint = r.at;
                        selectedAt = r.stamp;
                    }
                    return true;
                }
            }
            if (auto p = pattern<IUIAutomationTogglePattern>(e, UIA_TogglePatternId)) {
                if (current())
                    p->Toggle();
                return true;
            }
            if (auto p = pattern<IUIAutomationSelectionItemPattern>(e, UIA_SelectionItemPatternId)) {
                if (current())
                    p->Select();
                return true;
            }
            if (auto p = pattern<IUIAutomationInvokePattern>(e, UIA_InvokePatternId)) {
                if (current())
                    p->Invoke();
                return true;
            }
            if (auto p = pattern<IUIAutomationExpandCollapsePattern>(e, UIA_ExpandCollapsePatternId)) {
                ExpandCollapseState state{};
                if (SUCCEEDED(p->get_CurrentExpandCollapseState(&state)) &&
                    state != ExpandCollapseState_LeafNode) {
                    if (current()) {
                        if (state == ExpandCollapseState_Collapsed)
                            p->Expand();
                        else
                            p->Collapse();
                    }
                    return true;
                }
            }
        }
        return false;
    }
};

// Some hosted controls still use Win32 messages. Restrict that fallback
// to the selected frame and its verified island. No foreground activation.
inline void fallback(const Queue &q, const Request &r) {
    if (!q.current(r))
        return;
    HWND root = q.host.island ? q.host.island : checked(q.host.source);
    if (!root)
        return;
    HWND target = child(root, r.start);
    if (!owned(root, target) || !IsWindowEnabled(target))
        return;
    if (r.vertical || r.horizontal) {
        auto at = MAKELPARAM(r.at.x, r.at.y);
        if (r.vertical)
            PostMessageW(target, WM_MOUSEWHEEL, MAKEWPARAM(0, (short)r.vertical), at);
        if (r.horizontal)
            PostMessageW(target, WM_MOUSEHWHEEL, MAKEWPARAM(0, (short)r.horizontal), at);
    } else {
        POINT start = r.start, at = r.at;
        if (!ScreenToClient(target, &start) || !ScreenToClient(target, &at))
            return;
        PostMessageW(target, WM_MOUSEMOVE, 0, MAKELPARAM(start.x, start.y));
        PostMessageW(target, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(start.x, start.y));
        if (start.x != at.x || start.y != at.y)
            PostMessageW(target, WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(at.x, at.y));
        PostMessageW(target, WM_LBUTTONUP, 0, MAKELPARAM(at.x, at.y));
    }
}

inline void run(std::shared_ptr<Queue> q) {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    bool com = SUCCEEDED(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
    {
        Controls controls;
        bool ready = com && controls.init();
        for (;;) {
            Request r{};
            {
                std::unique_lock guard(q->lock);
                q->ready.wait(guard, [&] { return q->cancelled || !q->items.empty(); });
                if (q->cancelled)
                    break;
                r = q->items.front();
                q->items.pop_front();
            }
            if (!ready || !controls.act(*q, r)) {
#ifdef MD_DESKTOP_TEST
                q->fallbackCount++;
#endif
                fallback(*q, r);
            }
        }
    }
    if (com)
        CoUninitialize();
}

struct Controller {
    Host host{};
    POINT down{};
    bool pressed = false;
    std::shared_ptr<Queue> pending;

    void clear() {
        if (pending) {
            {
                std::lock_guard guard(pending->lock);
                pending->cancelled = true;
                pending->items.clear();
            }
            pending->ready.notify_one();
            pending.reset();
        }
        host = {};
        pressed = false;
    }

    Controller() = default;
    Controller(const Controller &) = delete;
    Controller &operator=(const Controller &) = delete;

    ~Controller() { clear(); }

    void bind(MdSource source, HWND root) {
        if (host.source.window == source.window && host.source.pid == source.pid &&
            (!host.island || keyboardRoot(root) == host.island))
            return;
        clear();
        host = identify(source, root);
    }

    HWND keyboardRoot(HWND root) const {
        DWORD pid{};
        if (host.island && root == checked(host.source) && IsChild(root, host.island) &&
            GetWindowThreadProcessId(host.island, &pid) && pid == host.content)
            return host.island;
        return root;
    }

    int route(MdSource source, HWND root, POINT p, int kind, int a, int b) {
        if (kind != MD_SCROLL && kind != MD_BUTTON && kind != MD_MOVE)
            return -1;
        bind(source, root);
        if (!host.content)
            return -1;
        if (kind == MD_MOVE)
            return pressed ? 1 : -1;
        if (kind == MD_BUTTON && a != 0)
            return -1;
        if (kind == MD_BUTTON && b) {
            down = p;
            pressed = true;
            return 1;
        }
        if (kind == MD_BUTTON && !pressed)
            return 1;
        if (kind == MD_BUTTON)
            pressed = false;
        if (!pending) {
            auto q = std::make_shared<Queue>();
            q->host = host;
            try {
                std::thread(run, q).detach();
            } catch (...) {
                return 0;
            }
            pending = std::move(q);
        }
        Request r{kind == MD_SCROLL ? p : down, p, kind == MD_SCROLL ? a : 0, kind == MD_SCROLL ? b : 0,
                  GetTickCount64()};
        {
            std::lock_guard guard(pending->lock);
            auto &items = pending->items;
            if (kind == MD_SCROLL && !items.empty()) {
                auto &last = items.back();
                if ((last.vertical || last.horizontal) && abs(last.at.x - p.x) < 5 &&
                    abs(last.at.y - p.y) < 5 && last.vertical * a >= 0 && last.horizontal * b >= 0 &&
                    r.stamp - last.stamp < 55) {
                    r.vertical = std::clamp(last.vertical + a, -720, 720);
                    r.horizontal = std::clamp(last.horizontal + b, -720, 720);
                    items.pop_back();
                }
            }
            if (items.size() >= 32)
                return 0;
            items.push_back(r);
        }
        pending->ready.notify_one();
        return 1;
    }
};

} // namespace controls
