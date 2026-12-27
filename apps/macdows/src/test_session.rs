//! Two real encrypted endpoints, deterministic desktop adapters. No simulated
//! keystrokes, movements or frames leave the test process.
use super::*;
use crate::{
    media::{Encoder, Frame},
    native::Shot,
    wire::{Video, tests::paired},
};
use std::sync::atomic::{AtomicBool, Ordering};

const WINDOW: Source = Source {
    window: 91,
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
#[path = "test_drag.rs"]
mod drag;
#[path = "test_ime.rs"]
mod text_input;
#[path = "test_window_state.rs"]
mod window_state;
struct Live(Arc<AtomicBool>);
impl Feed for Live {
    fn healthy(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}
struct Mock {
    s: Screen,
    hardware: Point,
    buttons: u8,
    relative: Point,
    captured: bool,
    injected: u8,
    keyboard: Vec<Input>,
    targets: Vec<(Point, u8, Option<Input>)>,
    hover_events: Vec<Option<Point>>,
    renewals: usize,
    foreground: Option<Rect>,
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
    native_caption: bool,
    mouse_move: Option<bool>,
    covered: bool,
    attached: bool,
    borrowed: bool,
    resumed: usize,
    native_move: bool,
    source_mini: bool,
    close_attempts: usize,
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
            buttons: 0,
            relative: ZERO,
            captured: false,
            injected: 0,
            keyboard: vec![],
            targets: vec![],
            hover_events: vec![],
            renewals: 0,
            foreground: Some(EDITOR),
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
            native_caption: false,
            mouse_move: None,
            covered: false,
            attached: true,
            borrowed: false,
            resumed: 0,
            native_move: false,
            source_mini: false,
            close_attempts: 0,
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
        assert_eq!(src, WINDOW);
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
    fn direct_begin(&mut self, src: Source, p: Point) -> bool {
        assert!(self.captured && !self.direct && self.over_source(src, p));
        self.hardware = p;
        self.direct = true;
        true
    }
    fn continuous_pointer(&self) -> bool {
        self.continuous && self.captured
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
        self.attached
            && !self.covered
            && src == WINDOW
            && self.foreground.is_some_and(|r| r.contains(p))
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
            .then_some(WINDOW)
    }
    fn geometry(&self, src: Source) -> Option<Rect> {
        assert_eq!(src, WINDOW);
        self.foreground.filter(|_| !self.source_mini)
    }
    fn minimized(&self, src: Source) -> Option<bool> {
        assert_eq!(src, WINDOW);
        self.foreground.map(|_| self.source_mini)
    }
    fn source_scale(&self, src: Source) -> i32 {
        assert_eq!(src, WINDOW);
        self.source_dpi.unwrap_or(self.s.scale)
    }
    fn close_source(&mut self, src: Source) -> bool {
        assert_eq!(src, WINDOW);
        self.close_attempts += 1;
        if !self.veto {
            self.foreground = None;
            self.live.store(false, Ordering::Release);
        }
        true
    }
    fn minimize_source(&mut self, src: Source) -> bool {
        assert_eq!(src, WINDOW);
        self.minimizations += 1;
        if !self.defer_minimize {
            self.source_mini = true;
        }
        true
    }
    fn reopen(&mut self, src: Source) -> bool {
        assert_eq!(src, WINDOW);
        self.reopenings += 1;
        if self.refuse_reopen {
            return false;
        }
        self.source_mini = false;
        self.live = Arc::new(AtomicBool::new(true));
        true
    }
    fn title(&self, src: Source) -> String {
        assert_eq!(src, WINDOW);
        "Macdows 测试编辑器".into()
    }
    fn shape(&self, src: Source, p: Point) -> u8 {
        assert_eq!(src, WINDOW);
        if p.y > 90 { 1 } else { 0 }
    }
    fn view_shape(&mut self, shape: u8) {
        self.shape = shape;
    }
    fn read_caret(&mut self, src: Source) -> Option<mpsc::Receiver<Rect>> {
        assert_eq!(src, WINDOW);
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
        assert_eq!(src, WINDOW);
        self.primed = true;
        self.preparations += 1;
    }
    fn cancel_capture(&mut self) {
        self.primed = false;
    }
    fn stream(&mut self, src: Source, id: u64, v: Video) -> Live {
        assert_eq!(src, WINDOW);
        if std::mem::take(&mut self.primed) {
            self.reused += 1;
        }
        if !self.wait_video {
            frame(id, &v);
        }
        Live(self.live.clone())
    }
    fn end_drag(&mut self, src: Source) {
        assert_eq!(src, WINDOW);
        self.motion = None;
    }
    fn place(&mut self, src: Source, mut r: Rect, mode: Placement) -> bool {
        assert_eq!(src, WINDOW);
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
        assert_eq!(src, WINDOW);
        assert!(self.foreground.is_some_and(|r| r.at(0, 0).contains(p)));
        self.targets.push((p, held, i.cloned()));
        true
    }
    fn forget(&mut self, src: Source) {
        assert_eq!(src, WINDOW);
    }
    fn hover(&mut self, src: Source, p: Point) {
        assert_eq!(src, WINDOW);
        self.hover_events.push(Some(p));
    }
    fn hover_state(&mut self, src: Source, keep: bool) {
        assert_eq!(src, WINDOW);
        if keep {
            self.renewals += 1
        } else {
            self.hover_events.push(None)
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
struct Pair {
    a: Client,
    b: Client,
}
impl Pair {
    fn new(mac: bool, edge: Edge) -> Self {
        let (a, b) = paired();
        let layout = Layout {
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
        view,
        kind,
        a,
        b,
        p,
        text: text.into(),
        at: Instant::now(),
    }
}

#[test]
fn immediate_crossings_and_reversals_both_devices_all_edges() {
    for mac in [false, true] {
        for edge in Edge::ALL {
            let mut p = Pair::new(mac, edge);
            for _ in 0..3 {
                p.enter();
                let target = edge.project(p.at(0), p.a.d.s, p.b.d.s, p.b.d.s.px(3));
                assert_eq!(p.b.d.hardware, target);
                p.back();
                assert_eq!(p.a.edge().depth(p.a.d.hardware, p.a.d.s), p.a.d.s.px(5));
            }
        }
    }
}
#[test]
fn dragging_can_reverse_before_button_up() {
    for mac in [false, true] {
        for edge in Edge::ALL {
            let mut p = Pair::new(mac, edge);
            p.start_drag();
            p.back();
            assert!(p.a.hand.is_some());
            p.a.d.hardware = Point::new(460, 218);
            p.a.d.buttons = 0;
            p.until(|p| p.b.view.is_none() && p.a.out.is_none());
            assert_eq!(p.a.d.foreground.unwrap().origin(), Point::new(240, 198));
            assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
            assert!(p.b.d.visible.is_none());
        }
    }
}
#[test]
fn one_mouse_moves_window_edits_scrolls_then_takes_it_back() {
    for mac in [false, true] {
        for edge in Edge::ALL {
            let mut p = Pair::new(mac, edge);
            p.transfer();
            let r = p.b.d.visible.unwrap().0;
            let editor = Point::new(r.x + r.w / 2, r.y + r.h / 2);
            p.steer(editor);
            p.hold(true);
            p.hold(false);
            p.until(|p| p.a.d.targets.len() == 2);
            p.b.event(event(true, native::TEXT, 0, 0, ZERO, "可编辑 · 246"));
            p.b.event(event(true, native::KEY, 65, 2, ZERO, ""));
            p.a.event(event(false, native::SCROLL, -120, 0, ZERO, ""));
            p.until(|p| p.a.d.targets.len() >= 5);
            let events = &p.a.d.targets;
            assert_eq!(events[0].2, Some(Input::Button(0, true)));
            assert!(events[0].0.distance(Point::new(305, 180)) <= 2);
            assert_eq!(events[1].2, Some(Input::Button(0, false)));
            assert_eq!(events[2].2, Some(Input::Text("可编辑 · 246".into())));
            assert_eq!(events[3].2, Some(Input::Key(65, 2)));
            assert_eq!(events[4].2, Some(Input::Scroll(-120, 0)));
            assert!(p.b.d.keyboard.is_empty());
            p.steer(Point::new(r.x + r.w / 2, r.y + p.b.d.s.px(16)));
            p.hold(true);
            let q = p.b.edge().at(p.b.d.s, 410, 7);
            p.steer(q);
            p.until(|p| {
                p.b.hand.is_some() && p.a.d.moves.last().is_some_and(|m| m.1 == Placement::Follow)
            });
            p.back();
            assert!(p.a.hand.is_some());
            p.a.d.hardware = Point::new(574, 292);
            p.a.d.buttons = 0;
            p.until(|p| p.b.view.is_none() && p.a.out.is_none());
            assert!(p.a.d.foreground.unwrap().contains(p.a.d.hardware));
            assert!(p.b.d.visible.is_none());
        }
    }
}
#[test]
fn physical_touchpad_can_take_over_and_cross_back() {
    let mut p = Pair::new(false, Edge::Right);
    p.enter();
    p.steer(Point::new(850, 420));
    if let Role::Guest(g) = &mut p.b.role {
        g.last_motion = Instant::now() - Duration::from_secs(1);
    }
    p.b.d.hardware = Point::new(0, 482);
    p.until(|p| {
        matches!(p.b.role, Role::Drive(Driver { accepted: true, .. }))
            && matches!(p.a.role, Role::Guest(_))
    });
    assert!(p.b.d.captured && !p.a.d.captured);
    p.b.d.relative = Point::new(70, 0);
    p.settled();
}
#[test]
fn a_late_mac_exit_move_does_not_start_a_second_trip() {
    for side in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
        let mut pair = Pair::new(false, side);
        pair.enter();
        let mac = &mut pair.b;
        let Role::Guest(guest) = mac.role else {
            panic!("expected guest")
        };
        let edge = mac.edge().at(mac.d.s, 300, 0);
        mac.exit(guest, edge, false);
        assert!(mac.exit_move.is_some());
        let inside = mac.edge().at(mac.d.s, 300, 38);
        mac.d.hardware = inside;
        mac.local();
        mac.d.hardware = edge;
        mac.local();
        assert!(matches!(mac.role, Role::Local));
        // No blanket cooldown. A fresh physical trip can follow immediately.
        mac.d.hardware = inside;
        mac.local();
        mac.d.hardware = edge;
        mac.local();
        assert!(matches!(mac.role, Role::Drive(_)));
    }
}
#[test]
fn edit_with_native_keyboard_and_return_using_other_mouse() {
    let mut p = Pair::new(false, Edge::Right);
    p.transfer();
    p.back();
    let win = p.b.d.visible.unwrap().0;
    let editor = Point::new(win.x + 160, win.y + 120);
    for b in [1, 0] {
        p.b.event(event(true, native::BUTTON, 0, b, editor, ""));
    }
    p.b.event(event(true, native::TEXT, 0, 0, ZERO, "原生中文输入"));
    p.until(|p| p.a.d.targets.len() == 3);
    assert_eq!(
        p.a.d.targets.last().unwrap().2,
        Some(Input::Text("原生中文输入".into()))
    );
    p.b.d.hardware = Point::new(win.x + 200, win.y + 16);
    p.b.d.buttons = 1;
    p.b.event(event(true, native::BUTTON, 0, 1, p.b.d.hardware, ""));
    p.b.step();
    p.b.d.hardware = Point::new(0, 250);
    p.until(|p| matches!(p.a.role, Role::Guest(_)) && p.a.hand.is_some());
    p.b.d.relative = Point::new(-724, 140);
    p.until(|p| p.a.d.hardware.x < 1800);
    p.b.d.buttons = 0;
    p.until(|p| p.a.out.is_none() && p.b.view.is_none());
    assert!(p.a.d.foreground.unwrap().contains(p.a.d.hardware));
}
#[test]
fn drag_a_remote_native_window_back_through_the_entry_edge() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        p.enter();
        p.steer(Point::new(475, 240));
        p.hold(true);
        p.steer(Point::new(25, 300));
        p.until(|p| p.b.hand.is_some() && p.a.d.visible.is_some());
        p.back();
        assert!(p.a.hand.is_some());
        p.a.d.hardware = Point::new(694, 432);
        p.a.d.buttons = 0;
        p.until(|p| {
            p.a.view.as_ref().is_some_and(|v| v.interactive())
                && p.b.d.foreground.unwrap().x > p.b.d.s.w
        });
        assert!(p.a.d.visible.unwrap().0.contains(p.a.d.hardware));
    }
}
#[test]
fn selecting_text_dragging_file_and_clicking_a_tab_do_not_share() {
    let mut p = Pair::new(false, Edge::Right);
    for start in [
        Point::new(370, 234),
        Point::new(510, 442),
        Point::new(23, 170),
    ] {
        p.a.d.hardware = start;
        p.a.d.buttons = 1;
        p.a.step();
        p.a.d.hardware = p.at(0);
        p.a.step();
        assert!(p.a.out.is_none() && !p.a.d.captured);
        p.a.d.buttons = 0;
        p.a.step();
        assert!(!p.a.d.captured);
    }
    assert!(p.b.view.is_none() && p.b.d.frames == 0);
}
#[test]
fn delayed_first_frame_never_parks_the_window_or_flashes_a_blank_surface() {
    let mut p = Pair::new(false, Edge::Right);
    p.a.d.wait_video = true;
    p.start_drag();
    p.hold(false);
    assert!(!p.a.d.moves.iter().any(|m| m.1 == Placement::Park));
    assert!(p.b.d.visible.is_none());
    frame(p.a.out.as_ref().unwrap().id, &p.a.link.video);
    p.until(|p| p.a.d.foreground.unwrap().x > p.a.d.s.w && p.b.d.visible.is_some());
}
#[test]
fn capture_error_and_escape_return_control_without_stuck_buttons() {
    let mut p = Pair::new(false, Edge::Right);
    p.transfer();
    p.a.d.live.store(false, Ordering::SeqCst);
    p.until(|p| p.b.view.is_none() && p.a.out.is_none());
    assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
    p.steer(Point::new(290, 615));
    p.hold(true);
    assert_eq!(p.b.d.injected, 1);
    p.a.event(event(false, native::DISMISS, 0, 0, ZERO, ""));
    p.settled();
}
#[test]
fn stale_events_and_invalid_window_ids_cannot_inject() {
    let mut p = Pair::new(false, Edge::Right);
    assert!(p.b.receive(Msg::Action(500, Input::Text("stale".into()))));
    p.enter();
    assert!(p.b.receive(Msg::Action(500, Input::Text("wrong session".into()))));
    assert!(!p.b.receive(Msg::Action(1, Input::Key(800, 0))));
    p.back();
    assert!(p.b.receive(Msg::Action(1, Input::Text("late".into()))));
    assert!(p.a.receive(Msg::Point(12, 0, 0, Some(Input::Button(0, true)))));
    assert!(p.a.d.targets.is_empty() && p.b.d.keyboard.is_empty());
}
#[test]
fn layout_sync_reconfigures_both_without_enabling_a_control_switch() {
    let mut p = Pair::new(false, Edge::Right);
    p.enter();
    p.b.command(Command::Layout(Layout {
        mac: Edge::Bottom,
        revision: 42,
    }));
    p.until(|p| p.a.edge() == Edge::Bottom && p.b.edge() == Edge::Top);
    p.settled();
    p.a.d.hardware = p.at(300);
    p.a.step();
    p.enter();
    p.back();
    p.b.receive(Msg::Layout(Layout {
        mac: Edge::Right,
        revision: 41,
    }));
    assert_eq!(p.b.edge(), Edge::Top);
}
#[test]
fn failure_to_park_rolls_back_both_halves() {
    let mut p = Pair::new(false, Edge::Right);
    p.a.d.refuse_park = true;
    p.start_drag();
    p.hold(false);
    p.until(|p| p.a.out.is_none() && p.b.view.is_none());
    assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
    assert!(p.b.d.visible.is_none());
}
#[test]
fn loss_of_permission_or_screen_lock_stops_input() {
    let mut p = Pair::new(false, Edge::Right);
    p.transfer();
    p.b.d.access = false;
    p.b.checked = Instant::now() - Duration::from_secs(2);
    p.until(|p| !p.a.ready() && !p.b.ready() && p.a.out.is_none() && p.b.view.is_none());
    assert!(!p.a.d.captured);
    p.a.d.locked = true;
    p.a.checked_lock = Instant::now() - Duration::from_secs(1);
    assert!(!p.a.step());
}

#[test]
fn title_motion_one_frame_after_the_cursor_still_transfers() {
    let mut p = Pair::new(false, Edge::Right);
    let start = p.at(145);
    let rect = EDITOR.at(start.x - 220, start.y - 20);
    p.a.d.foreground = Some(rect);
    p.a.d.hardware = start;
    p.a.d.buttons = 1;
    p.a.step();
    p.a.d.hardware = p.at(0);
    p.a.step();
    assert!(!p.a.d.captured);
    p.a.d.foreground = Some(rect.at(rect.x + 145, rect.y));
    p.until(|s| s.b.hand.is_some() && s.a.d.captured);
}
#[test]
fn title_and_press_coalesced_at_the_seam_do_not_lose_the_grab() {
    let mut p = Pair::new(false, Edge::Right);
    let at = p.at(0);
    let rect = EDITOR.at(at.x - 450, at.y - 20);
    p.a.d.foreground = Some(rect);
    p.a.d.hardware = at;
    p.a.d.buttons = 1;
    p.a.step();
    assert!(!p.a.d.captured);
    p.a.d.foreground = Some(rect.at(rect.x + 230, rect.y));
    p.until(|p| p.b.hand.is_some() && p.a.d.captured);
    let h = p.b.hand.unwrap();
    assert_eq!(h.c.there.offset, Point::new(220, 20));
}
#[test]
fn native_resize_zoom_and_return_keep_application_usable() {
    let mut p = Pair::new(false, Edge::Right);
    p.transfer();
    p.back();
    let r = p.b.d.visible.unwrap().0;
    let start = Point::new(r.right() - 2, r.bottom() - 2);
    p.b.d.hardware = start;
    p.b.d.buttons = 1;
    p.b.event(event(true, native::BUTTON, 0, 1, start, ""));
    p.b.step();
    let dest = Point::new(start.x + 85, start.y + 44);
    p.b.d.hardware = dest;
    p.b.step();
    p.b.d.buttons = 0;
    p.b.event(event(true, native::BUTTON, 0, 0, dest, ""));
    p.until(|p| p.a.d.foreground.unwrap().w > EDITOR.w);
    let bigger = p.b.d.visible.unwrap().0;
    assert_eq!(bigger.w, r.w + 85);
    assert_eq!(bigger.h, r.h + 44);
    p.b.event(event(true, native::ZOOM, 0, 0, ZERO, ""));
    assert_eq!(p.b.d.visible.unwrap().0, p.b.d.s.work);
    p.b.event(event(true, native::ZOOM, 0, 0, ZERO, ""));
    assert_eq!(p.b.d.visible.unwrap().0, bigger);
    p.b.command(Command::Return);
    p.until(|p| p.a.out.is_none() && p.b.view.is_none());
    assert!(p.a.d.s.work.contains(p.a.d.foreground.unwrap().origin()));
}
#[test]
fn drop_while_projected_editor_has_a_pressed_button_releases_it() {
    let mut p = Pair::new(false, Edge::Right);
    p.transfer();
    let r = p.b.d.visible.unwrap().0;
    p.steer(Point::new(r.x + 200, r.y + 145));
    p.hold(true);
    p.until(|p| p.a.d.targets.last().is_some_and(|x| x.1 == 1));
    p.a.reset();
    assert_eq!(p.a.d.targets.last().unwrap().1, 0);
    assert!(!p.a.d.captured);
    assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
}

#[test]
fn quick_minimize_and_reveal_keep_the_same_session_and_image() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Left);
        p.transfer();
        let r = p.b.d.visible.unwrap().0;
        let focus = if mac {
            Point::new(r.x + p.b.d.s.px(35), r.y + p.b.d.s.px(15))
        } else {
            Point::new(r.right() - p.b.d.s.px(112), r.y + p.b.d.s.px(16))
        };
        let id = p.b.view.as_ref().unwrap().id;
        p.steer(focus);
        p.hold(true);
        p.hold(false);
        assert!(p.b.status().minimized);
        assert!(p.b.d.visible.is_none());
        assert!(!p.b.view.as_ref().unwrap().interactive());
        let sent = p.a.d.targets.len();
        p.b.event(event(true, native::TEXT, 0, 0, ZERO, "ignored"));
        p.b.command(Command::Reveal);
        assert!(!p.b.status().minimized);
        assert_eq!(p.b.d.visible, Some((r, ViewState::Drop)));
        assert_eq!(p.b.view.as_ref().unwrap().id, id);
        p.steer(Point::new(r.x + 108, r.y + 120));
        p.hold(true);
        p.hold(false);
        p.until(|p| p.a.d.targets.len() >= sent + 2);
        assert_eq!(p.a.d.targets[sent].2, Some(Input::Button(0, true)));
        p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, ""));
        p.b.event(event(true, native::MINIMIZED, 0, 0, ZERO, ""));
        assert!(p.b.view.as_ref().unwrap().interactive());
        p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, ""));
        p.b.command(Command::Return);
        p.until(|p| p.a.out.is_none() && p.b.view.is_none());
        let back = p.a.d.foreground.unwrap();
        assert_eq!(back.fit(p.a.d.s.work), back);
        assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
    }
}

