//! A dragged window keeps its original process. Each peer owns only local OS
//! identifiers. The two Grab values describe complementary pieces at the seam.
use super::*;
#[path = "caret.rs"]
mod caret;
#[path = "window_state.rs"]
mod state;
const NORMAL: Rect = Rect::new(0, 0, 65536, 65536);

pub(super) struct Outgoing<F> {
    pub id: u64,
    pub title: String,
    pub(super) src: Source,
    home: Rect,
    resized: bool,
    size: Rect,
    stream: Option<F>,
    state: state::Origin,
    detached: bool,
    presented: bool,
    pub(super) parked: bool,
    wants_park: bool,
    following: Option<Rect>,
    followed: Option<Instant>,
    landing: Option<Landing>,
    checked: Instant,
    started: Instant,
    pub(super) held: u8,
    cursor: Point,
    inspect: Option<(Instant, Point)>,
    revisit: bool,
    hovered: Option<Point>,
    shape: u8,
    pub(super) caret: caret::Tracker,
}
impl<F> Outgoing<F> {
    pub(super) fn inspect_at(&mut self, p: Point, mac: bool, entering: bool) {
        if entering {
            // The viewer may have restored its arrow while the pointer was
            // outside, even when we re-enter on exactly the previous shape.
            self.shape = u8::MAX;
        }
        let mut due = Instant::now() + Duration::from_millis(if mac { 65 } else { 12 });
        if !mac && let Some((next, _)) = self.inspect {
            // Throttle Win32 sampling instead of postponing it indefinitely
            // while the mouse is moving through a text box.
            due = due.min(next);
        }
        self.inspect = Some((due, p));
        self.revisit = !mac;
    }
}
struct Landing {
    since: Instant,
    next: Instant,
    attempts: u8,
}
impl Landing {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            since: now,
            next: now,
            attempts: 0,
        }
    }
}
fn on_display(r: Rect, s: Screen, slot: Option<Rect>) -> bool {
    // Some DWM frames have a transparent shadow or a fractional DPI
    // inset straddling the seam. Test the app, not its outermost pixel.
    let inset = s.px(6).min(r.w / 4).min(r.h / 4);
    let visible = r.right() > inset && r.bottom() > inset && r.x < s.w - inset && r.y < s.h - inset;
    !visible && slot.is_none_or(|extra| extra.contains(Point::new(r.x + r.w / 2, r.y + r.h / 2)))
}
pub(super) struct Portal {
    pub id: u64,
    pub title: String,
    pub(super) original: Rect,
    pub(super) rect: Rect,
    phase: Option<ViewState>,
    frame: bool,
    pub focus: bool,
    caret_ticket: Option<u64>,
    pub minimized: bool,
    zoomed: Option<Rect>,
    reflow_on_drop: bool,
    held: u8,
    pub(super) cursor: Point,
    last_title: Option<(Instant, Point)>,
    hover: Option<(Point, Instant)>,
    hover_checked: Instant,
    state: state::Viewer,
}
impl Portal {
    fn request_wake(&mut self, link: &Link) {
        if std::mem::take(&mut self.state.suspended) {
            link.send(Msg::RestoreSource(self.id));
        }
    }
    pub fn zoomed(&self) -> bool {
        self.zoomed.is_some()
    }
    pub fn interactive(&self) -> bool {
        self.frame && !self.minimized && self.phase == Some(ViewState::Window)
    }
    fn place(&mut self, d: &mut impl Desktop, r: Rect, phase: Option<ViewState>) {
        if self.phase == phase && self.rect == r && phase != Some(ViewState::Drop) {
            return;
        }
        self.phase = phase;
        self.rect = r;
        if self.frame {
            self.present(d);
        }
    }
    fn present(&mut self, d: &mut impl Desktop) {
        if let Some(phase) = self.phase {
            if phase == ViewState::Transit {
                self.focus = false;
                self.caret_ticket = None;
            }
            d.show(self.rect, phase, &self.title);
            if phase == ViewState::Drop {
                self.minimized = false;
                self.phase = Some(ViewState::Window);
                self.focus = true;
            }
        } else {
            d.hide(false);
            self.focus = false;
            self.caret_ticket = None;
        }
    }
    fn update(&mut self, p: Point, input: Option<Input>) -> Msg {
        self.cursor = self.rect.bound(p);
        if let Some(Input::Button(n, pressed)) = &input {
            if *pressed {
                self.held |= 1 << n;
            } else {
                self.held &= !(1 << n);
            }
        }
        let q = self.rect.map(self.cursor, NORMAL);
        Msg::Point(self.id, q.x as u16, q.y as u16, input)
    }
}
#[derive(Debug, Clone, Copy)]
pub(super) struct Hand {
    pub c: Carry,
    native: bool,
    last: Option<(Rect, Rect, Aspect)>,
}
#[derive(Debug, Clone, Copy)]
pub(super) struct Probe {
    src: Source,
    start: Point,
    window: Rect,
    confirmed: bool,
    prepared: bool,
    last: Option<(Instant, Point)>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Hit {
    Title,
    Minimize,
    Zoom,
    Close,
}
#[derive(Debug, Clone, Copy)]
pub(super) enum Gesture {
    Title { start: Point, grab: Grab, hit: Hit },
    Resize { start: Point, r: Rect, sides: u8 },
}
const LEFT: u8 = 1;
const TOP: u8 = 2;
const RIGHT: u8 = 4;
const BOTTOM: u8 = 8;

fn good_size(w: i32, h: i32) -> bool {
    (60..=16384).contains(&w) && (40..=16384).contains(&h) && (w as i64 * h as i64) <= 50_000_000
}
fn resized(mut r: Rect, start: Point, p: Point, sides: u8, screen: Screen) -> Rect {
    let dx = p.x - start.x;
    let dy = p.y - start.y;
    let min_w = screen.px(190).min(r.w).min(screen.work.w);
    let min_h = screen.px(110).min(r.h).min(screen.work.h);
    if sides & LEFT != 0 {
        let end = r.right();
        r.x = (r.x + dx).clamp(screen.work.x.min(end - min_w), end - min_w);
        r.w = end - r.x;
    }
    if sides & TOP != 0 {
        let end = r.bottom();
        r.y = (r.y + dy).clamp(screen.work.y.min(end - min_h), end - min_h);
        r.h = end - r.y;
    }
    if sides & RIGHT != 0 {
        r.w = (r.w + dx).clamp(min_w, (screen.work.right() - r.x).max(min_w));
    }
    if sides & BOTTOM != 0 {
        r.h = (r.h + dy).clamp(min_h, (screen.work.bottom() - r.y).max(min_h));
    }
    r
}
fn title_hit(original: Rect, pt: Point, s: Screen, mac: bool) -> Option<Hit> {
    let x = pt.x * 1000 / s.scale;
    let y = pt.y * 1000 / s.scale;
    if mac {
        if (5..=30).contains(&y) && (5..=63).contains(&x) {
            return Some(if x < 25 {
                Hit::Close
            } else if x < 45 {
                Hit::Minimize
            } else {
                Hit::Zoom
            });
        }
    } else if y <= 32 {
        let right = (original.w - pt.x) * 1000 / s.scale;
        if right < 138 {
            return Some(if right < 46 {
                Hit::Close
            } else if right < 92 {
                Hit::Zoom
            } else {
                Hit::Minimize
            });
        }
    }
    (y < if mac { 38 } else { 36 }).then_some(Hit::Title)
}

impl<D: Desktop> Session<D> {
    // A blocked compositor can hide the start of a drag. Never infer a
    // drag from a hovered object. Require an OS move loop on the same root.
    pub(super) fn catch_native_move(&mut self, p: Point) {
        if self.here.video
            && !self.mac
            && let Some(src) = self.d.pick(p)
            && self.d.moving(src)
            && let Some(window) = self.d.geometry(src)
            && window.contains(p)
            && good_size(window.w, window.h)
            && p.y - window.y < self.here.screen.px(75)
        {
            self.probe = Some(Probe {
                src,
                start: p,
                window,
                confirmed: true,
                prepared: false,
                last: None,
            });
        }
    }
    pub(super) fn press(&mut self, p: Point) {
        self.probe = None;
        if !self.here.video || self.out.is_some() || self.on_view(p) {
            return;
        }
        if let Some(src) = self.d.pick(p)
            && let Some(window) = self.d.geometry(src)
            && window.contains(p)
            && good_size(window.w, window.h)
            && p.y - window.y <= self.here.screen.px(75)
        {
            self.probe = Some(Probe {
                src,
                start: p,
                window,
                confirmed: false,
                prepared: false,
                last: None,
            });
        }
    }
    fn check_drag(&mut self, p: Point) {
        let Some(mut test) = self.probe else {
            return;
        };
        let a = self.here.screen;
        let e = self.edge();
        let at_seam = e.depth(p, a) == 0;
        if (!at_seam && test.start.distance(p) < a.px(4) as u32)
            || (self.mac
                && !at_seam
                && test
                    .last
                    .is_some_and(|(t, _)| t.elapsed() < Duration::from_millis(6)))
            || test
                .last
                .is_some_and(|(t, q)| q == p && t.elapsed() < Duration::from_millis(12))
        {
            return;
        }
        let Some(r) = self.d.geometry(test.src) else {
            self.probe = None;
            return;
        };
        if !good_size(r.w, r.h) {
            self.probe = None;
            return;
        }
        let dx = p.x - test.start.x;
        let dy = p.y - test.start.y;
        let wx = r.x - test.window.x;
        let wy = r.y - test.window.y;
        let follows = (wx.abs() >= a.px(3) && dx.signum() == wx.signum()
            || wy.abs() >= a.px(3) && dy.signum() == wy.signum())
            && p.x >= r.x - a.px(90)
            && p.x < r.right() + a.px(90)
            && p.y >= r.y - a.px(65)
            && p.y <= r.y + a.px(135);
        let same_size = test.window.w == r.w && test.window.h == r.h;
        let unmaximized =
            test.window.w >= a.work.w - a.px(12) && test.window.h >= a.work.h - a.px(12);
        let window_travel = e.depth(test.window.origin(), a) - e.depth(r.origin(), a);
        let native_move = self.d.moving(test.src);
        // A rapid fling may have moved the cursor to the edge before our
        // first sample of the down state. Reconstruct the grab from the
        // window that caught up, only after seeing it move in that direction.
        let coalesced = at_seam
            && (window_travel >= a.px(4) || native_move)
            && r.contains(p)
            && p.y - r.y < a.px(75)
            && test.start.distance(p) < a.px(4) as u32;
        if (follows || native_move || coalesced)
            && (same_size || unmaximized && r.w < test.window.w)
        {
            test.confirmed = true;
        }
        test.last = Some((Instant::now(), p));
        self.probe = Some(test);
        let towards = (e.depth(test.start, a) - e.depth(p, a)).max(window_travel);
        if !test.confirmed || (towards < a.px(4) && !coalesced) || self.out.is_some() {
            return;
        }
        let grab = if same_size && !coalesced {
            Grab::new(
                r,
                Point::new(
                    r.x + test.start.x - test.window.x,
                    r.y + test.start.y - test.window.y,
                ),
            )
        } else {
            Grab::new(r, p)
        };
        let spill = e.overflow(grab.under(p), a);
        if spill < a.px(4) && e.depth(p, a) > a.px(1) {
            if self.mac && !test.prepared && spill >= -a.px(260) && towards >= a.px(12) {
                self.d.prepare_capture(test.src);
                test.prepared = true;
                self.probe = Some(test);
            }
            return;
        }
        let id = self.id();
        let title = self.d.title(test.src);
        let home = r.at(test.window.x, test.window.y).fit(a.work);
        self.send(Msg::Offer {
            id,
            title: title.clone(),
            source: r,
        });
        let stream = self.d.stream(test.src, id, self.link.video.clone());
        self.out = Some(Outgoing {
            id,
            src: test.src,
            title,
            home,
            resized: false,
            size: r,
            stream: Some(stream),
            state: state::Origin::default(),
            detached: false,
            presented: false,
            parked: false,
            wants_park: false,
            following: None,
            followed: None,
            landing: None,
            checked: Instant::now(),
            started: Instant::now(),
            held: 0,
            cursor: Point::default(),
            inspect: None,
            revisit: false,
            hovered: None,
            shape: 0,
            caret: caret::Tracker::default(),
        });
        let c = Carry {
            id,
            here: grab,
            there: grab.on(a, self.peer.unwrap().screen),
        };
        self.hand = Some(Hand {
            c,
            native: true,
            last: None,
        });
        self.probe = None;
    }
    pub(super) fn drag(&mut self, p: Point) {
        if let Some(gesture) = self.gesture {
            let Some(v) = &mut self.view else {
                self.gesture = None;
                return;
            };
            match gesture {
                Gesture::Resize { start, r, sides } => {
                    let before = v.rect;
                    let r = resized(r, start, p, sides, self.here.screen);
                    v.place(&mut self.d, r, Some(ViewState::Window));
                    if r != before {
                        self.request_size(sides, false);
                    }
                }
                Gesture::Title {
                    start,
                    grab,
                    hit: Hit::Title,
                } if start.distance(p) >= self.here.screen.px(3) as u32 => {
                    self.gesture = None;
                    let mut g = grab;
                    if let Some(r) = v.zoomed.take() {
                        let at = v.rect.map(start, r);
                        g = Grab::new(r, at);
                        v.reflow_on_drop = true;
                    }
                    let offset = g.original.at(0, 0).map(g.offset, v.original.at(0, 0));
                    let c = Carry {
                        id: v.id,
                        here: g,
                        there: Grab {
                            original: v.original,
                            offset,
                        },
                    };
                    self.hand = Some(Hand {
                        c,
                        native: false,
                        last: None,
                    });
                }
                _ => {}
            }
        }
        if self.probe.is_some() {
            self.check_drag(p);
        }
        if self.hand.is_some() {
            self.follow(p);
        }
    }
    pub(super) fn follow(&mut self, p: Point) {
        let Some(hand) = self.hand else {
            return;
        };
        let c = hand.c;
        let here = c.here.under(p);
        let a = self.here.screen;
        let b = self.peer.unwrap().screen;
        let edge = self.edge();
        let there = c.here.other(p, edge, a, b, c.there);
        let aspect = if edge.overflow(here, a) > 0 {
            Aspect::Slice
        } else {
            Aspect::Park
        };
        let next = (here, there, aspect);
        if hand.last == Some(next) {
            return;
        }
        if !hand.native {
            if let Some(v) = &mut self.view
                && v.id == c.id
            {
                v.place(&mut self.d, here, Some(ViewState::Window));
            } else if let Some(o) = &mut self.out
                && o.id == c.id
            {
                o.wants_park = false;
                o.landing = None;
                o.parked = false;
                if self.mac {
                    o.following = Some(here);
                } else if !self.d.place(o.src, here, Placement::Follow) {
                    self.failed(c.id);
                    return;
                }
            }
        }
        if hand
            .last
            .is_none_or(|(_, r, k)| k != aspect || (k == Aspect::Slice && r != there))
        {
            self.send(Msg::Place(c.id, there, aspect));
        }
        if let Some(h) = &mut self.hand {
            h.last = Some(next);
        }
    }
    pub(super) fn depart(&mut self) -> Option<Carry> {
        let hand = self.hand.take()?;
        let id = hand.c.id;
        if let Some(o) = &mut self.out
            && o.id == id
        {
            if hand.native {
                if !self.d.protect(o.src, o.home) {
                    self.end(id, None, true);
                    self.report("无法保证原窗口能够取回，已取消这次传送。");
                    return None;
                }
                self.d.end_drag(o.src);
            }
            o.detached = true;
            o.following = None;
        } else if let Some(v) = &mut self.view
            && v.id == id
        {
            // This surface will now be the trailing, click-through slice.
            v.place(&mut self.d, v.rect, Some(ViewState::Transit));
        }
        self.gesture = None;
        self.probe = None;
        Some(hand.c.reversed())
    }
    pub(super) fn attach(&mut self, mut c: Carry) -> bool {
        if !c.valid() || self.hand.is_some() {
            return false;
        }
        // The app can finish a pending resize (or a DPI change) between
        // the grab and handoff. Its identity comes from the offer, never
        // from geometry. Rebase the grab on our last confirmed dimensions.
        let rebase = |grab: &mut Grab, r: Rect| {
            if grab.original.w != r.w || grab.original.h != r.h {
                grab.offset = grab.original.at(0, 0).map(grab.offset, r.at(0, 0));
                grab.original = r;
            }
        };
        if let Some(v) = &mut self.view
            && v.id == c.id
        {
            if !good_size(c.there.original.w, c.there.original.h) {
                return false;
            }
            rebase(&mut c.there, v.original);
            v.zoomed = None;
        } else if let Some(o) = &mut self.out
            && o.id == c.id
            && o.detached
        {
            if !good_size(c.here.original.w, c.here.original.h) || o.state.asleep {
                return false;
            }
            rebase(&mut c.here, o.size);
            o.parked = false;
            o.wants_park = false;
            o.landing = None;
            o.following = None;
        } else {
            return false;
        }
        self.gesture = None;
        self.probe = None;
        self.hand = Some(Hand {
            c,
            native: false,
            last: None,
        });
        true
    }
    pub(super) fn release(&mut self, p: Point) {
        self.probe = None;
        if self.hand.is_some() {
            self.drop_here(p);
        } else if self.gesture.is_some() {
            self.view_release(p, 0);
        }
    }
    pub(super) fn drop_here(&mut self, p: Point) {
        let Some(hand) = self.hand.take() else {
            return;
        };
        let id = hand.c.id;
        let final_rect = hand.c.here.under(p).fit(self.here.screen.work);
        if let Some(v) = &mut self.view
            && v.id == id
        {
            v.place(&mut self.d, final_rect, Some(ViewState::Drop));
            // Fit an oversized source to the destination's work area by
            // asking the native application to lay out its content there.
            let from = if v.state.scale > 0 {
                v.state.scale
            } else {
                self.peer.unwrap().screen.scale
            };
            let to = self.here.screen.scale;
            v.reflow_on_drop |= state::convert(v.original.w, from, to) > final_rect.w + 2
                || state::convert(v.original.h, from, to) > final_rect.h + 2;
            let reflow = v.frame && std::mem::take(&mut v.reflow_on_drop);
            self.send(Msg::Place(id, hand.c.there.original, Aspect::Drop));
            if reflow {
                self.request_size(0, true);
            }
        } else {
            // A native drag released before the cursor crossed belongs to its OS.
            self.end(id, (!hand.native).then_some(final_rect), true);
        }
    }

