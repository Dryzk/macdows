//! Poll only the OS revision on a dedicated worker. An inactive connection
//! has no access to the clipboard. Never log data or keep a clipboard history.
mod format;
mod native;
#[cfg(test)]
mod tests;

use crate::wire::{Clipboard, Epoch};
use format::Paste;
use std::{
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};

pub(crate) enum Notice {
    TooLarge,
    Unavailable,
}
pub(crate) fn start(port: Clipboard) -> Receiver<Notice> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut worker = Worker::new(native::System, crate::MAC, tx);
        while !port.closed() {
            let epoch = port.epoch();
            worker.poll(&port, epoch);
            thread::sleep(Duration::from_millis(if epoch.is_some() { 30 } else { 90 }));
        }
    });
    rx
}

enum Read {
    Data(u8, Vec<u8>),
    Skip,
    TooLarge,
    Busy,
}

trait Board {
    fn revision(&self) -> Option<u64>;
    fn read(&mut self, revision: u64) -> Read;
    fn write(&mut self, revision: u64, item: &Paste) -> Option<u64>;
}

struct Worker<B> {
    board: B,
    mac: bool,
    notices: SyncSender<Notice>,
    seen: Option<(Epoch, u64)>,
    retry: Option<Instant>,
    pending: Option<(u64, Paste, Instant)>,
}

impl<B: Board> Worker<B> {
    fn new(board: B, mac: bool, notices: SyncSender<Notice>) -> Self {
        Self {
            board,
            mac,
            notices,
            seen: None,
            retry: None,
            pending: None,
        }
    }
    fn poll(&mut self, port: &Clipboard, epoch: Option<Epoch>) {
        let Some(epoch) = epoch else {
            self.seen = None;
            self.pending = None;
            self.retry = None;
            return;
        };
        let Some(rev) = self.board.revision() else {
            return;
        };
        let Some((old, seen)) = self.seen.filter(|(e, _)| *e == epoch) else {
            // Neither pairing nor turning sharing back on exports old data.
            self.seen = Some((epoch, rev));
            self.pending = None;
            self.retry = None;
            return;
        };
        if seen != rev {
            self.pending = None;
            let Some(id) = port.change(epoch, self.mac) else {
                return;
            };
            let read = self.board.read(rev);
            if matches!(read, Read::Busy)
                && self.retry.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(2)
            {
                return;
            }
            self.retry = None;
            self.seen = Some((old, rev));
            match read {
                Read::Data(kind, data) => {
                    if let Some(packet) = format::outgoing(kind, data) {
                        if self.board.revision() == Some(rev) {
                            port.publish(epoch, id, packet);
                        }
                    } else {
                        let _ = self.notices.try_send(Notice::Unavailable);
                    }
                }
                Read::Skip => {}
                Read::TooLarge => {
                    let _ = self.notices.try_send(Notice::TooLarge);
                }
                Read::Busy => {
                    let _ = self.notices.try_send(Notice::Unavailable);
                }
            }
            return;
        }
        if let Some((id, data)) = port.take(epoch) {
            self.pending = format::incoming(&data, self.mac).map(|item| (id, item, Instant::now()));
            if self.pending.is_none() {
                let _ = self.notices.try_send(Notice::Unavailable);
            }
        }
        if let Some((id, item, since)) = self.pending.take() {
            // Decoding a large image can take several polls. Recheck both
            // the session and the OS revision before replacing anything.
            if !port.current(epoch, id) || self.board.revision() != Some(rev) {
                return;
            }
            if let Some(written) = self.board.write(rev, &item) {
                self.seen = Some((epoch, written));
            } else if since.elapsed() < Duration::from_secs(2) {
                self.pending = Some((id, item, since));
            } else {
                let _ = self.notices.try_send(Notice::Unavailable);
            }
        }
    }
}
