// Manual regression fixture. No sockets, desktop capture or keyboard hooks.
// All counters are local to the controls of this one blank window.
// cl /nologo /std:c++20 /utf-8 /O2 /MT /EHsc /DUNICODE /D_UNICODE /DNOMINMAX interactive.cpp user32.lib gdi32.lib /link /subsystem:windows
#include <windows.h>
#include <windowsx.h>
#include <cwchar>
#include <cstdio>
#include <cstring>
#include <algorithm>
#include <initializer_list>

namespace {
struct Totals {
    unsigned down = 0, up = 0, moves = 0, right = 0, wheels = 0, clicks = 0, doubles = 0;
    unsigned long long travel = 0;
    bool typing = false, hover = false;
} counts;

HWND edit{}, button{};
HFONT titleFont{}, textFont{};
int scale = 96;
// Optional test output goes only to an explicitly redirected stdout.
// Never inspect text or report pointer positions, input events or key codes.
static HANDLE report{};

// Scope the IME check to this fixture's own EDIT. Retain only the path used
// since the last click. Never inspect character data, scan codes or text.
struct InputReport {
    WNDPROC original{};
    unsigned trial{};
    bool localKey{}, localIme{}, replacement{};
} input;

LRESULT CALLBACK checkInput(HWND h, UINT msg, WPARAM w, LPARAM l) {
    if (msg == WM_LBUTTONDOWN || msg == WM_LBUTTONDBLCLK) {
        ++input.trial;
        input.localKey = input.localIme = input.replacement = false;
    } else if (msg == WM_IME_STARTCOMPOSITION || msg == WM_IME_COMPOSITION) {
        input.localIme = true;
    } else if (msg == WM_KEYDOWN && GetForegroundWindow() == GetParent(h)) {
        input.localKey = true;
    } else if (msg == EM_REPLACESEL && (InSendMessageEx(nullptr) & ISMEX_SEND)) {
        input.replacement = true;
    }
    return CallWindowProcW(input.original, h, msg, w, l);
}

void reportInput(HWND h) {
    if (!report)
        return;
    HWND pad = FindWindowW(L"MacdowsDesktopSurface", L"Macdows · Esc");
    HWND front = GetForegroundWindow();
    MONITORINFO monitor{sizeof(monitor)};
    if (!GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &monitor))
        return;
    bool secondary = !(monitor.dwFlags & MONITORINFOF_PRIMARY);
    if (!secondary)
        input.localKey = input.localIme = input.replacement = false;
    char line[192]{};
    static char previous[sizeof(line)]{};
    int n = sprintf_s(line,
                      "trial=%u secondary=%d editor=%d controller=%d localKey=%d localIme=%d "
                      "replacement=%d\n",
                      input.trial, secondary, front == h, pad && front == pad, input.localKey,
                      input.localIme, input.replacement);
    if (n <= 0 || !strcmp(previous, line))
        return;
    DWORD written = 0;
    if (!WriteFile(report, line, DWORD(n), &written, nullptr) || written != DWORD(n))
        report = nullptr;
    else
        strcpy_s(previous, line);
}

void reportChanges(HWND h) {
    if (!report)
        return;
    MONITORINFO monitor{sizeof(monitor)};
    RECT client{};
    if (!GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &monitor) ||
        !GetClientRect(h, &client))
        return;
    static char previous[320]{};
    char line[320]{};
    int n = sprintf_s(line,
                      "secondary=%d active=%d mini=%d hover=%d content=%ldx%ld dpi=%d down=%u up=%u "
                      "right=%u drag=%u scroll=%u button=%u textChanged=%d travel=%.2f\n",
                      (monitor.dwFlags & MONITORINFOF_PRIMARY) == 0, GetForegroundWindow() == h,
                      IsIconic(h) != 0, counts.hover, client.right, client.bottom, scale, counts.down,
                      counts.up, counts.right, counts.moves, counts.wheels, counts.clicks,
                      counts.typing, double(counts.travel) / 3.);
    if (n <= 0 || strcmp(previous, line) == 0)
        return;
    DWORD written = 0;
    if (!WriteFile(report, line, (DWORD)n, &written, nullptr) || written != (DWORD)n)
        report = nullptr;
    else
        strcpy_s(previous, line);
}

int px(int n) {
    return MulDiv(n, scale, 96);
}

RECT box(int x, int y, int w, int h) {
    return {px(x), px(y), px(x + w), px(y + h)};
}

RECT canvas(HWND root) {
    RECT r{};
    GetClientRect(root, &r);
    return {px(20), px(65), r.right - px(20), r.bottom - px(94)};
}

