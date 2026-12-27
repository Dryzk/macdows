//! Uses a real, disposable editor owned by this executable.
use super::*;
use std::time::{Duration, Instant};
#[path = "../examples/desktop/editor.rs"]
mod editor;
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
        UI::{HiDpi::*, WindowsAndMessaging::*},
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
        assert!(src.target(field, TEXT, 0, 0, 0, text));
        pump();
        let mut result = [0u16; 128];
        let n = GetWindowTextW(box2, result.as_mut_ptr(), 128);
        src.forget();
        DestroyWindow(top);
        SetThreadDpiAwarenessContext(prior);
        assert_eq!(received, 31);
        assert_eq!(String::from_utf16_lossy(&result[..n as usize]), text);
    }
}
