//! Interactive tests are restricted to the windows created by this executable.
//! No focus activation, physical keyboard injection or desktop capture is needed.
use crate::native::*;
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{COLOR_WINDOW, UpdateWindow},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

#[cfg(test)]
use std::{
    thread,
    time::{Duration, Instant},
};
pub fn pump() {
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
pub struct Fixture {
    top: HWND,
    edit: HWND,
    pub src: Source,
}
impl Fixture {
    pub fn new() -> Self {
        Self::create(false)
    }
    pub fn create(interactive: bool) -> Self {
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let class = string("MacdowsTestFrame");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: (COLOR_WINDOW as usize + 1) as _,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let top = CreateWindowExW(
                if interactive { 0 } else { WS_EX_NOACTIVATE },
                class.as_ptr(),
                string(if interactive {
                    "Macdows Edge Test"
                } else {
                    "Macdows UI test"
                })
                .as_ptr(),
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
                string(if interactive {
                    "Move this test window by its title bar."
                } else {
                    ""
                })
                .as_ptr(),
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
    pub fn text(&self) -> String {
        unsafe {
            let mut buf = [0; 300];
            let n = GetWindowTextW(self.edit, buf.as_mut_ptr(), 300);
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }
    #[cfg(test)]
    pub fn snapshot(&self, cam: &mut Camera, wait: Duration) -> Option<Vec<u8>> {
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