void draw(HDC dc, RECT r, LPCWSTR str, HFONT font, COLORREF color) {
    auto before = SelectObject(dc, font);
    SetTextColor(dc, color);
    SetBkMode(dc, TRANSPARENT);
    DrawTextW(dc, str, -1, &r, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
    SelectObject(dc, before);
}

void label(HWND h) {
    wchar_t message[64]{};
    swprintf_s(message, L"已点击 %u 次", counts.clicks);
    SetWindowTextW(h, message);
}

void resize(HWND h) {
    if (!button || !edit)
        return;
    RECT r{};
    GetClientRect(h, &r);
    int top = r.bottom - px(77);
    MoveWindow(button, px(20), top, px(160), px(37), TRUE);
    MoveWindow(edit, px(194), top + px(1), std::max(70, (int)r.right - px(214)), px(35), TRUE);
    InvalidateRect(h, nullptr, TRUE);
}

HFONT font(int pt, int weight) {
    return CreateFontW(-MulDiv(pt, scale, 72), 0, 0, 0, weight, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                       OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, DEFAULT_PITCH,
                       L"Microsoft YaHei UI");
}

void fonts(HWND h) {
    auto old1 = textFont, old2 = titleFont;
    titleFont = font(15, FW_SEMIBOLD);
    textFont = font(11, FW_NORMAL);
    for (HWND control : {edit, button})
        SendMessageW(control, WM_SETFONT, (WPARAM)textFont, TRUE);
    if (old1)
        DeleteObject(old1);
    if (old2)
        DeleteObject(old2);
    resize(h);
}

void paint(HWND h) {
    PAINTSTRUCT ps{};
    auto dc = BeginPaint(h, &ps);
    RECT client{};
    GetClientRect(h, &client);
    FillRect(dc, &client, (HBRUSH)GetStockObject(WHITE_BRUSH));
    auto frame = canvas(h);
    auto blue = CreateSolidBrush(counts.hover ? RGB(5, 123, 102) : RGB(39, 79, 206));
    FillRect(dc, &frame, blue);
    DeleteObject(blue);
    draw(dc, box(20, 10, 490, 48), L"B · Windows 窗口", titleFont, RGB(19, 37, 71));
    draw(dc, box(39, 78, 438, 35),
         counts.hover ? L"已收到悬浮　试试点击、双击、拖动或滚动" : L"将鼠标移入蓝色区域，悬浮时会变绿",
         textFont, RGB(255, 255, 255));
    wchar_t s[128]{};
    swprintf_s(s, L"按下 %u　松开 %u　双击 %u　右键 %u", counts.down, counts.up, counts.doubles,
               counts.right);
    draw(dc, box(39, 119, 438, 32), s, textFont, RGB(255, 255, 255));
    swprintf_s(s, L"拖动 %u　滚轮 %u　客户区 %ld × %ld px", counts.moves, counts.wheels, client.right,
               client.bottom);
    draw(dc, box(39, 154, 438, 32), s, textFont, RGB(255, 255, 255));
    MONITORINFO mon{sizeof(mon)};
    GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mon);
    swprintf_s(s, L"%s　%u%%　%s　%s", mon.dwFlags & MONITORINFOF_PRIMARY ? L"主屏" : L"扩展屏",
               (unsigned)MulDiv(100, scale, 96), GetForegroundWindow() == h ? L"已激活" : L"后台",
               GetFocus() == edit ? L"输入框已聚焦"
               : counts.typing    ? L"已收到文字"
                                  : L"文字只用于本次测试");
    draw(dc, {px(21), client.bottom - px(39), client.right - px(10), client.bottom}, s, textFont,
         RGB(62, 84, 119));
    EndPaint(h, &ps);
}

