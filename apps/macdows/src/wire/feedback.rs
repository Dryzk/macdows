//! Two ordered credits bound the video pipeline. Timing them includes queueing,
//! transmission and decoding. No clocks have to be synchronized across hosts.

use super::Out;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, mpsc::SyncSender},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Window {
    sent: VecDeque<Instant>,
    average_us: u64,
    last_ack: Option<Instant>,
}

impl Window {
    fn level(&self, now: Instant) -> usize {
        if self
            .last_ack
            .is_none_or(|t| now.duration_since(t) > Duration::from_secs(1))
        {
            return 0;
        }
        match self.average_us {
            0..=12000 => 0,
            12001..=20000 => 1,
            20001..=32000 => 2,
            _ => 3,
        }
    }

    fn acknowledge(&mut self, now: Instant) -> bool {
        let Some(sent) = self.sent.pop_front() else {
            return false;
        };
        let elapsed = now.duration_since(sent).as_micros().min(160_000) as u64;
        self.average_us = if self
            .last_ack
            .is_none_or(|t| now.duration_since(t) > Duration::from_secs(1))
        {
            elapsed
        } else {
            (3 * self.average_us + elapsed) / 4
        };
        self.last_ack = Some(now);
        true
    }
}

#[derive(Clone, Default)]
pub(super) struct Feedback(Arc<Mutex<Window>>, Arc<Mutex<()>>);
impl Feedback {
    pub fn acknowledge(&self) -> bool {
        self.0.lock().unwrap().acknowledge(Instant::now())
    }

    pub fn level(&self) -> usize {
        self.0.lock().unwrap().level(Instant::now())
    }

    pub fn ready(&self) -> bool {
        self.0.lock().unwrap().sent.len() < 2
    }

    pub fn idle(&self) -> bool {
        self.0.lock().unwrap().sent.is_empty()
    }

    // Encoders share two credits. A competing encoder can finish while
    // another is still encoding. Dropping a delta would desync that stream.
    // Wait only on the media workers, never on the input or decoder thread.
    pub fn send_frame(&self, queue: &SyncSender<Out>, message: Out) -> bool {
        let _turn = self.1.lock().unwrap();
        let start = Instant::now();
        while !self.ready() {
            if start.elapsed() >= Duration::from_secs(2) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.enqueue(queue, message)
    }

    pub fn enqueue(&self, queue: &SyncSender<Out>, message: Out) -> bool {
        let mut window = self.0.lock().unwrap();
        if window.sent.len() >= 2 || queue.try_send(message).is_err() {
            return false;
        }
        window.sent.push_back(Instant::now());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordered_credits_recover_after_congestion_or_idle() {
        let mut window = Window::default();
        let now = Instant::now();
        assert!(!window.acknowledge(now));
        for i in 0..20 {
            let sent = now + Duration::from_millis(i * 100);
            window.sent.push_back(sent);
            let ack = sent + Duration::from_millis(if i < 5 { 55 } else { 4 });
            assert!(window.acknowledge(ack));
            if i == 4 {
                assert_eq!(window.level(ack), 3);
            }
            if i == 19 {
                assert_eq!(window.level(ack), 0);
            }
        }
        window.sent.push_back(now + Duration::from_secs(4));
        let ack = now + Duration::from_millis(4100);
        assert!(window.acknowledge(ack));
        assert_eq!(window.level(ack), 3);
        assert_eq!(window.level(ack + Duration::from_secs(2)), 0);
    }
}
