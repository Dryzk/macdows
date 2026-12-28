//! Remote input delivery and local takeover detection.

use super::*;

impl<D: Desktop> Session<D> {
    pub(super) fn accept(&mut self, seq: u64, point: Point, carry: Option<Carry>) {
        // Resolve a simultaneous crossing deterministically on both machines.
        if matches!(self.role, Role::Drive(_)) && self.mac {
            route_event("simultaneous-entry");
            self.stop_motion(true);
        }
        let refusal = if !matches!(self.role, Role::Local) {
            Some("busy-control")
        } else if self.hand.is_some() || self.pending_return.is_some() || self.gesture.is_some() {
            Some("busy-window")
        } else if self.d.sample().1 != 0 {
            Some("busy-pointer")
        } else if carry.is_some_and(|c| !self.attach(c)) {
            Some("busy-transfer")
        } else {
            None
        };
        if let Some(reason) = refusal {
            route_event(reason);
            // The driver might already be back home, so a Leave alone
            // cannot reliably cancel the in-flight window offer.
            if let Some(c) = carry {
                self.end(c.id, None, true);
            }
            self.send(Msg::Leave(seq));
            return;
        }
        self.probe = None;
        self.seam_release = None;
        self.gate.reset();
        self.release_hover();
        route_event("accepted");
        self.exit_move = None;
        self.send(Msg::Granted(seq));
        self.d.input(point, 0, None);
        self.role = Role::Guest(Guest {
            seq,
            point,
            buttons: u8::from(carry.is_some()),
            injected: 0,
            over_view: 0,
            surface: None,
            checked: Instant::now() - Duration::from_secs(1),
            last_motion: Instant::now(),
            actual: point,
            synced: false,
            pending_shift: None,
            keyboard: ime::Target::Desktop,
            keys: Default::default(),
        });
        if carry.is_some() {
            self.follow(point);
        }
    }

    pub(super) fn move_guest(&mut self, g: &mut Guest, p: Point) {
        if g.pending_shift.take().is_some() {
            route_event("remote-motion-resumed");
        }
        g.point = p;
        g.actual = p;
        g.synced = false;
        g.last_motion = Instant::now();
        self.d.input(p, g.injected, None);
        if g.buttons & 1 != 0 {
            self.drag(p);
        }
        if g.over_view != 0 && self.gesture.is_none() && self.hand.is_none() {
            self.view_send(p, None);
        }
    }

    pub(super) fn apply(&mut self, g: &mut Guest, input: Input) {
        let p = g.point;
        match input {
            // Physical events ALWAYS go through the receiving OS, including
            // when an imported window owns focus. Only committed text goes
            // back into that window's original process.
            Input::Physical(scan, down) => self.physical(g, scan, down),
            Input::Button(button, down) => {
                let bit = 1 << button;
                if (g.buttons & bit != 0) == down {
                    return;
                }
                g.buttons ^= bit;
                g.last_motion = Instant::now();
                g.pending_shift = None;
                if down {
                    self.change_input_target(g);
                    if g.over_view == 0
                        && let Some(id) = self.hit_portal(p)
                        && self.view.as_ref().is_some_and(|v| v.id != id)
                    {
                        self.release_keys(g);
                        self.blur_view();
                        self.select_portal(id);
                    }
                    if self.on_view(p) || g.over_view != 0 {
                        if let Some(v) = &self.view {
                            g.keyboard = ime::Target::View(v.id);
                        }
                        g.over_view |= bit;
                        self.view_press(p, button, false, true);
                        return;
                    }
                    g.keyboard = ime::Target::Desktop;
                    self.blur_view();
                    if button == 0 {
                        self.press(p);
                    }
                    g.injected |= bit;
                    self.d.input(p, g.injected, Some(&input));
                } else {
                    if g.injected & bit != 0 {
                        g.injected &= !bit;
                        self.d.input(p, g.injected, Some(&input));
                    }
                    if g.over_view & bit != 0 {
                        g.over_view &= !bit;
                        if button == 1 && self.mac && g.buttons == 0 {
                            // Button-down withdrew hover. Revalidate the topmost
                            // viewer before its release, in the same wire order.
                            self.advertise_surface(g, true);
                        }
                        self.view_release(p, button);
                    } else if button == 0 {
                        self.release(p);
                    }
                }
            }
            Input::Scroll(_, _) => {
                if let Some(id) = self.hit_portal(p) {
                    g.last_motion = Instant::now();
                    g.pending_shift = None;
                    route_burst("scroll-over-view");
                    self.visit(id, |s| s.view_send(p, Some(input)));
                } else {
                    route_burst("scroll-desktop");
                    self.d.input(p, g.injected, Some(&input));
                }
            }
            // A driver cannot submit its own composition. These inputs
            // are only accepted from a viewer via a transfer-scoped Point.
            Input::Text(_) | Input::Key(_, _) => {}
        }
    }