#[test]
fn a_stationary_os_offset_is_not_physical_takeover() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        p.enter();
        let Role::Guest(mut g) = p.b.role else {
            panic!()
        };
        g.synced = false;
        let offset = Point::new(g.point.x + 7, g.point.y + 4);
        p.b.d.hardware = offset;
        for ms in [4, 18, 36, 65, 120, 750] {
            g.last_motion = Instant::now() - Duration::from_millis(ms);
            p.b.receiving(g);
            let Role::Guest(new) = p.b.role else {
                panic!("bounced at {ms}")
            };
            g = new;
        }
        p.b.d.hardware.x += 21;
        p.settled();
    }
}

#[test]
fn guest_ime_owns_physical_keys_until_release_and_disconnect() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        p.transfer();
        let Role::Drive(a) = p.a.role else { panic!() };
        for i in [
            Input::Physical(0x31, true),
            Input::Physical(0x31, false),
            Input::Physical(0x17, true),
            Input::Physical(0x17, false),
            Input::Physical(0x2a, true),
        ] {
            p.a.send(Msg::Action(a.seq, i));
        }
        p.until(|p| p.b.d.keyboard.len() == 5);
        assert!(
            p.a.d.targets.is_empty(),
            "the driver must never pre-compose text"
        );
        p.b.event(event(true, native::TEXT, 0, 0, ZERO, "你"));
        p.until(|p| p.a.d.targets.len() == 1);
        assert_eq!(p.a.d.targets[0].2, Some(Input::Text("你".into())));
        p.back();
        assert_eq!(p.b.d.keyboard.last(), Some(&Input::Physical(0x2a, false)));
        p.enter();
        let Role::Drive(driver) = p.a.role else {
            panic!()
        };
        p.a.send(Msg::Action(driver.seq, Input::Physical(0x1d, true)));
        p.until(|p| p.b.d.keyboard.len() == 7);
        p.b.reset();
        assert_eq!(p.b.d.keyboard.last(), Some(&Input::Physical(0x1d, false)));
    }
}

