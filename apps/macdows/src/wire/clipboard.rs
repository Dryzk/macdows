//! Clipboard records use the authenticated media socket. Keep just the newest
//! item, leave the decoder's two frame credits alone and bound the amount of
//! clipboard data that can queue ahead of the next window update.
use super::{Arc, FRAGMENT, Mutex};

pub(super) const MODE: u8 = 8;
pub(super) const PART: u8 = 9;
pub(super) const CREDIT: u8 = 10;
const HEADER: usize = 8 * 3 + 4 * 2;
const BLOCK: usize = FRAGMENT - HEADER;
// The send budget is independent of how often the receiver returns credit.
// Keep the latter fixed so tuning one endpoint cannot stall the other.
const WINDOW: u8 = 8;
const ACK_EVERY: u8 = 2;
pub(crate) const MAX_ITEM: usize = 20 * 1024 * 1024;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Epoch {
    local: u64,
    remote: u64,
}

impl Epoch {
    fn enabled(self) -> bool {
        self.local & self.remote & 1 != 0
    }
}

#[derive(Default)]
struct Transfer {
    id: u64,
    bytes: Vec<u8>,
    offset: usize,
}

#[derive(Default)]
struct State {
    ready: bool,
    wake: Option<super::SyncSender<super::Out>>,
    queued: bool,
    epoch: Epoch,
    closed: bool,
    announce: bool,
    // The low bit breaks ties between concurrent copies on the two machines.
    clock: u64,
    sending: Option<Transfer>,
    receiving: Option<Transfer>,
    received: Option<(u64, Vec<u8>)>,
    outstanding: u8,
    credit: u8,
}

impl State {
    // Two entries in this queue belong to frame credits. Coalesce all
    // clipboard wakeups into the third, including when both sides send.
    fn schedule(&mut self) {
        if !self.closed
            && self.ready
            && !self.queued
            && (self.announce
                || self.credit >= ACK_EVERY
                || (self.sending.is_some() && self.outstanding < WINDOW))
            && let Some(wake) = &self.wake
        {
            self.queued = wake.try_send(super::Out::Clipboard).is_ok();
        }
    }
    fn clear(&mut self) {
        self.sending = None;
        self.receiving = None;
        self.received = None;
    }

    fn part(&mut self, data: &[u8]) -> bool {
        if data.len() <= HEADER || data.len() > FRAGMENT {
            return false;
        }
        let num = |i| u64::from_be_bytes(data[i..i + 8].try_into().unwrap());
        let epoch = Epoch {
            local: num(8),
            remote: num(0),
        };
        let id = num(16);
        let total = u32::from_be_bytes(data[24..28].try_into().unwrap()) as usize;
        let offset = u32::from_be_bytes(data[28..32].try_into().unwrap()) as usize;
        let body = &data[HEADER..];
        if id == 0
            || id >= u64::MAX - 4
            || total > MAX_ITEM
            || offset >= total
            || body.len() != (total - offset).min(BLOCK)
            || self.credit == u8::MAX
        {
            return false;
        }
        self.credit += 1;
        // A receiver can switch off while records are still in flight.
        // Acknowledge those bytes without allocating or publishing anything.
        if self.closed || !self.epoch.enabled() || self.epoch != epoch || id < self.clock {
            return true;
        }
        if offset == 0 {
            if id <= self.clock {
                return true;
            }
            self.clear();
            self.clock = id;
            self.receiving = Some(Transfer {
                id,
                bytes: Vec::with_capacity(total),
                offset: total,
            });
        }
        let Some(t) = &mut self.receiving else {
            return true;
        };
        if t.id != id || t.offset != total || t.bytes.len() != offset {
            return false;
        }
        t.bytes.extend_from_slice(body);
        if t.bytes.len() == total {
            self.received = Some((id, self.receiving.take().unwrap().bytes));
        }
        true
    }
}

#[derive(Default, Clone)]
pub(crate) struct Clipboard(Arc<Mutex<State>>);

impl Clipboard {
    // Our approval and the media writer use different TCP streams. Wait
    // for a control message that proves the peer has processed our approval.
    pub(super) fn ready(&self) {
        let mut s = self.0.lock().unwrap();
        s.ready = true;
        s.schedule();
    }

    pub(super) fn attach(&self, wake: super::SyncSender<super::Out>) {
        self.0.lock().unwrap().wake = Some(wake);
    }

    pub(crate) fn enable(&self, enabled: bool) {
        let mut s = self.0.lock().unwrap();
        if s.closed || enabled == (s.epoch.local & 1 != 0) {
            return;
        }
        s.clear();
        s.epoch.local += 1;
        s.announce = true;
        s.schedule();
    }

    pub(crate) fn close(&self) {
        let mut s = self.0.lock().unwrap();
        s.closed = true;
        s.wake = None;
        s.clear();
    }

    pub(crate) fn epoch(&self) -> Option<Epoch> {
        let s = self.0.lock().unwrap();
        (s.ready && s.epoch.enabled() && !s.closed).then_some(s.epoch)
    }

    pub(crate) fn closed(&self) -> bool {
        self.0.lock().unwrap().closed
    }

    // Reserve a revision before native conversion. A fresh local copy also
    // cancels a pending paste even if the new format isn't shareable.
    pub(crate) fn change(&self, epoch: Epoch, mac: bool) -> Option<u64> {
        let mut s = self.0.lock().unwrap();
        if s.closed || !epoch.enabled() || s.epoch != epoch {
            return None;
        }
        s.clear();
        s.clock = ((s.clock & !1).checked_add(2)?) | u64::from(mac);
        Some(s.clock)
    }

