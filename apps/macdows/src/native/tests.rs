//! Uses a real, disposable editor owned by this executable.

use super::*;
use std::time::{Duration, Instant};
#[path = "../../examples/desktop/editor.rs"]
mod editor;
#[cfg(feature = "desktop-test")]
#[path = "stack_windows.rs"]
mod stack_windows;
use editor::{Fixture, pump};

#[test]
#[ignore = "creates a temporary test editor on the interactive desktop"]
fn parked_editor() {
    let app = Fixture::new();
    let src = app.src;
    let screen = screen();
    let rect = src.geometry().unwrap();
    eprintln!("Display {screen:?}, editor {rect:?}");
    let mut cam = Camera::new(src).expect("no WGC camera");
    let first = app
        .snapshot(&mut cam, Duration::from_secs(2))
        .expect("no initial capture");
    eprintln!("initial {} bytes", first.len());
    assert!(src.place(rect, Placement::Park));
    pump();
    let away = src.geometry().unwrap();
    eprintln!("parked {away:?}");
    assert!(away.x >= screen.w);
    let p = Point::new(51, 106);
    let mut recent = first;
    for _ in 0..4 {
        if let Some(frame) = app.snapshot(&mut cam, Duration::from_millis(50)) {
            recent = frame;
        }
    }
    assert!(src.target(p, BUTTON, 0, 1, 1, ""));
    assert!(src.target(p, BUTTON, 0, 0, 0, ""));
    pump();
    assert!(src.target(p, TEXT, 0, 0, 0, "Test 012345 · 窗口可编辑"));
    pump();
    eprintln!("typed {:?}", app.text());
    assert_eq!(app.text(), "Test 012345 · 窗口可编辑");
    let start = Instant::now();
    let changes = loop {
        let after = app
            .snapshot(&mut cam, Duration::from_millis(250))
            .expect("no updates while parked");
        let changes = recent
            .iter()
            .zip(after.iter())
            .filter(|(a, b)| a != b)
            .count();
        if changes > 100 {
            break changes;
        }
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "frozen while parked"
        );
    };
    eprintln!("changed bytes = {changes} after {:?}", start.elapsed());
    assert!(src.geometry().unwrap().x >= screen.w);
    let moved = rect.at(97, 107);
    assert!(src.place(moved, Placement::Follow));
    pump();
    let restored = src.geometry().unwrap();
    assert!(
        restored.origin().distance(moved.origin()) < 4,
        "restored to {restored:?}"
    );
}