#[test]
fn a_trackpad_tap_shorter_than_a_poll_hits_the_remote_window_exactly_once() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Left);
        p.transfer();
        let r = p.b.d.visible.unwrap().0;
        p.steer(Point::new(r.x + r.w / 2, r.y + r.h / 2));
        for down in [1, 1, 0, 0] {
            p.a.event(event(false, native::BUTTON, 0, down, ZERO, ""));
        }
        p.until(|p| p.a.d.targets.len() == 2);
        assert_eq!(p.a.d.targets[0].2, Some(Input::Button(0, true)));
        assert_eq!(p.a.d.targets[1].2, Some(Input::Button(0, false)));
        assert!(p.a.d.targets[0].0.distance(Point::new(305, 180)) <= 2);
        p.back();
        assert_eq!(p.a.d.targets.len(), 2);
    }
}

#[test]
fn a_busy_receiver_cannot_strand_a_window_released_before_the_grant() {
    for mac in [false, true] {
        for released_on_entry in [false, true] {
            let mut p = Pair::new(mac, if mac { Edge::Right } else { Edge::Left });
            let start = p.at(330);
            let first = EDITOR.at(start.x - 225, start.y - 22);
            p.a.d.foreground = Some(first);
            p.a.d.hardware = start;
            p.a.d.motion = Some(Grab::new(first, start));
            p.a.d.buttons = 1;
            p.a.step();
            p.a.d.move_window(p.at(7));
            p.until(|p| matches!(p.b.d.visible, Some((_, ViewState::Transit))));
            p.b.d.buttons = 2; // An existing local right click cannot be stolen.
            p.a.d.move_window(p.at(0));
            p.a.d.buttons = u8::from(!released_on_entry);
            p.a.step();
            assert!(p.a.d.captured);
            if !released_on_entry {
                p.a.d.buttons = 0;
                p.a.step();
            }
            p.settled();
            assert!(p.a.out.is_none(), "sender retained an unaccepted window");
            assert_eq!(p.a.d.foreground, Some(first.fit(p.a.d.s.work)));
            p.b.d.buttons = 0;
            p.until(|p| p.b.view.is_none());
            assert!(p.b.d.visible.is_none());
            assert!(p.a.d.targets.is_empty() && p.b.d.actions.is_empty());
            p.transfer();
            p.back();
        }
    }
}

