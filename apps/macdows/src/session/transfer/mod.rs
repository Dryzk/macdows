//! A dragged window keeps its original process. Each peer owns only local OS
//! identifiers. The two Grab values describe complementary pieces at the seam.

use super::*;
mod caret;
mod drag;
mod lifecycle;
mod messages;
mod state;
mod viewer;
mod wake;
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
    pub(super) hovered: Option<Point>,
    shape: u8,
    pub(super) caret: caret::Tracker,
}

impl<F> Outgoing<F> {
    pub(super) fn asleep(&self) -> bool {
        self.state.asleep
    }
    pub(super) fn can_point(&self) -> bool {
        self.detached && self.presented && self.parked && self.state.input_ready()
    }

    pub(super) fn controller_point(&self, portal: Rect, p: Point) -> Option<Point> {
        self.can_point().then(|| portal.map(p, self.size.at(0, 0)))
    }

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
            self.state.restore = Some(wake::Restore::new());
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
                self.state.restore = None;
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
            self.state.restore = None;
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
