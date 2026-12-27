//! Drag detection, movement and release on either side of the seam.

use super::*;

impl<D: Desktop> Session<D> {
    // A blocked compositor can hide the start of a drag. Never infer a
    // drag from a hovered object. Require an OS move loop on the same root.
    pub(in crate::session) fn catch_native_move(&mut self, p: Point) {
        if self.here.video
            && !self.mac
            && let Some(src) = self.d.pick(p)
            && !self.exporting(src)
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

    pub(in crate::session) fn press(&mut self, p: Point) {
        self.probe = None;
        if !self.here.video || self.hit_portal(p).is_some() {
            return;
        }
        if let Some(src) = self.d.pick(p)
            && !self.exporting(src)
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

    pub(super) fn check_drag(&mut self, p: Point) {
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
        if !test.confirmed || (towards < a.px(4) && !coalesced) || self.exporting(test.src) {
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
            if self.can_export()
                && self.mac
                && !test.prepared
                && spill >= -a.px(260)
                && towards >= a.px(12)
            {
                self.d.prepare_capture(test.src);
                test.prepared = true;
                self.probe = Some(test);
            }
            return;
        }
        if !self.can_export() {
            // The adjacent virtual desktop can still catch the native drag.
            // Never let an unshared source disappear onto that desktop.
            if at_seam {
                self.probe = None;
                self.d.end_drag(test.src);
                self.d.place(
                    test.src,
                    r.at(test.window.x, test.window.y).fit(a.work),
                    Placement::Restore,
                );
                self.report(if self.layout.options.enabled {
                    "已达窗口上限，可在设置中调整。"
                } else {
                    "已关闭窗口传送，可在设置中开启。"
                });
            }
            return;
        }
        if let Some(previous) = self.out.take() {
            self.other_sources.push(previous);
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

    pub(in crate::session) fn drag(&mut self, p: Point) {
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

    pub(in crate::session) fn follow(&mut self, p: Point) {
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

    pub(in crate::session) fn depart(&mut self) -> Option<Carry> {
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

    pub(in crate::session) fn attach(&mut self, mut c: Carry) -> bool {
        if !c.valid() || self.hand.is_some() || !self.select_transfer(c.id) {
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

    pub(in crate::session) fn release(&mut self, p: Point) {
        self.probe = None;
        if self.hand.is_some() {
            self.drop_here(p);
        } else if self.gesture.is_some() {
            self.view_release(p, 0);
        }
    }

    pub(in crate::session) fn drop_here(&mut self, p: Point) {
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
}
