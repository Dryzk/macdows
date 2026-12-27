//! One desktop made of two primary displays. The wire format uses each
//! computer's own cursor units (Win32 pixels, Quartz points), never JPEG pixels.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(C)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
    pub fn distance(self, other: Self) -> u32 {
        self.x.abs_diff(other.x).max(self.y.abs_diff(other.y))
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(C)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn at(self, x: i32, y: i32) -> Self {
        Self { x, y, ..self }
    }
    pub fn origin(self) -> Point {
        Point::new(self.x, self.y)
    }
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn contains(self, p: Point) -> bool {
        (self.x..self.right()).contains(&p.x) && (self.y..self.bottom()).contains(&p.y)
    }
    pub fn valid(self) -> bool {
        (-65536..=65536).contains(&self.x)
            && (-65536..=65536).contains(&self.y)
            && (1..=32768).contains(&self.w)
            && (1..=32768).contains(&self.h)
    }
    pub fn bound(self, p: Point) -> Point {
        Point::new(
            p.x.clamp(self.x, self.right() - 1),
            p.y.clamp(self.y, self.bottom() - 1),
        )
    }
    pub fn fit(self, work: Self) -> Self {
        let scale = (work.w as f64 / self.w as f64)
            .min(work.h as f64 / self.h as f64)
            .min(1.);
        let w = ((self.w as f64 * scale).round() as i32).clamp(1, work.w);
        let h = ((self.h as f64 * scale).round() as i32).clamp(1, work.h);
        Self::new(
            self.x.clamp(work.x, work.right() - w),
            self.y.clamp(work.y, work.bottom() - h),
            w,
            h,
        )
    }
    pub fn map(self, p: Point, onto: Self) -> Point {
        let p = self.bound(p);
        Point::new(
            onto.x + scaled(p.x - self.x, self.w, onto.w),
            onto.y + scaled(p.y - self.y, self.h, onto.h),
        )
    }
}
fn scaled(n: i32, from: i32, to: i32) -> i32 {
    crate::map_edge_offset(n.clamp(0, from - 1) as u32, from as u32, to as u32).unwrap_or(0) as i32
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(C)]
pub struct Screen {
    pub w: i32,
    pub h: i32,
    /// Cursor units per 1000 logical pixels. A Retina desktop already speaks points.
    pub scale: i32,
    pub work: Rect,
}
impl Screen {
    pub fn bounds(self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }
    pub fn valid(self) -> bool {
        (240..=32768).contains(&self.w)
            && (180..=32768).contains(&self.h)
            && (500..=6000).contains(&self.scale)
            && self.work.valid()
            && self.work.x >= 0
            && self.work.y >= 0
            && self.work.right() <= self.w
            && self.work.bottom() <= self.h
            && self.work.w >= 120
            && self.work.h >= 80
    }
    pub fn px(self, logical: i32) -> i32 {
        (logical * self.scale + 500) / 1000
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edge {
    Left,
    #[default]
    Right,
    Top,
    Bottom,
}
impl Edge {
    pub const ALL: [Edge; 4] = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom];
    pub const fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
        }
    }
    pub const fn horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
    /// Signed distance inside this display. Negative values are past the seam.
    pub fn depth(self, p: Point, s: Screen) -> i32 {
        match self {
            Self::Left => p.x,
            Self::Right => s.w - 1 - p.x,
            Self::Top => p.y,
            Self::Bottom => s.h - 1 - p.y,
        }
    }
    pub fn at(self, s: Screen, cross: i32, depth: i32) -> Point {
        match self {
            Self::Left => Point::new(depth, cross),
            Self::Right => Point::new(s.w - 1 - depth, cross),
            Self::Top => Point::new(cross, depth),
            Self::Bottom => Point::new(cross, s.h - 1 - depth),
        }
    }
    pub fn project(self, p: Point, a: Screen, b: Screen, inset: i32) -> Point {
        let along = if self.horizontal() {
            scaled(p.y, a.h, b.h)
        } else {
            scaled(p.x, a.w, b.w)
        };
        self.opposite().at(b, along, inset)
    }
    pub fn overflow(self, r: Rect, s: Screen) -> i32 {
        match self {
            Self::Left => -r.x,
            Self::Right => r.right() - s.w,
            Self::Top => -r.y,
            Self::Bottom => r.bottom() - s.h,
        }
    }
    pub fn span(self, r: Rect) -> i32 {
        if self.horizontal() { r.w } else { r.h }
    }
    /// An extra display belongs to this link only when it is adjacent to
    /// the selected edge. A monitor plugged in by the user is never a peer.
    pub fn adjacent(self, s: Screen, r: Rect) -> bool {
        r.valid()
            && match self {
                Self::Left => r.right() == 0 && r.y == 0,
                Self::Right => r.x == s.w && r.y == 0,
                Self::Top => r.bottom() == 0 && r.x == 0,
                Self::Bottom => r.y == s.h && r.x == 0,
            }
    }
}

