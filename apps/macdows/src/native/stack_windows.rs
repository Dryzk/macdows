//! Opt-in Z order test. Each fixture has a separate OS message queue and
//! intentionally overlaps the other on the active test display. Only query
//! hits, never inject input or bring another user's process to the front.
use super::*;
use std::{ptr::null_mut, sync::mpsc, thread};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

unsafe extern "C" {
    fn md_test_extension(slot: *mut Rect) -> i32;
    fn md_test_stack_target(src: Source, slot: Rect, point: Point, urgent: i32) -> i32;
}

struct Panel {
    src: Source,
    worker: Option<thread::JoinHandle<()>>,
}

impl Panel {
    fn new(slot: Rect) -> Self {
        Self::create(slot, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, WS_POPUP)
    }

    fn create(slot: Rect, extended_style: u32, style: u32) -> Self {
        let (tx, rx) = mpsc::channel();
        let worker = thread::spawn(move || unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
            let hwnd = CreateWindowExW(
                extended_style,
                wide("STATIC").as_ptr(),
                wide("Macdows stack fixture").as_ptr(),
                style,
                slot.x + 100,
                slot.y + 120,
                680,
                440,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            tx.send(Source {
                window: hwnd as usize as u32,
                pid: std::process::id(),
            })
            .unwrap();
            let mut msg = MSG::default();
            while IsWindow(hwnd) != 0 && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
        let src = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        Self {
            src,
            worker: Some(worker),
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.src.forget();
        unsafe {
            PostMessageW(self.src.window as usize as HWND, WM_CLOSE, 0, 0);
        }
        let _ = self.worker.take().unwrap().join();
    }
}

#[test]
#[ignore = "requires an existing Macdows test display"]
fn overlapping_native_windows() {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut slot = Rect::new(0, 0, 0, 0);
    assert_eq!(
        unsafe { md_test_extension(&mut slot) },
        1,
        "no active test display"
    );
    assert!(slot.w >= 900 && slot.h >= 630);
    let at = Point::new(slot.x + 310, slot.y + 285);
    for size in [2, 3, 6] {
        let panels: Vec<_> = (0..size).map(|_| Panel::new(slot)).collect();
        let hit = |v: &Panel, mode: i32| unsafe { md_test_stack_target(v.src, slot, at, mode) };
        thread::sleep(Duration::from_millis(140));
        for panel in &panels {
            let _ = hit(panel, -1);
        }
        const TRIALS: usize = 60;
        let (mut immediate, mut delayed) = (0, 0);
        for i in 0..TRIALS {
            let panel = &panels[i % size];
            immediate += hit(panel, 1);
            thread::sleep(Duration::from_millis(12));
            delayed += hit(panel, -1);
        }
        eprintln!(
            "{size} windows: {immediate}/{TRIALS} exact hits at press, {delayed}/{TRIALS} after 12 ms"
        );
        assert_eq!(immediate, TRIALS as i32);
        assert_eq!(delayed, TRIALS as i32);
        // An unrelated panel must not be moved out of the way.
        let other = Panel::new(slot);
        thread::sleep(Duration::from_millis(80));
        assert_eq!(hit(&panels[0], 1), 0);
        assert_eq!(hit(&other, -1), 1);
    }
}

// Run from a different process than the paired client to exercise its actual
// periodic scan. The guard belongs to our fixture, never a user's window.
#[test]
#[ignore = "requires a paired test client with an idle private display"]
fn paired_client_recovers_only_the_unguarded_sibling() {
    use crate::platform::recovery::Guard;
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut slot = Rect::default();
    assert_eq!(unsafe { md_test_extension(&mut slot) }, 1);
    let screen = unsafe { md_display() };
    let on_screen = |panel: &Panel, area: Rect| {
        panel.src.geometry().is_some_and(|r| {
            area.contains(Point::new(r.x, r.y))
                && area.contains(Point::new(r.right() - 1, r.bottom() - 1))
        })
    };
    let original = Panel::create(slot, 0, WS_OVERLAPPEDWINDOW);
    let mut guard = Guard::start(original.src, Rect::new(100, 100, 680, 440)).unwrap();
    assert!(guard.running() && on_screen(&original, slot));
    let replacement = Panel::create(slot, 0, WS_OVERLAPPEDWINDOW);
    assert!(on_screen(&replacement, slot));
    let start = Instant::now();
    while !on_screen(&replacement, screen.bounds()) && start.elapsed() < Duration::from_secs(5) {
        assert!(guard.running() && on_screen(&original, slot));
        thread::sleep(Duration::from_millis(24));
    }
    assert!(on_screen(&replacement, screen.bounds()));
    let elapsed = start.elapsed().as_millis();
    let mut saved = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe {
        assert_ne!(
            GetWindowPlacement(replacement.src.window as usize as HWND, &mut saved),
            0
        );
    }
    let r = saved.rcNormalPosition;
    assert!(
        screen
            .bounds()
            .contains(Point::new((r.left + r.right) / 2, (r.top + r.bottom) / 2))
    );
    assert!(guard.running() && on_screen(&original, slot));
    drop(replacement);
    drop(original);
    drop(guard);
    eprintln!(
        "Recovered unguarded frame and saved position in {elapsed} ms, protected sibling stayed on extension"
    );
}