#[test]
fn fast_release_at_the_seam_is_one_drop_not_a_cancel() {
    for mac in [false, true] {
        for edge in Edge::ALL {
            for delayed in [false, true] {
                let mut p = Pair::new(mac, edge);
                let start = p.at(330);
                let rect = EDITOR.at(start.x - 225, start.y - 22);
                p.a.d.foreground = Some(rect);
                p.a.d.hardware = start;
                p.a.d.motion = Some(Grab::new(rect, start));
                p.a.d.buttons = 1;
                p.a.step();
                let end = p.at(0);
                p.a.d.hardware = end;
                p.a.d.buttons = 0;
                if delayed {
                    p.a.step();
                    assert!(p.a.out.is_none() && p.a.seam_release.is_some());
                }
                p.a.d.move_window(end);
                p.until(|p| {
                    p.b.view.as_ref().is_some_and(|v| v.interactive())
                        && p.a.d.moves.last().is_some_and(|m| m.1 == Placement::Park)
                });
                assert!(matches!(p.b.role,Role::Guest(g) if g.buttons==0 && g.injected==0));
                assert!(p.b.hand.is_none() && p.a.seam_release.is_none());
                assert_eq!(
                    p.a.d
                        .moves
                        .iter()
                        .filter(|m| m.1 == Placement::Park)
                        .count(),
                    1
                );
                assert!(p.a.d.targets.is_empty());
                p.back();
                assert!(p.b.view.as_ref().unwrap().interactive());
            }
        }
    }
}
#[test]
fn expired_or_reversed_seam_release_cannot_claim_a_later_window_move() {
    for moved in [false, true] {
        let mut p = Pair::new(false, Edge::Left);
        let start = p.at(332);
        let rect = EDITOR.at(start.x - 200, start.y - 18);
        p.a.d.foreground = Some(rect);
        p.a.d.hardware = start;
        p.a.d.buttons = 1;
        p.a.step();
        let end = p.at(0);
        p.a.d.hardware = end;
        p.a.d.buttons = 0;
        p.a.step();
        assert!(p.a.seam_release.is_some());
        if moved {
            p.a.d.hardware = p.at(10);
        } else {
            p.a.seam_release = Some((end, Instant::now() - Duration::from_millis(95)));
        }
        p.a.step();
        p.a.d.foreground = Some(rect.at(rect.x - 332, rect.y));
        p.a.step();
        assert!(p.a.seam_release.is_none() && p.a.out.is_none() && !p.a.d.captured);
    }
}
#[test]
fn origin_activation_pauses_keys_and_keeps_the_mouse_on_the_peer() {
    let mut p = Pair::new(false, Edge::Left);
    p.transfer();
    let code = if crate::MAC { 56 } else { 0x2a };
    p.a.event(event(false, native::PHYSICAL, code, 1, ZERO, ""));
    p.a.event(event(false, native::PAUSE_KEYS, 0, 0, ZERO, ""));
    p.a.event(event(false, native::PHYSICAL, code, 0, ZERO, ""));
    p.until(|p| p.b.d.keyboard.len() == 2);
    assert_eq!(
        p.b.d.keyboard,
        [Input::Physical(0x2a, true), Input::Physical(0x2a, false)]
    );
    let r = p.b.d.visible.unwrap().0;
    p.steer(Point::new(r.x + 150, r.y + 160));
    p.hold(true);
    p.hold(false);
    p.until(|p| p.a.d.targets.len() == 2);
    assert!(p.a.d.captured && p.b.view.as_ref().unwrap().interactive());
    p.a.event(event(false, native::BLUR, 0, 0, ZERO, ""));
    p.settled();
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
#[test]
fn physical_hardware_goes_to_the_original_without_duplicate_clicks() {
    for mac in [false, true] {
        for edge in Edge::ALL {
            let mut p = Pair::new(mac, edge);
            let (source, view) = point_at_original(&mut p);
            p.until(|p| p.a.d.direct);
            assert!(
                p.a.d
                    .hardware
                    .distance(source.map(Point::new(source.x + 305, source.y + 180), source))
                    <= 2
            );
            let pos = Point::new(source.x + 180, source.y + 100);
            p.a.d.hardware = pos;
            p.a.d.buttons = 1;
            p.until(|p| p.b.d.hardware.distance(source.map(pos, view)) <= 1);
            assert!(matches!(p.b.role,Role::Guest(g) if g.buttons==0));
            p.a.d.buttons = 0;
            p.a.step();
            assert!(p.a.d.targets.is_empty());
            assert!(p.b.d.actions.iter().all(|(_, _, e)| e.is_none()));
            p.a.d.hardware = Point::new(source.x + 120, source.y + 16);
            p.until(|p| !p.a.d.direct);
            assert_eq!(p.a.d.resumed, 1);
            p.back();
            assert!(p.b.view.as_ref().unwrap().interactive());
        }
    }
}
#[test]
fn both_windows_can_stay_across_the_seam_while_the_two_mice_trade_control() {
    let mut p = Pair::new(true, Edge::Right);
    p.a.d.continuous = true;
    let (_, a) = point_at_original(&mut p);
    p.hold(true);
    p.hold(false);
    p.until(|p| p.a.d.targets.len() == 2);
    p.back();
    std::mem::swap(&mut p.a, &mut p.b);
    p.a.d.native_caption = true;
    let (source, b) = point_at_original(&mut p);
    p.until(|p| p.a.d.direct);
    let caption = Point::new(source.x + 135, source.y + 22);
    p.a.d.hardware = caption;
    p.until(|p| !p.a.d.direct && p.b.d.hardware.distance(source.map(caption, b)) <= 2);
    p.hold(true);
    p.hold(false);
    p.steer(Point::new(b.x + 152, b.y + 133));
    p.until(|p| p.a.d.direct);
    assert!(p.a.d.targets.is_empty());
    // A real Mac press on B reclaims this viewer only. It must not send
    // either window home or lose the next Mac -> Windows touchpad gesture.
    let on_b = p.b.d.hardware;
    for down in [1, 0] {
        p.b.event(event(true, native::BUTTON, 0, down, on_b, ""));
    }
    p.until(|p| p.a.d.targets.len() == 2 && !p.a.d.captured);
    p.settled();
    std::mem::swap(&mut p.a, &mut p.b);
    p.a.d.hardware = p.at(70);
    p.a.step();
    p.enter();
    let on_a = Point::new(a.x + 224, a.y + 180);
    p.steer(on_a);
    p.hold(true);
    p.hold(false);
    p.a.event(event(false, native::SCROLL, -120, 0, ZERO, ""));
    p.until(|p| p.a.d.targets.len() == 5);
    p.steer(Point::new(on_a.x + 3, on_a.y + 4));
    assert!(p.a.d.captured && !p.a.d.direct && p.a.d.continuous_pointer());
    assert_eq!(p.a.d.targets[4].2, Some(Input::Scroll(-120, 0)));
    for side in [&p.a, &p.b] {
        assert!(side.view.as_ref().unwrap().interactive());
        assert!(side.out.as_ref().is_some_and(|o| o.parked && o.held == 0));
    }
    p.back();
    p.a.command(Command::Recall);
    p.b.command(Command::Recall);
    p.until(|p| p.a.view.is_none() && p.b.view.is_none());
    for side in [&p.a, &p.b] {
        assert!(side.out.is_none());
        assert!(side.d.s.work.contains(side.d.foreground.unwrap().origin()));
    }
}
#[test]
fn windows_mouse_can_click_title_and_tab_on_mac_then_move_back_into_content() {
    for edge in Edge::ALL {
        let mut p = Pair::new(false, edge);
        p.a.d.native_caption = true;
        let (source, view) = point_at_original(&mut p);
        p.until(|p| p.a.d.direct);
        let caption = Point::new(source.x + 174, source.y + 22);
        let target = source.map(caption, view);
        p.a.d.hardware = caption;
        p.until(|p| !p.a.d.direct && p.b.d.hardware.distance(target) <= 2);
        p.hold(true);
        assert!(p.b.gesture.is_some());
        p.hold(false);
        // A click on a custom client tab immediately after the caption
        // must still get one complete click. It also fences the earlier up.
        let tab = source.map(Point::new(source.x + 358, source.y + 23), view);
        p.steer(tab);
        p.hold(true);
        p.hold(false);
        p.until(|p| p.a.d.targets.len() >= 2);
        assert_eq!(p.a.d.targets.len(), 2);
        for (i, (at, held, event)) in p.a.d.targets.iter().enumerate() {
            assert!(at.distance(Point::new(358, 23)) <= 3);
            assert_eq!(*event, Some(Input::Button(0, i == 0)));
            assert_eq!(*held, u8::from(i == 0));
        }
        assert!(p.a.d.captured && matches!(p.b.role, Role::Guest(g) if g.buttons==0));
        p.steer(Point::new(view.x + 177, view.y + 134));
        p.until(|p| p.a.d.direct);
        assert!(p.a.d.captured && p.a.out.as_ref().unwrap().held == 0);
    }
}
#[test]
fn a_late_title_click_cannot_revoke_an_active_original() {
    let mut p = Pair::new(false, Edge::Left);
    p.a.d.native_caption = true;
    let (_, view) = point_at_original(&mut p);
    p.until(|p| p.a.d.direct);
    for x in [115, 285] {
        // Both packets can arrive after the pointer has re-entered the
        // native content area. Neither is a second physical mouse.
        let point = Point::new(view.x + x, view.y + 16);
        for down in [true, false] {
            p.b.view_send(point, Some(Input::Button(0, down)));
        }
    }
    p.until(|p| p.a.d.targets.len() >= 2);
    assert!(p.a.d.captured && p.a.d.resumed == 1);
    assert_eq!(p.a.d.targets.len(), 2);
    assert!(p.a.d.targets[0].0.x > EDITOR.w / 2);
    assert_eq!(p.a.d.targets[1].2, Some(Input::Button(0, false)));
    assert!(matches!(p.b.role, Role::Guest(_)));
    p.back();
}
#[test]
fn a_late_desktop_click_on_the_view_is_not_a_second_mouse() {
    for mac in [true, false] {
        let mut p = Pair::new(mac, Edge::Left);
        p.a.d.continuous = mac;
        let (_, view) = point_at_original(&mut p);
        if !mac {
            p.until(|p| p.a.d.direct);
        }
        let q = Point::new(view.x + 170, view.y + 120);
        for down in [1, 0] {
            p.b.event(event(true, native::RELAY_BUTTON, 0, down, q, ""));
        }
        p.until(|p| p.a.d.targets.len() == 2);
        assert!(p.a.d.captured && matches!(p.b.role, Role::Guest(_)));
        assert_eq!(p.a.d.targets[0].2, Some(Input::Button(0, true)));
        assert_eq!(p.a.d.targets[1].2, Some(Input::Button(0, false)));
        p.back();
    }
}
#[test]
fn a_real_second_mouse_press_immediately_reclaims_the_viewer() {
    let mut p = Pair::new(false, Edge::Left);
    let (_, view) = point_at_original(&mut p);
    p.until(|p| p.a.d.direct);
    let q = Point::new(view.x + 180, view.y + 140);
    for down in [1, 0] {
        p.b.event(event(true, native::BUTTON, 0, down, q, ""));
    }
    p.until(|p| p.a.d.targets.len() == 2);
    assert!(!p.a.d.captured && !p.a.d.direct && matches!(p.b.role, Role::Local));
    assert_eq!(p.a.d.targets[0].2, Some(Input::Button(0, true)));
    assert_eq!(p.a.d.targets[1].2, Some(Input::Button(0, false)));
}
#[test]
fn obscuring_either_end_switches_out_of_direct_mode() {
    for viewer in [true, false] {
        let mut p = Pair::new(false, Edge::Left);
        point_at_original(&mut p);
        p.until(|p| p.a.d.direct);
        if viewer {
            p.b.d.covered = true;
        } else {
            p.a.d.covered = true;
        }
        p.until(|p| !p.a.d.direct);
        assert_eq!(p.a.d.resumed, 1);
        assert!(p.a.d.targets.is_empty());
        assert!(p.a.d.captured);
        p.back();
    }
}
#[test]
fn unplug_restores_real_window_and_cursor_before_releasing_display() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        point_at_original(&mut p);
        p.until(|p| p.a.d.direct);
        p.a.d.attached = false;
        p.a.checked = Instant::now() - Duration::from_secs(1);
        assert!(!p.a.step());
        assert!(!p.a.d.direct && !p.a.d.captured && p.a.d.slot_closed);
        assert!(p.a.d.s.bounds().contains(p.a.d.hardware));
        assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
        assert!(p.a.d.s.work.contains(p.a.d.foreground.unwrap().origin()));
    }
}
#[test]
fn a_local_click_on_the_extension_is_not_a_second_crossing() {
    let mut p = Pair::new(false, Edge::Left);
    let slot = display_for(&p);
    p.a.slot = Some(slot);
    p.a.d.hardware = Point::new(slot.x + 800, slot.y + 530);
    p.a.d.borrowed = true;
    for b in [0, 1, 1, 0] {
        p.a.d.buttons = b;
        p.a.step();
        assert!(!p.a.d.captured && p.a.hand.is_none());
    }
    p.a.d.hardware = p.at(95);
    p.a.d.borrowed = false;
    p.a.step();
    p.enter();
    p.back();
}
#[test]
fn virtual_display_crossings_preserve_overshoot_in_all_directions() {
    for mac in [false, true] {
        for e in Edge::ALL {
            let mut p = Pair::new(mac, e);
            let slot = display_for(&p);
            p.a.slot = Some(slot);
            let raw = e.at(p.a.d.s, 368, -95);
            let depth = e.opposite().depth(slot.map(raw, p.b.d.s.bounds()), p.b.d.s);
            let expected = e.project(e.at(p.a.d.s, 368, 0), p.a.d.s, p.b.d.s, depth);
            p.a.d.hardware = raw;
            p.until(|p| matches!(p.b.role, Role::Guest(_)));
            assert_eq!(p.b.d.hardware, expected);
            assert!(e.opposite().depth(expected, p.b.d.s) > 10);
            p.back();
        }
    }
}
#[test]
fn verified_native_move_can_start_on_first_edge_sample() {
    let mut p = Pair::new(false, Edge::Left);
    let at = p.at(0);
    let initial = EDITOR.at(at.x - 120, at.y - 15);
    p.a.d.foreground = Some(initial);
    p.a.d.hardware = at;
    p.a.d.buttons = 1;
    p.a.d.native_move = true;
    p.a.step();
    assert!(p.a.d.captured);
    p.until(|p| p.b.hand.is_some());
    p.hold(false);
    p.until(|p| p.b.view.as_ref().is_some_and(|v| v.interactive()));
    p.back();
}

