//! Production desktop adapter. Session tests supply a pair of isolated desktops,
//! so their simulated keys cannot reach applications on the developer's machines.
use crate::{
    media::{Encoder, Frame},
    native::{self, Camera, Placement, Source, ViewState},
    wire::{Input, Video},
};
use macdows_core::{Edge, Point, Rect, Screen};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(windows)]
#[path = "recovery.rs"]
pub mod recovery;
#[cfg(windows)]
mod imp {
    pub fn access() -> bool {
        true
    }
    pub fn screen() -> bool {
        true
    }
    pub fn settings(_: bool) {}
}
#[cfg(target_os = "macos")]
mod imp {
    unsafe extern "C" {
        fn md_access() -> i32;
        fn md_screen() -> i32;
        fn md_request_screen();
        fn md_request_access();
    }
    pub fn access() -> bool {
        unsafe { md_access() != 0 }
    }
    pub fn screen() -> bool {
        unsafe { md_screen() != 0 }
    }
    pub fn settings(video: bool) {
        unsafe {
            if video {
                md_request_screen()
            } else {
                md_request_access()
            }
        }
        let pane = if video {
            "ScreenCapture"
        } else {
            "Accessibility"
        };
        let _ = std::process::Command::new("/usr/bin/open")
            .arg(format!(
                "x-apple.systempreferences:com.apple.preference.security?Privacy_{pane}"
            ))
            .status();
    }
}
pub use imp::*;

pub trait Feed {
    fn healthy(&self) -> bool;
}
struct Monitor {
    stopped: AtomicBool,
    alive: AtomicU64,
    start: Instant,
}
impl Monitor {
    fn now(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
}
pub struct Stream(Arc<Monitor>);
impl Drop for Stream {
    fn drop(&mut self) {
        self.0.stopped.store(true, Ordering::Release);
    }
}
impl Feed for Stream {
    fn healthy(&self) -> bool {
        !self.0.stopped.load(Ordering::Acquire)
            && self
                .0
                .now()
                .saturating_sub(self.0.alive.load(Ordering::Acquire))
                < 3500
    }
}
impl Stream {
    fn idle() -> Self {
        Self(Arc::new(Monitor {
            stopped: AtomicBool::new(false),
            alive: AtomicU64::new(0),
            start: Instant::now(),
        }))
    }
    fn start(src: Source, id: u64, video: Video) -> Self {
        let work = Self::idle();
        let status = work.0.clone();
        thread::spawn(move || {
            capture(Camera::new(src), id, video, &status);
            status.stopped.store(true, Ordering::Release);
        });
        work
    }
}
// ScreenCaptureKit startup is relatively expensive. Once a genuine title
// drag is approaching the seam, prepare just that window on the capture
// thread. This thread has no video channel until the user crosses the edge.
#[cfg(target_os = "macos")]
struct PreparedCapture {
    src: Source,
    created: Instant,
    start: std::sync::mpsc::Sender<(u64, Video, Arc<Monitor>)>,
}
#[cfg(target_os = "macos")]
impl PreparedCapture {
    fn new(src: Source) -> Self {
        let (start, rx) = std::sync::mpsc::channel();
        let prepared = Self {
            src,
            created: Instant::now(),
            start,
        };
        thread::spawn(move || {
            let camera = Camera::new(src);
            if let Ok((id, video, status)) = rx.recv_timeout(Duration::from_millis(900)) {
                if !status.stopped.load(Ordering::Acquire) {
                    capture(camera.or_else(|| Camera::new(src)), id, video, &status);
                }
                status.stopped.store(true, Ordering::Release);
            }
        });
        prepared
    }
    fn use_for(self, src: Source, id: u64, video: &Video) -> Option<Stream> {
        if self.src != src || self.created.elapsed() >= Duration::from_millis(700) {
            return None;
        }
        let work = Stream::idle();
        self.start.send((id, video.clone(), work.0.clone())).ok()?;
        Some(work)
    }
}
fn capture(camera: Option<Camera>, id: u64, video: Video, status: &Monitor) {
    let Some(mut cam) = camera else {
        return;
    };
    let mut encoder = Encoder::default();
    let mut failed = 0;
    let mut first = true;
    let mut changed = Instant::now();
    while !status.stopped.load(Ordering::Acquire) {
        let cycle = Instant::now();
        status.alive.store(status.now(), Ordering::Release);
        if first && status.now() > 3000 {
            break;
        }
        if !video.ready() {
            thread::sleep(Duration::from_millis(2));
            continue;
        }
        let delay = match cam.next_frame() {
            Err(()) => {
                failed += 1;
                if failed >= 5 {
                    break;
                }
                20
            }
            Ok(None) => 5,
            Ok(Some(frame)) => {
                failed = 0;
                encoder.set_pressure(video.pressure());
                match encoder.encode(&frame) {
                    Ok(Some(packet)) => {
                        if status.stopped.load(Ordering::Acquire) || !video.push(id, packet) {
                            break;
                        }
                        first = false;
                        changed = Instant::now();
                    }
                    Err(_) => break,
                    Ok(None) => {}
                }
                16
            }
        };
        if !first
            && changed.elapsed() >= Duration::from_millis(195)
            && video.idle()
            && let Some(patch) = encoder.refine()
            && !video.push(id, patch)
        {
            break;
        }
        if let Some(time) = Duration::from_millis(delay).checked_sub(cycle.elapsed()) {
            thread::sleep(time);
        }
    }
}

pub trait Desktop {
    type Feed: Feed;
    fn screen(&self) -> Screen;
    fn unlocked(&self) -> bool;
    fn permissions(&self) -> (bool, bool);
    fn arrange(&mut self, _edge: Edge, _here: Screen, _peer: Screen) -> Option<Rect> {
        None
    }
    fn active(&self, _expected: Rect) -> bool {
        true
    }
    fn borrowed(&self) -> bool {
        false
    }
    fn return_cursor(&mut self, _p: Point) {}
    fn close_slot(&mut self) {}
    fn sample(&self) -> (Point, u8);
    fn view_motion(&self, _age: Duration) -> Option<bool> {
        None
    }
    fn grab(&mut self) -> bool;
    fn continuous_pointer(&self) -> bool {
        false
    }
    fn direct_begin(&mut self, _src: Source, _point: Point) -> bool {
        false
    }
    fn direct_end(&mut self) -> bool {
        true
    }
    fn over_source(&self, _src: Source, _point: Point) -> bool {
        false
    }
    fn frame_hit(&self, _src: Source, _local: Point) -> bool {
        false
    }
    fn delta(&mut self) -> (Point, u8);
    fn release(&mut self, p: Point);
    fn input(&mut self, p: Point, held: u8, action: Option<&Input>);

