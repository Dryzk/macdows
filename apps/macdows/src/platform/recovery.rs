//! A local, user-selected repair for stranded windows from older versions.

use crate::native::Source;
use macdows_core::Rect;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Candidate {
    src: Source,
    pub rect: Rect,
    program: [u16; 96],
}
unsafe extern "C" {
    fn md_offscreen(items: *mut Candidate, limit: i32) -> i32;
    fn md_recover(item: *const Candidate) -> i32;
}

pub fn scan() -> Vec<Candidate> {
    let mut items = vec![
        Candidate {
            src: Source::default(),
            rect: Rect::default(),
            program: [0; 96]
        };
        64
    ];
    let n = unsafe { md_offscreen(items.as_mut_ptr(), items.len() as i32) };
    items.truncate(n.max(0) as usize);
    items
}

impl Candidate {
    pub fn name(&self) -> String {
        let n = self
            .program
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(self.program.len());
        String::from_utf16_lossy(&self.program[..n])
    }

    pub fn bring_back(&self) -> bool {
        unsafe { md_recover(self) != 0 }
    }
}

// One temporary child of the same binary per detached window. Its pipe is
// closed by the kernel even if the transferring process exits without Drop.
// Nothing is stored on disk. The parent cannot pass a window on the wire.
use std::{
    io::{Read, Write},
    process::{Child, Command, ExitCode, Stdio},
    time::Duration,
};
unsafe extern "C" {
    fn md_guard_start(src: Source, guard: u32) -> i32;
    fn md_guard_clear(src: Source, guard: u32);
    fn md_guard_check(src: Source, home: Rect) -> i32;
}

pub struct Guard(Child);
impl Guard {
    pub fn start(src: Source, home: Rect) -> Option<Self> {
        if !home.valid() {
            return None;
        }
        let mut exec = Command::new(std::env::current_exe().ok()?);
        #[cfg(test)]
        exec.args([
            "--exact",
            "platform::recovery::tests::guard_child",
            "--ignored",
            "--nocapture",
        ])
        .env("MACDOWS_TEST_PIPE", "1");
        #[cfg(not(test))]
        exec.arg("--window-guard");
        let mut child = exec
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let id = child.id();
        if unsafe { md_guard_start(src, id) } == 0 {
            return None;
        }
        let bytes = record(src, home);
        let ok = child
            .stdin
            .as_mut()
            .is_some_and(|pipe| pipe.write_all(&bytes).is_ok());
        if !ok {
            unsafe { md_guard_clear(src, id) };
            return None;
        }
        Some(Self(child))
    }

    pub fn running(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
    }
}

fn record(src: Source, home: Rect) -> [u8; 24] {
    let mut b = [0; 24];
    for (item, n) in b.chunks_exact_mut(4).zip([
        src.window,
        src.pid,
        home.x as u32,
        home.y as u32,
        home.w as u32,
        home.h as u32,
    ]) {
        item.copy_from_slice(&n.to_le_bytes());
    }
    b
}

fn decode(b: [u8; 24]) -> Option<(Source, Rect)> {
    let n = |i: usize| u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap());
    let src = Source {
        window: n(0),
        pid: n(1),
    };
    let r = Rect::new(n(2) as i32, n(3) as i32, n(4) as i32, n(5) as i32);
    (src.window != 0 && src.pid != 0 && r.valid()).then_some((src, r))
}

pub fn run_guard() -> ExitCode {
    let mut bytes = [0; 24];
    let mut pipe = std::io::stdin().lock();
    if pipe.read_exact(&mut bytes).is_err() {
        return ExitCode::FAILURE;
    }
    let Some((src, home)) = decode(bytes) else {
        return ExitCode::FAILURE;
    };
    let _ = pipe.read(&mut [0]); // EOF from normal recall, disconnect or process exit
    let mut visible = 0;
    for ms in [45, 90, 160, 290, 480, 750, 1100] {
        std::thread::sleep(Duration::from_millis(ms));
        match unsafe { md_guard_check(src, home) } {
            0 => return ExitCode::SUCCESS,
            1 => {
                visible += 1;
                if visible >= 2 {
                    break;
                }
            }
            _ => visible = 0,
        }
    }
    unsafe { md_guard_clear(src, std::process::id()) };
    if visible == 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "only the private pipe parent test invokes this child"]
    fn guard_child() {
        if std::env::var_os("MACDOWS_TEST_PIPE").is_some() {
            assert_eq!(run_guard(), ExitCode::SUCCESS);
        }
    }

    #[test]
    fn closing_the_owner_pipe_recovers_only_the_tagged_hidden_fixture() {
        use std::{ptr::null_mut, thread, time::Instant};
        use windows_sys::Win32::{
            Foundation::RECT,
            UI::{HiDpi::*, WindowsAndMessaging::*},
        };
        // No ShowWindow or physical input. Both fixtures remain hidden for the
        // entire test, including when the independent guard releases its tag.
        unsafe {
            let prior = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let create = || {
                CreateWindowExW(
                    WS_EX_NOACTIVATE,
                    class.as_ptr(),
                    class.as_ptr(),
                    WS_OVERLAPPEDWINDOW,
                    100,
                    140,
                    630,
                    420,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    std::ptr::null(),
                )
            };
            let h = create();
            let other = create();
            assert!(!h.is_null() && !other.is_null());
            let src = Source {
                window: h as usize as u32,
                pid: std::process::id(),
            };
            let home = Rect::new(105, 125, 630, 420);
            let mut guard = Guard::start(src, home).expect("guard did not attach");
            let x = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 48;
            for w in [h, other] {
                assert_ne!(
                    SetWindowPos(
                        w,
                        null_mut(),
                        x,
                        20,
                        630,
                        420,
                        SWP_NOACTIVATE | SWP_NOZORDER
                    ),
                    0
                );
            }
            assert!(guard.running());
            // Simulate a process exiting without executing its ordinary restore.
            drop(guard.0.stdin.take());
            let start = Instant::now();
            loop {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if let Some(status) = guard.0.try_wait().unwrap() {
                    assert!(status.success(), "guard exited {status}");
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(5));
                thread::sleep(Duration::from_millis(4));
            }
            let mut restored = RECT::default();
            let mut untouched = RECT::default();
            GetWindowRect(h, &mut restored);
            GetWindowRect(other, &mut untouched);
            assert_eq!(IsWindowVisible(h), 0);
            assert_eq!(IsWindowVisible(other), 0);
            DestroyWindow(h);
            DestroyWindow(other);
            SetThreadDpiAwarenessContext(prior);
            assert_eq!((restored.left, restored.top), (home.x, home.y));
            assert_eq!((untouched.left, untouched.top), (x, 20));
        }
    }

    #[test]
    fn only_complete_local_window_records_are_allowed() {
        let s = Source {
            window: 0x1234567,
            pid: 1957,
        };
        for home in [Rect::new(0, 0, 1550, 1145), Rect::new(-720, 60, 621, 736)] {
            assert_eq!(decode(record(s, home)), Some((s, home)));
        }
        assert!(decode([0; 24]).is_none());
        assert!(decode(record(s, Rect::new(0, 0, 0, 730))).is_none());
    }
}