#[test]
fn late_window_manager_move_during_handoff_retries_but_manual_recall_wins() {
    let mut p = Pair::new(false, Edge::Left);
    p.transfer();
    let id = p.b.view.as_ref().unwrap().id;
    let parked = p.a.d.foreground.unwrap();
    p.a.d.foreground = Some(EDITOR.at(-60, 310));
    p.until(|p| {
        p.a.d
            .moves
            .iter()
            .filter(|m| m.1 == Placement::Park)
            .count()
            == 2
    });
    assert_eq!(p.b.view.as_ref().unwrap().id, id);
    assert!(p.b.view.as_ref().unwrap().interactive());
    assert_eq!(p.a.d.foreground.unwrap(), parked);
    thread::sleep(Duration::from_millis(170));
    p.a.step();
    let recalled = EDITOR.at(85, 162);
    p.a.d.foreground = Some(recalled);
    p.until(|p| p.a.out.is_none() && p.b.view.is_none());
    assert_eq!(p.a.d.foreground, Some(recalled));
    assert_eq!(
        p.a.d
            .moves
            .iter()
            .filter(|m| m.1 == Placement::Park)
            .count(),
        2
    );
}
#[test]
fn work_area_changes_do_not_end_a_transfer() {
    let mut p = Pair::new(true, Edge::Right);
    p.transfer();
    p.a.d.s.work = p.a.d.s.bounds();
    p.b.d.s.work.h -= 16;
    p.a.checked = Instant::now() - Duration::from_secs(1);
    p.b.checked = Instant::now() - Duration::from_secs(1);
    p.until(|p| p.a.peer.unwrap().screen == p.b.d.s && p.b.peer.unwrap().screen == p.a.d.s);
    assert!(p.a.out.is_some() && p.b.view.as_ref().unwrap().interactive());
    assert!(!p.a.d.slot_closed && !p.b.d.slot_closed);
    p.back();
}
#[test]
fn another_mouse_can_take_over_an_active_original_without_echo() {
    let mut p = Pair::new(false, Edge::Left);
    let (_, view) = point_at_original(&mut p);
    p.until(|p| p.a.d.direct);
    let q = Point::new(view.x + 190, view.y + 120);
    if let Role::Guest(g) = &mut p.b.role {
        g.last_motion = Instant::now() - Duration::from_secs(1);
    }
    p.b.d.hardware = q;
    p.settled();
    assert!(!p.a.d.direct && p.a.out.is_some());
    for b in [1, 0] {
        p.b.event(event(true, native::BUTTON, 0, b, q, ""));
    }
    p.until(|p| p.a.d.targets.len() == 2);
    assert_eq!(p.a.d.targets[0].2, Some(Input::Button(0, true)));
    assert_eq!(p.a.d.targets[1].2, Some(Input::Button(0, false)));
}

