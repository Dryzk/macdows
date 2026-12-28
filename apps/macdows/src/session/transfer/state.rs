//! Coordinate the two native windows. The viewer owns its desktop position,
//! the originating application owns the actual content size and minimum size.

use super::*;

#[derive(Clone, Copy)]
pub(super) struct Requested {
    size: Point,
    revision: u64,
}

#[derive(Clone, Copy)]
pub(super) struct Verify {
    target: Point,
    revision: u64,
    started: Instant,
    next: Instant,
}

#[derive(Default)]
pub(super) struct Origin {
    pub(super) scale: i32,
    pending: Option<Requested>,
    verify: Option<Verify>,
    last_request: Option<Instant>,
    pub(super) asleep: bool,
    waking: Option<Instant>,
    minimizing: Option<Instant>,
    restore_after_minimize: bool,
    pub(super) notify_restore: bool,
    minimized_by_viewer: bool,
    closing: Option<Instant>,
    checked: Option<Instant>,
}

impl Origin {
    pub(super) fn input_ready(&self) -> bool {
        !self.asleep && !self.notify_restore && self.minimizing.is_none()
    }
}

#[derive(Default)]
pub(super) struct Viewer {
    pub(super) scale: i32,
    sent: Option<Instant>,
    reply: Option<(u64, u8)>,
    pub(super) suspended: bool,
    pub(super) restore: Option<wake::Restore>,
}

pub(super) fn convert(n: i32, from: i32, to: i32) -> i32 {
    ((i64::from(n) * i64::from(to) + i64::from(from) / 2) / i64::from(from)).clamp(1, 32768) as i32
}

pub(super) fn scale(d: &impl Desktop, src: Source, fallback: i32) -> i32 {
    let actual = d.source_scale(src);
    if (500..=6000).contains(&actual) {
        actual
    } else {
        fallback
    }
}

impl<F> Outgoing<F> {
    pub(super) fn measured(&mut self, r: Rect, scale: i32, revision: u64, link: &Link) {
        if !good_size(r.w, r.h) {
            return;
        }
        let changed = self.size.w != r.w || self.size.h != r.h || self.state.scale != scale;
        self.state.scale = scale;
        self.size = r;
        if changed || revision != 0 {
            self.caret.resized();
            link.send(Msg::Size(self.id, r.w, r.h, scale, revision));
        }
    }
}

impl<D: Desktop> Session<D> {
    // Coalesce continuous drags at both ends. The last request is never
    // dropped even if the mouse-up follows the last move in the same tick.
    pub(super) fn request_size(&mut self, sides: u8, final_size: bool) {
        let revision = if final_size { self.id() } else { 0 };
        let Some(v) = self.view.as_mut() else { return };
        if !v.frame || v.phase != Some(ViewState::Window) {
            return;
        }
        v.state.reply = None;
        if !final_size
            && v.state
                .sent
                .is_some_and(|last| last.elapsed() < Duration::from_millis(20))
        {
            return;
        }
        v.state.sent = Some(Instant::now());
        if final_size {
            v.state.reply = Some((revision, sides));
        }
        self.link
            .send(Msg::Resize(v.id, v.rect.w, v.rect.h, revision));
    }

    pub(super) fn queue_resize(&mut self, id: u64, w: i32, h: i32, revision: u64) {
        let Some(peer) = self.peer else { return };
        if !good_size(w, h) || w > peer.screen.w || h > peer.screen.h {
            return;
        }
        let Some(o) = self
            .out
            .as_mut()
            .filter(|o| o.id == id && o.detached && o.presented)
        else {
            return;
        };
        if !(o.parked || o.wants_park || o.state.waking.is_some() || o.state.restore_after_minimize)
        {
            return;
        }
        o.state.pending = Some(Requested {
            size: Point::new(w, h),
            revision,
        });
        o.state.verify = None;
    }

