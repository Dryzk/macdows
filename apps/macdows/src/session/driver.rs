//! Local edge detection and the physical pointer driving the peer.

use super::*;

impl<D: Desktop> Session<D> {
    // Incoming traffic and menu commands unpark the worker immediately.
    // Back off only for a stationary local pointer away from the seam.
    pub(super) fn idle_pointer(&self) -> bool {
        matches!(self.role, Role::Local)
            && self.out.is_none()
            && self.view.is_none()
            && self.probe.is_none()
            && self.hand.is_none()
            && self.gesture.is_none()
            && self.pending_return.is_none()
            && self.still_pointer.is_some_and(|(at, since)| {
                self.edge().depth(at, self.here.screen) > self.here.screen.px(48)
                    && since.elapsed() >= Duration::from_millis(450)
            })
    }

    pub(super) fn local(&mut self) {
        // A short-lived native click on a transferred source cannot also
        // initiate a crossing back to the viewer.
        if self.d.borrowed() {
            return;
        }
        let (raw, buttons) = self.d.sample();
        if buttons != 0 {
            self.still_pointer = None;
        } else if self.still_pointer.is_none_or(|(at, _)| at != raw) {
            self.still_pointer = Some((raw, Instant::now()));
        }
        if let Some((edge_point, sent)) = self.exit_move {
            if buttons != 0 || sent.elapsed() > Duration::from_millis(60) {
                self.exit_move = None;
            } else if raw == edge_point {
                self.exit_move = None;
                self.gate.reset();
                self.last_buttons = buttons;
                return;
            }
        }
        let virtual_point = self.slot.filter(|r| r.contains(raw));
        let p = if virtual_point.is_some() {
            self.here.screen.bounds().bound(raw)
        } else {
            raw
        };
        if let Some((_, since)) = self.pending_return {
            if since.elapsed() < Duration::from_millis(900) {
                self.last_buttons = buttons;
                return;
            }
            self.reset();
        }
        // The compositor can report the cursor reaching the seam and the
        // button coming up before it reports the final title-bar move.
        // Keep the original candidate briefly, never pick a new one here.
        let at_seam =
            self.here.screen.bounds().contains(p) && self.edge().depth(p, self.here.screen) == 0;
        if self
            .seam_release
            .is_some_and(|(at, _)| p != at || buttons != 0)
        {
            self.seam_release = None;
            self.probe = None;
        }
        let released_at_edge = at_seam
            && buttons == 0
            && (self.last_buttons == 1 || self.seam_release.is_some())
            && (self.hand.is_some() || self.probe.is_some() || self.gesture.is_some());
        if released_at_edge {
            self.drag(p);
            if self.hand.is_none() && self.probe.is_some() {
                let when = self
                    .seam_release
                    .get_or_insert_with(|| (p, Instant::now()))
                    .1;
                self.last_buttons = 0;
                self.gate.observe(p, self.here.screen, self.edge());
                if when.elapsed() >= Duration::from_millis(64) {
                    self.probe = None;
                    self.seam_release = None;
                }
                return;
            }
            self.seam_release = None;
        }
        let drop_on_peer = released_at_edge && self.hand.is_some();
        if self.last_buttons & 1 == 0
            && buttons & 1 != 0
            && self.gesture.is_none()
            && self.hand.is_none()
        {
            self.press(p);
        }
        if buttons == 1
            && self.hand.is_none()
            && self.gesture.is_none()
            && self.probe.is_none()
            && at_seam
        {
            self.catch_native_move(raw);
        }
        if buttons & 1 != 0 {
            self.drag(p);
        } else if !drop_on_peer
            && (self.last_buttons & 1 != 0 || self.hand.is_some() || self.gesture.is_some())
            && buttons & 1 == 0
        {
            self.release(p);
        }
        self.last_buttons = buttons;
        let crossed =
            self.gate.observe(p, self.here.screen, self.edge()) || virtual_point.is_some();
        // If the window manager acknowledged the drag a frame after the
        // cursor hit the edge, the stationary cursor still carries that window.
        let caught_up = buttons == 1
            && self.hand.is_some()
            && self.edge().depth(p, self.here.screen) == 0
            && self.here.screen.bounds().contains(p);
        if !crossed && !caught_up && !drop_on_peer {
            return;
        }
        // Never turn an ordinary mouse selection, slider or file drag into a
        // window transfer. A title grab is verified against real window motion.
        if buttons != 0 && (buttons != 1 || self.hand.is_none()) {
            if virtual_point.is_some() {
                self.d.return_cursor(p);
            }
            return;
        }
        let peer = self.peer.unwrap().screen;
        let path = if let Some(r) = virtual_point {
            Travel::through(self.here.screen, peer, self.edge(), raw, r)
        } else {
            Travel::start(self.here.screen, peer, self.edge(), p)
        };
        let carry = self.depart();
        if (buttons != 0 || drop_on_peer) && carry.is_none() {
            return;
        }
        if !self.d.grab() {
            if virtual_point.is_some() {
                self.d.return_cursor(self.here.screen.work.bound(p));
            }
            if let Some(c) = carry {
                self.end(c.id, None, true);
            }
            self.report("键鼠未能接入，已回到本机。");
            return;
        }
        let seq = self.id();
        route_event("entered");
        self.role = Role::Drive(Driver {
            seq,
            path,
            buttons,
            started: Instant::now(),
            accepted: false,
            // Until Granted, a fast mouse-up is only a proposed drop. A
            // refusal or timeout must still restore the exact original.
            carried: carry.map(|c| c.id),
            last_button_event: None,
            keys: Default::default(),
            hover: None,
            direct: None,
            retry_after: Instant::now(),
        });
        self.send(Msg::Enter {
            seq,
            point: path.point(),
            carry,
        });
        if drop_on_peer {
            // Enter carries the initial button-down state. A release sampled
            // in the same tick must follow it exactly once, in wire order.
            self.send(Msg::Action(seq, Input::Button(0, false)));
        }
    }