#[test]
fn mac_trackpad_can_alternate_between_native_windows_and_its_own_transferred_window() {
    let mut p = Pair::new(true, Edge::Right);
    p.a.d.continuous = true;
    let (source, view) = point_at_original(&mut p);
    let a = Point::new(view.x + 150, view.y + 120);
    let b = Point::new(WIN.w - 100, WIN.h - 200);
    assert!(view.contains(a) && !view.contains(b));
    p.b.d.actions.clear();
    for point in [b, a, b, a, b] {
        p.steer(point);
        if point == a {
            p.a.d.hardware = view.map(point, source);
            p.a.event(event(false, native::PAUSE_KEYS, 0, 0, ZERO, ""));
            p.a.event(event(false, native::SCROLL, -36, 0, ZERO, ""));
        }
        p.hold(true);
        p.hold(false);
        assert!(p.a.d.captured && !p.a.d.direct);
        assert!(matches!(p.b.role, Role::Guest(g) if g.buttons == 0));
    }
    p.until(|p| p.a.d.targets.len() >= 6);
    let local: Vec<_> =
        p.b.d
            .actions
            .iter()
            .filter_map(|(at, _, input)| input.as_ref().inspect(|_| assert!(at.distance(b) <= 2)))
            .cloned()
            .collect();
    let remote: Vec<_> =
        p.a.d
            .targets
            .iter()
            .filter_map(|(_, _, i)| i.clone())
            .collect();
    let click = [Input::Button(0, true), Input::Button(0, false)];
    assert_eq!(
        local,
        click.iter().cycle().take(6).cloned().collect::<Vec<_>>()
    );
    assert_eq!(
        remote,
        [
            Input::Scroll(-36, 0),
            Input::Button(0, true),
            Input::Button(0, false)
        ]
        .iter()
        .cycle()
        .take(6)
        .cloned()
        .collect::<Vec<_>>()
    );
    p.back();
}