// The fixture is created outside the entire desktop as a no-activate tool
// window. It never appears in Alt-Tab or uses physical keyboard/mouse input.
#[test]
fn offscreen_controls_accept_click_drag_scroll_and_ime_commit() {
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            HiDpi::*,
            Input::KeyboardAndMouse::{GetFocus, SetFocus},
            WindowsAndMessaging::*,
        },
    };
    unsafe extern "system" fn control(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            let flags = GetWindowLongPtrW(h, GWLP_USERDATA);
            let bit = match m {
                WM_LBUTTONDOWN => 1,
                WM_MOUSEMOVE if w & 1 != 0 => 2,
                WM_LBUTTONUP => 4,
                WM_MOUSEWHEEL => 8,
                WM_MOUSEHWHEEL => 16,
                _ => return DefWindowProcW(h, m, w, l),
            };
            SetWindowLongPtrW(h, GWLP_USERDATA, flags | bit);
            0
        }
    }
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    unsafe {
        let prior = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = wide("MacdowsTestClick");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(control),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 48;
        let top = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            wide("STATIC").as_ptr(),
            wide("Macdows hidden test").as_ptr(),
            WS_POPUP | WS_VISIBLE,
            x,
            20,
            700,
            440,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!top.is_null());
        let box1 = CreateWindowExW(
            0,
            class.as_ptr(),
            null_mut(),
            WS_CHILD | WS_VISIBLE,
            120,
            50,
            210,
            125,
            top,
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        let box2 = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            null_mut(),
            WS_CHILD | WS_VISIBLE,
            60,
            195,
            500,
            100,
            top,
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!box1.is_null() && !box2.is_null());
        let src = Source {
            window: top as usize as u32,
            pid: std::process::id(),
        };
        let at = Point::new(197, 103);
        let outside = Point::new(410, 123);
        // WS_EX_NOACTIVATE does not guarantee an empty focus slot in this
        // test thread's queue. Clear only our own focus before the check.
        SetFocus(null_mut());
        assert!(GetFocus().is_null());
        // The current pointer position alone is not a keyboard target.
        assert!(!src.target(Point::new(97, 221), TEXT, 0, 0, 0, "unfocused"));
        assert!(src.target(at, BUTTON, 0, 1, 1, ""));
        assert!(src.target(outside, MOVE, 0, 0, 1, ""));
        assert!(src.target(outside, BUTTON, 0, 0, 0, ""));
        assert!(src.target(at, SCROLL, 120, -120, 0, ""));
        pump();
        let received = GetWindowLongPtrW(box1, GWLP_USERDATA);
        let text = "窗口 / 输入法 019";
        let field = Point::new(97, 221);
        assert!(src.target(field, BUTTON, 0, 1, 1, ""));
        assert!(src.target(field, BUTTON, 0, 0, 0, ""));
        pump();
        assert!(src.target(at, MOVE, 0, 0, 0, ""));
        assert!(src.target(at, TEXT, 0, 0, 0, text));
        pump();
        let mut result = [0u16; 128];
        let n = GetWindowTextW(box2, result.as_mut_ptr(), 128);
        SetFocus(null_mut());
        DestroyWindow(box2);
        assert!(!src.target(at, TEXT, 0, 0, 0, "closed"));
        src.forget();
        DestroyWindow(top);
        SetThreadDpiAwarenessContext(prior);
        assert_eq!(received, 31);
        assert_eq!(String::from_utf16_lossy(&result[..n as usize]), text);
    }
}

// This never activates a user's window. Keep a disposable tool window
// beyond the virtual desktop and use the production placement / wake API.
#[test]
fn native_minimize_reopen_and_resize_keep_the_original_hwnd() {
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
    use windows_sys::Win32::UI::{HiDpi::*, WindowsAndMessaging::*};
    unsafe {
        let prior = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let edge = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP | WS_VISIBLE | WS_MINIMIZEBOX | WS_SYSMENU,
            edge + 96,
            80,
            560,
            360,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!hwnd.is_null());
        let src = Source {
            window: hwnd as usize as u32,
            pid: std::process::id(),
        };
        let before = src.geometry().unwrap();
        assert!(before.x >= edge);
        let wrong_owner = Source {
            pid: src.pid.wrapping_add(1),
            ..src
        };
        assert!(!wrong_owner.minimize() && !wrong_owner.close());
        assert!(src.minimize());
        let start = Instant::now();
        while src.minimized() != Some(true) && start.elapsed() < Duration::from_millis(500) {
            pump();
            std::thread::yield_now();
        }
        let minimized = src.minimized() == Some(true) && src.geometry().is_none();
        let requested = src.reopen();
        let start = Instant::now();
        while src.minimized() != Some(false) && start.elapsed() < Duration::from_millis(500) {
            pump();
            std::thread::yield_now();
        }
        let awake = src.minimized() == Some(false);
        let wanted = Rect::new(before.x, before.y, before.w + 105, before.h + 55);
        let accepted = src.place(wanted, Placement::Resize);
        pump();
        let after = src.geometry();
        src.forget();
        // A close request must reach the app's normal window procedure.
        // A disabled owner (for example behind a modal) must be left alone.
        EnableWindow(hwnd, 0);
        assert!(!src.close() && !src.minimize());
        EnableWindow(hwnd, 1);
        let closing = src.close();
        let start = Instant::now();
        while IsWindow(hwnd) != 0 && start.elapsed() < Duration::from_millis(500) {
            pump();
            std::thread::yield_now();
        }
        let closed = IsWindow(hwnd) == 0;
        if !closed {
            DestroyWindow(hwnd);
        }
        SetThreadDpiAwarenessContext(prior);
        assert!(closing && closed && !src.close() && !src.minimize());
        assert!(
            minimized && requested && awake && accepted,
            "minimized={minimized} reopen={requested} awake={awake} resize={accepted}"
        );
        assert_eq!(after, Some(wanted));
        assert_eq!(src.minimized(), None);
        assert!(!src.reopen());
    }
}

