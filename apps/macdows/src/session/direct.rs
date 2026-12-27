//! Native round trips. A person can move a Windows window to the Mac,
//! cross with the Windows mouse, and point at the same application again.
//! The viewer owns keyboard composition. A Windows hardware click on the
//! original can take the foreground away from the keyboard controller.
//! Keep those clicks on the viewer path and project only hover locally.

use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct Contact {
    pub id: u64,
    source: Source,
    actual: Rect,
    portal: Rect,
    checked: Instant,
    settled: bool,
    last: Point,
    buttons: u8,
}

const REFRESH: Duration = Duration::from_millis(92);
const EXPIRES: Duration = Duration::from_millis(330);
const VERIFY: Duration = Duration::from_millis(34);

fn inside_content(r: Rect, p: Point, s: Screen, mac: bool, entering: bool) -> bool {
    // Leave the real title bar, close controls and resize edges to the
    // viewer. A small hysteresis band avoids repeated cursor warps.
    let extra = if entering { 4 } else { 0 };
    let edge = s.px(6 + extra);
    let top = s.px((if mac { 39 } else { 37 }) + extra);
    p.x >= r.x + edge && p.x < r.right() - edge && p.y >= r.y + top && p.y < r.bottom() - edge
}

impl<D: Desktop> Session<D> {
    pub(super) fn advertise_surface(&mut self, g: &mut Guest) {
        let available = g.buttons == 0 && self.hand.is_none() && self.gesture.is_none();
        if available && g.checked.elapsed() < Duration::from_millis(14) {
            return;
        }
        let candidate = if available {
            self.hit_portal(g.point).and_then(|id| {
                self.view
                    .iter()
                    .chain(&self.other_views)
                    .find(|v| v.id == id)
                    .map(|v| (id, v.rect))
            })
        } else {
            None
        };
        if candidate.is_none() && g.surface.is_none() {
            return;
        }
        let elapsed = g.checked.elapsed();
        if elapsed < Duration::from_millis(14) && candidate.is_some() {
            return;
        }
        if candidate == g.surface && elapsed < REFRESH {
            return;
        }
        g.checked = Instant::now();
        let actual = candidate;
        if actual.is_some() || g.surface.is_some() {
            self.send(Msg::Over(g.seq, actual));
        }
        g.surface = actual;
    }

    pub(super) fn try_source(&mut self, a: &mut Driver) {
        if self.d.controller_pointer() {
            self.controller_hover(a);
            return;
        }
        let Some(slot) = self.slot else {
            return;
        };
        let Some((id, portal, stamp)) = a.hover else {
            return;
        };
        if !a.accepted
            // The scoped Mac pointer tap keeps consuming hardware deltas
            // over its own window. Never stop/recreate it mid-swipe.
            || self.d.continuous_pointer()
            || a.direct.is_some()
            || a.buttons != 0
            || a.carried.is_some()
            || stamp.elapsed() > EXPIRES
            || a.retry_after > Instant::now()
            || !a.keys.is_empty()
            || self.d.borrowed()
            || a.last_button_event
                .is_some_and(|t| t.elapsed() < Duration::from_millis(45))
        {
            return;
        }
        let Some(o) = self
            .out
            .as_ref()
            .filter(|o| o.id == id && o.parked && o.held == 0)
        else {
            return;
        };
        let p = a.path.point();
        if !portal.contains(p) {
            return;
        }
        a.retry_after = Instant::now() + Duration::from_millis(60);
        let Some(actual) = self.d.geometry(o.src) else {
            return;
        };
        let at = portal.map(p, actual);
        if !slot.contains(at)
            || !inside_content(actual, at, self.here.screen, self.mac, true)
            || !self.d.over_source(o.src, at)
            || !self.d.direct_begin(o.src, at)
        {
            return;
        }
        a.direct = Some(Contact {
            id,
            source: o.src,
            actual,
            portal,
            checked: Instant::now(),
            settled: false,
            last: at,
            buttons: 0,
        });
        if let Some(o) = &mut self.out {
            o.inspect_at(Point::new(at.x - actual.x, at.y - actual.y), self.mac, true);
        }
    }