#[test]
fn after_a_click_and_scroll_one_viewer_correction_cannot_eject_the_trackpad() {
    for evidence in [None, Some(false)] {
        let mut p = Pair::new(true, Edge::Right);
        p.a.d.continuous = true;
        p.b.d.mouse_move = evidence;
        let (_, view) = point_at_original(&mut p);
        for n in 0..4 {
            p.hold(true);
            p.hold(false);
            p.a.event(event(false, native::SCROLL, 12, 0, ZERO, ""));
            p.until(|p| p.a.d.targets.len() == 3 * (n + 1));
            let Role::Guest(mut g) = p.b.role else {
                panic!()
            };
            g.last_motion = Instant::now() - Duration::from_millis(70);
            p.b.d.hardware.x += 51;
            p.b.receiving(g);
            let Role::Guest(mut g) = p.b.role else {
                panic!("shift revoked control")
            };
            assert!(g.pending_shift.is_some());
            g.pending_shift.as_mut().unwrap().1 -= Duration::from_millis(600);
            p.b.receiving(g);
            assert!(matches!(p.b.role, Role::Guest(_)));
            p.steer(Point::new(view.x + 225, view.y + 135 + 17 * n as i32));
            assert!(matches!(p.b.role,Role::Guest(g) if g.pending_shift.is_none()));
            assert!(p.a.d.captured);
        }
        let Role::Guest(mut g) = p.b.role else {
            panic!()
        };
        g.last_motion = Instant::now() - Duration::from_secs(1);
        p.b.d.hardware.x += 13;
        if evidence.is_some() {
            p.b.d.mouse_move = Some(true);
        } else {
            p.b.receiving(g);
            let Role::Guest(next) = p.b.role else {
                panic!()
            };
            g = next;
            g.pending_shift.as_mut().unwrap().1 -= Duration::from_millis(25);
            p.b.d.hardware.x += 21;
        }
        p.b.receiving(g);
        assert!(matches!(p.b.role, Role::Local));
        p.settled();
        assert!(p.a.out.is_some() && p.b.view.as_ref().unwrap().interactive());
    }
}

