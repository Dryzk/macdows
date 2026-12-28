//! Process peer messages without reordering input around a focus change.

use super::*;

impl<D: Desktop> Session<D> {
    // Collapse only adjacent positions or wheel fragments already queued.
    // Never delay a tick to fill a batch, skip a click, drop a stroke or
    // combine across a change of ownership, visibility or direction.
    pub(super) fn batch(&mut self, pending: &mut Option<Msg>, next: Msg) -> bool {
        if let Some(prev) = pending.replace(next) {
            if self.mac {
                let merged = match (&prev, pending.as_mut().unwrap()) {
                    (Msg::Action(a, i), Msg::Action(b, j)) if *a == *b => merge_scroll(i, j),
                    (Msg::Point(a, x, y, Some(i)), Msg::Point(b, u, v, Some(j)))
                        if *a == *b && *x == *u && *y == *v =>
                    {
                        merge_scroll(i, j)
                    }
                    _ => false,
                };
                if merged {
                    return true;
                }
            }
            let replace = match (&prev, pending.as_ref().unwrap()) {
                (Msg::Move(a, p), Msg::Move(b, q)) if a == b => {
                    matches!(self.role,Role::Guest(g) if g.seq==*a &&
                        (g.buttons==0 || self.hand.is_some() || matches!(self.gesture,Some(Gesture::Resize{..}))))
                        && self.here.screen.bounds().contains(*p)
                        && self.here.screen.bounds().contains(*q)
                }
                (Msg::Place(a, r, Aspect::Slice), Msg::Place(b, s, Aspect::Slice)) => {
                    a == b && r.valid() && s.valid()
                }
                (Msg::Hover(a, Some(_)), Msg::Hover(b, Some(_))) => a == b,
                _ => false,
            };
            if !replace {
                return self.receive(prev);
            }
        }
        true
    }

    pub(super) fn receive(&mut self, m: Msg) -> bool {
        match m {
            Msg::Ready {
                screen,
                access,
                video,
                layout,
            } => {
                if !screen.valid() {
                    return false;
                }
                let other = Display {
                    screen,
                    access,
                    video,
                };
                if let Some(old) = self.peer {
                    self.change_display(old, other);
                }
                self.peer = Some(other);
                self.merge(layout);
            }
            Msg::Layout(l) => self.merge(l),
            Msg::Prepared(l) => {
                if l == self.layout {
                    self.peer_ready = Some(l);
                }
            }
            Msg::Approve | Msg::Ping => return false,
            Msg::End(id) => self.end(id, None, false),
            Msg::Unavailable(id) => {
                self.end(id, None, false);
                self.report("对方无法继续显示这个窗口，已结束这次传送。");
            }
            _ if !self.ready() => {}
            Msg::Enter { seq, point, carry } => {
                if !self.other_id(seq) || !self.here.screen.bounds().contains(point) {
                    return false;
                }
                self.accept(seq, point, carry);
            }
            Msg::Granted(seq) => {
                if let Role::Drive(driver) = &mut self.role
                    && driver.seq == seq
                {
                    route_event("peer-granted");
                    driver.accepted = true;
                    if driver.buttons & 1 == 0 {
                        driver.carried = None;
                    }
                }
            }
            Msg::Over(seq, area) => {
                let primary = self.out.as_ref().map(|o| o.id);
                if let Role::Drive(a) = &mut self.role
                    && a.seq == seq
                {
                    let screen = self.peer.unwrap().screen.bounds();
                    a.hover = area
                        .filter(|(id, r)| {
                            r.valid()
                                && r.w >= 60
                                && r.h >= 40
                                && r.fit(screen) == *r
                                && (primary == Some(*id)
                                    || self.other_sources.iter().any(|o| o.id == *id))
                        })
                        .map(|(id, r)| (id, r, Instant::now()));
                    if let Some((id, _, _)) = a.hover
                        && self.hand.is_none()
                        && a.direct.is_none()
                        && primary != Some(id)
                    {
                        self.release_hover();
                        self.select_source(id);
                    }
                }
            }
            Msg::Move(seq, p) => {
                if let Role::Guest(mut guest) = self.role
                    && seq == guest.seq
                {
                    if !self.here.screen.bounds().contains(p) {
                        return false;
                    }
                    self.move_guest(&mut guest, p);
                    self.role = Role::Guest(guest);
                }
            }
            Msg::FocusView(seq, id, point) => {
                if let Role::Guest(mut guest) = self.role
                    && seq == guest.seq
                    && guest.surface.is_some_and(|(current, _)| current == id)
                {
                    self.focus_direct(&mut guest, id, point);
                    self.role = Role::Guest(guest);
                }
            }
            Msg::Action(seq, i) => {
                if !i.valid() {
                    return false;
                }
                if let Role::Guest(mut guest) = self.role
                    && seq == guest.seq
                {
                    self.apply(&mut guest, i);
                    self.role = Role::Guest(guest);
                }
            }
            Msg::Exit { seq, point, held } => {
                if let Role::Guest(guest) = self.role
                    && seq == guest.seq
                {
                    if !self.here.screen.bounds().contains(point) {
                        return false;
                    }
                    self.exit(guest, point, held);
                }
            }
            Msg::Returned(seq, carry) => {
                if self.pending_return.is_some_and(|(id, _)| id == seq) {
                    self.pending_return = None;
                    if let Some(c) = carry {
                        if !matches!(self.role, Role::Local) || !self.attach(c) {
                            self.end(c.id, None, true);
                        } else {
                            let (p, b) = self.d.sample();
                            self.follow(p);
                            if b & 1 == 0 {
                                self.drop_here(p);
                            }
                        }
                    }
                } else if let Some(c) = carry {
                    self.end(c.id, None, true);
                }
            }
            Msg::Reclaim(seq, _) | Msg::Leave(seq) => {
                if matches!(self.role,Role::Drive(Driver{seq:s,..})|Role::Guest(Guest{seq:s,..}) if seq==s)
                {
                    route_event(if matches!(m, Msg::Reclaim(..)) {
                        "peer-took-over"
                    } else {
                        "peer-left"
                    });
                    self.stop_motion(false);
                }
            }
            other => self.window_message(other),
        }
        true
    }
}