    fn controller_hover(&mut self, a: &Driver) {
        // During a gesture the viewer sends the press, drag and release in
        // order. Do not race them with a second local stream of moves.
        if a.buttons != 0 || a.carried.is_some() || self.out.as_ref().is_some_and(|o| o.held != 0) {
            return;
        }
        let p = a.path.point();
        let hit = a.hover.filter(|(_, r, stamp)| {
            a.accepted && r.contains(p) && stamp.elapsed() < EXPIRES && !self.d.borrowed()
        });
        if let (Some((id, portal, _)), Some(slot), Some(o)) = (hit, self.slot, &mut self.out)
            && o.id == id
            && let Some(local) = o.controller_point(portal, p)
        {
            if o.hovered == Some(local) {
                return;
            }
            if let Some(actual) = self.d.geometry(o.src)
                && let at = Point::new(actual.x + local.x, actual.y + local.y)
                && slot.contains(at)
                && actual.contains(at)
                && self.d.over_source(o.src, at)
                && self.d.target(o.src, local, 0, None)
            {
                o.inspect_at(local, self.mac, o.hovered.is_none());
                o.hovered = Some(local);
                return;
            }
        }
        self.release_hover();
    }

    fn finish_source(&mut self, mut a: Driver, buttons: u8) {
        a.direct = None;
        a.hover = None;
        a.retry_after = Instant::now() + Duration::from_millis(72);
        // Any physically held buttons belong to the native gesture. Do not
        // begin a drag on the other desktop until that gesture is over.
        a.buttons = buttons;
        a.last_button_event = Some(Instant::now());
        self.role = Role::Drive(a);
        if !self.d.direct_end() {
            route_event("direct-return-failed");
            self.stop_motion(true);
        }
    }

    pub(super) fn leave_source(&mut self, id: u64) {
        if let Role::Drive(a) = self.role
            && a.direct.is_some_and(|c| c.id == id)
        {
            self.finish_source(a, self.d.sample().1);
        }
    }

    pub(super) fn drive_source(&mut self, mut a: Driver) {
        let Some(mut c) = a.direct else {
            return;
        };
        let (p, buttons) = self.d.sample();
        let Some(slot) = self.slot else {
            self.finish_source(a, buttons);
            return;
        };
        if !c.settled {
            // AppKit posts the cursor handoff to the main queue. Its old
            // position is not an instruction to leave the other desktop.
            if !slot.contains(p) && c.checked.elapsed() < Duration::from_millis(110) {
                return;
            }
            c.settled = true;
        }
        let live = self
            .out
            .as_ref()
            .is_some_and(|o| o.id == c.id && o.parked && o.src == c.source && o.held == 0);
        let visible = a
            .hover
            .is_some_and(|(id, r, t)| id == c.id && c.portal == r && t.elapsed() < EXPIRES);
        if !live || !visible || !slot.contains(p) {
            self.finish_source(a, buttons);
            return;
        }
        if c.checked.elapsed() >= VERIFY {
            if self.d.geometry(c.source) != Some(c.actual) || !self.d.over_source(c.source, p) {
                self.finish_source(a, buttons);
                return;
            }
            c.checked = Instant::now();
        }
        if p != c.last {
            let previous = a.path.point();
            let remote = c.actual.map(p, c.portal);
            // Preserve overshoot on leaving a native window. Otherwise a
            // fast move through a border appears to stick to the title bar.
            let edge = c.actual.bound(p);
            let extra = |d: i32, src: i32, dst: i32| {
                (i64::from(d) * i64::from(dst) / i64::from(src)).clamp(-65536, 65536) as i32
            };
            let next = Point::new(
                remote.x + extra(p.x - edge.x, c.actual.w, c.portal.w),
                remote.y + extra(p.y - edge.y, c.actual.h, c.portal.h),
            );
            a.path.set(next);
            if a.path.point() != previous {
                self.send(Msg::Move(a.seq, a.path.point()));
            }
            c.last = p;
            if let Some(o) = &mut self.out {
                o.inspect_at(
                    Point::new(p.x - c.actual.x, p.y - c.actual.y),
                    self.mac,
                    false,
                );
            }
        }
        // A click can take focus without moving the pointer even one pixel.
        // Direct hardware input has no corresponding Action(Button) packet.
        if buttons & !c.buttons & 3 != 0
            && c.actual.contains(p)
            && c.portal.contains(a.path.point())
            && self.d.over_source(c.source, p)
        {
            self.send(Msg::FocusView(a.seq, c.id, a.path.point()));
        }
        let released = c.buttons != 0 && buttons == 0;
        if released && let Some(o) = &mut self.out {
            o.caret.refresh();
        }
        c.buttons = buttons;
        // A click can deactivate the macOS fallback keyboard panel.
        // Restore it on release. The continuous trackpad path never enters here.
        if (self.mac && released)
            || (!inside_content(c.actual, p, self.here.screen, self.mac, false) && buttons == 0)
        {
            self.finish_source(a, 0);
            return;
        }
        a.direct = Some(c);
        self.role = Role::Drive(a);
    }
}