    pub(super) fn apply_resize(&mut self) {
        let Some(peer) = self.peer else { return };
        let Some(o) = self.out.as_ref() else { return };
        if !o.parked || o.state.asleep || o.held != 0 || self.hand.is_some() {
            return;
        }
        let Some(want) = o.state.pending else {
            if o.state.verify.is_some_and(|v| v.next <= Instant::now()) {
                self.check_resize();
            }
            return;
        };
        if want.revision == 0
            && o.state
                .last_request
                .is_some_and(|t| t.elapsed() < Duration::from_millis(18))
        {
            return;
        }
        let id = o.id;
        self.leave_source(id);
        self.release_hover();
        let Some(o) = self.out.as_mut().filter(|o| o.id == id) else {
            return;
        };
        let Some(r) = self.d.geometry(o.src) else {
            return;
        };
        if !on_display(r, self.here.screen, self.slot) {
            return;
        }
        let dpi = scale(&self.d, o.src, self.here.screen.scale);
        let target = Point::new(
            convert(want.size.x, peer.screen.scale, dpi).clamp(60, 16384),
            convert(want.size.y, peer.screen.scale, dpi).clamp(40, 16384),
        );
        o.state.pending = None;
        if !good_size(target.x, target.y) {
            o.measured(r, dpi, want.revision, &self.link);
            return;
        }
        let now = Instant::now();
        o.state.last_request = Some(now);
        let resize = Rect::new(r.x, r.y, target.x, target.y);
        // Re-submit a final size when a prior asynchronous OS request could
        // still be in the queue, including a rapid maximize then restore.
        if resize != r || want.revision != 0 {
            let accepted = self.d.place(o.src, resize, Placement::Resize);
            if accepted && resize != r {
                o.resized = true;
            }
            if !accepted {
                o.measured(r, dpi, want.revision, &self.link);
                if want.revision != 0 {
                    self.report("原应用拒绝了这次缩放，已同步实际大小。");
                }
                return;
            }
        }
        o.state.verify = Some(Verify {
            target,
            revision: want.revision,
            started: now,
            next: now + Duration::from_millis(18),
        });
    }

    fn check_resize(&mut self) {
        let Some(o) = &mut self.out else { return };
        let Some(mut check) = o.state.verify.take() else {
            return;
        };
        let Some(actual) = self.d.geometry(o.src) else {
            return;
        };
        let dpi = scale(&self.d, o.src, self.here.screen.scale);
        let difference = check.target.distance(Point::new(actual.w, actual.h));
        if difference > 1 && check.started.elapsed() < Duration::from_millis(180) {
            check.next = Instant::now() + Duration::from_millis(24);
            o.state.verify = Some(check);
            o.measured(actual, dpi, 0, &self.link);
        } else {
            o.measured(actual, dpi, check.revision, &self.link);
        }
    }

    pub(super) fn received_size(&mut self, id: u64, w: i32, h: i32, dpi: i32, revision: u64) {
        if !good_size(w, h) || !(500..=6000).contains(&dpi) {
            return;
        }
        let Some(v) = self.view.as_mut().filter(|v| v.id == id) else {
            return;
        };
        if revision != 0 && v.state.reply.is_none_or(|(pending, _)| pending != revision) {
            return;
        }
        v.original.w = w;
        v.original.h = h;
        v.state.scale = dpi;
        if revision == 0 {
            return;
        }
        let Some((_, sides)) = v.state.reply.take() else {
            return;
        };
        if self.hand.is_some() || self.gesture.is_some() || v.phase != Some(ViewState::Window) {
            return;
        }
        let s = self.here.screen;
        let measured = Point::new(convert(w, dpi, s.scale), convert(h, dpi, s.scale));
        if measured.distance(Point::new(v.rect.w, v.rect.h)) <= 2 {
            return;
        }
        // The native app may impose a minimum width, keep an aspect ratio
        // or reject resizing. Pin the opposite edge instead of stretching.
        let mut r = v.rect;
        if sides & LEFT != 0 {
            r.x = r.right() - measured.x;
        }
        if sides & TOP != 0 {
            r.y = r.bottom() - measured.y;
        }
        r.w = measured.x;
        r.h = measured.y;
        r = r.fit(s.work);
        // Keep the original restore rectangle even if the source cannot
        // grow all the way to the viewer's work area.
        if v.minimized {
            v.rect = r;
        } else {
            v.place(&mut self.d, r, Some(ViewState::Window));
        }
        self.report("已按原应用实际允许的大小显示。");
    }

