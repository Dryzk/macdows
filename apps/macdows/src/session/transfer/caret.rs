//! An input method needs the caret, even when the mouse has moved elsewhere.
//! Poll only in short bursts around edits. Late replies belong to the old
//! transfer and field, never the next one. Nothing here accesses text.

use super::*;

#[derive(Default)]
pub(in super::super) struct Tracker {
    pub(super) ticket: u64,
    last: Option<(u16, u16, u16)>,
    due: Option<Instant>,
    attempt: usize,
    pending: Option<(Instant, mpsc::Receiver<Rect>)>,
}

impl Tracker {
    pub(super) fn start(&mut self, ticket: u64) {
        *self = Self {
            ticket,
            ..Self::default()
        };
        self.refresh();
    }

    pub(in super::super) fn refresh(&mut self) {
        if self.ticket == 0 {
            return;
        }
        // Invalidate the reading from before the key, even when the AX call
        // is still running. Allow the native app a frame to lay out text.
        self.pending = None;
        self.attempt = 0;
        let soon = Instant::now() + Duration::from_millis(8);
        self.due = Some(self.due.map_or(soon, |d| d.min(soon)));
    }

    pub(super) fn resized(&mut self) {
        self.last = None;
        self.refresh();
    }

    pub(super) fn poll(
        &mut self,
        d: &mut impl Desktop,
        src: Source,
        bounds: Rect,
    ) -> Option<(u16, u16, u16)> {
        let now = Instant::now();
        if let Some((sent, rx)) = self.pending.take()
            && now.duration_since(sent) < Duration::from_millis(140)
        {
            match rx.try_recv() {
                Ok(r) => {
                    let result = encode(bounds, r)?;
                    if self.last != Some(result) {
                        self.last = Some(result);
                        return Some(result);
                    }
                }
                Err(TryRecvError::Empty) => {
                    self.pending = Some((sent, rx));
                    return None;
                }
                Err(TryRecvError::Disconnected) => {}
            }
        }
        if self.due.is_some_and(|due| now >= due) {
            self.pending = d.read_caret(src).map(|rx| (now, rx));
            // AppKit and Chromium may publish geometry one or two frames
            // after handling a key. Stop completely once the edit settles.
            self.due = [18, 42, 100, 180]
                .get(self.attempt)
                .map(|ms| now + Duration::from_millis(*ms));
            self.attempt += 1;
        }
        None
    }
}

fn encode(bounds: Rect, r: Rect) -> Option<(u16, u16, u16)> {
    let src = bounds.at(0, 0);
    if !src.valid() || !r.valid() || !(2..=1024).contains(&r.h) || !src.contains(r.origin()) {
        return None;
    }
    let a = src.map(r.origin(), NORMAL);
    let b = src.map(Point::new(r.x, r.bottom() - 1), NORMAL);
    (a.y < b.y).then_some((a.x as u16, a.y as u16, b.y as u16))
}

pub(super) fn decode(bounds: Rect, x: u16, y: u16, bottom: u16) -> Option<Rect> {
    if bottom <= y || !bounds.valid() {
        return None;
    }
    let dst = bounds.at(0, 0);
    let a = NORMAL.map(Point::new(x.into(), y.into()), dst);
    let b = NORMAL.map(Point::new(x.into(), bottom.into()), dst);
    let height = b.y - a.y + 1;
    (1..=1024)
        .contains(&height)
        .then_some(Rect::new(a.x, a.y, 1, height))
}