    pub(crate) fn publish(&self, epoch: Epoch, id: u64, bytes: Vec<u8>) {
        let mut s = self.0.lock().unwrap();
        if !s.closed
            && epoch.enabled()
            && s.epoch == epoch
            && s.clock == id
            && !bytes.is_empty()
            && bytes.len() <= MAX_ITEM
        {
            s.sending = Some(Transfer {
                id,
                bytes,
                offset: 0,
            });
            s.schedule();
        }
    }

    pub(crate) fn take(&self, epoch: Epoch) -> Option<(u64, Vec<u8>)> {
        let mut s = self.0.lock().unwrap();
        if s.epoch != epoch {
            return None;
        }
        s.received.take()
    }

    pub(crate) fn current(&self, epoch: Epoch, id: u64) -> bool {
        let s = self.0.lock().unwrap();
        !s.closed && s.epoch == epoch && s.clock == id
    }

    pub(super) fn read(&self, kind: u8, data: &[u8]) -> bool {
        let mut s = self.0.lock().unwrap();
        let accepted = match kind {
            MODE if data.len() == 8 => {
                let next = u64::from_be_bytes(data.try_into().unwrap());
                if next <= s.epoch.remote {
                    return false;
                }
                s.clear();
                s.epoch.remote = next;
                true
            }
            PART => s.part(data),
            CREDIT if data.len() == 1 && data[0] > 0 && data[0] <= s.outstanding => {
                s.outstanding -= data[0];
                true
            }
            _ => false,
        };
        if accepted {
            s.schedule();
        }
        accepted
    }

    pub(super) fn next(&self, buf: &mut Vec<u8>) -> bool {
        let mut s = self.0.lock().unwrap();
        s.queued = false;
        if s.closed {
            return false;
        }
        buf.clear();
        if s.announce {
            s.announce = false;
            buf.push(MODE);
            buf.extend_from_slice(&s.epoch.local.to_be_bytes());
        } else if s.credit >= ACK_EVERY {
            buf.extend_from_slice(&[CREDIT, std::mem::take(&mut s.credit)]);
        } else if s.outstanding < WINDOW && s.epoch.enabled() && s.sending.is_some() {
            buf.push(PART);
            buf.extend_from_slice(&s.epoch.local.to_be_bytes());
            buf.extend_from_slice(&s.epoch.remote.to_be_bytes());
            let t = s.sending.as_mut().unwrap();
            buf.extend_from_slice(&t.id.to_be_bytes());
            buf.extend_from_slice(&(t.bytes.len() as u32).to_be_bytes());
            buf.extend_from_slice(&(t.offset as u32).to_be_bytes());
            let end = (t.offset + BLOCK).min(t.bytes.len());
            buf.extend_from_slice(&t.bytes[t.offset..end]);
            t.offset = end;
            if end == t.bytes.len() {
                s.sending = None;
            }
            s.outstanding += 1;
        } else {
            return false;
        }
        s.schedule();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn active() -> (Clipboard, Epoch) {
        let port = Clipboard::default();
        port.enable(true);
        assert!(port.read(MODE, &1u64.to_be_bytes()));
        assert!(port.epoch().is_none());
        port.ready();
        assert!(port.next(&mut vec![]));
        let e = port.epoch().unwrap();
        (port, e)
    }
    fn packet(p: &Clipboard) -> Vec<u8> {
        let mut b = vec![];
        assert!(p.next(&mut b));
        b
    }

    #[test]
    fn simultaneous_copies_converge_without_echo() {
        let (a, ea) = active();
        let (b, eb) = active();
        a.publish(ea, a.change(ea, false).unwrap(), vec![1, 65]);
        b.publish(eb, b.change(eb, true).unwrap(), vec![1, 66]);
        let old = packet(&a);
        let new = packet(&b);
        assert!(a.read(PART, &new[1..]));
        assert!(b.read(PART, &old[1..]));
        assert_eq!(a.take(ea).unwrap().1, vec![1, 66]);
        assert!(b.take(eb).is_none());
        assert!(!a.next(&mut vec![]) && !b.next(&mut vec![]));
    }

    #[test]
    fn newest_wins_and_unfinished_images_never_survive_pause() {
        let (a, ea) = active();
        let (b, eb) = active();
        a.publish(ea, a.change(ea, false).unwrap(), vec![2; BLOCK * 2]);
        assert!(b.read(PART, &packet(&a)[1..]));
        assert!(b.take(eb).is_none());
        a.publish(ea, a.change(ea, false).unwrap(), vec![1, 70]);
        assert!(b.read(PART, &packet(&a)[1..]));
        assert_eq!(b.take(eb).unwrap().1, vec![1, 70]);
        a.publish(ea, a.change(ea, false).unwrap(), vec![2; BLOCK + 1]);
        assert!(b.read(PART, &packet(&a)[1..]));
        let last = packet(&a);
        b.enable(false);
        b.enable(true);
        assert!(b.read(PART, &last[1..]));
        assert!(b.take(b.epoch().unwrap()).is_none());
        assert!(b.change(eb, true).is_none());
    }

    #[test]
    fn malformed_fragments_and_extra_credits_are_rejected() {
        let (a, ea) = active();
        let (b, _) = active();
        a.publish(ea, a.change(ea, false).unwrap(), vec![2; BLOCK * 2]);
        let mut b1 = packet(&a);
        assert!(!b.read(PART, &b1[1..40]));
        assert!(!b.read(CREDIT, &[1]));
        b1[25..29].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(!b.read(PART, &b1[1..]));
        assert!(!b.read(MODE, &1u64.to_be_bytes()));
    }
}