    pub(super) fn close_view(&mut self) {
        if let Some(v) = self
            .view
            .as_mut()
            .filter(|v| v.frame && v.phase == Some(ViewState::Window))
            && self.hand.is_none()
        {
            v.state.restore = None;
            self.link.send(Msg::CloseSource(v.id));
        }
    }

    fn managed(&self, id: u64) -> bool {
        self.out.as_ref().is_some_and(|o| {
            o.id == id && o.detached && o.presented && (o.parked || o.state.asleep) && o.held == 0
        }) && self.hand.is_none()
    }

    pub(super) fn request_close(&mut self, id: u64) {
        if !self.managed(id) || !self.d.unlocked() {
            return;
        }
        self.leave_source(id);
        self.release_hover();
        let Some(o) = &mut self.out else { return };
        if o.state.closing.is_some() {
            return;
        }
        self.d.end_edit(o.src);
        o.caret.start(0);
        if self.d.close_source(o.src) {
            o.state.closing = Some(Instant::now());
            o.state.checked = None;
        } else {
            self.link.send(Msg::CloseBlocked(id));
        }
    }

    pub(super) fn request_minimize(&mut self, id: u64) {
        if !self.managed(id) || !self.d.unlocked() {
            return;
        }
        self.leave_source(id);
        self.release_hover();
        let Some(o) = &mut self.out else { return };
        o.state.restore_after_minimize = false;
        if o.state.minimizing.is_some() || o.state.asleep {
            return;
        }
        if self.d.minimize_source(o.src) {
            o.state.minimizing = Some(Instant::now());
            o.state.checked = None;
        } else {
            self.link.send(Msg::SourceMinimized(id, false));
        }
    }

    pub(super) fn request_restore(&mut self, id: u64) {
        let Some(o) = self.out.as_mut().filter(|o| o.id == id && o.detached) else {
            return;
        };
        if o.state.minimizing.is_some() {
            o.state.restore_after_minimize = true;
            return;
        }
        // Only an actual suspended source can be reopened. A duplicate
        // viewer restore must not undo a subsequent local minimize.
        if !o.state.asleep || o.state.waking.is_some() {
            return;
        }
        if self.d.minimized(o.src) == Some(false) || self.d.reopen(o.src) {
            o.state.waking = Some(Instant::now());
            o.state.checked = None;
        } else {
            self.link.send(Msg::SourceMinimized(id, true));
            self.report("原应用暂时无法还原，可以再次恢复窗口。");
        }
    }

    pub(super) fn suspend_source(&mut self, id: u64) {
        self.leave_source(id);
        self.release_hover();
        let Some(o) = self.out.as_mut().filter(|o| o.id == id) else {
            return;
        };
        for i in 0..3 {
            if o.held & (1 << i) != 0 {
                o.held &= !(1 << i);
                self.d
                    .target(o.src, o.cursor, o.held, Some(&Input::Button(i, false)));
            }
        }
        o.stream = None;
        o.caret.start(0);
        // Both local and remote minimizes deliver exactly one ViewBlur.
        o.state.asleep = true;
        o.state.notify_restore = false;
        o.state.waking = None;
        o.state.verify = None;
        let requested = o.state.minimizing.take().is_some();
        o.state.minimized_by_viewer = requested;
        let wake = std::mem::take(&mut o.state.restore_after_minimize);
        if !wake {
            o.state.pending = None;
        }
        o.state.checked = Some(Instant::now());
        o.wants_park = false;
        o.parked = false;
        o.landing = None;
        // The initiating viewer is already minimized. A delayed echo
        // would minimize it again after a quick local restore.
        if !requested {
            self.link.send(Msg::SourceMinimized(id, true));
        }
        if wake {
            self.request_restore(id);
        }
    }
    // A closed window has no valid placement to restore. In particular,
    // don't wake its application, reuse its video route for a replacement,
    // or report a capture-permission error to the peer.
    pub(super) fn source_closed(&mut self, id: u64) {
        if let Some(o) = &mut self.out
            && o.id == id
        {
            o.detached = false;
            // The native forget path cancels any outstanding gesture.
            // Never deliver its release to a newly opened window.
            o.held = 0;
            self.end(id, None, true);
        }
    }

