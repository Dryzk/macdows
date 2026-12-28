//! The system displaying a window owns its input method. A click and OS
//! activation are asynchronous. Keep pending make/break events scoped to
//! that one transfer, and never fall through to a different foreground app.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Desktop,
    View(u64),
    Blocked,
}

const FOCUS_WAIT: Duration = Duration::from_millis(220);
const MAX_PENDING: usize = 32;

pub(super) struct Pending {
    seq: u64,
    id: u64,
    since: Instant,
    events: Vec<(u16, bool)>,
}

impl<D: Desktop> Session<D> {
    pub(super) fn focus_direct(&mut self, g: &mut Guest, id: u64, p: Point) {
        self.change_input_target(g);
        if p != g.point
            || g.buttons != 0
            || self.gesture.is_some()
            || self.hand.is_some()
            || !g
                .surface
                .is_some_and(|(owner, r)| owner == id && r.contains(p))
            || self.hit_portal(p) != Some(id)
        {
            self.block_keys(g);
            return;
        }
        // Changing the native target ends the previous window's composition.
        // Do this only after verifying the latest advertised viewer and hit.
        if self.view.as_ref().is_some_and(|v| v.id != id) {
            self.release_keys(g);
            self.blur_view();
            self.select_portal(id);
        }
        let Some(v) = &mut self.view else { return };
        if !v.focus {
            route_event("viewer-focus-request");
        }
        g.keyboard = Target::View(id);
        v.focus = true;
        v.cursor = p;
        self.d.focus_view(p);
        self.watch_caret();
    }

    pub(super) fn release_keys(&mut self, g: &mut Guest) {
        self.pending_keys = None;
        for scan in g.keys.release() {
            self.d
                .input(g.point, g.injected, Some(&Input::Physical(scan, false)));
        }
    }

    pub(super) fn change_input_target(&mut self, g: &mut Guest) {
        // A queued release may balance a modifier already delivered before
        // activation changed. Never discard that release in isolation.
        if self.pending_keys.is_some() {
            self.release_keys(g);
        }
    }

    fn block_keys(&mut self, g: &mut Guest) {
        self.release_keys(g);
        g.keyboard = Target::Blocked;
    }

    pub(super) fn cancel_view_keys(&mut self) {
        if let Role::Guest(mut g) = self.role
            && matches!(g.keyboard, Target::View(id) if self.view.as_ref().is_some_and(|v|v.id==id))
        {
            self.block_keys(&mut g);
            self.role = Role::Guest(g);
        }
    }

    fn put_key(&mut self, g: &mut Guest, scan: u16, down: bool) {
        if g.keys.update(scan, down) {
            self.d
                .input(g.point, g.injected, Some(&Input::Physical(scan, down)));
        }
    }

    fn expected_view(&self, id: u64) -> bool {
        self.view
            .as_ref()
            .is_some_and(|v| v.id == id && v.interactive() && v.focus)
    }

    pub(super) fn physical(&mut self, g: &mut Guest, scan: u16, down: bool) {
        if g.keyboard == Target::Desktop
            && let Some(v) = self.view.as_ref().filter(|v| v.interactive() && v.focus)
        {
            // Dropping a carried window can activate it before the first click.
            g.keyboard = Target::View(v.id);
        }
        match g.keyboard {
            Target::Desktop => self.put_key(g, scan, down),
            Target::Blocked => {
                if down {
                    self.report("请点一下要输入的窗口。");
                }
            }
            Target::View(id) => {
                if !self.expected_view(id) {
                    self.block_keys(g);
                    return;
                }
                if self.pending_keys.is_none() && self.d.view_focused() {
                    self.put_key(g, scan, down);
                    return;
                }
                let pending = self.pending_keys.get_or_insert_with(|| Pending {
                    seq: g.seq,
                    id,
                    since: Instant::now(),
                    events: Vec::new(),
                });
                if pending.events.len() >= MAX_PENDING {
                    self.block_keys(g);
                    self.report("窗口没有获得键盘焦点，请点一下输入框。");
                    return;
                }
                pending.events.push((scan, down));
            }
        }
    }

    pub(super) fn flush_keys(&mut self, g: &mut Guest) {
        let Some(pending) = self.pending_keys.take() else {
            return;
        };
        if pending.seq != g.seq || g.keyboard != Target::View(pending.id) {
            return;
        }
        if !self.expected_view(pending.id) || pending.since.elapsed() > FOCUS_WAIT {
            self.block_keys(g);
            self.report("窗口没有获得键盘焦点，请点一下输入框。");
        } else if self.d.view_focused() {
            for (scan, down) in pending.events {
                self.put_key(g, scan, down);
            }
        } else {
            self.pending_keys = Some(pending);
        }
    }
}
