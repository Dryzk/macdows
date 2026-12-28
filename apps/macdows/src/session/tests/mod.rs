//! Two real encrypted endpoints, deterministic desktop adapters. No simulated
//! keystrokes, movements or frames leave the test process.

use super::*;
use crate::{
    media::{Encoder, Frame},
    native::Shot,
    wire::{Video, tests::paired},
};
use std::sync::atomic::{AtomicBool, Ordering};

mod crossing;
mod direct_input;
mod drag;
mod handoff;
mod lifecycle;
mod multiple;
mod text_input;
mod trackpad;
mod window_state;

const WINDOW: Source = Source {
    window: 91,
    pid: 14,
};
const SECOND: Source = Source {
    window: 92,
    pid: 14,
};
const WIN: Screen = Screen {
    w: 2560,
    h: 1440,
    scale: 1250,
    work: Rect::new(0, 0, 2560, 1392),
};
const MACBOOK: Screen = Screen {
    w: 1470,
    h: 956,
    scale: 1000,
    work: Rect::new(0, 34, 1470, 846),
};
const EDITOR: Rect = Rect::new(290, 220, 610, 360);
const ZERO: Point = Point::new(0, 0);
struct Live(Arc<AtomicBool>);
impl Feed for Live {
    fn healthy(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

// A decoded frame may arrive before the first Place message. Native
// surfaces retain their backing image even when temporarily concealed.
struct SavedSurface {
    visible: Option<(Rect, ViewState)>,
    frames: usize,
}

struct Mock {
    s: Screen,
    hardware: Point,
    delay_move: bool,
    buttons: u8,
    relative: Point,
    captured: bool,
    injected: u8,
    keyboard: Vec<Input>,
    targets: Vec<(Point, u8, Option<Input>)>,
    hover_events: Vec<Option<Point>>,
    renewals: usize,
    foreground: Option<Rect>,
    previous: Option<Rect>,
    target_windows: Vec<Source>,
    refuse_down: Option<Source>,
    selected: u64,
    surfaces: std::collections::HashMap<u64, SavedSurface>,
    motion: Option<Grab>,
    visible: Option<(Rect, ViewState)>,
    frames: usize,
    moves: Vec<(Rect, Placement)>,
    video: bool,
    access: bool,
    live: Arc<AtomicBool>,
    locked: bool,
    refuse_park: bool,
    wait_video: bool,
    actions: Vec<(Point, u8, Option<Input>)>,
    direct: bool,
    focus_requests: Vec<Point>,
    focus_pending: bool,
    ended_edits: usize,
    continuous: bool,
    controller: bool,
    native_content: bool,
    native_caption: bool,
    mouse_move: Option<bool>,
    covered: bool,
    attached: bool,
    borrowed: bool,
    resumed: usize,
    native_move: bool,
    source_mini: bool,
    close_attempts: usize,
    hidden_close: Option<Source>,
    veto: bool,
    minimizations: usize,
    defer_minimize: bool,
    reopenings: u32,
    source_dpi: Option<i32>,
    minimum: Option<Point>,
    refuse_reopen: bool,
    slot_closed: bool,
    shape: u8,
    source_caret: Option<Rect>,
    view_carets: Vec<Rect>,
    caret_reads: usize,
    primed: bool,
    preparations: u32,
    reused: u32,
}

impl Mock {
    fn new(mac: bool) -> Self {
        Self {
            s: if mac { MACBOOK } else { WIN },
            hardware: Point::new(553, 414),
            delay_move: false,
            buttons: 0,
            relative: ZERO,
            captured: false,
            injected: 0,
            keyboard: vec![],
            targets: vec![],
            hover_events: vec![],
            renewals: 0,
            foreground: Some(EDITOR),
            previous: None,
            target_windows: vec![],
            refuse_down: None,
            selected: 0,
            surfaces: Default::default(),
            motion: None,
            visible: None,
            frames: 0,
            moves: vec![],
            video: true,
            access: true,
            live: Arc::new(AtomicBool::new(true)),
            locked: false,
            refuse_park: false,
            wait_video: false,
            actions: vec![],
            direct: false,
            focus_requests: Vec::new(),
            focus_pending: false,
            ended_edits: 0,
            continuous: false,
            controller: false,
            native_content: false,
            native_caption: false,
            mouse_move: None,
            covered: false,
            attached: true,
            borrowed: false,
            resumed: 0,
            native_move: false,
            source_mini: false,
            close_attempts: 0,
            hidden_close: None,
            veto: false,
            minimizations: 0,
            defer_minimize: false,
            reopenings: 0,
            source_dpi: None,
            minimum: None,
            refuse_reopen: false,
            slot_closed: false,
            shape: 0,
            source_caret: None,
            view_carets: Vec::new(),
            caret_reads: 0,
            primed: false,
            preparations: 0,
            reused: 0,
        }
    }

    fn move_window(&mut self, p: Point) {
        if let Some(g) = self.motion {
            self.foreground = Some(g.under(p));
        }
        self.hardware = p;
    }
}

fn frame(id: u64, video: &Video) {
    let (w, h) = (120, 68);
    let data = vec![215; w * h * 4];
    let bytes = Encoder::default()
        .encode(&Shot {
            bytes: &data,
            w,
            h,
            stride: w * 4,
        })
        .unwrap()
        .unwrap();
    assert!(video.push(id, bytes));
}

impl Desktop for Mock {
    type Feed = Live;
    fn screen(&self) -> Screen {
        self.s
    }

    fn permissions(&self) -> (bool, bool) {
        (self.access, self.video)
    }

    fn unlocked(&self) -> bool {
        !self.locked
    }

    fn sample(&self) -> (Point, u8) {
        (self.hardware, self.buttons | self.injected)
    }

    fn active(&self, _: Rect) -> bool {
        self.attached
    }

    fn focus_view(&mut self, p: Point) {
        self.focus_requests.push(p);
    }

    fn end_edit(&mut self, src: Source) {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        self.ended_edits += 1;
    }

    fn view_focused(&self) -> bool {
        !self.focus_pending
    }

    fn borrowed(&self) -> bool {
        self.borrowed
    }

    fn return_cursor(&mut self, p: Point) {
        self.hardware = p;
    }

    fn close_slot(&mut self) {
        self.slot_closed = true;
    }

    fn moving(&self, src: Source) -> bool {
        self.native_move && src == WINDOW
    }

    fn context_release(&mut self, src: Source, local: Point) -> (bool, Option<Point>) {
        let r = self.geometry(src).unwrap();
        let at = Point::new(r.x + local.x, r.y + local.y);
        if !self.over_source(src, at) || self.buttons != 0 {
            return (false, None);
        }
        let sent = self.target(src, local, 0, Some(&Input::Button(1, false)));
        assert!(sent && self.direct_begin(src, at));
        (true, Some(at))
    }

    fn direct_begin(&mut self, src: Source, p: Point) -> bool {
        assert!(self.captured && !self.direct && self.over_source(src, p));
        self.hardware = p;
        self.direct = true;
        true
    }

    fn continuous_pointer(&self) -> bool {
        self.continuous && self.captured
    }

    fn native_content(&self, _: Source) -> bool {
        self.native_content
    }

    fn controller_pointer(&self) -> bool {
        self.controller
    }

    fn view_motion(&self, _age: Duration) -> Option<bool> {
        self.mouse_move
    }

    fn direct_end(&mut self) -> bool {
        assert!(self.captured && self.direct);
        self.direct = false;
        self.resumed += 1;
        true
    }

    fn over_source(&self, src: Source, p: Point) -> bool {
        self.attached && !self.covered && self.geometry(src).is_some_and(|r| r.contains(p))
    }

    fn frame_hit(&self, src: Source, p: Point) -> bool {
        // Half of the top strip is a real caption. The rest is a client tab.
        self.native_caption && src == WINDOW && p.y < self.s.px(34) && p.x < EDITOR.w / 2
    }

    fn grab(&mut self) -> bool {
        assert!(!self.captured);
        self.captured = true;
        true
    }

    fn delta(&mut self) -> (Point, u8) {
        assert!(self.captured);
        (std::mem::take(&mut self.relative), self.buttons)
    }

    fn release(&mut self, p: Point) {
        assert!(self.captured);
        self.captured = false;
        self.direct = false;
        self.hardware = p;
    }

    fn input(&mut self, p: Point, held: u8, action: Option<&Input>) {
        self.actions.push((p, held, action.cloned()));
        match action {
            None if self.delay_move => (),
            None => self.move_window(p),
            Some(Input::Button(0, true)) => {
                if let Some(r) = self.foreground
                    && r.contains(p)
                    && p.y - r.y < 40
                {
                    self.motion = Some(Grab::new(r, p));
                }
            }
            Some(Input::Button(0, false)) => self.motion = None,
            Some(Input::Text(_) | Input::Key(_, _) | Input::Physical(..)) => {
                self.keyboard.push(action.unwrap().clone())
            }
            _ => {}
        }
        self.injected = held;
    }

    fn pick(&self, p: Point) -> Option<Source> {
        self.foreground
            .is_some_and(|r| r.contains(p) && p.y - r.y < 50)
            .then_some(if self.previous.is_some() {
                SECOND
            } else {
                WINDOW
            })
    }

    fn geometry(&self, src: Source) -> Option<Rect> {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        if src == WINDOW && self.previous.is_some() {
            return self.previous;
        }
        self.foreground.filter(|_| !self.source_mini)
    }

    fn minimized(&self, src: Source) -> Option<bool> {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        if src == WINDOW && self.previous.is_some() {
            return Some(false);
        }
        self.foreground.map(|_| self.source_mini)
    }

    fn source_scale(&self, src: Source) -> i32 {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        self.source_dpi.unwrap_or(self.s.scale)
    }

    fn close_source(&mut self, src: Source) -> bool {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        self.close_attempts += 1;
        if self.hidden_close == Some(src) {
            self.source_mini = true;
        } else if !self.veto {
            self.foreground = None;
            self.live.store(false, Ordering::Release);
        }
        true
    }

    fn retired_after_close(&self, src: Source) -> bool {
        self.hidden_close == Some(src) && self.source_mini
    }

    fn minimize_source(&mut self, src: Source) -> bool {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        self.minimizations += 1;
        if !self.defer_minimize {
            self.source_mini = true;
        }
        true
    }

    fn reopen(&mut self, src: Source) -> bool {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        self.reopenings += 1;
        if self.refuse_reopen {
            return false;
        }
        self.source_mini = false;
        self.live = Arc::new(AtomicBool::new(true));
        true
    }

    fn title(&self, src: Source) -> String {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        "Macdows 测试编辑器".into()
    }

    fn shape(&self, src: Source, p: Point) -> u8 {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        if p.y > 90 { 1 } else { 0 }
    }

    fn view_shape(&mut self, shape: u8) {
        self.shape = shape;
    }

    fn read_caret(&mut self, src: Source) -> Option<mpsc::Receiver<Rect>> {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        self.caret_reads += 1;
        let (tx, rx) = mpsc::sync_channel(1);
        tx.send(self.source_caret?).unwrap();
        Some(rx)
    }

    fn view_caret(&mut self, r: Rect) {
        assert!(self.visible.unwrap().0.at(0, 0).contains(r.origin()));
        self.view_carets.push(r);
    }

    fn prepare_capture(&mut self, src: Source) {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        self.primed = true;
        self.preparations += 1;
    }

    fn cancel_capture(&mut self) {
        self.primed = false;
    }

    fn stream(&mut self, src: Source, id: u64, v: Video) -> Live {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        if std::mem::take(&mut self.primed) {
            self.reused += 1;
        }
        if !self.wait_video {
            frame(id, &v);
        }
        Live(self.live.clone())
    }

    fn end_drag(&mut self, src: Source) {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        self.motion = None;
    }

    fn place(&mut self, src: Source, mut r: Rect, mode: Placement) -> bool {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        if mode == Placement::Restore {
            self.source_mini = false;
        }
        if mode == Placement::Resize
            && let Some(min) = self.minimum
        {
            r.w = r.w.max(min.x);
            r.h = r.h.max(min.y);
        }
        self.moves.push((r, mode));
        if src == WINDOW && self.previous.is_some() {
            self.previous = Some(r);
            return true;
        }
        if self.foreground.is_none() {
            return false;
        }
        if mode == Placement::Park && self.refuse_park {
            return false;
        }
        self.foreground = Some(if mode == Placement::Park {
            r.at(self.s.w + 20, 42)
        } else {
            r
        });
        true
    }

    fn target(&mut self, src: Source, p: Point, held: u8, i: Option<&Input>) -> bool {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        assert!(self.foreground.is_some_and(|r| r.at(0, 0).contains(p)));
        if self.refuse_down == Some(src) && matches!(i, Some(Input::Button(_, true))) {
            return false;
        }
        self.target_windows.push(src);
        self.targets.push((p, held, i.cloned()));
        true
    }

    fn forget(&mut self, src: Source) {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
    }

    fn hover(&mut self, src: Source, p: Point) {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        self.hover_events.push(Some(p));
    }

    fn hover_state(&mut self, src: Source, keep: bool) {
        assert!(src == WINDOW || (self.previous.is_some() && src == SECOND));
        if keep {
            self.renewals += 1
        } else {
            self.hover_events.push(None)
        }
    }

    fn select_view(&mut self, id: u64) {
        if self.selected == id {
            return;
        }
        if self.frames != 0 {
            self.surfaces.insert(
                self.selected,
                SavedSurface {
                    visible: self.visible.take(),
                    frames: std::mem::take(&mut self.frames),
                },
            );
        }
        self.selected = id;
        if let Some(saved) = self.surfaces.remove(&id) {
            self.visible = saved.visible;
            self.frames = saved.frames;
        }
    }

    fn hit(&self, p: Point) -> bool {
        !self.covered
            && self
                .visible
                .is_some_and(|(r, s)| r.contains(p) && s != ViewState::Transit)
    }

    fn show(&mut self, r: Rect, phase: ViewState, _: &str) {
        assert!(
            self.frames > 0,
            "uninitialized window flashed before receipt of the image"
        );
        self.visible = Some((r, phase));
    }

    fn image(&mut self, f: &Frame) {
        assert_eq!(f.pixels[0], 215);
        self.frames += 1;
    }

    fn hide(&mut self, clear: bool) {
        self.visible = None;
        if clear {
            self.frames = 0;
        }
    }

    fn minimize(&mut self) {
        self.visible = None;
    }
}

type Client = Session<Mock>;
impl Client {
    fn single(&self) -> service::WindowInfo {
        let mut list = self.window_list();
        assert_eq!(list.len(), 1);
        list.pop().unwrap()
    }
    fn single_command(&mut self, action: WindowAction) {
        let outgoing = matches!(action, WindowAction::Recall);
        let id = self
            .window_list()
            .into_iter()
            .find(|w| w.outgoing == outgoing)
            .unwrap()
            .id;
        self.command(Command::Window(id, action));
    }
}
struct Pair {
    a: Client,
    b: Client,
}

impl Pair {
    fn new(mac: bool, edge: Edge) -> Self {
        let (a, b) = paired();
        let layout = Layout {
            options: Default::default(),
            mac: if mac { edge.opposite() } else { edge },
            revision: 41,
        };
        let mut pair = Self {
            a: Session::new(Mock::new(mac), a, layout, mac),
            b: Session::new(Mock::new(!mac), b, layout, !mac),
        };
        pair.until(|p| p.a.ready() && p.b.ready());
        assert_eq!(pair.a.edge(), edge);
        pair
    }

    #[track_caller]
    fn until(&mut self, f: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        loop {
            assert!(self.a.step());
            assert!(self.b.step());
            if f(self) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(2),
                "timed out\nA {:?} {:?} {:?} {:?} {:?}\nB {:?} {:?} {:?} {:?} {:?}",
                self.a.role,
                self.a.status(),
                self.a.hand,
                self.a.d.hardware,
                self.a.d.visible,
                self.b.role,
                self.b.status(),
                self.b.hand,
                self.b.d.hardware,
                self.b.d.visible
            );
            thread::sleep(Duration::from_micros(500));
        }
    }

    fn settled(&mut self) {
        self.until(|p| {
            matches!(p.a.role, Role::Local)
                && matches!(p.b.role, Role::Local)
                && p.a.pending_return.is_none()
        });
        assert!(!self.a.d.captured && !self.b.d.captured);
        assert_eq!((self.a.d.injected, self.b.d.injected), (0, 0));
    }

    fn at(&self, depth: i32) -> Point {
        let s = self.a.d.s;
        let e = self.a.edge();
        e.at(s, if e.horizontal() { s.h / 2 } else { s.w / 2 }, depth)
    }

    fn enter(&mut self) {
        self.a.d.hardware = self.at(0);
        self.until(|p| {
            matches!(p.a.role, Role::Drive(Driver { accepted: true, .. }))
                && matches!(p.b.role, Role::Guest(_))
        });
        assert!(self.a.d.captured);
    }

    fn steer(&mut self, end: Point) {
        let Role::Drive(driver) = self.a.role else {
            panic!("no physical driver")
        };
        let cur = driver.path.point();
        let scale =
            |n: i32| (n as f64 * self.a.d.s.scale as f64 / self.b.d.s.scale as f64).round() as i32;
        self.a.d.relative = Point::new(scale(end.x - cur.x), scale(end.y - cur.y));
        self.until(|p| p.b.d.hardware.distance(end) <= 2);
    }

    fn back(&mut self) {
        let p = self.a.edge().opposite().at(self.b.d.s, 300, -40);
        let Role::Drive(d) = self.a.role else {
            panic!("not driving")
        };
        let cur = d.path.point();
        self.a.d.relative = Point::new((p.x - cur.x) * 2, (p.y - cur.y) * 2);
        assert!(self.a.step());
        assert!(!self.a.d.captured, "release was blocked on a reply");
        self.settled();
    }

    fn hold(&mut self, yes: bool) {
        self.a.d.buttons = u8::from(yes);
        self.until(|p| matches!(p.b.role,Role::Guest(g) if g.buttons==u8::from(yes)));
    }

    fn start_drag(&mut self) {
        let start = self.at(340);
        let rect = EDITOR.at(start.x - 220, start.y - 20);
        self.a.d.hardware = start;
        self.a.d.foreground = Some(rect);
        self.a.d.buttons = 1;
        self.a.d.motion = Some(Grab::new(rect, start));
        assert!(self.a.step());
        self.a.d.move_window(self.at(9));
        if !self.a.d.wait_video {
            self.until(|p| matches!(p.b.d.visible, Some((_, ViewState::Transit))));
            let r = self.b.d.visible.unwrap().0;
            assert!(
                self.b.edge().overflow(r, self.b.d.s) > 0
                    && self.b.edge().overflow(r, self.b.d.s) < self.b.edge().span(r)
            );
        } else {
            self.until(|p| p.b.view.is_some());
        }
        self.enter();
        self.steer(Point::new(self.b.d.s.w / 2, self.b.d.s.h / 2));
    }

    fn transfer(&mut self) {
        self.start_drag();
        self.hold(false);
        self.until(|p| {
            p.a.d.foreground.is_some_and(|r| r.x > p.a.d.s.w)
                && p.b.view.as_ref().is_some_and(|v| v.interactive())
        });
        assert_eq!(self.b.d.visible.unwrap().1, ViewState::Drop);
        assert!(self.b.d.visible.unwrap().0.contains(self.b.d.hardware));
    }
}

fn event(view: bool, kind: i32, a: i32, b: i32, p: Point, text: &str) -> NativeEvent {
    NativeEvent {
        transfer: None,
        view,
        kind,
        a,
        b,
        p,
        text: text.into(),
        at: Instant::now(),
    }
}

fn display_for(p: &Pair) -> Rect {
    let s = p.a.d.s;
    let (w, h) = (2400, 1540);
    match p.a.edge() {
        Edge::Left => Rect::new(-w, 0, w, h),
        Edge::Right => Rect::new(s.w, 0, w, h),
        Edge::Top => Rect::new(0, -h, w, h),
        Edge::Bottom => Rect::new(0, s.h, w, h),
    }
}

fn point_at_original(p: &mut Pair) -> (Rect, Rect) {
    p.transfer();
    let slot = display_for(p);
    let original = EDITOR.at(slot.x + 340, slot.y + 128);
    let display = p.b.d.visible.unwrap().0;
    p.a.d.foreground = Some(original);
    p.a.slot = Some(slot);
    p.steer(Point::new(
        display.x + display.w / 2,
        display.y + display.h / 2,
    ));
    (original, display)
}