    fn pick(&self, p: Point) -> Option<Source>;
    fn geometry(&self, src: Source) -> Option<Rect>;
    fn minimized(&self, src: Source) -> Option<bool> {
        self.geometry(src).map(|_| false)
    }
    fn source_scale(&self, _src: Source) -> i32 {
        self.screen().scale
    }
    fn minimize_source(&mut self, _src: Source) -> bool {
        false
    }
    fn close_source(&mut self, _src: Source) -> bool {
        false
    }
    fn reopen(&mut self, _src: Source) -> bool {
        false
    }
    fn title(&self, src: Source) -> String;
    fn shape(&self, _src: Source, _p: Point) -> u8 {
        0
    }
    fn view_shape(&mut self, _shape: u8) {}
    fn view_caret(&mut self, _r: Rect) {}
    fn read_caret(&mut self, _src: Source) -> Option<mpsc::Receiver<Rect>> {
        None
    }
    fn prepare_capture(&mut self, _src: Source) {}
    fn cancel_capture(&mut self) {}
    fn stream(&mut self, src: Source, id: u64, video: Video) -> Self::Feed;
    fn protect(&mut self, _src: Source, _home: Rect) -> bool {
        true
    }
    fn protected(&mut self) -> bool {
        true
    }
    fn end_drag(&mut self, src: Source);
    fn moving(&self, _src: Source) -> bool {
        false
    }
    fn place(&mut self, src: Source, r: Rect, mode: Placement) -> bool;
    fn target(&mut self, src: Source, p: Point, held: u8, input: Option<&Input>) -> bool;
    // The source desktop is free only if its own cursor isn't currently
    // driving the peer, or receiving a different stream of remote events.
    fn target_local(&mut self, src: Source, p: Point, held: u8, input: Option<&Input>) -> bool {
        self.target(src, p, held, input)
    }
    fn hover(&mut self, src: Source, p: Point);
    fn hover_state(&mut self, src: Source, keep: bool);
    fn forget(&mut self, src: Source);