LRESULT CALLBACK handler(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
        case WM_CREATE: {
            scale = GetDpiForWindow(h);
            button = CreateWindowExW(0, L"BUTTON", L"点我计数",
                                     WS_VISIBLE | WS_CHILD | WS_TABSTOP | BS_PUSHBUTTON, 0, 0, 1, 1, h,
                                     (HMENU)100, nullptr, nullptr);
            edit = CreateWindowExW(WS_EX_CLIENTEDGE, L"EDIT", L"",
                                   WS_VISIBLE | WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL, 0, 0, 1, 1, h,
                                   (HMENU)101, nullptr, nullptr);
            SendMessageW(edit, EM_LIMITTEXT, 96, 0);
            SendMessageW(edit, 0x1501, FALSE, (LPARAM)L"只输入测试文字");
            fonts(h);
            return 0;
        }
        case WM_GETMINMAXINFO: {
            auto info = (MINMAXINFO *)l;
            info->ptMinTrackSize = {px(505), px(360)};
            return 0;
        }
        case WM_SIZE:
            resize(h);
            return 0;
        case WM_ACTIVATE:
        case WM_MOVE:
            InvalidateRect(h, nullptr, FALSE);
            break;
        case WM_DPICHANGED: {
            scale = LOWORD(w);
            auto r = (RECT *)l;
            SetWindowPos(h, nullptr, r->left, r->top, r->right - r->left, r->bottom - r->top,
                         SWP_NOZORDER | SWP_NOACTIVATE);
            fonts(h);
            return 0;
        }
        case WM_COMMAND:
            if (LOWORD(w) == 100 && HIWORD(w) == BN_CLICKED) {
                counts.clicks++;
                label(button);
            }
            if (LOWORD(w) == 101 && HIWORD(w) == EN_CHANGE)
                counts.typing = true;
            InvalidateRect(h, nullptr, FALSE);
            return 0;
        case WM_PAINT:
            paint(h);
            return 0;
        case WM_TIMER:
            if (w == 1) {
                reportChanges(h);
                return 0;
            }
            if (w == 2) {
                reportInput(h);
                return 0;
            }
            break;
        case WM_MOUSELEAVE: {
            if (counts.hover) {
                counts.hover = false;
                auto r = canvas(h);
                InvalidateRect(h, &r, FALSE);
            }
            return 0;
        }
        case WM_ERASEBKGND:
            return TRUE;
        case WM_DESTROY:
            if (textFont)
                DeleteObject(textFont);
            if (titleFont)
                DeleteObject(titleFont);
            PostQuitMessage(0);
            return 0;
        case WM_LBUTTONDOWN:
        case WM_LBUTTONDBLCLK:
        case WM_RBUTTONDOWN:
        case WM_MOUSEWHEEL:
        case WM_MOUSEHWHEEL:
        case WM_MOUSEMOVE:
        case WM_LBUTTONUP: {
            POINT p{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
            auto hit = canvas(h);
            if (m == WM_MOUSEMOVE) {
                bool inside = PtInRect(&hit, p) != 0;
                if (inside != counts.hover) {
                    counts.hover = inside;
                    if (inside) {
                        TRACKMOUSEEVENT track{sizeof(track), TME_LEAVE, h, 0};
                        TrackMouseEvent(&track);
                    }
                    InvalidateRect(h, &hit, FALSE);
                }
            }
            bool wheel = m == WM_MOUSEWHEEL || m == WM_MOUSEHWHEEL;
            if (wheel)
                ScreenToClient(h, &p);
            if (!PtInRect(&hit, p) && GetCapture() != h)
                return DefWindowProcW(h, m, w, l);
            if (wheel) {
                int amount = GET_WHEEL_DELTA_WPARAM(w);
                if (amount)
                    counts.wheels++;
                // Use the same directionless point unit as interactive.m.
                counts.travel += abs(amount);
            } else if (m == WM_RBUTTONDOWN)
                counts.right++;
            else if (m == WM_LBUTTONDOWN || m == WM_LBUTTONDBLCLK) {
                if (m == WM_LBUTTONDBLCLK)
                    counts.doubles++;
                counts.down++;
                SetCapture(h);
            } else if (m == WM_LBUTTONUP) {
                counts.up++;
                if (GetCapture() == h)
                    ReleaseCapture();
            } else if (GetCapture() == h)
                counts.moves++;
            else
                return 0;
            InvalidateRect(h, &hit, FALSE);
            return 0;
        }
    }
    return DefWindowProcW(h, m, w, l);
}
} // namespace

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE, PWSTR args, int) {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    scale = GetDpiForSystem();
    WNDCLASSW c{};
    c.hInstance = instance;
    c.lpfnWndProc = handler;
    c.style = CS_DBLCLKS;
    c.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    c.lpszClassName = L"MacdowsBlankWindow";
    if (!RegisterClassW(&c))
        return 1;
    RECT work{};
    int x = CW_USEDEFAULT, y = CW_USEDEFAULT;
    if (SystemParametersInfoW(SPI_GETWORKAREA, 0, &work, 0) && work.right - work.left > px(1200) &&
        work.bottom - work.top > px(440)) {
        x = work.right - px(625);
        y = work.top + (work.bottom - work.top - px(390)) / 2;
    }
    HWND h = CreateWindowExW(0, c.lpszClassName, L"B · Windows 窗口测试",
                             WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, x, y, px(590), px(390), nullptr,
                             nullptr, instance, nullptr);
    if (!h)
        return 2;
    ShowWindow(h, SW_SHOWNORMAL);
    bool checkIme = args && wcscmp(args, L"--ime-report") == 0;
    if (checkIme || (args && wcscmp(args, L"--report") == 0)) {
        HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
        if (out && out != INVALID_HANDLE_VALUE && GetFileType(out) == FILE_TYPE_DISK) {
            report = out;
            if (checkIme) {
                input.original = reinterpret_cast<WNDPROC>(
                    SetWindowLongPtrW(edit, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(checkInput)));
                if (!input.original)
                    return 3;
                SetTimer(h, 2, 50, nullptr);
            } else {
                reportChanges(h);
                SetTimer(h, 1, 350, nullptr);
            }
        }
    }
    MSG msg{};
    while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
        if (!IsDialogMessageW(h, &msg)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    return 0;
}