    pub(super) fn window_message(&mut self, m: Msg) {
        match m {
            Msg::Offer { id, title, source } => {
                if self.view.is_some()
                    || !self.other_id(id)
                    || !source.valid()
                    || !good_size(source.w, source.h)
                    || title.len() > 768
                    || title.chars().any(|c| c.is_control())
                    || !self.peer.is_some_and(|p| p.video)
                {
                    self.send(Msg::Unavailable(id));
                    return;
                }
                self.view = Some(Portal {
                    id,
                    title,
                    original: source,
                    rect: source,
                    phase: None,
                    frame: false,
                    minimized: false,
                    focus: false,
                    caret_ticket: None,
                    zoomed: None,
                    reflow_on_drop: false,
                    held: 0,
                    cursor: Point::default(),
                    last_title: None,
                    hover: None,
                    hover_checked: Instant::now(),
                    state: state::Viewer::default(),
                });
            }
            Msg::Place(id, r, mode) if r.valid() => {
                if self.hand.is_some_and(|h| h.c.id == id) {
                    return;
                }
                if let Some(v) = &mut self.view
                    && v.id == id
                {
                    if mode != Aspect::Drop {
                        let state = (mode == Aspect::Slice).then_some(ViewState::Transit);
                        v.place(&mut self.d, r, state);
                    }
                } else if let Some(o) = &mut self.out
                    && o.id == id
                    && o.detached
                {
                    if mode == Aspect::Slice {
                        o.wants_park = false;
                        o.landing = None;
                        o.parked = false;
                        let r = o.size.at(r.x, r.y);
                        if self.mac {
                            o.following = Some(r);
                        } else if !self.d.place(o.src, r, Placement::Follow)
                            && (self.slot.is_none() || self.d.geometry(o.src).is_none())
                        {
                            self.failed(id);
                        }
                    } else {
                        o.following = None;
                        o.wants_park = true;
                        self.park();
                    }
                }
            }
            Msg::Presented(id) => {
                if let Some(o) = &mut self.out
                    && o.id == id
                {
                    o.presented = true;
                    self.park();
                }
            }
            Msg::ViewBlur(id) => {
                if let Some(o) = self.out.as_mut().filter(|o| o.id == id) {
                    o.caret.start(0);
                    self.d.end_edit(o.src);
                }
            }
            Msg::WatchCaret(id, ticket) if self.other_id(ticket) => {
                if let Some(o) = self
                    .out
                    .as_mut()
                    .filter(|o| o.id == id && o.detached && o.presented && o.parked)
                {
                    o.caret.start(ticket);
                }
            }
            Msg::Caret(id, ticket, x, y, bottom) => {
                if let Some(v) = &self.view
                    && v.id == id
                    && v.caret_ticket == Some(ticket)
                    && v.interactive()
                    && v.focus
                    && let Some(r) = caret::decode(v.rect, x, y, bottom)
                {
                    self.d.view_caret(r);
                }
            }
            Msg::Shape(id, value) if value <= 3 => {
                if self
                    .view
                    .as_ref()
                    .is_some_and(|v| v.id == id && v.interactive())
                {
                    self.d.view_shape(value);
                }
            }
            Msg::Hover(id, next) => {
                let Some(o) = self.out.as_mut().filter(|o| o.id == id) else {
                    return;
                };
                let Some((x, y)) = next else {
                    o.shape = 0;
                    o.inspect = None;
                    if o.hovered.take().is_some() {
                        self.d.hover_state(o.src, false);
                    }
                    return;
                };
                if !o.detached
                    || !o.presented
                    || !o.parked
                    || o.held != 0
                    || !(matches!(self.role, Role::Local)
                        || matches!(self.role,Role::Drive(a) if a.accepted && a.direct.is_none() && self.d.continuous_pointer()))
                    || self.hand.is_some()
                    || self.gesture.is_some()
                    || self.probe.is_some()
                {
                    return;
                }
                let pt = NORMAL.map(Point::new(x.into(), y.into()), o.size.at(0, 0));
                if o.hovered == Some(pt) {
                    // A still pointer may extend an existing hover. Never
                    // take it back from someone using the original computer.
                    self.d.hover_state(o.src, true);
                } else {
                    self.d.hover(o.src, pt);
                    o.hovered = Some(pt);
                    o.inspect_at(pt, self.mac, false);
                }
            }
            Msg::Point(id, x, y, input) => {
                if input
                    .as_ref()
                    .is_some_and(|i| !i.valid() || matches!(i, Input::Physical(..)))
                {
                    return;
                }
                // The viewer may be finishing our own title click when the
                // physical mouse has already re-entered the content area.
                // Only an explicit Reclaim from the viewer changes ownership.
                let direct =
                    matches!(self.role,Role::Drive(a) if a.direct.is_some_and(|c|c.id==id));
                if direct && input.is_none() {
                    return;
                }
                let Some(o) = &mut self.out else {
                    return;
                };
                if id != o.id || !o.detached || !o.presented || !o.parked {
                    return;
                }
                // Moving a window to a different DPI can resize its native
                // backing store before the next regular geometry poll.
                if matches!(input, Some(Input::Button(_, true)))
                    && let Some(actual) = self.d.geometry(o.src)
                    && good_size(actual.w, actual.h)
                {
                    if !on_display(actual, self.here.screen, self.slot) {
                        return;
                    }
                    if actual.w != o.size.w || actual.h != o.size.h {
                        let dpi = state::scale(&self.d, o.src, self.here.screen.scale);
                        o.measured(actual, dpi, 0, &self.link);
                    }
                }
                let pt = NORMAL.map(Point::new(x.into(), y.into()), o.size.at(0, 0));
                if let Some(Input::Button(n, pressed)) = &input {
                    if (o.held & (1 << n) != 0) == *pressed {
                        return;
                    }
                    // The viewer already focused the title. Do not inject a
                    // second press on a real Windows caption or resize edge.
                    // Its matching up will also be ignored by the held mask.
                    if *n == 0 && *pressed && o.held == 0 && self.d.frame_hit(o.src, pt) {
                        route_event("viewer-frame");
                        return;
                    }
                    if direct && *pressed {
                        if self.d.sample().1 != 0 {
                            return;
                        }
                        self.leave_source(id);
                        route_event("viewer-client-resumed");
                    }
                }
                let Some(o) = &mut self.out else {
                    return;
                };
                if let Some(Input::Button(n, _)) = &input {
                    o.held ^= 1 << n;
                }
                o.cursor = pt;
                if input.is_none() || matches!(input, Some(Input::Button(..))) {
                    o.inspect_at(pt, self.mac, false);
                }
                let sent = if (matches!(self.role, Role::Local)
                    || matches!(self.role,Role::Drive(a) if a.accepted && a.direct.is_none() && self.d.continuous_pointer()))
                    && self.hand.is_none()
                    && self.gesture.is_none()
                    && self.probe.is_none()
                {
                    self.d.target_local(o.src, pt, o.held, input.as_ref())
                } else {
                    self.d.target(o.src, pt, o.held, input.as_ref())
                };
                if sent && input.is_some() {
                    o.caret.refresh();
                }
                if matches!(input, Some(Input::Scroll(..))) {
                    wheel_route(if sent {
                        "scroll-window"
                    } else {
                        "scroll-rejected"
                    });
                }
                if !sent && input.is_some() {
                    self.report("应用没有接收这次输入。可拖回原屏继续操作。");
                }
            }
            Msg::Resize(id, w, h, revision) => self.queue_resize(id, w, h, revision),
            Msg::Size(id, w, h, scale, revision) => self.received_size(id, w, h, scale, revision),
            Msg::SourceMinimized(id, mini) => self.source_visibility(id, mini),
            Msg::RestoreSource(id) => self.request_restore(id),
            Msg::MinimizeSource(id) => self.request_minimize(id),
            Msg::CloseSource(id) => self.request_close(id),
            Msg::CloseBlocked(id) if self.view.as_ref().is_some_and(|v| v.id == id) => {
                self.report("应用仍在运行，请检查是否有保存提示。");
            }
            _ => {}
        }
    }
    fn park(&mut self) {
        let Some(o) = &mut self.out else {
            return;
        };
        if !o.detached || !o.presented || !o.wants_park || o.parked {
            return;
        }
        let id = o.id;
        let state = o.landing.get_or_insert_with(Landing::new);
        if state.next > Instant::now() {
            return;
        }
        if state.attempts >= 4 || state.since.elapsed() > Duration::from_millis(540) {
            self.failed(id);
            return;
        }
        state.attempts += 1;
        state.next = Instant::now() + Duration::from_millis(42);
        if self.d.place(o.src, o.size, Placement::Park) {
            o.parked = true;
            o.checked = Instant::now();
        } else if self.slot.is_none() {
            self.failed(id);
        }
    }
    fn settle(&mut self) {
        let Some(o) = &mut self.out else {
            return;
        };
        let Some(state) = &mut o.landing else {
            return;
        };
        if state.next > Instant::now() {
            return;
        }
        if !o.parked {
            self.park();
            return;
        }
        let Some(r) = self.d.geometry(o.src) else {
            state.next = Instant::now() + Duration::from_millis(40);
            let id = o.id;
            if state.since.elapsed() > Duration::from_millis(420) {
                self.failed(id);
            }
            return;
        };
        if on_display(r, self.here.screen, self.slot) {
            if state.since.elapsed() >= Duration::from_millis(155) {
                o.landing = None;
            } else {
                state.next = Instant::now() + Duration::from_millis(48);
            }
            let dpi = state::scale(&self.d, o.src, self.here.screen.scale);
            o.measured(r, dpi, 0, &self.link);
            return;
        }
        // A queued native move can run after the initial SetWindowPos.
        // Retry only during handoff. A later manual recall always wins.
        if self.d.moving(o.src) || o.held != 0 {
            o.landing = None;
        } else {
            o.parked = false;
            self.park();
        }
    }
    // AX positioning is synchronous. Keep only the most recent location
    // while a window straddles the seam, and never replay it after a drop.
    fn flush_follow(&mut self) {
        let Some(o) = &mut self.out else { return };
        if o.followed
            .is_some_and(|at| at.elapsed() < Duration::from_millis(8))
        {
            return;
        }
        let Some(r) = o.following.take() else { return };
        if o.wants_park || o.parked || !o.detached {
            return;
        }
        o.followed = Some(Instant::now());
        let id = o.id;
        if !self.d.place(o.src, r, Placement::Follow)
            && (self.slot.is_none() || self.d.geometry(o.src).is_none())
        {
            self.failed(id);
        }
    }
    pub(super) fn update_windows(&mut self) {
        self.flush_follow();
        self.settle();
        self.poll_hover();
        if let Some(v) = &mut self.view
            && let Some(f) = self.link.frame_for(v.id)
        {
            let id = v.id;
            self.d.image(&f);
            if !v.frame {
                v.frame = true;
                v.present(&mut self.d);
                let reflow = v.interactive() && std::mem::take(&mut v.reflow_on_drop);
                self.send(Msg::Presented(id));
                if reflow {
                    self.request_size(0, true);
                }
            }
        }
        if !self.track_source() {
            return;
        }
        self.apply_resize();
        let Some(o) = &mut self.out else {
            return;
        };
        let id = o.id;
        if o.parked
            && o.detached
            && o.presented
            && o.held == 0
            && let Some((x, y, bottom)) = o.caret.poll(&mut self.d, o.src, o.size)
        {
            self.link.send(Msg::Caret(id, o.caret.ticket, x, y, bottom));
        }
        if o.parked
            && o.held == 0
            && let Some((t, p)) = o.inspect
            && t <= Instant::now()
        {
            // Chromium can set its cursor one compositor frame after the
            // initial hit test. Check the final position once more at rest.
            o.inspect = std::mem::take(&mut o.revisit)
                .then(|| (Instant::now() + Duration::from_millis(75), p));
            let shape = self.d.shape(o.src, p);
            if shape <= 3 && shape != o.shape {
                o.shape = shape;
                self.link.send(Msg::Shape(id, shape));
            }
        }
        if !o.stream.as_ref().is_some_and(Feed::healthy)
            || (!o.presented && o.started.elapsed() > Duration::from_secs(4))
        {
            self.failed(id);
            return;
        }
        if o.checked.elapsed() > Duration::from_millis(220) {
            o.checked = Instant::now();
            if o.detached && !self.d.protected() {
                self.failed(id);
                return;
            }
            let Some(now) = self.d.geometry(o.src) else {
                match self.d.minimized(o.src) {
                    Some(true) if o.parked => self.suspend_source(id),
                    None => self.source_closed(id),
                    _ => self.failed(id),
                }
                return;
            };
            let s = self.here.screen;
            if o.parked && o.landing.is_none() && !on_display(now, s, self.slot) {
                // A user recalled the real window from the dock, or this app
                // refuses to move outside the desktop. Do not fight the user.
                self.end(id, Some(now.fit(s.work)), true);
                self.report("原窗口已在本机显示，已结束这次传送。");
                return;
            }
            let dpi = state::scale(&self.d, o.src, self.here.screen.scale);
            o.measured(now, dpi, 0, &self.link);
        }
    }
    fn failed(&mut self, id: u64) {
        self.send(Msg::Unavailable(id));
        self.end(id, None, false);
        self.report("无法继续传送这个窗口，请检查应用和屏幕录制权限。");
    }
    pub(super) fn end(&mut self, id: u64, position: Option<Rect>, notify: bool) {
        let mut found = false;
        self.leave_source(id);
        if self.out.as_ref().is_some_and(|o| o.id == id) {
            found = true;
            let mut o = self.out.take().unwrap();
            drop(o.stream);
            for i in 0..3 {
                if o.held & (1 << i) != 0 {
                    o.held &= !(1 << i);
                    self.d
                        .target(o.src, o.cursor, o.held, Some(&Input::Button(i, false)));
                }
            }
            if o.detached {
                let mut rect = position.unwrap_or(o.home);
                // A DPI transition can change the original's physical
                // pixels. Preserve pre-transfer size for an ordinary recall.
                if o.resized && position.is_none() {
                    let here = self.here.screen.scale;
                    // A recall may arrive before the deferred size check.
                    // Measure the real application one last time, in its
                    // current display's units, before it changes monitors.
                    let dpi = state::scale(&self.d, o.src, here);
                    let latest = self
                        .d
                        .geometry(o.src)
                        .filter(|r| good_size(r.w, r.h))
                        .unwrap_or(o.size);
                    rect.w = state::convert(latest.w, dpi, here);
                    rect.h = state::convert(latest.h, dpi, here);
                }
                let work = self.here.screen.work;
                if rect.w > work.w || rect.h > work.h {
                    rect = rect.fit(work);
                    self.d.place(o.src, rect, Placement::Resize);
                }
                if !self.d.place(o.src, rect.fit(work), Placement::Restore) {
                    self.report("窗口已关闭或无法复位，请从原应用重新打开。");
                }
            }
            self.d.forget(o.src);
        }
        if self.view.as_ref().is_some_and(|v| v.id == id) {
            self.cancel_view_keys();
            self.view = None;
            self.d.view_shape(0);
            self.gesture = None;
            self.d.hide(true);
            found = true;
        }
        if self.hand.is_some_and(|h| h.c.id == id) {
            self.hand = None;
        }
        if let Role::Drive(d) = &mut self.role
            && d.carried == Some(id)
        {
            d.carried = None;
        }
        if found && notify {
            self.send(Msg::End(id));
        }
    }
    pub(super) fn on_view(&self, p: Point) -> bool {
        self.view
            .as_ref()
            .is_some_and(|v| v.interactive() && v.rect.contains(p))
            && self.d.hit(p)
    }
    pub(super) fn release_hover(&mut self) {
        if let Some(o) = &mut self.out
            && o.hovered.take().is_some()
        {
            self.d.hover_state(o.src, false);
        }
    }
    fn hover_point(&mut self, p: Option<Point>) {
        let Some(v) = &mut self.view else { return };
        let now = Instant::now();
        let Some(p) = p else {
            if v.hover.take().is_some() {
                self.link.send(Msg::Hover(v.id, None));
                self.d.view_shape(0);
            }
            return;
        };
        if v.hover
            .is_some_and(|(at, t)| at == p && t.elapsed() < Duration::from_millis(230))
        {
            return;
        }
        v.hover = Some((p, now));
        v.cursor = p;
        let q = v.rect.map(p, NORMAL);
        self.link
            .send(Msg::Hover(v.id, Some((q.x as u16, q.y as u16))));
    }
    fn poll_hover(&mut self) {
        let available = self.ready()
            && (matches!(self.role, Role::Local)
                || (!self.mac && matches!(self.role,Role::Guest(g) if g.buttons==0)))
            && self.hand.is_none()
            && self.gesture.is_none()
            && self.probe.is_none();
        let Some(v) = &mut self.view else { return };
        if !available || !v.interactive() || self.d.borrowed() {
            self.hover_point(None);
            return;
        }
        // AppKit can stop delivering mouseMoved to a background window.
        // Verify the visible surface before accepting a sampled position.
        if v.held != 0 || v.hover_checked.elapsed() < Duration::from_millis(9) {
            return;
        }
        let (p, buttons) = self.d.sample();
        if v.hover.is_some_and(|(old, _)| old == p)
            && v.hover_checked.elapsed() < Duration::from_millis(42)
        {
            return;
        }
        v.hover_checked = Instant::now();
        let hit = buttons == 0 && v.rect.contains(p) && self.d.hit(p);
        self.hover_point(hit.then_some(p));
    }
    pub(super) fn watch_caret(&mut self) {
        let ticket = self.id();
        if let Some(v) = self.view.as_mut().filter(|v| v.interactive() && v.focus) {
            v.caret_ticket = Some(ticket);
            self.link.send(Msg::WatchCaret(v.id, ticket));
        }
    }
    pub(super) fn view_send(&mut self, p: Point, input: Option<Input>) {
        if let Some(v) = &mut self.view
            && v.interactive()
        {
            let watch = matches!(input, Some(Input::Button(0, true)))
                || (v.caret_ticket.is_none()
                    && matches!(input, Some(Input::Text(_) | Input::Key(..))));
            let msg = v.update(p, input);
            self.send(msg);
            if watch {
                self.watch_caret();
            }
        }
    }
    pub(super) fn cancel_presses(&mut self) {
        if let Some(v) = &mut self.view {
            for i in 0..3 {
                if v.held & (1 << i) != 0 {
                    let m = v.update(v.cursor, Some(Input::Button(i, false)));
                    self.link.send(m);
                }
            }
        }
    }
    pub(super) fn reveal(&mut self) {
        if self.hand.is_some() {
            return;
        }
        if let Some(v) = &mut self.view
            && v.frame
            && v.phase == Some(ViewState::Window)
        {
            let r = v.rect.fit(self.here.screen.work);
            v.request_wake(&self.link);
            v.last_title = None;
            v.place(&mut self.d, r, Some(ViewState::Drop));
        }
    }
    pub(super) fn blur_view(&mut self) {
        if let Some(v) = &mut self.view
            && std::mem::take(&mut v.focus)
        {
            v.caret_ticket = None;
            self.link.send(Msg::ViewBlur(v.id));
        }
    }
    fn visibility(&mut self, minimized: bool) {
        let Some(v) = &mut self.view else { return };
        if v.phase != Some(ViewState::Window) {
            return;
        }
        if !minimized && v.minimized {
            v.request_wake(&self.link);
        }
        if minimized && !v.minimized && !v.state.suspended {
            v.state.suspended = true;
            self.link.send(Msg::MinimizeSource(v.id));
        }
        v.minimized = minimized;
        v.last_title = None;
        if minimized {
            self.blur_view();
            self.cancel_view_keys();
            self.cancel_presses();
            self.gesture = None;
        }
    }
    pub(super) fn zoom(&mut self) {
        if self.hand.is_some() {
            return;
        }
        if let Some(v) = &mut self.view
            && v.frame
            && v.phase == Some(ViewState::Window)
        {
            let work = self.here.screen.work;
            v.request_wake(&self.link);
            let r = if v.zoomed.is_some() && v.minimized {
                work
            } else if let Some(r) = v.zoomed.take() {
                r.fit(work)
            } else {
                v.zoomed = Some(v.rect);
                work
            };
            v.last_title = None;
            v.place(&mut self.d, r, Some(ViewState::Drop));
            self.request_size(0, true);
        }
    }

