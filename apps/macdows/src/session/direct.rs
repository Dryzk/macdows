//! Native round trips. A person can move a Windows window to the Mac,
//! cross with the Windows mouse, and point at the same application again.
//! Keep keyboard composition on the viewer. Shell and XAML content needs
//! the physical cursor on its exact backing window. Ordinary and browser
//! fields keep their projected clicks and uninterrupted controller focus.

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
    menu_origin: Option<Point>,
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
    pub(super) fn advertise_surface(&mut self, g: &mut Guest, force: bool) {
        let available = g.buttons == 0 && self.hand.is_none() && self.gesture.is_none();
        if !force && available && g.checked.elapsed() < Duration::from_millis(14) {
            return;
        }
        let candidate = if available {
            self.hit_portal(g.point).and_then(|id| {
                self.view
                    .iter()
                    .chain(&self.other_views)
                    .find(|v| v.id == id && !v.awaiting_restore())
                    .map(|v| (id, v.rect))
            })
        } else {
            None
        };
        if candidate.is_none() && g.surface.is_none() {
            return;
        }
        let elapsed = g.checked.elapsed();
        if !force && elapsed < Duration::from_millis(14) && candidate.is_some() {
            return;
        }
        if !force && candidate == g.surface && elapsed < REFRESH {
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
            let native = self.slot.is_some()
                && a.hover.is_some_and(|(id, portal, stamp)| {
                    stamp.elapsed() < EXPIRES
                        && portal.contains(a.path.point())
                        && self.out.as_ref().is_some_and(|o| {
                            o.id == id && o.can_point() && self.d.native_content(o.src)
                        })
                });
            if !native {
                self.controller_hover(a);
                return;
            }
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
            || self.other_sources.iter().any(|o| o.held != 0)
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
        let Some(actual) = self.d.geometry(o.src) else {
            return;
        };
        let at = portal.map(p, actual);
        if !slot.contains(at) {
            return;
        }
        if !inside_content(actual, at, self.here.screen, self.mac, true) {
            if self.d.controller_pointer() {
                // The viewer owns caption gestures. Keep tab and header
                // highlights responsive without moving the hardware there.
                self.controller_hover(a);
            }
            return;
        }
        let source = o.src;
        a.retry_after = Instant::now() + Duration::from_millis(60);
        self.release_hover();
        if !self.d.over_source(source, at) {
            route_burst("window-pointer-obscured");
            return;
        }
        if !self.d.direct_begin(source, at) {
            route_burst("window-pointer-refused");
            return;
        }
        route_event("window-pointer-enter");
        a.direct = Some(Contact {
            id,
            source,
            actual,
            portal,
            checked: Instant::now(),
            settled: false,
            last: at,
            buttons: 0,
            menu_origin: None,
        });
        if let Some(o) = &mut self.out {
            o.inspect_at(Point::new(at.x - actual.x, at.y - actual.y), self.mac, true);
        }
    }

    // An early right-click may have travelled through the viewer before
    // the native hover arrived. Keep the physical contact that delivered
    // its release. Never replay a click to establish the new route.
    pub(super) fn release_context(&mut self, local: Point) -> Option<bool> {
        let Role::Drive(mut a) = self.role else {
            return None;
        };
        let (id, portal, stamp) = a.hover?;
        let o = self.out.as_ref()?;
        // Unlike passive hover, this is the end of an explicit click.
        // A held modifier (e.g. Shift + right-click) is valid here.
        if !self.d.controller_pointer()
            || !a.accepted
            || a.direct.is_some()
            || a.buttons != 0
            || a.carried.is_some()
            || self.d.borrowed()
            || self.hand.is_some()
            || self.other_sources.iter().any(|other| other.held != 0)
            || id != o.id
            || o.held != 0
            || !o.can_point()
            || stamp.elapsed() >= EXPIRES
            || !portal.contains(a.path.point())
        {
            return None;
        }
        let source = o.src;
        let actual = self.d.geometry(source)?;
        let at = Point::new(actual.x + local.x, actual.y + local.y);
        if !actual.contains(at)
            || !self.slot?.contains(at)
            || actual.map(at, portal).distance(a.path.point()) > self.peer?.screen.px(8) as u32
        {
            return None;
        }
        self.release_hover();
        let (sent, origin) = self.d.context_release(source, local);
        if let Some(origin) = origin {
            a.direct = Some(Contact {
                id,
                source,
                actual,
                portal,
                checked: Instant::now(),
                settled: true,
                last: origin,
                buttons: 0,
                menu_origin: Some(origin),
            });
            self.role = Role::Drive(a);
            route_event("window-context-held");
        }
        Some(sent)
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
                if o.hovered.is_none() {
                    route_burst("window-projected-hover");
                }
                o.inspect_at(local, self.mac, o.hovered.is_none());
                o.hovered = Some(local);
                return;
            }
        }
        self.release_hover();
    }

    fn finish_source(&mut self, mut a: Driver, buttons: u8) {
        let old = a.direct.take().map(|c| c.id);
        // A fresh report can already point to the next viewer. Keep it
        // through the return so the next window need not wait for a heartbeat.
        let next = a.hover.filter(|(id, rect, stamp)| {
            self.d.controller_pointer()
                && Some(*id) != old
                && buttons == 0
                && rect.contains(a.path.point())
                && stamp.elapsed() < EXPIRES
        });
        a.hover = next;
        a.retry_after = Instant::now() + Duration::from_millis(if next.is_some() { 0 } else { 72 });
        // Any physically held buttons belong to the native gesture. Do not
        // begin a drag on the other desktop until that gesture is over.
        a.buttons = buttons;
        a.last_button_event = next.is_none().then(Instant::now);
        self.role = Role::Drive(a);
        if !self.d.direct_end() {
            route_event("direct-return-failed");
            self.stop_motion(true);
        } else if let Some((id, _, _)) = next {
            self.select_source(id);
            route_event("window-pointer-switch");
        } else {
            route_event("window-pointer-exit");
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
        // A context click can start in a tab strip. Give the menu its
        // anchor without turning caption drags into direct hardware drags.
        let mut exit = buttons == 0
            && !inside_content(c.actual, p, self.here.screen, self.mac, false)
            && !(c.menu_origin.is_some_and(|q| p.distance(q) <= 2)
                && self.d.context_active(c.source));
        if c.checked.elapsed() >= VERIFY {
            if buttons == 0
                && self.d.controller_pointer()
                && !self.d.native_content(c.source)
                && !self.d.context_active(c.source)
            {
                // A transient editor menu has closed. Restore projected
                // clicks before the next edit, leaving the gesture balanced.
                exit = true;
            }
            // A transparent DWM corner can already miss the source. Still
            // project the last position before releasing an unpressed cursor.
            if self.d.geometry(c.source) != Some(c.actual)
                || (!exit && !self.d.over_source(c.source, p))
            {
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
        if (self.mac && released) || exit {
            self.finish_source(a, 0);
            return;
        }
        a.direct = Some(c);
        self.role = Role::Drive(a);
    }
}