/// The source integrates physical deltas locally. This avoids any dependence on
/// when a synthesized move becomes visible in the target OS cursor query.
#[derive(Debug, Clone, Copy)]
pub struct Travel {
    from: Screen,
    to: Screen,
    back: Edge,
    x: f64,
    y: f64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Remote(Point),
    Home(Point),
}
impl Travel {
    pub fn start(from: Screen, to: Screen, edge: Edge, p: Point) -> Self {
        let entry = edge.project(p, from, to, to.px(3).max(2));
        Self {
            from,
            to,
            back: edge.opposite(),
            x: entry.x as f64,
            y: entry.y as f64,
        }
    }
    pub fn point(self) -> Point {
        Point::new(self.x.round() as i32, self.y.round() as i32)
    }
    /// Native monitor boundaries can be crossed between samples. Preserve
    /// the distance already travelled instead of restarting at the seam.
    pub fn through(from: Screen, to: Screen, edge: Edge, p: Point, extra: Rect) -> Self {
        let mut path = Self::start(from, to, edge, from.bounds().bound(p));
        if extra.contains(p) && edge.adjacent(from, extra) {
            let mapped = extra.map(p, to.bounds());
            let back = edge.opposite();
            let depth = back.depth(mapped, to).max(to.px(2));
            // The spare display may be taller or wider than the physical
            // one. Its extra rows must not shift where the pointer lands.
            let entry = path.point();
            let along = if edge.horizontal() { entry.y } else { entry.x };
            path.set(back.at(to, along, depth));
        }
        path
    }
    pub fn set(&mut self, p: Point) {
        let p = self.to.bounds().bound(p);
        self.x = p.x as f64;
        self.y = p.y as f64;
    }
    pub fn advance(&mut self, delta: Point) -> Step {
        let factor = self.to.scale as f64 / self.from.scale as f64;
        let previous = self.point();
        self.x = (self.x + delta.x as f64 * factor).clamp(0., (self.to.w - 1) as f64);
        self.y = (self.y + delta.y as f64 * factor).clamp(0., (self.to.h - 1) as f64);
        let p = self.point();
        let outward = self.back.depth(delta, self.to) < self.back.depth(Point::default(), self.to);
        if self.back.depth(p, self.to) <= 0 && (outward || self.back.depth(previous, self.to) > 0) {
            Step::Home(self.back.project(p, self.to, self.from, self.from.px(5)))
        } else {
            Step::Remote(p)
        }
    }
}
/// Only crossing *toward* the configured side is significant. Parking a
/// synthetic pointer on the far side must never trigger an automatic bounce.
#[derive(Default, Debug)]
pub struct EdgeGate {
    previous: Option<Point>,
    armed: bool,
}
impl EdgeGate {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn observe(&mut self, p: Point, s: Screen, e: Edge) -> bool {
        let old = self.previous.replace(p);
        if !s.bounds().contains(p) {
            self.armed = false;
            return false;
        }
        let d = e.depth(p, s);
        if d >= s.px(2).max(2) {
            self.armed = true;
        }
        let hit = self.armed && d <= 0 && old.is_some_and(|o| e.depth(o, s) > d);
        if hit {
            self.armed = false;
        }
        hit
    }
}