    pub(super) fn release_guest(&mut self, g: &mut Guest) {
        self.release_keys(g);
        for i in 0..3 {
            let bit = 1 << i;
            if g.injected & bit != 0 {
                g.injected &= !bit;
                self.d
                    .input(g.point, g.injected, Some(&Input::Button(i, false)));
            }
        }
        if g.over_view != 0 {
            self.cancel_presses();
        }
        self.role = Role::Local;
        self.last_buttons = self.d.sample().1;
        self.gate.reset();
    }

    pub(super) fn exit(&mut self, mut g: Guest, p: Point, held: bool) {
        if p != g.point {
            self.move_guest(&mut g, p);
        }
        let carry = if held && g.buttons & 1 != 0 && self.hand.is_some() {
            self.depart()
        } else {
            self.release(p);
            None
        };
        self.release_guest(&mut g);
        // The final Mac move is asynchronous for a returning title drag
        // as well as an empty crossing. Ignore only that exact echo. A new
        // physical press still cancels the guard immediately in local().
        if self.mac && self.edge().depth(p, self.here.screen) == 0 {
            self.exit_move = Some((p, Instant::now()));
        }
        self.probe = None;
        self.gesture = None;
        self.send(Msg::Returned(g.seq, carry));
    }

    pub(super) fn takeover_motion(&mut self, g: &mut Guest, actual: Point, age: Duration) -> bool {
        if actual.distance(g.actual) <= 2 || actual.distance(g.point) <= 2 {
            g.pending_shift = None;
            return false;
        }
        if self.mac || self.hit_portal(g.point).is_none() {
            route_event("takeover-motion");
            return true;
        }
        // On Windows the compositor or a delayed absolute move can change
        // GetCursorPos after the viewer activates. Prefer real relative
        // movement from our foreground viewer over a shifted coordinate.
        let hardware = self.d.view_motion(age);
        let distance = self.here.screen.px(5) as u32;
        if hardware == Some(true) && actual.distance(g.point) >= distance {
            route_event("takeover-device");
            return true;
        }
        if let Some((anchor, since)) = g.pending_shift {
            // Some devices (including absolute pointers) do not deliver
            // relative reports. A sustained move still takes control.
            if since.elapsed() >= Duration::from_millis(16) && actual.distance(anchor) >= distance {
                route_event("takeover-continued");
                return true;
            }
        } else {
            g.pending_shift = Some((actual, Instant::now()));
            route_event(match hardware {
                Some(false) => "view-position-shift",
                Some(true) => "view-small-shift",
                None => "view-motion-unavailable",
            });
        }
        false
    }

    pub(super) fn receiving(&mut self, mut g: Guest) {
        // OS window movement can lag a posted drag by one compositor frame.
        if g.buttons & 1 != 0 && self.probe.is_some() {
            self.drag(g.point);
        }
        // Always establish the actual cursor baseline first. Once synced
        // there is no need to query WindowServer again until the physical
        // takeover window opens or another event changes the target.
        if self.mac
            && g.synced
            && g.buttons == 0
            && g.last_motion.elapsed() < Duration::from_millis(32)
        {
            self.advertise_surface(&mut g, false);
            self.role = Role::Guest(g);
            return;
        }
        let (actual, buttons) = self.d.sample();
        if !self.here.screen.bounds().contains(actual) {
            if self.slot.is_some_and(|slot| slot.contains(actual))
                && !self.d.borrowed()
                && g.buttons == 0
                && g.last_motion.elapsed() >= Duration::from_millis(32)
            {
                route_event("takeover-extension");
                self.send(Msg::Reclaim(g.seq, self.here.screen.bounds().bound(actual)));
                self.release_guest(&mut g);
                self.last_buttons = 0;
                self.local();
            }
            return;
        }
        // WindowServer, DWM and cursor confinement can settle on a point
        // slightly different from the requested warp. An unmoving offset
        // isn't physical takeover. Remember the first settled position and
        // require an actual change from that baseline.
        let age = g.last_motion.elapsed();
        if !g.synced {
            g.actual = actual;
            g.synced = actual.distance(g.point) <= 2 || age >= Duration::from_millis(16);
        }
        if g.buttons == 0
            && age >= Duration::from_millis(32)
            && (buttons != 0 || self.takeover_motion(&mut g, actual, age))
        {
            if buttons != 0 {
                route_event("takeover-press");
            }
            self.send(Msg::Reclaim(g.seq, actual));
            self.release_guest(&mut g);
            self.gate.observe(g.point, self.here.screen, self.edge());
            self.last_buttons = 0;
            self.local();
        } else {
            self.advertise_surface(&mut g, false);
            self.role = Role::Guest(g);
        }
    }
}
