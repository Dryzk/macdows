//! Validate transfer messages against the live source or viewer.

use super::*;

impl<D: Desktop> Session<D> {
    pub(in crate::session) fn window_message(&mut self, m: Msg) {
        use Msg::*;
        let transfer = match &m {
            Place(id, ..)
            | Presented(id)
            | ViewBlur(id)
            | WatchCaret(id, ..)
            | Caret(id, ..)
            | Shape(id, ..)
            | Hover(id, ..)
            | Point(id, ..)
            | Resize(id, ..)
            | Size(id, ..)
            | SourceMinimized(id, ..)
            | RestoreSource(id)
            | MinimizeSource(id)
            | CloseSource(id)
            | CloseBlocked(id) => Some(*id),
            _ => None,
        };
        if let Some(id) = transfer {
            self.visit(id, |s| s.apply_window_message(m));
        } else {
            self.apply_window_message(m);
        }
    }

    fn apply_window_message(&mut self, m: Msg) {
        match m {
            Msg::Offer { id, title, source } => {
                if self
                    .view
                    .iter()
                    .chain(&self.other_views)
                    .any(|v| v.id == id)
                {
                    return;
                }
                if self.other_views.len() + usize::from(self.view.is_some())
                    >= self.layout.options.capacity()
                    || !self.other_id(id)
                    || id >= i32::MAX as u64
                    || !source.valid()
                    || !good_size(source.w, source.h)
                    || title.len() > 768
                    || title.chars().any(|c| c.is_control())
                    || !self.peer.is_some_and(|p| p.video)
                {
                    self.link.forget_frame(id);
                    self.send(Msg::Unavailable(id));
                    return;
                }
                if let Some(previous) = self.view.take() {
                    self.other_views.push(previous);
                }
                self.d.select_view(id);
                self.view = Some(Portal {
                    id,
                    title,
                    original: source,
                    rect: source,
                    phase: None,
                    frame: false,
                    minimized: false,
                    focus: false,
                    caret_ticket: None,
                    zoomed: None,
                    reflow_on_drop: false,
                    held: 0,
                    cursor: Point::default(),
                    last_title: None,
                    hover: None,
                    hover_checked: Instant::now(),
                    state: state::Viewer::default(),
                });
            }
            Msg::Place(id, r, mode) if r.valid() => {
                if self.hand.is_some_and(|h| h.c.id == id) {
                    return;
                }
                if let Some(v) = &mut self.view
                    && v.id == id
                {
                    if mode != Aspect::Drop {
                        let state = (mode == Aspect::Slice).then_some(ViewState::Transit);
                        v.place(&mut self.d, r, state);
                    }
                } else if let Some(o) = &mut self.out
                    && o.id == id
                    && o.detached
                {
                    if mode == Aspect::Slice {
                        o.wants_park = false;
                        o.landing = None;
                        o.parked = false;
                        let r = o.size.at(r.x, r.y);
                        if self.mac {
                            o.following = Some(r);
                        } else if !self.d.place(o.src, r, Placement::Follow)
                            && (self.slot.is_none() || self.d.geometry(o.src).is_none())
                        {
                            self.failed(id);
                        }
                    } else {
                        o.following = None;
                        o.wants_park = true;
                        self.park();
                    }
                }
            }
            Msg::Presented(id) => {
                if let Some(o) = &mut self.out
                    && o.id == id
                {
                    o.presented = true;
                    self.park();
                }
            }
            Msg::ViewBlur(id) => {
                if let Some(o) = self.out.as_mut().filter(|o| o.id == id) {
                    o.caret.start(0);
                    self.d.end_edit(o.src);
                }
            }
            Msg::WatchCaret(id, ticket) if self.other_id(ticket) => {
                if let Some(o) = self
                    .out
                    .as_mut()
                    .filter(|o| o.id == id && o.detached && o.presented && o.parked)
                {
                    o.caret.start(ticket);
                }
            }
            Msg::Caret(id, ticket, x, y, bottom) => {
                if let Some(v) = &self.view
                    && v.id == id
                    && v.caret_ticket == Some(ticket)
                    && v.interactive()
                    && v.focus
                    && let Some(r) = caret::decode(v.rect, x, y, bottom)
                {
                    self.d.view_caret(r);
                }
            }
            Msg::Shape(id, value) if value <= 3 => {
                if self
                    .view
                    .as_ref()
                    .is_some_and(|v| v.id == id && v.interactive())
                {
                    self.d.view_shape(value);
                }
            }
            Msg::Hover(id, next) => {
                let Some(o) = self.out.as_mut().filter(|o| o.id == id) else {
                    return;
                };
                let Some((x, y)) = next else {
                    o.shape = 0;
                    o.inspect = None;
                    if o.hovered.take().is_some() {
                        self.d.hover_state(o.src, false);
                    }
                    return;
                };
                if !o.detached
                    || !o.presented
                    || !o.parked
                    || o.held != 0
                    || !(matches!(self.role, Role::Local)
                        || matches!(self.role,Role::Drive(a) if a.accepted && a.direct.is_none() && self.d.continuous_pointer()))
                    || self.hand.is_some()
                    || self.gesture.is_some()
                    || self.probe.is_some()
                {
                    return;
                }
                let pt = NORMAL.map(Point::new(x.into(), y.into()), o.size.at(0, 0));
                if o.hovered == Some(pt) {
                    // A still pointer may extend an existing hover. Never
                    // take it back from someone using the original computer.
                    self.d.hover_state(o.src, true);
                } else {
                    self.d.hover(o.src, pt);
                    o.hovered = Some(pt);
                    o.inspect_at(pt, self.mac, false);
                }
            }
            Msg::Point(id, x, y, input) => {
                if input
                    .as_ref()
                    .is_some_and(|i| !i.valid() || matches!(i, Input::Physical(..)))
                {
                    return;
                }
                // The viewer may be finishing our own title click when the
                // physical mouse has already re-entered the content area.
                // Only an explicit Reclaim from the viewer changes ownership.
                let contact = match self.role {
                    Role::Drive(driver) => driver.direct.map(|c| c.id),
                    _ => None,
                };
                // A late pointer packet for a sibling must not move the
                // hardware off the current owner. A real takeover arrives
                // as Reclaim first. Text still belongs to the focused view.
                if self.d.controller_pointer()
                    && contact.is_some_and(|active| active != id)
                    && matches!(
                        input,
                        None | Some(Input::Button(_, true) | Input::Scroll(..))
                    )
                {
                    route_burst("window-stale-contact");
                    return;
                }
                let direct = contact == Some(id);
                if direct && input.is_none() {
                    return;
                }
                let Some(o) = &mut self.out else {
                    return;
                };
                if id != o.id || !o.can_point() {
                    return;
                }
                // Moving a window to a different DPI can resize its native
                // backing store before the next regular geometry poll.
                if matches!(input, Some(Input::Button(_, true)))
                    && let Some(actual) = self.d.geometry(o.src)
                    && good_size(actual.w, actual.h)
                {
                    if !on_display(actual, self.here.screen, self.slot) {
                        return;
                    }
                    if actual.w != o.size.w || actual.h != o.size.h {
                        let dpi = state::scale(&self.d, o.src, self.here.screen.scale);
                        o.measured(actual, dpi, 0, &self.link);
                    }
                }
                let pt = NORMAL.map(Point::new(x.into(), y.into()), o.size.at(0, 0));
                if let Some(Input::Button(n, pressed)) = &input {
                    if (o.held & (1 << n) != 0) == *pressed {
                        return;
                    }
                    // The viewer already focused the title. Do not inject a
                    // second press on a real Windows caption or resize edge.
                    // Its matching up will also be ignored by the held mask.
                    if *n == 0 && *pressed && o.held == 0 && self.d.frame_hit(o.src, pt) {
                        route_event("viewer-frame");
                        return;
                    }
                    if direct && *pressed {
                        if self.d.sample().1 != 0 {
                            return;
                        }
                        self.leave_source(id);
                        route_event("viewer-client-resumed");
                    }
                }
                let Some(o) = &mut self.out else {
                    return;
                };
                if let Some(Input::Button(n, _)) = &input {
                    o.held ^= 1 << n;
                }
                o.cursor = pt;
                if input.is_none() || matches!(input, Some(Input::Button(..))) {
                    o.inspect_at(pt, self.mac, false);
                }
                let menu = if matches!(input, Some(Input::Button(1, false))) {
                    self.release_context(pt)
                } else {
                    None
                };
                let Some(o) = &mut self.out else { return };
                let sent = if let Some(sent) = menu {
                    sent
                } else if (matches!(self.role, Role::Local)
                    || matches!(self.role,Role::Drive(a) if a.accepted && a.direct.is_none() && self.d.continuous_pointer()))
                    && self.hand.is_none()
                    && self.gesture.is_none()
                    && self.probe.is_none()
                {
                    self.d.target_local(o.src, pt, o.held, input.as_ref())
                } else {
                    self.d.target(o.src, pt, o.held, input.as_ref())
                };
                // Only a delivered down owns a release. A rejected down may
                // have been covered by another application during handoff.
                if !sent && let Some(Input::Button(n, true)) = &input {
                    o.held &= !(1 << n);
                }
                if sent && input.is_some() {
                    o.caret.refresh();
                }
                if matches!(input, Some(Input::Scroll(..))) {
                    route_burst(if sent {
                        "scroll-window"
                    } else {
                        "scroll-rejected"
                    });
                }
                if !sent && input.is_some() {
                    self.report("应用没有接收这次输入。可拖回原屏继续操作。");
                }
            }
            Msg::Resize(id, w, h, revision) => self.queue_resize(id, w, h, revision),
            Msg::Size(id, w, h, scale, revision) => self.received_size(id, w, h, scale, revision),
            Msg::SourceMinimized(id, mini) => self.source_visibility(id, mini),
            Msg::RestoreSource(id) => self.request_restore(id),
            Msg::MinimizeSource(id) => self.request_minimize(id),
            Msg::CloseSource(id) => self.request_close(id),
            Msg::CloseBlocked(id) if self.view.as_ref().is_some_and(|v| v.id == id) => {
                self.report("应用仍在运行，请检查是否有保存提示。");
            }
            _ => {}
        }
    }
}