    fn hit(&self, p: Point) -> bool;
    fn show(&mut self, r: Rect, phase: ViewState, title: &str);
    fn image(&mut self, f: &Frame);
    fn hide(&mut self, clear: bool);
    fn focus_view(&mut self, _p: Point) {}
    fn end_edit(&mut self, _src: Source) {}
    fn view_focused(&self) -> bool {
        true
    }
    fn minimize(&mut self);
}

// AX/MSAA are cross-process calls. One slow provider must never block
// input or pile up work. Each click can discard its own pending reply.
struct CaretJob {
    src: Source,
    requested: Instant,
    reply: mpsc::SyncSender<Rect>,
}
fn caret_worker() -> Option<mpsc::SyncSender<CaretJob>> {
    let (tx, rx) = mpsc::sync_channel::<CaretJob>(1);
    thread::Builder::new()
        .name("caret".into())
        .spawn(move || {
            while let Ok(job) = rx.recv() {
                if job.requested.elapsed() < Duration::from_millis(80)
                    && let Some(r) = native::read_caret(job.src)
                {
                    let _ = job.reply.try_send(r);
                }
            }
        })
        .ok()?;
    Some(tx)
}
pub struct System {
    caret: Option<mpsc::SyncSender<CaretJob>>,
    #[cfg(target_os = "macos")]
    prepared: Option<PreparedCapture>,
    #[cfg(windows)]
    guard: Option<recovery::Guard>,
}
impl System {
    pub fn init() -> Self {
        native::init();
        Self {
            caret: None,
            #[cfg(target_os = "macos")]
            prepared: None,
            #[cfg(windows)]
            guard: None,
        }
    }
}
impl Drop for System {
    fn drop(&mut self) {
        native::shutdown();
    }
}

fn command(input: Option<&Input>) -> (i32, i32, i32, &str) {
    match input {
        None => (native::MOVE, 0, 0, ""),
        Some(Input::Physical(scan, down)) => (native::PHYSICAL, *scan as i32, *down as i32, ""),
        Some(Input::Text(s)) => (native::TEXT, 0, 0, s),
        Some(Input::Key(k, m)) => (native::KEY, *k as i32, *m as i32, ""),
        Some(Input::Button(n, b)) => (native::BUTTON, *n as i32, *b as i32, ""),
        Some(Input::Scroll(y, x)) => (native::SCROLL, *y, *x, ""),
    }
}
impl Desktop for System {
    type Feed = Stream;
    fn screen(&self) -> Screen {
        native::screen()
    }
    fn unlocked(&self) -> bool {
        native::unlocked()
    }
    fn permissions(&self) -> (bool, bool) {
        (access(), screen())
    }
    fn arrange(&mut self, edge: Edge, here: Screen, peer: Screen) -> Option<Rect> {
        #[cfg(target_os = "macos")]
        native::prepare_recovery(None);
        native::arrange(edge, here, peer)
    }
    fn active(&self, expected: Rect) -> bool {
        native::active(expected)
    }
    fn borrowed(&self) -> bool {
        native::borrowed()
    }
    fn return_cursor(&mut self, p: Point) {
        native::return_cursor(p)
    }
    fn close_slot(&mut self) {
        native::close_slot()
    }
    fn sample(&self) -> (Point, u8) {
        (native::pointer(), native::buttons())
    }
    #[cfg(windows)]
    fn view_motion(&self, age: Duration) -> Option<bool> {
        native::view_motion(age)
    }
    fn grab(&mut self) -> bool {
        native::start_pad()
    }
    fn continuous_pointer(&self) -> bool {
        native::continuous_pointer()
    }
    fn direct_begin(&mut self, src: Source, point: Point) -> bool {
        native::direct_begin(src, point)
    }
    fn direct_end(&mut self) -> bool {
        native::direct_end()
    }
    fn over_source(&self, src: Source, point: Point) -> bool {
        native::over_source(src, point)
    }
    #[cfg(windows)]
    fn frame_hit(&self, src: Source, local: Point) -> bool {
        native::frame_hit(src, local)
    }
    fn delta(&mut self) -> (Point, u8) {
        (native::delta(), native::driven_buttons())
    }
    fn release(&mut self, p: Point) {
        native::stop_pad(p)
    }
    fn input(&mut self, p: Point, held: u8, action: Option<&Input>) {
        match action {
            Some(Input::Physical(scan, down)) => native::physical(*scan, *down),
            // Committed text and editing commands require a specific source.
            Some(Input::Text(_) | Input::Key(_, _)) => {}
            _ => {
                let (kind, a, b, _) = command(action);
                native::mouse(p, kind, a, b, held);
                #[cfg(windows)]
                if kind == native::SCROLL && a != 0 && b != 0 {
                    native::mouse(p, kind, 0, b, held);
                }
            }
        }
    }
    fn pick(&self, p: Point) -> Option<Source> {
        native::pick(p)
    }
    fn geometry(&self, src: Source) -> Option<Rect> {
        src.geometry()
    }
    fn minimized(&self, src: Source) -> Option<bool> {
        src.minimized()
    }
    fn source_scale(&self, src: Source) -> i32 {
        src.scale()
    }
    fn minimize_source(&mut self, src: Source) -> bool {
        src.minimize()
    }
    fn close_source(&mut self, src: Source) -> bool {
        src.close()
    }
    fn reopen(&mut self, src: Source) -> bool {
        src.reopen()
    }
    fn title(&self, src: Source) -> String {
        src.title()
    }
    fn shape(&self, src: Source, p: Point) -> u8 {
        native::shape(src, p)
    }
    fn view_caret(&mut self, r: Rect) {
        native::view_caret(r);
    }
    fn read_caret(&mut self, src: Source) -> Option<mpsc::Receiver<Rect>> {
        if self.caret.is_none() {
            self.caret = caret_worker();
        }
        let (reply, rx) = mpsc::sync_channel(1);
        self.caret
            .as_ref()?
            .try_send(CaretJob {
                src,
                requested: Instant::now(),
                reply,
            })
            .ok()?;
        Some(rx)
    }
    fn view_shape(&mut self, shape: u8) {
        native::view_shape(shape)
    }
    #[cfg(target_os = "macos")]
    fn prepare_capture(&mut self, src: Source) {
        if self.prepared.as_ref().is_none_or(|p| p.src != src) {
            self.prepared = Some(PreparedCapture::new(src));
        }
    }
    #[cfg(target_os = "macos")]
    fn cancel_capture(&mut self) {
        self.prepared = None;
    }
    fn stream(&mut self, src: Source, id: u64, video: Video) -> Stream {
        #[cfg(target_os = "macos")]
        if let Some(stream) = self
            .prepared
            .take()
            .and_then(|p| p.use_for(src, id, &video))
        {
            return stream;
        }
        Stream::start(src, id, video)
    }
    #[cfg(windows)]
    fn protect(&mut self, src: Source, home: Rect) -> bool {
        self.guard = recovery::Guard::start(src, home);
        self.guard.is_some()
    }
    #[cfg(target_os = "macos")]
    fn protect(&mut self, src: Source, home: Rect) -> bool {
        src.watch_replacements(home);
        true
    }
    #[cfg(windows)]
    fn protected(&mut self) -> bool {
        self.guard.as_mut().is_some_and(|g| g.running())
    }
    fn end_drag(&mut self, src: Source) {
        src.end_drag()
    }
    fn moving(&self, src: Source) -> bool {
        src.moving()
    }
    fn place(&mut self, src: Source, r: Rect, mode: Placement) -> bool {
        src.place(r, mode)
    }
    fn target(&mut self, src: Source, p: Point, held: u8, input: Option<&Input>) -> bool {
        let (k, a, b, text) = command(input);
        src.target(p, k, a, b, held, text)
    }
    fn target_local(&mut self, src: Source, p: Point, held: u8, input: Option<&Input>) -> bool {
        let (k, a, b, text) = command(input);
        src.local_target(p, k, a, b, held, text)
    }
    fn hover(&mut self, src: Source, p: Point) {
        src.local_target(p, native::MOVE, 0, 0, 0, "");
    }
    fn hover_state(&mut self, src: Source, keep: bool) {
        src.hover_state(keep);
    }
    fn forget(&mut self, src: Source) {
        src.forget();
        #[cfg(windows)]
        {
            self.guard.take();
        }
    }
    fn hit(&self, p: Point) -> bool {
        native::view_at(p)
    }
    fn show(&mut self, r: Rect, phase: ViewState, title: &str) {
        native::display(r, phase, title)
    }
    fn image(&mut self, f: &Frame) {
        native::image(&f.pixels, f.w as i32, f.h as i32, f.dirty)
    }
    fn hide(&mut self, clear: bool) {
        if clear {
            native::hide()
        } else {
            native::conceal()
        }
    }
    fn focus_view(&mut self, p: Point) {
        native::focus_view(p)
    }
    #[cfg(windows)]
    fn end_edit(&mut self, src: Source) {
        native::end_edit(src)
    }
    fn view_focused(&self) -> bool {
        native::view_focused()
    }
    fn minimize(&mut self) {
        native::minimize()
    }
}
