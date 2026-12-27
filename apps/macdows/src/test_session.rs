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
        self.foreground
    }
    fn title(&self, src: Source) -> String {
        assert_eq!(src, WINDOW);
        "Macdows 测试编辑器".into()
    }
    fn stream(&mut self, src: Source, id: u64, v: Video) -> Live {
        assert_eq!(src, WINDOW);
        if !self.wait_video {
            frame(id, &v);
        }
        Live(self.live.clone())
    }
    fn end_drag(&mut self, src: Source) {
        assert_eq!(src, WINDOW);
        self.motion = None;
    }
    fn place(&mut self, src: Source, r: Rect, mode: Placement) -> bool {
        assert_eq!(src, WINDOW);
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
    fn hit(&self, p: Point) -> bool {
        self.visible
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
            p.a.event(event(false, native::TEXT, 0, 0, ZERO, "可编辑 · 246"));
            p.a.event(event(false, native::KEY, 65, 2, ZERO, ""));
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
    p.b.event(event(true, native::DISMISS, 1, 0, ZERO, ""));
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
fn minimizing_is_local_and_reveal_keeps_the_same_session_and_image() {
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
