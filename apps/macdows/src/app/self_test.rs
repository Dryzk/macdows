//! Local Mac self-test. Only the disposable child launched from this exact
//! executable can be addressed. The report contains no screenshots or keys.

use crate::{
    native::{self, Camera, Placement, Source},
    platform as os,
};
use macdows_core::{Edge, Point, Rect};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, ExitCode, Stdio},
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn md_check_init();
    fn md_check_pump();
    fn md_editor_check();
    fn md_click_count() -> u32;
    fn md_check_menu_center(src: Source, point: *mut Point) -> i32;
    fn md_check_stream_target(src: Source, pos: Point, kind: i32, a: i32, b: i32, held: i32)
    -> i32;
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

fn mouse_flags(src: Source, round: u32) -> Option<u64> {
    let value = src
        .title()
        .strip_prefix("Macdows · mouse ")?
        .parse::<u64>()
        .ok()?;
    ((value >> 16) & 255 == u64::from(round)).then_some(value)
}

fn reset_probe(
    src: Source,
    child: &mut impl Write,
    round: u32,
    buttons: bool,
) -> Result<(), &'static str> {
    child
        .write_all(if buttons { b"p" } else { b"w" })
        .map_err(|_| "self-test child unavailable")?;
    let start = Instant::now();
    while mouse_flags(src, round).is_none() {
        if start.elapsed() > Duration::from_millis(500) {
            return Err("pointer probe could not reset the test child");
        }
        advance(8);
    }
    Ok(())
}