    pub(super) fn advance_driver(
        &mut self,
        driver: &mut Driver,
        delta: Point,
        buttons: u8,
    ) -> bool {
        if delta != Point::default() {
            let last = driver.path.point();
            match driver.path.advance(delta) {
                Step::Home(home) => {
                    route_event(if self.d.continuous_pointer() {
                        "edge-return-stream"
                    } else {
                        "edge-return-fallback"
                    });
                    // No network round trip is needed to release the local cursor.
                    self.home(home);
                    let pressed = buttons & 1 != 0 && driver.buttons & 1 != 0;
                    if pressed {
                        self.pending_return = Some((driver.seq, Instant::now()));
                    }
                    self.send(Msg::Exit {
                        seq: driver.seq,
                        point: driver.path.point(),
                        held: pressed,
                    });
                    return false;
                }
                Step::Remote(p) if p != last => self.send(Msg::Move(driver.seq, p)),
                _ => {}
            }
        }
        true
    }

    pub(super) fn drive(&mut self, mut driver: Driver) {
        if !driver.accepted && driver.started.elapsed() > Duration::from_millis(950) {
            route_event("peer-timeout");
            self.stop_motion(true);
            self.report("另一台电脑没有响应，键鼠已返回。");
            return;
        }
        let (delta, buttons) = self.d.delta();
        if driver.direct.is_some() {
            self.drive_source(driver);
            return;
        }
        if !self.advance_driver(&mut driver, delta, buttons) {
            return;
        }
        let buttons = if driver
            .last_button_event
            .is_some_and(|t| t.elapsed() < Duration::from_millis(6))
        {
            driver.buttons
        } else {
            buttons
        };
        for i in 0..3 {
            if (buttons ^ driver.buttons) & (1 << i) != 0 {
                let down = buttons & (1 << i) != 0;
                self.send(Msg::Action(driver.seq, Input::Button(i, down)));
                if i == 0 && !down && driver.accepted {
                    driver.carried = None;
                }
            }
        }
        driver.buttons = buttons;
        self.try_source(&mut driver);
        self.role = Role::Drive(driver);
    }

    pub(super) fn home(&mut self, p: Point) {
        if self.d.controller_pointer() {
            self.release_hover();
        }
        self.d.release(p);
        self.role = Role::Local;
        self.last_buttons = self.d.sample().1;
        self.gate.reset();
        self.gate.observe(p, self.here.screen, self.edge());
    }
}
