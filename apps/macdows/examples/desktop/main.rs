//! Opt-in Windows ↔ Mac test executable. The only possible source is its own
//! disposable editor. This adapter has no OS desktop mouse or keyboard injection.
//! No real user keystrokes, clipboard data or desktop screenshots are used.
#![allow(dead_code)]
#[path = "../../src/clipboard/mod.rs"]
mod clipboard;
#[cfg(windows)]
mod editor;
#[path = "../../src/media/mod.rs"]
mod media;
#[path = "../../src/native/mod.rs"]
mod native;
#[path = "../../src/platform/mod.rs"]
mod platform;
#[path = "../../src/session/mod.rs"]
mod session;
#[path = "../../src/wire/mod.rs"]
mod wire;

use macdows_core::{Edge, Point, Rect, Screen};
use native::NativeEvent;
use native::{Placement, Source, ViewState};
use platform::{Desktop, Stream, System};
use session::Activity;
use session::Session;
use std::{
    net::{Ipv4Addr, TcpStream},
    thread,
    time::{Duration, Instant},
};
use wire::{Input, Layout, Link, Msg, Video};

const MAC: bool = cfg!(target_os = "macos");
const REVERSE_TEXT: &str = "Macdows    Mac → Windows    键鼠双向使用";
fn reverse() -> bool {
    std::env::var_os("MACDOWS_TEST_REVERSE").is_some()
}
mod reverse;
#[cfg(windows)]
unsafe extern "C" {
    fn md_lab_view() -> Source;
}
const PORT: u16 = 45971;
const TEST_TEXT: &str = "Macdows    Windows → Mac    窗口可编辑  012345";

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn md_lab_init();
    fn md_lab_window() -> Source;
    fn md_lab_position(r: Rect, mode: Placement) -> i32;
    fn md_lab_text(text: *const std::ffi::c_char) -> i32;
    fn md_lab_capture(p: *mut reverse::LabPixels) -> i32;
    fn md_lab_pump();
    fn md_lab_surface(r: *mut Rect) -> i32;
    fn md_lab_edit() -> i32;
    fn md_lab_export() -> i32;
}
fn connect() -> Link {
    let ip = std::env::var("MACDOWS_TEST_IP")
        .unwrap()
        .parse::<Ipv4Addr>()
        .unwrap();
    let context = std::env::var("MACDOWS_TEST_CONTEXT").expect("missing per-run context");
    assert!(context.len() >= 32 && wire::lan(ip));
    let listener = MAC.then(|| std::net::TcpListener::bind(("0.0.0.0", PORT)).unwrap());
    let socket = if let Some(l) = &listener {
        l.set_nonblocking(true).unwrap();
        let started = Instant::now();
        eprintln!("Fixture ready");
        loop {
            if let Ok((s, addr)) = l.accept()
                && addr.ip() == ip
            {
                break s;
            }
            assert!(started.elapsed() < Duration::from_secs(25));
            thread::sleep(Duration::from_millis(20));
        }
    } else {
        TcpStream::connect_timeout(&(ip, PORT).into(), Duration::from_secs(5)).unwrap()
    };
    socket.set_nonblocking(false).unwrap();
    let prologue = format!("macdows-disposable-editor/{context}");
    let mut link = Link::open_with_context(socket, listener.as_ref(), prologue.as_bytes()).unwrap();
    link.approve();
    assert_eq!(
        link.rx.recv_timeout(Duration::from_secs(4)).unwrap(),
        Msg::Approve
    );
    link.agreed = true;
    link
}
struct LabFeed(Option<Stream>);
impl platform::Feed for LabFeed {
    fn healthy(&self) -> bool {
        self.0.as_ref().is_none_or(platform::Feed::healthy)
    }
}
struct Isolated {
    sends: bool,
    mac_window: Option<Source>,
    mac_stream: Option<(u64, Video, media::Encoder)>,
    system: System,
    #[cfg(windows)]
    editor: Option<editor::Fixture>,
    sample: Point,
    delta: Point,
    buttons: u8,
    placed: Option<(Rect, ViewState)>,
    frames: usize,
    first: Option<Instant>,
    pixels: Vec<u8>,
    hits: usize,
    commit: bool,
}
impl Isolated {
    fn new() -> Self {
        #[cfg(target_os = "macos")]
        unsafe {
            md_lab_init();
        }
        let sends = MAC == reverse();
        #[cfg(target_os = "macos")]
        let mac_window = if sends {
            Some(unsafe { md_lab_window() })
        } else {
            None
        };
        #[cfg(windows)]
        let mac_window = None;
        let s = Self {
            sends,
            mac_window,
            mac_stream: None,
            system: System::init(),
            #[cfg(windows)]
            editor: sends.then(editor::Fixture::new),
            sample: Point::new(520, 310),
            delta: Point::default(),
            buttons: 0,
            placed: None,
            frames: 0,
            first: None,
            pixels: vec![],
            hits: 0,
            commit: false,
        };
        for _ in 0..15 {
            pump();
        }
        eprintln!(
            "{} desktop {:?} unlocked={} AX={} capture={}",
            if MAC { "Mac" } else { "Windows" },
            s.screen(),
            native::unlocked(),
            platform::access(),
            platform::screen()
        );
        s
    }
    fn ours(&self) -> Source {
        #[cfg(windows)]
        {
            self.editor.as_ref().unwrap().src
        }
        #[cfg(target_os = "macos")]
        {
            self.mac_window.unwrap()
        }
    }
}
impl Desktop for Isolated {
    type Feed = LabFeed;
    fn screen(&self) -> Screen {
        self.system.screen()
    }
    // This test operates in its own in-memory cursor space with zero OS input.
    fn unlocked(&self) -> bool {
        true
    }
    fn permissions(&self) -> (bool, bool) {
        (true, self.sends)
    }
    fn sample(&self) -> (Point, u8) {
        (self.sample, self.buttons)
    }
    fn grab(&mut self) -> bool {
        true
    }
    fn delta(&mut self) -> (Point, u8) {
        (std::mem::take(&mut self.delta), self.buttons)
    }
    fn release(&mut self, p: Point) {
        self.sample = p;
    }
    fn input(&mut self, p: Point, _held: u8, action: Option<&Input>) {
        if let Some(Input::Physical(0x1e, down)) = action {
            assert!(!self.sends && self.placed.is_some());
            self.commit = !down;
            return;
        }
        assert!(
            action.is_none(),
            "input escaped the intended surface: {action:?} {p:?} in {:?}",
            self.placed
        );
        self.sample = p;
    }
    fn pick(&self, p: Point) -> Option<Source> {
        if !self.sends {
            return None;
        }
        let src = self.ours();
        src.geometry().filter(|r| r.contains(p)).map(|_| src)
    }
    fn geometry(&self, src: Source) -> Option<Rect> {
        assert_eq!(src, self.ours());
        src.geometry()
    }
    fn title(&self, src: Source) -> String {
        assert_eq!(src, self.ours());
        src.title()
    }
    fn stream(&mut self, src: Source, id: u64, video: Video) -> Self::Feed {
        assert_eq!(src, self.ours());
        #[cfg(target_os = "macos")]
        {
            self.mac_stream = Some((id, video, media::Encoder::default()));
            self.picture();
            LabFeed(None)
        }
        #[cfg(windows)]
        {
            LabFeed(Some(self.system.stream(src, id, video)))
        }
    }
    fn end_drag(&mut self, src: Source) {
        assert_eq!(src, self.ours());
        #[cfg(windows)]
        src.end_drag();
    }
    fn place(&mut self, src: Source, r: Rect, mode: Placement) -> bool {
        assert_eq!(src, self.ours());
        #[cfg(windows)]
        {
            src.place(r, mode)
        }
        #[cfg(target_os = "macos")]
        {
            unsafe { md_lab_position(r, mode) != 0 }
        }
    }
    fn target(&mut self, src: Source, p: Point, held: u8, i: Option<&Input>) -> bool {
        assert_eq!(src, self.ours());
        // No clipboard actions or shortcuts, only this run's known test text.
        assert!(match i {
            Some(Input::Text(s)) => s == "AppKit" || s == TEST_TEXT || s == REVERSE_TEXT,
            None | Some(Input::Button(0, _) | Input::Scroll(_, _)) => true,
            _ => false,
        });
        if i.is_some() {
            self.hits += 1;
        }
        #[cfg(windows)]
        {
            let sent = self.system.target(src, p, held, i);
            // The fixture shares its UI thread with the session. Dispatch
            // queued clicks so the edit receives focus before a commit in
            // the same batch. Real applications run their own message loop.
            if matches!(i, Some(Input::Button(..))) {
                editor::pump();
            }
            sent
        }
        #[cfg(target_os = "macos")]
        {
            let _ = (p, held);
            if let Some(Input::Text(text)) = i {
                let c = std::ffi::CString::new(text.as_str()).unwrap();
                assert_ne!(unsafe { md_lab_text(c.as_ptr()) }, 0);
                self.picture();
            }
            true
        }
    }
    fn hover(&mut self, src: Source, _: Point) {
        assert_eq!(src, self.ours());
    }
    fn hover_state(&mut self, src: Source, _: bool) {
        assert_eq!(src, self.ours());
    }
    fn forget(&mut self, src: Source) {
        assert_eq!(src, self.ours());
        self.mac_stream = None;
        src.forget();
    }
    fn hit(&self, p: Point) -> bool {
        let hit = self.system.hit(p);
        eprintln!("surface hit {p:?} in {:?} => {hit}", self.placed);
        hit
    }
    fn show(&mut self, r: Rect, phase: ViewState, title: &str) {
        assert!(!self.sends);
        self.placed = Some((r, phase));
        self.system.show(r, phase, title);
    }
    fn image(&mut self, f: &media::Frame) {
        assert!(!self.sends);
        #[cfg(target_os = "macos")]
        assert!(
            f.w >= 675 && f.w <= 750 && f.h > 400 && f.h <= 460,
            "incorrect DPI crop {} x {}",
            f.w,
            f.h
        );
        self.frames += 1;
        if self.first.is_none() {
            eprintln!("first image {} × {}", f.w, f.h);
            self.first = Some(Instant::now());
        }
        self.pixels.clone_from(f.pixels.as_ref());
        self.system.image(f);
    }
    fn hide(&mut self, clear: bool) {
        assert!(!self.sends);
        self.placed = None;
        self.system.hide(clear);
    }
    fn minimize(&mut self) {
        panic!("unexpected minimize")
    }
}
fn pump() {
    #[cfg(windows)]
    {
        native::poll();
        thread::sleep(Duration::from_millis(2));
    }
    #[cfg(target_os = "macos")]
    unsafe {
        md_lab_pump();
    }
}
type Lab = Session<Isolated>;
// Simulate the keyboard on the driver and the input method on the viewer.
// Neither endpoint injects keyboard events into a desktop in this test.
fn synthetic_key(s: &mut Lab) {
    for b in [1, 0] {
        s.event(NativeEvent {
            transfer: None,
            view: false,
            kind: native::PHYSICAL,
            a: if MAC { 0 } else { 0x1e },
            b,
            p: Point::default(),
            text: String::new(),
            at: Instant::now(),
        });
    }
}
fn simulate_commit(s: &mut Lab) {
    if std::mem::take(&mut s.d.commit) {
        s.event(NativeEvent {
            transfer: None,
            view: true,
            kind: native::TEXT,
            a: 0,
            b: 0,
            p: Point::default(),
            text: if MAC { TEST_TEXT } else { REVERSE_TEXT }.into(),
            at: Instant::now(),
        });
    }
}
fn run_until(s: &mut Lab, timeout: u64, exit: impl Fn(&Lab) -> bool) {
    let t = Instant::now();
    loop {
        pump();
        assert!(s.step(), "disconnected unexpectedly");
        simulate_commit(s);
        if exit(s) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_millis(timeout),
            "timeout {:?} {:?}",
            s.status(),
            s.d.placed
        );
    }
}
fn run_ms(s: &mut Lab, n: u64) {
    let t = Instant::now();
    run_until(s, n + 4000, |_| t.elapsed() >= Duration::from_millis(n));
}
fn main() {
    #[cfg(target_os = "macos")]
    if let Some(p) = std::env::var_os("MACDOWS_TEST_WORK") {
        std::env::set_current_dir(p).unwrap();
    }
    let mut s = Lab::new(
        Isolated::new(),
        connect(),
        Layout {
            options: Default::default(),
            mac: Edge::Right,
            revision: 1,
        },
        MAC,
    );
    run_until(&mut s, 4500, |s| s.status().ready);
    if reverse() {
        reverse::run(&mut s);
    } else {
        run(&mut s);
    }
    eprintln!("end to end editor test OK");
}