fn wheel_result(src: Source, round: u32, name: &str, posted: bool, expected: i16) -> (u64, bool) {
    let start = Instant::now();
    let mut flags = 0;
    let mut arrival = None;
    while start.elapsed() < Duration::from_millis(650) {
        advance(if arrival.is_some() { 15 } else { 4 });
        flags = mouse_flags(src, round).unwrap_or(flags);
        if flags & 32 != 0 {
            let seen = *arrival.get_or_insert_with(Instant::now);
            if seen.elapsed() >= Duration::from_millis(265) {
                break;
            }
        }
    }
    let net = (flags >> 24) as i16;
    let distance = (flags >> 40) as u16;
    let count = flags >> 56;
    let passed =
        posted && flags & 0x7e0 == 0x3e0 && net == expected && distance == expected.unsigned_abs();
    println!(
        "wheel={name} posted={posted} observed_ms={} queue={count} addressed={} window={} canvas={} exact={} wrong={} net={net} travel={distance} expected={expected} passed={passed}",
        arrival.map_or(-1, |t| t.duration_since(start).as_millis() as i64),
        flags & 512 != 0,
        flags & 64 != 0,
        flags & 128 != 0,
        flags & 32 != 0,
        flags & 1024 != 0
    );
    (flags, passed)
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

fn verify_panes(src: Source, cam: &mut Camera, child: &mut impl Write) -> bool {
    if child.write_all(b"s").is_err() {
        return false;
    }
    advance(135);
    let Some(bounds) = src.geometry() else {
        return false;
    };
    if bounds.w < 654 || src.title() != "Macdows · panes 000" {
        return false;
    }
    let scroll = |x, expected: &str| {
        let p = Point::new(x, bounds.h - 108);
        let sent = src.local_target(p, native::MOVE, 0, 0, 0, "")
            && src.local_target(p, native::SCROLL, -120, 0, 0, "");
        advance(140);
        sent && src.title() == expected
    };
    let right = scroll(514, "Macdows · panes 010");
    let left = scroll(153, "Macdows · panes 110");
    let p = Point::new(613, bounds.h - 42);
    let click = |p, n| {
        let sent = src.local_target(p, native::MOVE, 0, 0, 0, "");
        advance(45);
        let down = src.local_target(p, native::BUTTON, n, 1, 1 << n, "");
        advance(65);
        let up = src.local_target(p, native::BUTTON, n, 0, 0, "");
        println!("menu_button={n} hovered={sent} down={down} up={up}");
        up && down && sent
    };
    let opened = click(p, 1);
    let start = Instant::now();
    let mut point = Point::new(0, 0);
    let mut visible = false;
    while opened && start.elapsed() < Duration::from_millis(1350) {
        advance(8);
        if let Ok(Some(_)) = cam.next_frame()
            && unsafe { md_check_menu_center(src, &mut point) } == 1
        {
            visible = true;
            break;
        }
    }
    // Let AppKit complete the menu opening animation. Keep collecting
    // frames, including the final position after the system has placed it.
    let settle = Instant::now();
    while visible && settle.elapsed() < Duration::from_millis(315) {
        let _ = cam.next_frame();
        advance(12);
    }
    let ready = visible && unsafe { md_check_menu_center(src, &mut point) } == 1;
    let sent = ready && click(point, 0);
    let start = Instant::now();
    let mut picked = false;
    while sent && start.elapsed() < Duration::from_millis(650) {
        let _ = cam.next_frame();
        advance(15);
        if src.title() == "Macdows · panes 112" {
            picked = true;
            break;
        }
    }
    println!(
        "menu_settled={ready} menu_sent={sent} menu_ack_ms={}",
        start.elapsed().as_millis()
    );
    src.hover_state(false);
    if !picked {
        advance(2600);
    }
    let until = Instant::now() + Duration::from_millis(520);
    while Instant::now() < until && unsafe { md_check_menu_center(src, &mut point) } == 1 {
        let _ = cam.next_frame();
        advance(12);
    }
    let gone = unsafe { md_check_menu_center(src, &mut point) } == 0;
    println!(
        "split_right={right} split_left={left} popup={visible} selected_second={picked} dismissed={gone}"
    );
    left && right && picked && gone
}

fn verify(src: Source, child: &mut impl Write) -> Result<(), &'static str> {
    advance(380);
    let r = src.geometry().ok_or("editor unavailable")?;
    let began = Instant::now();
    let mut cam = Camera::new(src).ok_or("ScreenCaptureKit could not start")?;
    let preview = frame(&mut cam, 2300).ok_or("ScreenCaptureKit didn't deliver a frame")?;
    println!(
        "preview={} bytes; editor={}x{} first_frame_ms={}",
        preview.len(),
        r.w,
        r.h,
        began.elapsed().as_millis()
    );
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
    let hover_sent = src.local_target(left, native::MOVE, 0, 0, 0, "");
    let until = Instant::now() + Duration::from_millis(350);
    while src.title() != "Macdows · hover" && Instant::now() < until {
        advance(10);
    }
    let hovered = hover_sent
        && native::borrowed()
        && src.title() == "Macdows · hover"
        && native::pointer().distance(Point::new(at.x + left.x, at.y + left.y)) <= 2;
    src.hover_state(false);
    advance(30);
    let left_hover = !native::borrowed() && unsafe { md_click_count() } == initial;
    println!("hover={hovered} hover_released={left_hover}");
    let mut accepted = true;
    let gesture = [
        (left, native::BUTTON, 0, 1, 1),
        (right, native::MOVE, 0, 0, 1),
        (right, native::BUTTON, 0, 0, 0),
        (left, native::BUTTON, 1, 1, 2),
        (left, native::BUTTON, 1, 0, 0),
    ];
    for (p, kind, a, b, held) in gesture {
        accepted &= src.local_target(p, kind, a, b, held, "");
        advance(25);
    }
    let wheel = src.local_target(left, native::SCROLL, 120, 0, 0, "");
    accepted &= wheel;
    let (mask, clicked_ok) = wheel_result(src, 0, "after-click", wheel, 40);
    reset_probe(src, child, 1, false)?;
    accepted &= src.local_target(left, native::MOVE, 0, 0, 0, "");
    advance(95);
    let still = native::borrowed() && native::pointer() == Point::new(at.x + left.x, at.y + left.y);
    let wheel = still && src.local_target(left, native::SCROLL, -120, 0, 0, "");
    accepted &= wheel;
    let (live, hovered_ok) = wheel_result(src, 1, "hover", wheel, -40);
    src.hover_state(true);
    reset_probe(src, child, 2, false)?;
    // Exercise desktop delivery only while the disposable child is still
    // the verified, unobscured owner of this point on our temporary screen.
    let at_left = Point::new(at.x + left.x, at.y + left.y);
    let desktop = native::unlocked()
        && native::borrowed()
        && src.geometry() == Some(at)
        && native::over_source(src, at_left)
        && native::pointer() == at_left;
    if desktop {
        native::mouse(at_left, native::SCROLL, 120, 0, 0);
    }
    let (_, desktop_ok) = wheel_result(src, 2, "desktop", desktop, 40);
    src.hover_state(false);
    advance(45);
    let mut next = 3;
    if !clicked_ok || !hovered_ok || !desktop_ok {
        // Distinguish routing from timing. This independent sample
        // is diagnostic only and can never turn a failed test into a pass.
        reset_probe(src, child, 3, false)?;
        next += 1;
        advance(325);
        let idle = src.target(left, native::SCROLL, 120, 0, 0, "");
        wheel_result(src, 3, "idle-window", idle, 40);
    }
    let downs = unsafe { md_click_count() } - initial;
    println!(
        "mouse_mask={} click={} drag={} right_click={} scroll={} hover_scroll={} virtual_presses={downs}",
        mask & 63,
        mask & 5 == 5,
        mask & 2 != 0,
        mask & 24 == 24,
        mask & 32 != 0,
        live & 32 != 0
    );
    // Reuse the same child and target coordinates. A successful global
    // press from the previous round cannot satisfy this independent check.
    reset_probe(src, child, next, true)?;
    let home = native::pointer();
    let mut stationary = !native::borrowed();
    let mut routed = true;
    for (p, kind, a, b, held) in gesture {
        routed &= unsafe { md_check_stream_target(src, p, kind, a, b, held.into()) } == 1;
        advance(25);
        stationary &= native::pointer() == home;
    }
    advance(45);
    let received = mouse_flags(src, next).unwrap_or_default();
    stationary &= native::pointer() == home && !native::borrowed();
    let exact = received & (2048 | 31) == 31;
    println!(
        "roundtrip_mask={} exact={exact} routed={routed} pointer_stationary={stationary}",
        received & 31
    );
    let p = Point::new(120, 70);
    accepted &= src.local_target(p, native::BUTTON, 0, 1, 1, "");
    accepted &= src.local_target(p, native::BUTTON, 0, 0, 0, "");
    advance(55);
    let empty = native::read_caret(src);
    let text_sent = src.target(p, native::TEXT, 0, 0, 0, "Macdows 2715");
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
    let returned = !native::borrowed();
    println!(
        "text_sent={text_sent} typed_and_focused={visible} frame_updated={changed} pointer_returned={returned}"
    );
    // The private editor is the only source under test. Compare changes
    // relative to its own origin, and never log positions or typed strings.
    advance(30);
    let after = native::read_caret(src);
    let advances = empty
        .zip(after)
        .is_some_and(|(a, b)| b.x > a.x && b.y == a.y);
    let enter = visible && src.target(p, native::KEY, 269, 0, 0, "");
    advance(95);
    let line = native::read_caret(src);
    let newline = enter && after.zip(line).is_some_and(|(a, b)| b.y > a.y && b.x < a.x);
    let commit = visible && src.target(p, native::TEXT, 0, 0, 0, "中文");
    advance(75);
    let chinese = commit
        && line
            .zip(native::read_caret(src))
            .is_some_and(|(a, b)| b.x > a.x && b.y == a.y);
    println!(
        "caret_empty={} advances={advances} newline={newline} chinese={chinese}",
        empty.is_some()
    );
    let mut larger = at;
    larger.w += 110;
    larger.h += 66;
    let began = Instant::now();
    let resize_sent = src.place(larger, Placement::Resize);
    let mut resized = false;
    let mut scaled = false;
    while resize_sent && began.elapsed() < Duration::from_millis(1600) {
        advance(12);
        resized = src
            .geometry()
            .is_some_and(|s| (s.w - larger.w).abs() <= 2 && (s.h - larger.h).abs() <= 2);
        if let Ok(Some(f)) = cam.next_frame() {
            scaled |= [1, 2].iter().any(|scale| {
                (f.w as i32 - larger.w * scale).abs() <= 4
                    && (f.h as i32 - larger.h * scale).abs() <= 4
            });
        }
        if resized && scaled {
            break;
        }
    }
    println!(
        "native_resized={resized} capture_resized={scaled} resize_ms={}",
        began.elapsed().as_millis()
    );
    let panes = resized && scaled && verify_panes(src, &mut cam, child);
    drop(cam);
    child
        .write_all(b"m")
        .map_err(|_| "self-test child unavailable")?;
    let deadline = Instant::now() + Duration::from_millis(1300);
    while src.minimized() != Some(true) && Instant::now() < deadline {
        advance(20);
    }
    let minimized = src.minimized() == Some(true);
    let requested = minimized && src.reopen();
    let deadline = Instant::now() + Duration::from_millis(1300);
    while requested
        && (src.minimized() != Some(false) || src.geometry().is_none())
        && Instant::now() < deadline
    {
        advance(20);
    }
    let reopened = requested && src.minimized() == Some(false) && src.geometry().is_some();
    let resumed =
        reopened && Camera::new(src).is_some_and(|mut camera| frame(&mut camera, 1650).is_some());
    println!("minimized={minimized} reopened={reopened} capture_resumed={resumed}");
    if !hovered || !left_hover {
        return Err("native hover missing");
    }
    if mask & 31 != 31 || downs != 2 {
        return Err("custom view did not receive exact pointer positions");
    }
    if !exact || !stationary || !routed {
        return Err("window-relative gesture failed or displaced the desktop pointer");
    }
    if !accepted || !clicked_ok || !hovered_ok || !desktop_ok {
        return Err("wrong wheel delivery, destination, direction or total travel");
    }
    if !text_sent || !visible || !changed || !returned {
        return Err("window input or redraw missing");
    }
    if !advances || !newline || !chinese {
        return Err("editor insertion point did not follow committed text and newline");
    }
    if !resized || !scaled {
        return Err("source or capture size did not follow");
    }
    if !reopened || !resumed {
        return Err("minimize / reopen failed");
    }
    if !panes {
        return Err("split scrolling or native context menu selection failed");
    }
    Ok(())
}

