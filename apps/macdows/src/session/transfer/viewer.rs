//! Local viewer focus, pointer hit testing and caption actions.

use super::*;

impl<D: Desktop> Session<D> {
    pub(in crate::session) fn on_view(&self, p: Point) -> bool {
        self.view
            .as_ref()
            .is_some_and(|v| v.interactive() && v.rect.contains(p))
            && self.d.hit(p)
    }

    pub(in crate::session) fn release_hover(&mut self) {
        if let Some(o) = &mut self.out
            && o.hovered.take().is_some()
        {
            self.d.hover_state(o.src, false);
        }
    }

    pub(super) fn hover_point(&mut self, p: Option<Point>) {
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

    pub(super) fn poll_hover(&mut self) {
        let available = self.ready()
            && (matches!(self.role, Role::Local)
                || (!self.mac && matches!(self.role,Role::Guest(g) if g.buttons==0)))
            && self.hand.is_none()
            && self.gesture.is_none()
            && self.probe.is_none();
        let Some(v) = &mut self.view else { return };
        if !available || !v.interactive() || v.awaiting_restore() || self.d.borrowed() {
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

    pub(in crate::session) fn watch_caret(&mut self) {
        let ticket = self.id();
        if let Some(v) = self.view.as_mut().filter(|v| v.interactive() && v.focus) {
            v.caret_ticket = Some(ticket);
            self.link.send(Msg::WatchCaret(v.id, ticket));
        }
    }

    pub(in crate::session) fn view_send(&mut self, p: Point, input: Option<Input>) {
        if let Some(v) = &mut self.view
            && v.interactive()
        {
            let watch = matches!(input, Some(Input::Button(0, true)))
                || (v.caret_ticket.is_none()
                    && matches!(input, Some(Input::Text(_) | Input::Key(..))));
            v.send_point(&self.link, p, input);
            if watch && !v.awaiting_restore() {
                self.watch_caret();
            }
        }
    }

    pub(in crate::session) fn cancel_presses(&mut self) {
        if let Some(v) = &mut self.view {
            for i in 0..3 {
                if v.held & (1 << i) != 0 {
                    let m = v.update(v.cursor, Some(Input::Button(i, false)));
                    self.link.send(m);
                }
            }
        }
    }

    pub(in crate::session) fn reveal(&mut self) {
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

    pub(in crate::session) fn blur_view(&mut self) {
        if let Some(v) = &mut self.view
            && std::mem::take(&mut v.focus)
        {
            v.caret_ticket = None;
            v.state.restore = None;
            self.link.send(Msg::ViewBlur(v.id));
        }
    }

    pub(super) fn visibility(&mut self, minimized: bool) {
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
            v.state.restore = None;
            self.blur_view();
            self.cancel_view_keys();
            self.cancel_presses();
            self.gesture = None;
        }
    }

    pub(in crate::session) fn zoom(&mut self) {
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

    pub(in crate::session) fn view_press(
        &mut self,
        p: Point,
        button: u8,
        double: bool,
        bring_forward: bool,
    ) {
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

    pub(in crate::session) fn view_release(&mut self, p: Point, button: u8) {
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

    pub(in crate::session) fn view_event(&mut self, e: NativeEvent) {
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
                    route_burst("scroll-from-view");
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
