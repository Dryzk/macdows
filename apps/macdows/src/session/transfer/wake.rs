//! The viewer can redraw its last image before the native window finishes
//! minimizing and reopening. Keep an immediate click on that viewer until
//! the original confirms a usable position. Never replay after a focus loss.
use super::*;

const LIFETIME: Duration = Duration::from_millis(350);
const LIMIT: usize = 32;

pub(super) struct Restore {
    // Each viewer has a separate queue on the ordered control connection.
    since: Instant,
    points: Vec<Msg>,
    overflow: bool,
}

impl Restore {
    pub(super) fn new() -> Self {
        Self {
            since: Instant::now(),
            points: Vec::new(),
            overflow: false,
        }
    }

    fn push(&mut self, point: Msg) {
        if self.overflow {
            return;
        }
        if matches!(point, Msg::Point(.., None)) {
            if self.points.is_empty() {
                return;
            }
            if matches!(self.points.last(), Some(Msg::Point(.., None))) {
                self.points.pop();
            }
        }
        if self.points.len() >= LIMIT {
            self.points.clear();
            self.overflow = true;
            return;
        }
        self.points.push(point);
    }
}

impl Portal {
    pub(in crate::session) fn awaiting_restore(&self) -> bool {
        self.state.restore.is_some()
    }

    pub(super) fn expire_restore(&mut self) {
        if self
            .state
            .restore
            .as_ref()
            .is_some_and(|w| w.since.elapsed() > LIFETIME)
        {
            self.state.restore = None;
        }
    }

    pub(super) fn send_point(&mut self, link: &Link, p: Point, input: Option<Input>) {
        let point = self.update(p, input);
        self.expire_restore();
        if let Some(wait) = self.state.restore.as_mut() {
            wait.push(point);
        } else {
            link.send(point);
        }
    }

    pub(super) fn finish_restore(&mut self, link: &Link, active: bool) -> bool {
        let Some(wait) = self.state.restore.take() else {
            return false;
        };
        if !active
            || !self.focus
            || !self.interactive()
            || wait.since.elapsed() > LIFETIME
            || wait.overflow
            || wait.points.is_empty()
        {
            return false;
        }
        for point in wait.points {
            link.send(point);
        }
        true
    }
}

impl<F> Outgoing<F> {
    pub(super) fn confirm_restore(&mut self, link: &Link) {
        if std::mem::take(&mut self.state.notify_restore) {
            link.send(Msg::SourceMinimized(self.id, false));
        }
    }
}