    /// A minimized native window often disappears from the capture API.
    /// Keep its identity and guard and pause just the capture until restored.
    pub(super) fn track_source(&mut self) -> bool {
        let Some(o) = &mut self.out else {
            return false;
        };
        if !o.detached || (!o.parked && !o.state.asleep) {
            return true;
        }
        let waking = o.state.waking;
        let check_every =
            if waking.is_some() || o.state.minimizing.is_some() || o.state.closing.is_some() {
                20
            } else if o.state.asleep && !self.mac {
                42
            } else {
                175
            };
        if o.state
            .checked
            .is_some_and(|last| last.elapsed() < Duration::from_millis(check_every))
            && (o.state.asleep || o.stream.as_ref().is_some_and(Feed::healthy))
        {
            return !o.state.asleep;
        }
        o.state.checked = Some(Instant::now());
        let id = o.id;
        if o.state.closing.is_some() && self.d.retired_after_close(o.src) {
            self.source_closed(id);
            return false;
        }
        if o.state
            .closing
            .is_some_and(|t| t.elapsed() > Duration::from_millis(1100))
        {
            o.state.closing = None;
            self.link.send(Msg::CloseBlocked(id));
        }
        if o.state
            .minimizing
            .is_some_and(|t| t.elapsed() > Duration::from_millis(1100))
            && self.d.minimized(o.src) == Some(false)
        {
            o.state.minimizing = None;
            o.state.restore_after_minimize = false;
            self.link.send(Msg::SourceMinimized(id, false));
        }
        if !self.d.protected(o.src) {
            self.failed(id);
            return false;
        }
        match self.d.minimized(o.src) {
            None => {
                self.source_closed(id);
                false
            }
            Some(true) => {
                if !o.state.asleep {
                    self.suspend_source(id);
                } else if waking.is_some_and(|start| start.elapsed() > Duration::from_millis(1300))
                {
                    o.state.waking = None;
                    self.link.send(Msg::SourceMinimized(id, true));
                    self.report("正在等待原应用恢复，可以再试一次。");
                }
                false
            }
            Some(false) if o.state.asleep => {
                // Some apps briefly restore on the primary display when
                // selected from the taskbar. Keep the viewer's placement
                // when it initiated this minimize.
                if waking.is_none()
                    && !o.state.minimized_by_viewer
                    && let Some(actual) = self.d.geometry(o.src)
                    && !on_display(actual, self.here.screen, self.slot)
                {
                    self.end(id, Some(actual.fit(self.here.screen.work)), true);
                    return false;
                }
                o.state.asleep = false;
                o.state.minimized_by_viewer = false;
                o.state.waking = None;
                o.wants_park = true;
                o.state.notify_restore = true;
                o.stream = Some(self.d.stream(o.src, id, self.link.video.clone()));
                o.started = Instant::now();
                self.park();
                true
            }
            Some(false) => true,
        }
    }

    pub(super) fn source_visibility(&mut self, id: u64, minimized: bool) {
        let Some(v) = self
            .view
            .as_mut()
            .filter(|v| v.id == id && v.phase == Some(ViewState::Window))
        else {
            return;
        };
        let was_suspended = std::mem::replace(&mut v.state.suspended, minimized);
        if minimized {
            if !v.minimized {
                self.visibility(true);
                self.d.minimize();
            }
        } else if was_suspended && v.minimized {
            self.reveal();
        } else if v.awaiting_restore()
            && v.finish_restore(&self.link, self.d.unlocked() && self.d.view_focused())
        {
            self.watch_caret();
        }
    }
}