#[cfg(windows)]
fn run(s: &mut Lab) {
    let src = s.d.ours();
    let surface = s.d.screen();
    let r = src.geometry().unwrap();
    let pos = |x: i32| Point::new(x, 712);
    let place = |x: i32| r.at(x - 270, 692);
    let start = surface.w - 484;
    assert!(src.place(place(start), Placement::Follow));
    pump();
    s.d.sample = pos(start);
    s.d.buttons = 1;
    run_ms(s, 50);
    let start_time = Instant::now();
    for n in 0..14 {
        let x = start + 28 * (n + 1);
        assert!(src.place(place(x), Placement::Follow));
        s.d.sample = pos(x);
        run_ms(s, 9);
    }
    run_until(s, 1000, |x| x.status().windows.iter().any(|w| w.outgoing));
    run_ms(s, 420);
    let edge = surface.w - 1;
    assert!(src.place(place(edge), Placement::Follow));
    s.d.sample = pos(edge);
    run_until(s, 1000, |x| x.status().activity == Activity::Driving);
    for _ in 0..20 {
        s.d.delta = Point::new(42, 1);
        run_ms(s, 8);
    }
    s.d.buttons = 0;
    run_until(s, 3000, |_| {
        src.geometry().is_some_and(|r| r.x >= surface.w)
    });
    eprintln!(
        "real editor outside source display {:?}, elapsed {:?}",
        src.geometry(),
        start_time.elapsed()
    );
    run_until(s, 1800, |s| s.d.editor.as_ref().unwrap().text() == "AppKit");
    assert_eq!(s.status().activity, Activity::Driving);
    eprintln!("AppKit commit reached the original editor exactly once");
    s.d.delta = Point::new(0, 145);
    run_ms(s, 40);
    s.d.buttons = 1;
    run_ms(s, 50);
    s.d.buttons = 0;
    run_ms(s, 40);
    let then = Instant::now();
    synthetic_key(s);
    run_until(s, 2400, |s| {
        s.d.editor.as_ref().unwrap().text().contains(TEST_TEXT)
    });
    eprintln!(
        "second commit after {:?}, {} inputs",
        then.elapsed(),
        s.d.hits
    );
    assert!(src.geometry().unwrap().x >= surface.w);
    run_ms(s, 700);
    s.d.delta = Point::new(0, -145);
    run_ms(s, 60);
    s.d.buttons = 1;
    run_ms(s, 50);
    for _ in 0..19 {
        s.d.delta = Point::new(-42, 0);
        run_ms(s, 10);
    }
    run_until(s, 1500, |_| src.geometry().is_some_and(|r| r.x < surface.w));
    s.d.delta = Point::new(-180, 0);
    run_ms(s, 100);
    s.d.sample = Point::new(775, 254);
    run_ms(s, 80);
    s.d.buttons = 0;
    run_until(s, 1200, |s| s.status().windows.iter().all(|w| !w.outgoing));
    let arrived = src.geometry().unwrap();
    eprintln!("editor arrived back at {arrived:?}");
    assert!(arrived.contains(Point::new(775, 254)));
    let text = s.d.editor.as_ref().unwrap().text();
    assert_eq!(text.matches(TEST_TEXT).count(), 1);
    assert_eq!(text.matches("AppKit").count(), 1);
    // The Mac closes the test link after observing the NSWindow disappear.
    let finishing = Instant::now();
    while s.step() {
        pump();
        assert!(finishing.elapsed() < Duration::from_secs(3));
    }
}
#[cfg(target_os = "macos")]
fn run(s: &mut Lab) {
    let mut transit = false;
    let mut dropped = None;
    let mut baseline = vec![];
    let mut edited = false;
    let mut saved = false;
    let mut restored = false;
    let start = Instant::now();
    loop {
        pump();
        if !s.step() {
            break;
        }
        simulate_commit(s);
        assert!(start.elapsed() < Duration::from_secs(14));
        let mut rect = Rect::default();
        let state = unsafe { md_lab_surface(&mut rect) };
        assert!(state >= 0, "unexpected NSWindow title bar");
        if !transit && state == 1 {
            transit = true;
            eprintln!(
                "native split window at {rect:?}, elapsed {:?}",
                start.elapsed()
            );
        }
        if dropped.is_none()
            && state == 2
            && s.d
                .placed
                .is_some_and(|(_, phase)| phase == ViewState::Drop)
        {
            dropped = Some(Instant::now());
            eprintln!("borderless NSWindow at {rect:?}");
        }
        if let Some(t) = dropped {
            if t.elapsed() > Duration::from_millis(210) && !edited {
                baseline = s.d.pixels.clone();
                while native::next_event().is_some() {}
                let result = unsafe { md_lab_edit() };
                assert_eq!(result, 2, "the AppKit test window must have focus");
                // Consume only our own synthetic events before the AppKit loop runs again.
                let mut buttons = Vec::new();
                let mut commits = 0;
                while let Some(ev) = native::next_event() {
                    if !ev.view {
                        continue;
                    }
                    if ev.kind == native::RELAY_BUTTON {
                        assert!(rect.contains(ev.p));
                        buttons.push((ev.a, ev.b));
                        s.event(ev);
                    } else if ev.kind == native::TEXT {
                        assert_eq!(ev.text, "AppKit");
                        commits += 1;
                        s.event(ev);
                    }
                }
                assert_eq!(buttons, [(0, 1), (0, 0)], "expected a single relayed click");
                assert_eq!(commits, 1);
                assert_eq!(s.status().activity, Activity::Receiving);
                eprintln!("AppKit relayed one click and one commit without taking control");
                edited = true;
            }
            if !saved && t.elapsed() > Duration::from_millis(1050) {
                let changed =
                    s.d.pixels
                        .iter()
                        .zip(&baseline)
                        .filter(|(a, b)| a != b)
                        .count();
                eprintln!(
                    "changed editor bytes displayed: {changed}, frames received {} after {:?}",
                    s.d.frames,
                    t.elapsed()
                );
                assert!(changed > 250);
                saved = unsafe { md_lab_export() } == 1;
                assert!(saved);
            }
            if saved && state == 0 && s.status().windows.iter().all(|w| w.outgoing) {
                restored = true;
                break;
            }
        }
    }
    assert!(transit && saved && restored);
}
