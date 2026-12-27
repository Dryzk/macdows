//! Per-transfer routing. Exactly one pointer can drag at a time, but every
//! transfer continues to receive frames, state updates and recovery checks.
use super::*;
use service::WindowInfo;

impl<D: Desktop> Session<D> {
    pub(super) fn window_list(&self) -> Vec<WindowInfo> {
        let mut rows: Vec<_> = self
            .out
            .iter()
            .chain(&self.other_sources)
            .map(|o| WindowInfo {
                id: o.id,
                title: o.title.clone(),
                outgoing: true,
                minimized: o.asleep(),
                zoomed: false,
            })
            .chain(
                self.view
                    .iter()
                    .chain(&self.other_views)
                    .map(|v| WindowInfo {
                        id: v.id,
                        title: v.title.clone(),
                        outgoing: false,
                        minimized: v.minimized,
                        zoomed: v.zoomed(),
                    }),
            )
            .collect();
        rows.sort_by_key(|r| (!r.outgoing, r.id));
        rows
    }

    pub(super) fn has_source(&self, id: u64) -> bool {
        self.out
            .iter()
            .chain(&self.other_sources)
            .any(|o| o.id == id)
    }

    pub(super) fn exporting(&self, src: Source) -> bool {
        self.out
            .iter()
            .chain(&self.other_sources)
            .any(|o| o.src == src)
    }

    pub(super) fn can_export(&self) -> bool {
        self.layout.options.enabled
            && self.other_sources.len() + usize::from(self.out.is_some())
                < self.layout.options.capacity()
    }

    pub(super) fn select_source(&mut self, id: u64) -> bool {
        if self.out.as_ref().is_some_and(|o| o.id == id) {
            return true;
        }
        let Some(index) = self.other_sources.iter().position(|o| o.id == id) else {
            return false;
        };
        let next = self.other_sources.swap_remove(index);
        if let Some(old) = self.out.replace(next) {
            self.other_sources.push(old);
        }
        true
    }

    pub(super) fn select_portal(&mut self, id: u64) -> bool {
        if self.view.as_ref().is_some_and(|v| v.id == id) {
            return true;
        }
        let Some(index) = self.other_views.iter().position(|v| v.id == id) else {
            return false;
        };
        let next = self.other_views.swap_remove(index);
        if let Some(old) = self.view.replace(next) {
            self.other_views.push(old);
        }
        self.d.select_view(id);
        true
    }

    pub(super) fn select_transfer(&mut self, id: u64) -> bool {
        if self.other_id(id) {
            self.select_portal(id)
        } else {
            self.select_source(id)
        }
    }

    pub(super) fn hit_portal(&mut self, p: Point) -> Option<u64> {
        let prior = self.view.as_ref()?;
        let current = prior.id;
        if prior.interactive() && prior.rect.contains(p) && self.d.hit(p) {
            return Some(current);
        }
        for v in &self.other_views {
            if v.interactive() && v.rect.contains(p) {
                self.d.select_view(v.id);
                let hit = self.d.hit(p);
                self.d.select_view(current);
                if hit {
                    return Some(v.id);
                }
            }
        }
        None
    }

    /// Temporary visits for state messages and background frames must not
    /// redirect an active title drag or a keyboard composition to a sibling.
    pub(super) fn visit(&mut self, id: u64, run: impl FnOnce(&mut Self)) {
        if self.other_id(id) {
            let previous = self.view.as_ref().map(|v| v.id);
            if !self.select_portal(id) {
                return;
            }
            if previous == Some(id) {
                run(self);
                return;
            }
            let gesture = self.gesture.take();
            run(self);
            if let Some(old) = previous
                && self.select_portal(old)
            {
                self.gesture = gesture;
            }
        } else {
            let previous = self.out.as_ref().map(|o| o.id);
            if !self.select_source(id) {
                return;
            }
            run(self);
            if let Some(old) = previous {
                self.select_source(old);
            }
        }
    }

    pub(super) fn native_view_event(&mut self, e: NativeEvent) {
        let Some(id) = e.transfer else {
            self.view_event(e);
            return;
        };
        let owns_gesture = self.gesture.is_some() || self.hand.is_some();
        let active = self.view.as_ref().is_some_and(|v| v.id == id);
        let press = matches!(e.kind, native::BUTTON | native::RELAY_BUTTON);
        if !active && (press && e.b == 0 || owns_gesture && e.kind == native::ACTIVATE) {
            return;
        }
        if !active && !owns_gesture && (e.kind == native::ACTIVATE || press) {
            if !self.other_views.iter().any(|v| v.id == id) {
                return;
            }
            self.blur_view();
            self.cancel_view_keys();
            self.select_portal(id);
        }
        // Never replay a late event from a closed or unfocused native window.
        if matches!(e.kind, native::TEXT | native::KEY) && !active {
            return;
        }
        if owns_gesture
            && !active
            && matches!(e.kind, native::MOVE | native::BUTTON | native::RELAY_BUTTON)
        {
            return;
        }
        self.visit(id, |s| s.view_event(e));
    }

    pub(super) fn window_command(&mut self, id: u64, action: WindowAction) {
        match action {
            WindowAction::Recall if self.has_source(id) => self.end(id, None, true),
            WindowAction::Return if self.other_id(id) => self.end(id, None, true),
            WindowAction::Reveal | WindowAction::Zoom
                if self.gesture.is_none() && self.hand.is_none() && self.select_portal(id) =>
            {
                if matches!(action, WindowAction::Reveal) {
                    self.reveal()
                } else {
                    self.zoom()
                }
            }
            _ => {}
        }
    }
}