/// Distance between the user's grab point and the top-left corner of the
/// window, expressed in the source screen's own coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grab {
    pub original: Rect,
    pub offset: Point,
}
impl Grab {
    pub fn new(r: Rect, p: Point) -> Self {
        let p = r.bound(p);
        Self {
            original: r,
            offset: Point::new(p.x - r.x, p.y - r.y),
        }
    }
    pub fn valid(self) -> bool {
        self.original.valid()
            && Rect::new(0, 0, self.original.w, self.original.h).contains(self.offset)
    }
    /// Preserve the pointer's relative place on the title bar even when the
    /// target is too small to show the original window at its full logical size.
    pub fn on(self, from: Screen, to: Screen) -> Self {
        let zoom = (to.scale as f64 / from.scale as f64)
            .min(to.work.w as f64 / self.original.w as f64)
            .min(to.work.h as f64 / self.original.h as f64);
        let w = ((self.original.w as f64 * zoom).round() as i32).max(1);
        let h = ((self.original.h as f64 * zoom).round() as i32).max(1);
        let r = Rect::new(0, 0, w, h);
        Self::new(r, self.original.at(0, 0).map(self.offset, r))
    }
    pub fn under(self, p: Point) -> Rect {
        self.original.at(p.x - self.offset.x, p.y - self.offset.y)
    }
    /// The complementary piece of a dragged window on the opposite display.
    /// A 30% spill on this screen exposes exactly 30% across the seam, even
    /// with different logical dimensions on the two screens.
    pub fn other(self, p: Point, e: Edge, from: Screen, to: Screen, other: Self) -> Rect {
        let rect = self.under(p);
        let spill = e.overflow(rect, from).clamp(0, e.span(rect));
        let len = e.span(other.original);
        let amount = (spill as i64 * len as i64 / e.span(rect) as i64) as i32;
        let at = e.project(p, from, to, 0);
        let r = other.under(at);
        match e {
            Edge::Right => r.at(amount - r.w, r.y),
            Edge::Left => r.at(to.w - amount, r.y),
            Edge::Bottom => r.at(r.x, amount - r.h),
            Edge::Top => r.at(r.x, to.h - amount),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(w: i32, h: i32, scale: i32) -> Screen {
        Screen {
            w,
            h,
            scale,
            work: Rect::new(0, 30, w, h - 70),
        }
    }
    const fn dir(edge: Edge, n: i32) -> Point {
        match edge {
            Edge::Right => Point::new(n, 0),
            Edge::Left => Point::new(-n, 0),
            Edge::Top => Point::new(0, -n),
            Edge::Bottom => Point::new(0, n),
        }
    }
    #[test]
    fn every_edge_round_trip_with_mismatched_scales() {
        for win in [
            screen(2560, 1440, 1250),
            screen(3840, 2160, 2000),
            screen(1920, 1080, 1000),
        ] {
            let mac = screen(1470, 956, 1000);
            for (a, b) in [(win, mac), (mac, win)] {
                for e in Edge::ALL {
                    let len = if e.horizontal() { a.h } else { a.w };
                    for cross in 0..len {
                        let src = e.at(a, cross, 0);
                        let mut t = Travel::start(a, b, e, src);
                        let first = t.point();
                        assert!(b.bounds().contains(first));
                        assert_eq!(e.opposite().depth(first, b), b.px(3));
                        for step in [7, 3, 26, 100, 20, 190] {
                            let Step::Remote(p) = t.advance(dir(e, step)) else {
                                panic!("came back early")
                            };
                            assert!(b.bounds().contains(p));
                        }
                        let Step::Home(p) = t.advance(dir(e, -430)) else {
                            panic!("stuck at {e:?}")
                        };
                        assert!(p.distance(e.at(a, cross, a.px(5))) <= 2);
                    }
                }
            }
        }
    }
    #[test]
    fn immediate_reversal_is_never_blocked_by_a_timer() {
        for e in Edge::ALL {
            let a = screen(2560, 1440, 1250);
            let b = screen(1440, 900, 1000);
            let mut t = Travel::start(a, b, e, e.at(a, 128, 0));
            assert!(matches!(t.advance(dir(e, -8)), Step::Home(_)));
        }
    }
    #[test]
    fn stationary_warp_does_not_bounce() {
        for edge in Edge::ALL {
            let s = screen(1440, 900, 1000);
            let mut gate = EdgeGate::default();
            for d in [0, 0, 0, 1, 0] {
                assert!(!gate.observe(edge.at(s, 321, d), s, edge));
            }
            assert!(!gate.observe(edge.at(s, 321, 3), s, edge));
            assert!(gate.observe(edge.at(s, 321, 0), s, edge));
            assert!(!gate.observe(edge.at(s, 321, 0), s, edge));
        }
    }
    #[test]
    fn complementary_window_parts_and_grab_survive_screen_change() {
        let desktop = screen(2560, 1440, 1250);
        let laptop = screen(1440, 900, 1000);
        for e in Edge::ALL {
            let g = Grab::new(Rect::new(30, 130, 1500, 1000), Point::new(380, 160));
            let small = g.on(desktop, laptop);
            for d in 0..=e.span(g.original) {
                let p = e.at(desktop, 700, d);
                let local = g.under(p);
                let remote = g.other(p, e, desktop, laptop, small);
                let shown = (e.span(remote) - e.opposite().overflow(remote, laptop)) as f32
                    / e.span(remote) as f32;
                let spill = e.overflow(local, desktop).max(0) as f32 / e.span(local) as f32;
                assert!((shown - spill).abs() < 0.002);
                if d == 0 {
                    let anchor = e.project(p, desktop, laptop, 0);
                    assert!(remote.origin().distance(small.under(anchor).origin()) <= 2);
                }
            }
        }
    }
    #[test]
    fn dropped_window_and_corners_fit_in_work_area() {
        let work = Rect::new(0, 32, 1200, 750);
        let big = Rect::new(-1900, 630, 2000, 1200);
        let inside = big.fit(work);
        assert!(work.contains(inside.origin()));
        assert!(work.contains(Point::new(inside.right() - 1, inside.bottom() - 1)));
        let pixels = inside.at(0, 0);
        let dst = big.at(0, 0);
        assert_eq!(
            pixels.map(Point::new(pixels.w - 1, pixels.h - 1), dst),
            Point::new(1999, 1199)
        );
    }
}
