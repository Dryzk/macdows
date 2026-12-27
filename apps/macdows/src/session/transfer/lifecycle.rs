//! Source placement, frame presentation, recovery and teardown.

use super::*;

impl<D: Desktop> Session<D> {
    pub(super) fn park(&mut self) {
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
            if o.state.notify_restore
                && self
                    .d
                    .geometry(o.src)
                    .is_some_and(|r| on_display(r, self.here.screen, self.slot))
            {
                o.confirm_restore(&self.link);
            }
        } else if self.slot.is_none() {
            self.failed(id);
        }
    }

    pub(super) fn settle(&mut self) {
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
            o.confirm_restore(&self.link);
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
    pub(super) fn flush_follow(&mut self) {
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

    pub(in crate::session) fn update_windows(&mut self) {
        let mut ids = [0u64; crate::wire::MAX_WINDOWS * 2];
        let mut count = 0;
        for id in self
            .other_sources
            .iter()
            .map(|o| o.id)
            .chain(self.other_views.iter().map(|v| v.id))
        {
            ids[count] = id;
            count += 1;
        }
        self.update_view();
        self.update_source();
        for &id in &ids[..count] {
            self.visit(id, |s| {
                if s.other_id(id) {
                    s.update_view()
                } else {
                    s.update_source()
                }
            });
        }
    }

    fn update_view(&mut self) {
        if let Some(v) = &mut self.view {
            v.expire_restore();
        }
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
    }
    fn update_source(&mut self) {
        self.flush_follow();
        self.settle();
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
            if o.detached && !self.d.protected(o.src) {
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

    pub(super) fn failed(&mut self, id: u64) {
        self.send(Msg::Unavailable(id));
        self.end(id, None, false);
        self.report("无法继续传送这个窗口，请检查应用和屏幕录制权限。");
    }

    pub(in crate::session) fn end(&mut self, id: u64, position: Option<Rect>, notify: bool) {
        if self.other_sources.iter().any(|o| o.id == id)
            || self.other_views.iter().any(|v| v.id == id)
        {
            self.visit(id, |s| s.end(id, position, notify));
            return;
        }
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
            self.out = self.other_sources.pop();
        }
        if self.view.as_ref().is_some_and(|v| v.id == id) {
            self.cancel_view_keys();
            self.view = None;
            self.d.view_shape(0);
            self.gesture = None;
            self.d.hide(true);
            self.link.forget_frame(id);
            self.view = self.other_views.pop();
            if let Some(v) = &self.view {
                self.d.select_view(v.id);
            }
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
}
