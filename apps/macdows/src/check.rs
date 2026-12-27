//! Local Mac self-test. Only the disposable child launched from this exact
//! executable can be addressed. The report contains no screenshots or keys.
use crate::{
    native::{self, Camera, Placement, Source},
    os,
};
use macdows_core::Point;
use std::{
    io::{BufRead, BufReader},
    process::{Command, ExitCode, Stdio},
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn md_check_init();
    fn md_check_pump();
    fn md_editor_check();
    fn md_click_count() -> u32;
}
fn pump() {
    unsafe { md_check_pump() }
    native::poll();
}
fn advance(ms: u64) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(ms) {
        pump();
    }
}
fn frame(cam: &mut Camera, ms: u64) -> Option<Vec<u8>> {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(ms) {
        pump();
        if let Some(f) = cam.next_frame().ok()? {
            let mut pixels = Vec::with_capacity(f.w * f.h * 4);
            for line in f.bytes.chunks(f.stride) {
                pixels.extend_from_slice(&line[..f.w * 4]);
            }
            return Some(pixels);
        }
    }
    None
}
fn verify(src: Source) -> Result<(), &'static str> {
    advance(380);
    let r = src.geometry().ok_or("editor unavailable")?;
    let mut cam = Camera::new(src).ok_or("ScreenCaptureKit could not start")?;
    let preview = frame(&mut cam, 2300).ok_or("ScreenCaptureKit didn't deliver a frame")?;
    println!("preview={} bytes; editor={}x{}", preview.len(), r.w, r.h);
    let start = Instant::now();
    if !src.place(r, Placement::Park) {
        return Err("the editor declined the move");
    }
    advance(260);
    let at = src.geometry().ok_or("window disappeared")?;
    println!("parked at {},{} in {:?}", at.x, at.y, start.elapsed());
    let s = native::screen();
    if at.x < s.w && at.y < s.h {
        return Err("editor still on the primary screen");
    }
    let mut before = preview;
    for _ in 0..4 {
        if let Some(f) = frame(&mut cam, 60) {
            before = f;
        }
    }
    let left = Point::new(131, at.h - 134);
    let right = Point::new(223, at.h - 134);
    let initial = unsafe { md_click_count() };
    for (p, kind, a, b, held) in [
        (left, native::BUTTON, 0, 1, 1),
        (right, native::MOVE, 0, 0, 1),
        (right, native::BUTTON, 0, 0, 0),
        (left, native::BUTTON, 1, 1, 2),
        (left, native::BUTTON, 1, 0, 0),
        (left, native::SCROLL, 120, 0, 0),
    ] {
        if !src.local_target(p, kind, a, b, held, "") {
            return Err("native pointer event refused");
        }
        advance(25);
    }
    let deadline = Instant::now() + Duration::from_millis(900);
    while src.title() != "Macdows · mouse 63" {
        if Instant::now() > deadline {
            println!(
                "mouse mask={}",
                src.title().strip_prefix("Macdows · mouse ").unwrap_or("0")
            );
            return Err("custom view did not receive exact pointer positions");
        }
        advance(30);
    }
    let downs = unsafe { md_click_count() } - initial;
    println!("click=true drag=true right_click=true scroll=true virtual_presses={downs}");
    if downs != 2 {
        return Err("native desktop delivery unavailable");
    }
    let p = Point::new(120, 70);
    if !src.local_target(p, native::BUTTON, 0, 1, 1, "")
        || !src.local_target(p, native::BUTTON, 0, 0, 0, "")
    {
        return Err("click delivery failed");
    }
    advance(55);
    if !src.target(p, native::TEXT, 0, 0, 0, "Macdows 2715") {
        return Err("target focus refused input");
    }
    let written = Instant::now();
    let mut visible = false;
    let mut changed = false;
    while written.elapsed() < Duration::from_secs(2) {
        if let Some(img) = frame(&mut cam, 65) {
            changed |= img
                .iter()
                .zip(&before)
                .filter(|(a, b)| a != b)
                .take(512)
                .count()
                == 512;
        }
        visible |= src.title() == "Macdows · OK";
        if visible && changed {
            break;
        }
    }
    println!(
        "typed_and_focused={visible} frame_updated={changed} pointer_returned={}",
        !native::borrowed()
    );
    if !visible || !changed {
        return Err("window input or redraw missing");
    }
    Ok(())
}
fn test() -> Result<(), &'static str> {
    if !(native::unlocked() && os::access() && os::screen()) {
        return Err("requires unlocked desktop, Accessibility and Screen Recording");
    }
    unsafe {
        md_check_init();
    }
    let me = std::env::current_exe().map_err(|_| "missing binary")?;
    let mut child = Command::new(me)
        .arg("--self-test-editor")
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "cannot start test window")?;
    let result = (|| {
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .map_err(|_| "no window number")?;
        let src = Source {
            pid: child.id(),
            window: line.trim().parse().map_err(|_| "invalid window number")?,
        };
        if src.window == 0 || src.pid == 0 {
            return Err("no editor");
        }
        // A window number can be published before the first WindowServer commit.
        let wait = Instant::now();
        let home = loop {
            if let Some(r) = src.geometry() {
                break r;
            }
            if wait.elapsed() > Duration::from_secs(2) {
                return Err("editor inaccessible");
            }
            advance(30);
        };
        let result = verify(src);
        let back = src.place(home, Placement::Restore);
        advance(150);
        src.forget();
        advance(420);
        let restored = back
            && src
                .geometry()
                .is_some_and(|r| r.origin().distance(home.origin()) <= 5);
        println!("restored={restored}");
        result?;
        if !restored {
            return Err("not restored");
        }
        Ok(())
    })();
    let _ = child.kill();
    let _ = child.wait();
    result
}
pub fn run(child: bool) -> ExitCode {
    if child {
        unsafe {
            md_editor_check();
        }
        return ExitCode::SUCCESS;
    }
    match test() {
        Ok(()) => {
            println!("self-test passed");
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("self-test stopped: {e}");
            ExitCode::FAILURE
        }
    }
}