fn on_live_display(src: Source, home: Rect, slot: Rect, stage: &str) -> Result<(), &'static str> {
    let began = Instant::now();
    let mut at_slot = false;
    let mut returned = false;
    while began.elapsed() < Duration::from_secs(3) {
        if let Some(r) = src.geometry() {
            at_slot |= slot.contains(r.origin());
            returned = at_slot && r.origin().distance(home.origin()) <= 5;
            if returned {
                break;
            }
        }
        advance(15);
    }
    let connected = native::active(slot);
    println!(
        "{stage}_on_aux={at_slot} {stage}_returned={returned} same_display={connected} return_ms={}",
        began.elapsed().as_millis()
    );
    if !at_slot || !returned || !connected {
        return Err("stranded window was not recovered on the live display");
    }
    Ok(())
}

fn check_replacement(
    src: Source,
    home: Rect,
    slot: Rect,
    command: &mut impl Write,
    reply: &mut impl BufRead,
) -> Result<(), &'static str> {
    src.watch_replacements(home);
    if !src.place(home, Placement::Park) {
        return Err("could not move the test window again");
    }
    advance(920);
    let protected = src.geometry().is_some_and(|r| slot.contains(r.origin()));
    println!("original_protected={protected}");
    if !protected {
        return Err("active source moved unexpectedly");
    }
    command.write_all(b"n").map_err(|_| "editor unavailable")?;
    advance(200);
    src.forget();
    let mut line = String::new();
    reply.read_line(&mut line).map_err(|_| "no new window")?;
    let new = Source {
        pid: src.pid,
        window: line.trim().parse().map_err(|_| "bad replacement id")?,
    };
    if new.window == 0 || new == src {
        return Err("editor did not create a distinct window");
    }
    on_live_display(new, home, slot, "replacement")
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
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "cannot start test window")?;
    let result = (|| {
        let mut line = String::new();
        let mut reply = BufReader::new(child.stdout.take().unwrap());
        reply.read_line(&mut line).map_err(|_| "no window number")?;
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
        let screen = native::screen();
        advance(180);
        // Restrict both the pre-attach snapshot and subsequent AX lookups
        // to this child. Never relocate a user's window during --self-test.
        native::prepare_recovery(Some(src));
        let slot =
            native::arrange(Edge::Right, screen, screen).ok_or("test display unavailable")?;
        // No source has been registered yet. Simulate the OS restoring a
        // pre-existing app to a reattached virtual display.
        if !src.place(home, Placement::Park) {
            return Err("could not simulate a window stranded on reconnect");
        }
        on_live_display(src, home, slot, "reconnect")?;
        let command = child.stdin.as_mut().ok_or("missing editor pipe")?;
        src.watch_replacements(home);
        let result = verify(src, command);
        if let Some(actual) = src.geometry() {
            let _ = src.place(home.at(actual.x, actual.y), Placement::Resize);
        }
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
        check_replacement(src, home, slot, command, &mut reply)
    })();
    native::close_slot();
    advance(420);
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
