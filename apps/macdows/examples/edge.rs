//! Interactive, local-only test. Drag the disposable editor's title bar to
//! the right. The test simulates a seam 180 pixels from the grab point.
//! There is no network connection or forwarding of input in this executable.
#![allow(dead_code)]
#[cfg(windows)]
#[path = "desktop/editor.rs"]
mod editor;
#[cfg(windows)]
#[path = "../src/native/mod.rs"]
mod native;

#[cfg(windows)]
mod test {
    use super::{editor, native};
    use native::Source;
    use std::{
        io::{BufRead, BufReader},
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    pub fn child() {
        let e = editor::Fixture::create(true);
        println!("{}", e.src.window);
        let now = Instant::now();
        while now.elapsed() < Duration::from_secs(85) && e.src.geometry().is_some() {
            editor::pump();
            thread::sleep(Duration::from_millis(2));
        }
    }
    fn moving(src: Source) -> bool {
        unsafe {
            let mut info = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            let thread = GetWindowThreadProcessId(src.window as usize as _, std::ptr::null_mut());
            GetGUIThreadInfo(thread, &mut info) != 0 && (info.flags & GUI_INMOVESIZE) != 0
        }
    }
    fn pad_focus() -> bool {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
            pid == std::process::id()
        }
    }
    pub fn parent() {
        native::init();
        let mut editor = Command::new(std::env::current_exe().unwrap())
            .arg("editor")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let line = BufReader::new(editor.stdout.take().unwrap())
            .lines()
            .next()
            .unwrap()
            .unwrap();
        let src = Source {
            window: line.parse().unwrap(),
            pid: editor.id(),
        };
        eprintln!("ready: drag Macdows Edge Test 180+ pixels to the right");
        let begin = Instant::now();
        let mut pressed = None;
        let mut seen = false;
        let mut handed_off = false;
        let mut was_down = false;
        let mut peak = 0;
        let mut travel = 0;
        while begin.elapsed() < Duration::from_secs(80) && editor.try_wait().unwrap().is_none() {
            native::poll();
            let left = native::buttons() & 1 != 0;
            if left && !was_down {
                let p = native::pointer();
                if let Some(r) = src.geometry()
                    && r.contains(p)
                    && native::pick(p) == Some(src)
                {
                    pressed = Some((p, r, Instant::now()));
                    seen = true;
                    peak = 0;
                    travel = 0;
                    eprintln!("verified test HWND, offset ({},{})", p.x - r.x, p.y - r.y);
                }
            }
            was_down = left;
            if let Some((start, rect, down)) = pressed {
                if !left {
                    eprintln!(
                        "released before handoff after {:?}, pointer {peak} window {travel}",
                        down.elapsed()
                    );
                    pressed = None;
                    continue;
                }
                let p = native::pointer();
                let dx = p.x - start.x;
                let Some(window) = src.geometry() else { break };
                peak = peak.max(dx);
                travel = travel.max(window.x - rect.x);
                if (dx >= 180 && (window.x - rect.x >= 30 || moving(src)))
                    || window.x - rect.x >= 180
                {
                    eprintln!(
                        "before: dx={dx}, window delta={}, moving={}, elapsed {:?}",
                        window.x - rect.x,
                        moving(src),
                        down.elapsed()
                    );
                    let when = Instant::now();
                    src.end_drag();
                    let cancelled = !moving(src);
                    let got = native::start_pad();
                    let focus = pad_focus();
                    let mut focus2 = focus;
                    let mut deltas = 0;
                    let mut count = 0;
                    let mut left_up = false;
                    let mut blurred = false;
                    while got && when.elapsed() < Duration::from_millis(690) {
                        native::poll();
                        let d = native::delta();
                        deltas += d.x;
                        if d.x != 0 || d.y != 0 {
                            count += 1;
                        }
                        focus2 |= pad_focus();
                        while let Some(e) = native::next_event() {
                            if matches!(e.kind, native::BLUR | native::WATCHDOG | native::DISMISS) {
                                blurred = true;
                            }
                        }
                        if native::buttons() & 1 == 0 {
                            left_up = true;
                            if when.elapsed() > Duration::from_millis(260) {
                                break;
                            }
                        }
                        if blurred {
                            break;
                        }
                        thread::sleep(Duration::from_millis(2));
                    }
                    native::stop_pad(start);
                    eprintln!(
                        "handoff: cancelled={cancelled}, pad={got}, focus={focus}/{focus2}, samples={count}, dx={deltas}, blur={blurred}, released={left_up}, moving={}, elapsed {:?}",
                        moving(src),
                        when.elapsed()
                    );
                    if let Some(now) = src.geometry() {
                        eprintln!("position change while held={}", now.x - window.x);
                    }
                    handed_off = cancelled && got && focus2 && left_up && !blurred;
                    break;
                }
            }
            thread::sleep(Duration::from_millis(1));
        }
        eprintln!("checked={seen} completed={handed_off}");
        thread::sleep(Duration::from_millis(2300));
        if editor.try_wait().unwrap().is_none() && src.geometry().is_some() {
            unsafe {
                PostMessageW(src.window as usize as _, WM_CLOSE, 0, 0);
            }
        }
        let _ = editor.wait();
        native::shutdown();
        assert!(handed_off);
    }
}
#[cfg(windows)]
fn main() {
    if std::env::args().nth(1).as_deref() == Some("editor") {
        test::child()
    } else {
        test::parent()
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("The Win32 edge test runs only on Windows.");
}
