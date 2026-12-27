//! Interactive tests are restricted to the windows created by this executable.
//! No focus activation, physical keyboard injection or desktop capture is needed.
use super::*;
use std::{
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::UpdateWindow,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

fn pump() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
fn string(t: &str) -> Vec<u16> {
    t.encode_utf16().chain(Some(0)).collect()
}
struct Fixture {
    top: HWND,
    edit: HWND,
    src: Source,
}
impl Fixture {
    fn new() -> Self {
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let top = CreateWindowExW(
                WS_EX_NOACTIVATE,
                string("STATIC").as_ptr(),
                string("Macdows UI test").as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN,
                80,
                80,
                720,
                440,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            );
            assert!(!top.is_null());
            let edit = CreateWindowExW(
                0,
                string("EDIT").as_ptr(),
                string("").as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_BORDER | ES_MULTILINE as u32,
                20,
                25,
                620,
                250,
                top,
                null_mut(),
                null_mut(),
                std::ptr::null(),
            );
            assert!(!edit.is_null());
            UpdateWindow(top);
            UpdateWindow(edit);
            let src = Source {
                window: top as usize as u32,
                pid: std::process::id(),
            };
            Self { top, edit, src }
        }
    }
    fn text(&self) -> String {
        unsafe {
            let mut buf = [0; 300];
            let n = GetWindowTextW(self.edit, buf.as_mut_ptr(), 300);
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }
    fn snapshot(&self, cam: &mut Camera, wait: Duration) -> Option<Vec<u8>> {
        let now = Instant::now();
        while now.elapsed() < wait {
            pump();
            if let Some(shot) = cam.next_frame().unwrap() {
                let mut out = Vec::new();
                for row in shot.bytes.chunks(shot.stride) {
                    out.extend_from_slice(&row[..shot.w * 4]);
                }
                return Some(out);
            }
            thread::sleep(Duration::from_millis(2));
        }
        None
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.top);
        }
    }
}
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