// Exercise the real provider on a disposable off-screen window owned by
// this test. Two overlapping hosts ensure a global point lookup would fail.
#[cfg(feature = "desktop-test")]
#[test]
fn scoped_controls_use_the_transferred_root_and_cancel_late_clicks() {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::{HiDpi::*, WindowsAndMessaging::*};
    unsafe extern "C" {
        fn md_test_control_fallbacks(src: Source) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    unsafe {
        let prior = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 48;
        let fixture = || {
            let root = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                wide("STATIC").as_ptr(),
                wide("Macdows test host").as_ptr(),
                WS_POPUP | WS_VISIBLE,
                x,
                20,
                440,
                230,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!root.is_null());
            let part = |offset| {
                CreateWindowExW(
                    0,
                    wide("BUTTON").as_ptr(),
                    wide("Macdows test checkbox").as_ptr(),
                    WS_VISIBLE | WS_CHILD | BS_AUTOCHECKBOX as u32,
                    offset,
                    40,
                    155,
                    48,
                    root,
                    null_mut(),
                    null_mut(),
                    null(),
                )
            };
            let a = part(40);
            let b = part(225);
            assert!(!a.is_null() && !b.is_null());
            (root, a, b)
        };
        let (top, a, b) = fixture();
        let (cover, c, d) = fixture();
        let mark = wide("Macdows.Test.Controls");
        assert_ne!(
            SetPropW(
                top,
                mark.as_ptr(),
                std::ptr::dangling_mut::<std::ffi::c_void>()
            ),
            0
        );
        let src = Source {
            window: top as usize as u32,
            pid: std::process::id(),
        };
        let other = Source {
            window: cover as usize as u32,
            pid: std::process::id(),
        };
        assert_ne!(
            SetPropW(
                cover,
                mark.as_ptr(),
                std::ptr::dangling_mut::<std::ffi::c_void>()
            ),
            0
        );
        let checked = |h| SendMessageW(h, BM_GETCHECK, 0, 0) != 0;
        let click = |src: Source, at| {
            assert!(src.target(at, BUTTON, 0, 1, 1, ""));
            assert!(src.target(at, BUTTON, 0, 0, 0, ""));
        };
        pump();
        // Queue both before pumping messages. Switching targets must not
        // cancel the first provider's request even if it is still blocked.
        click(src, Point::new(60, 62));
        click(other, Point::new(250, 62));
        let deadline = Instant::now() + Duration::from_secs(3);
        while !(checked(a) && checked(d)) && Instant::now() < deadline {
            pump();
            std::thread::sleep(Duration::from_millis(2));
        }
        let matched = checked(a) && !checked(b) && !checked(c) && checked(d);
        let fallback = (
            md_test_control_fallbacks(src),
            md_test_control_fallbacks(other),
        );
        // Hold the window thread until the transfer has been cancelled.
        click(src, Point::new(250, 62));
        click(other, Point::new(60, 62));
        src.forget();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !checked(c) && Instant::now() < deadline {
            pump();
            std::thread::sleep(Duration::from_millis(3));
        }
        pump();
        let cancelled = !checked(b) && checked(c) && checked(d);
        other.forget();
        RemovePropW(cover, mark.as_ptr());
        RemovePropW(top, mark.as_ptr());
        DestroyWindow(top);
        DestroyWindow(cover);
        SetThreadDpiAwarenessContext(prior);
        assert!(
            matched,
            "expected both fixtures to receive only their own clicks, fallback={fallback:?}"
        );
        assert_eq!(
            fallback,
            (0, 0),
            "both providers must have handled their clicks"
        );
        assert!(cancelled);
    }
}