    pub(super) fn view_press(&mut self, p: Point, button: u8, double: bool, bring_forward: bool) {
        let Some(v) = &mut self.view else {
            return;
        };
        if !v.interactive() {
            return;
        }
        if bring_forward {
            if !v.focus {
                v.place(&mut self.d, v.rect, Some(ViewState::Drop));
            }
            self.d.focus_view(p);
        }
        v.focus = true;
        if button == 0 && v.held == 0 {
            self.probe = None;
            let screen = self.here.screen;
            let r = v.rect;
            let border = screen.px(5).max(3);
            let mut sides = 0;
            if p.x - r.x < border {
                sides |= LEFT;
            }
            if p.y - r.y < border {
                sides |= TOP;
            }
            if r.right() - p.x <= border {
                sides |= RIGHT;
            }
            if r.bottom() - p.y <= border {
                sides |= BOTTOM;
            }
            if sides != 0 && v.zoomed.is_none() {
                self.gesture = Some(Gesture::Resize { start: p, r, sides });
                return;
            }
            let pt = r.map(p, v.original.at(0, 0));
            let mut source_screen = self.peer.unwrap().screen;
            if v.state.scale > 0 {
                source_screen.scale = v.state.scale;
            }
            if let Some(hit) = title_hit(v.original, pt, source_screen, !self.mac) {
                let twice = double
                    || v.last_title.is_some_and(|(t, q)| {
                        t.elapsed() < Duration::from_millis(425)
                            && p.distance(q) <= screen.px(5) as u32
                    });
                if twice && hit == Hit::Title {
                    v.last_title = None;
                    self.zoom();
                } else {
                    self.gesture = Some(Gesture::Title {
                        start: p,
                        grab: Grab::new(r, p),
                        hit,
                    });
                }
                return;
            }
        }
        self.view_send(p, Some(Input::Button(button, true)));
    }
    pub(super) fn view_release(&mut self, p: Point, button: u8) {
        if button == 0 {
            if self.hand.is_some() {
                self.drop_here(p);
                return;
            }
            if let Some(g) = self.gesture.take() {
                match g {
                    Gesture::Resize { start, r, sides } => {
                        let end = resized(r, start, p, sides, self.here.screen);
                        if let Some(v) = &mut self.view {
                            v.place(&mut self.d, end, Some(ViewState::Window));
                        }
                        self.request_size(sides, true);
                    }
                    Gesture::Title { start, hit, .. }
                        if start.distance(p) <= self.here.screen.px(4) as u32 =>
                    {
                        match hit {
                            Hit::Title => {
                                if let Some(v) = &mut self.view {
                                    v.last_title = Some((Instant::now(), p));
                                }
                                // Many apps draw real tabs and controls inside the title area.
                                self.view_send(p, Some(Input::Button(0, true)));
                                self.view_send(p, Some(Input::Button(0, false)));
                            }
                            Hit::Zoom => self.zoom(),
                            Hit::Minimize => {
                                self.visibility(true);
                                self.d.minimize();
                            }
                            Hit::Close => self.close_view(),
                        }
                    }
                    _ => {}
                }
                return;
            }
        }
        if self
            .view
            .as_ref()
            .is_some_and(|v| v.held & (1 << button) != 0)
        {
            self.view_send(p, Some(Input::Button(button, false)));
        }
    }
    pub(super) fn view_event(&mut self, e: NativeEvent) {
        let Some(v) = &mut self.view else {
            return;
        };
        if e.kind == native::DISMISS && e.a != 0 {
            self.close_view();
            return;
        }
        if e.kind == native::MINIMIZED {
            self.visibility(e.a != 0);
            return;
        }
        if e.kind == native::ZOOM && v.phase == Some(ViewState::Window) {
            if e.a == 1 && v.zoomed.is_some() && !v.minimized {
                self.reveal();
            } else if e.a != 2 || v.zoomed.is_some() {
                self.zoom();
            }
            return;
        }
        if e.kind == native::ACTIVATE && v.phase == Some(ViewState::Window) {
            if v.minimized {
                v.request_wake(&self.link);
            }
            v.minimized = false;
        }
        if e.kind == native::BLUR {
            self.blur_view();
            self.cancel_view_keys();
            self.cancel_presses();
            self.gesture = None;
            return;
        }
        if !v.interactive() {
            return;
        }
        let p = e.p;
        match e.kind {
            native::ACTIVATE => {
                route_event("viewer-activated");
                v.focus = true;
                if let Role::Guest(g) = &mut self.role {
                    g.keyboard = ime::Target::View(v.id);
                }
            }
            native::DISMISS => self.stop_motion(true),
            native::BUTTON | native::RELAY_BUTTON if (0..=2).contains(&e.a) => {
                if e.b > 0 {
                    // A guest press normally goes through apply(). A late
                    // desktop press can also land on a newly exposed viewer.
                    // Only a local press can reclaim before sending Point.
                    if e.kind == native::BUTTON
                        && let Role::Guest(mut g) = self.role
                        && g.buttons == 0
                        && g.injected == 0
                        && g.over_view == 0
                    {
                        route_event("takeover-view-press");
                        self.send(Msg::Reclaim(g.seq, self.here.screen.bounds().bound(p)));
                        self.release_guest(&mut g);
                    }
                    self.view_press(p, e.a as u8, e.b > 1, false);
                } else {
                    self.view_release(p, e.a as u8);
                }
            }
            native::MOVE => {
                if self.gesture.is_some() || self.hand.is_some() {
                    if matches!(self.role, Role::Local) {
                        self.drag(p);
                    }
                } else if (matches!(self.role, Role::Local)
                    || (!self.mac && matches!(self.role,Role::Guest(g) if g.buttons==0)))
                    && v.held == 0
                {
                    if !self.d.borrowed() && v.rect.contains(p) {
                        self.hover_point(Some(p));
                    }
                } else if !matches!(self.role,Role::Guest(g) if g.over_view!=0) {
                    self.view_send(p, None);
                }
            }
            native::TEXT | native::KEY if !v.focus || matches!(self.role, Role::Drive(_)) => {}
            _ => {
                let point = if e.kind == native::SCROLL {
                    wheel_route("scroll-from-view");
                    p
                } else {
                    v.cursor
                };
                if let Some(i) = translate(e) {
                    self.view_send(point, Some(i));
                }
            }
        }
    }
}
