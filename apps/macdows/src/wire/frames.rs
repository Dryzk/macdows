//! One delta history and latest frame per transfer. The media socket can
//! precede Offer or trail End, so retirement also rejects late packets.
use super::{Arc, Decoder, Frame, MAX_WINDOWS, Mutex};
use std::collections::{HashMap, VecDeque};

#[derive(Default)]
struct Stream {
    decoder: Option<Decoder>,
    frame: Option<Frame>,
}

#[derive(Default)]
struct Pool {
    streams: HashMap<u64, Stream>,
    retired: VecDeque<u64>,
}

#[derive(Clone, Default)]
pub(super) struct Incoming(Arc<Mutex<Pool>>);

impl Incoming {
    pub fn decode(&self, id: u64, packet: &[u8]) -> bool {
        let mut decoder = {
            let mut pool = self.0.lock().unwrap();
            if pool.retired.contains(&id) {
                return true;
            }
            if pool.streams.len() >= MAX_WINDOWS + 2 && !pool.streams.contains_key(&id) {
                return false;
            }
            pool.streams
                .entry(id)
                .or_default()
                .decoder
                .take()
                .unwrap_or_default()
        };
        // A large frame must not delay presenting another window or a click.
        let Some(mut frame) = decoder.decode(packet) else {
            return false;
        };
        let mut pool = self.0.lock().unwrap();
        if let Some(stream) = pool.streams.get_mut(&id) {
            if stream.frame.is_some() {
                frame.dirty = None;
            }
            stream.frame = Some(frame);
            stream.decoder = Some(decoder);
        }
        true
    }

    pub fn take(&self, id: u64) -> Option<Frame> {
        self.0.lock().unwrap().streams.get_mut(&id)?.frame.take()
    }

    pub fn retire(&self, id: u64) {
        let mut pool = self.0.lock().unwrap();
        pool.streams.remove(&id);
        if pool.retired.len() >= 64 {
            pool.retired.pop_front();
        }
        pool.retired.push_back(id);
    }

    #[cfg(test)]
    pub fn take_any(&self) -> Option<(u64, Frame)> {
        self.0
            .lock()
            .unwrap()
            .streams
            .iter_mut()
            .find_map(|(&id, s)| s.frame.take().map(|f| (id, f)))
    }
}