#[test]
fn a_continuous_trackpad_stays_on_windows_across_its_own_mac_application() {
    let mut p = Pair::new(true, Edge::Right);
    p.a.d.continuous = true;
    let (original, view) = point_at_original(&mut p);
    p.until(|p| !p.a.d.hover_events.is_empty());
    for i in 0..4 {
        let pt = Point::new(view.x + 165 + 19 * i, view.y + 132);
        p.steer(pt);
        p.until(|p| {
            p.a.d.hover_events.last().is_some_and(|event| {
                event.is_some_and(|at| at.distance(view.map(pt, original.at(0, 0))) <= 2)
            })
        });
        // A real OS cursor on the virtual screen is independent of the
        // continuous trackpad deltas used to control Windows.
        p.a.d.hardware = view.map(pt, original);
        p.a.event(event(false, native::PAUSE_KEYS, 0, 0, ZERO, ""));
        p.hold(true);
        p.hold(false);
        p.until(|p| p.a.d.targets.len() == (i as usize + 1) * 2);
        assert!(p.a.d.captured && !p.a.d.direct);
        assert_eq!(p.a.d.resumed, 0);
        p.steer(Point::new(view.right() + 35, view.y + 125));
        p.until(|p| p.a.d.hover_events.last() == Some(&None));
        assert!(p.a.d.captured && p.b.view.as_ref().unwrap().interactive());
    }
    p.back();
    assert_eq!(
        p.a.d
            .targets
            .iter()
            .filter(|(_, _, i)| *i == Some(Input::Button(0, true)))
            .count(),
        4
    );
}

#[test]
fn native_hover_renews_but_leaves_when_hidden_without_mouse_movement() {
    for mac in [true, false] {
        let mut p = Pair::new(mac, Edge::Right);
        p.transfer();
        p.back();
        let view = p.b.d.visible.unwrap().0;
        let point = Point::new(view.x + 120, view.y + 155);
        p.b.d.hardware = point;
        p.until(|p| p.a.d.hover_events.iter().any(|e| e.is_some()));
        p.until(|p| p.a.d.renewals > 0);
        assert_eq!(p.b.d.shape, 1);
        let id = p.b.view.as_ref().unwrap().id;
        assert_eq!(p.a.d.hover_events.len(), 1);
        assert!(p.a.receive(Msg::Hover(id + 2, None)));
        assert_eq!(p.a.d.hover_events.len(), 1);
        p.b.d.covered = true;
        p.until(|p| p.a.d.hover_events.last() == Some(&None));
        assert_eq!(p.b.d.shape, 0);
        p.b.d.covered = false;
        p.until(|p| p.a.d.hover_events.len() == 3);
        p.until(|p| p.b.d.shape == 1);
        p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, ""));
        p.until(|p| p.a.d.hover_events.len() == 4);
        assert_eq!(p.a.d.hover_events.last(), Some(&None));
        assert!(p.a.d.targets.is_empty());
    }
}

#[test]
fn only_the_current_window_can_choose_a_cursor_shape() {
    let mut p = Pair::new(true, Edge::Right);
    p.a.d.continuous = true;
    p.transfer();
    let id = p.b.view.as_ref().unwrap().id;
    let r = p.b.d.visible.unwrap().0;
    p.steer(Point::new(r.x + 123, r.y + 185));
    p.b.event(event(
        true,
        native::MOVE,
        0,
        0,
        Point::new(r.x + 123, r.y + 185),
        "",
    ));
    p.until(|p| p.b.d.shape == 1);
    p.b.receive(Msg::Shape(id + 2, 2));
    p.b.receive(Msg::Shape(id, 31));
    assert_eq!(p.b.d.shape, 1);
    p.b.command(Command::Return);
    assert_eq!(p.b.d.shape, 0);
    p.b.receive(Msg::Shape(id, 2));
    assert_eq!(p.b.d.shape, 0);
}
#[test]
fn a_dpi_change_during_landing_does_not_shrink_the_original_on_recall() {
    let mut p = Pair::new(false, Edge::Left);
    p.transfer();
    let parked = p.a.d.foreground.unwrap();
    p.a.d.foreground = Some(Rect::new(parked.x, parked.y, 488, 288));
    p.until(|p| p.b.view.as_ref().is_some_and(|v| v.original.w == 488));
    p.b.command(Command::Return);
    p.until(|p| p.a.out.is_none());
    let actual = p.a.d.foreground.unwrap();
    assert_eq!((actual.w, actual.h), (EDITOR.w, EDITOR.h));
}
#[test]
fn same_side_layout_revision_and_access_recovery_complete_the_handshake() {
    let mut p = Pair::new(true, Edge::Right);
    p.a.command(Command::Layout(Layout {
        mac: p.a.layout.mac,
        revision: 108,
    }));
    p.until(|p| p.a.ready() && p.b.ready() && p.b.layout.revision == 108);
    p.a.d.access = false;
    p.a.checked = Instant::now() - Duration::from_secs(2);
    p.until(|p| !p.a.ready() && !p.b.ready());
    p.a.d.access = true;
    p.a.checked = Instant::now() - Duration::from_secs(2);
    p.until(|p| p.a.ready() && p.b.ready());
    p.enter();
    p.back();
}
#[test]
fn an_unrealistic_viewport_cannot_reposition_the_physical_mouse() {
    let mut p = Pair::new(false, Edge::Left);
    p.transfer();
    let id = p.b.view.as_ref().unwrap().id;
    let Role::Drive(a) = p.a.role else { panic!() };
    let area = display_for(&p);
    p.a.slot = Some(area);
    p.a.d.foreground = Some(EDITOR.at(area.x + 34, area.y + 10));
    for invalid in [
        Msg::Over(a.seq, Some((id, Rect::new(0, 0, 65535, 65535)))),
        Msg::Over(a.seq, Some((id + 2, p.b.d.s.bounds()))),
        Msg::Over(a.seq, Some((id, Rect::new(-800, -120, 1920, 1080)))),
    ] {
        assert!(p.a.receive(invalid));
        assert!(matches!(p.a.role,Role::Drive(d) if d.hover.is_none()));
    }
    assert!(!p.a.d.direct);
    p.back();
}

#[path = "../examples/desktop/trackpad.rs"]
mod trackpad;
