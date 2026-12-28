//! Two real encrypted links, but no system clipboard, keyboard, or user data.
use super::format::{DIB, PNG, TEXT, incoming, outgoing};
use super::*;
use crate::wire::{Msg, tests::paired};
use image::ImageEncoder;

#[derive(Default)]
struct Scratch {
    rev: u64,
    kind: u8,
    bytes: Vec<u8>,
    writes: usize,
    reads: usize,
    busy: bool,
}
impl Scratch {
    fn copy(&mut self, kind: u8, data: &[u8]) {
        self.rev += 1;
        self.kind = kind;
        self.bytes = data.to_vec();
    }
}
impl Board for Scratch {
    fn revision(&self) -> Option<u64> {
        Some(self.rev)
    }
    fn read(&mut self, rev: u64) -> Read {
        self.reads += 1;
        assert_eq!(rev, self.rev);
        if self.busy {
            Read::Busy
        } else if self.kind == 0 {
            Read::Skip
        } else {
            Read::Data(self.kind, self.bytes.clone())
        }
    }
    fn write(&mut self, rev: u64, item: &Paste) -> Option<u64> {
        if self.busy || rev != self.rev {
            return None;
        }
        self.writes += 1;
        self.copy(item.kind, &item.data);
        Some(self.rev)
    }
}

fn until(mut predicate: impl FnMut() -> bool) {
    let start = Instant::now();
    while !predicate() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "clipboard timed out"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

fn worker(port: &Clipboard, mac: bool) -> Worker<Scratch> {
    let mut worker = Worker::new(Scratch::default(), mac, mpsc::sync_channel(1).0);
    worker.board.copy(TEXT, b"pre-existing");
    worker.poll(port, port.epoch());
    worker
}

#[test]
fn two_way_multiline_no_history_echo_or_disabled_copies() {
    let (a, b) = paired();
    let (win, mac) = (a.clipboard(), b.clipboard());
    win.enable(true);
    let mut left = worker(&win, false);
    left.board.copy(TEXT, b"off");
    left.poll(&win, win.epoch());
    assert_eq!(left.board.reads, 0);
    mac.enable(true);
    until(|| win.epoch().is_some() && mac.epoch().is_some());
    let mut right = worker(&mac, true);
    left.poll(&win, win.epoch());
    assert_eq!((left.board.reads, right.board.reads), (0, 0));
    left.board.copy(TEXT, "你好\r\n🦀".as_bytes());
    left.poll(&win, win.epoch());
    until(|| {
        right.poll(&mac, mac.epoch());
        right.board.writes == 1
    });
    assert_eq!(right.board.bytes, "你好\n🦀".as_bytes());
    right.poll(&mac, mac.epoch());
    assert_eq!(right.board.reads, 0);
    right.board.copy(TEXT, b"B\nC");
    right.poll(&mac, mac.epoch());
    until(|| {
        left.poll(&win, win.epoch());
        left.board.writes == 1
    });
    assert_eq!(left.board.bytes, b"B\r\nC");
    let old = mac.epoch();
    win.enable(false);
    until(|| mac.epoch().is_none());
    right.board.copy(TEXT, b"private");
    right.poll(&mac, None);
    win.enable(true);
    until(|| mac.epoch().is_some());
    assert!(mac.epoch() != old);
    right.poll(&mac, mac.epoch());
    left.poll(&win, win.epoch());
    assert_eq!((left.board.reads, right.board.reads), (1, 1));
    drop(a);
    until(|| mac.closed());
    assert!(win.closed() && mac.epoch().is_none());
}

#[test]
fn stale_image_does_not_replace_a_fresh_copy_during_busy_retry() {
    let (a, b) = paired();
    let (win, mac) = (a.clipboard(), b.clipboard());
    win.enable(true);
    mac.enable(true);
    until(|| win.epoch().is_some() && mac.epoch().is_some());
    let mut left = worker(&win, false);
    let mut right = worker(&mac, true);
    left.board.copy(TEXT, b"old");
    left.poll(&win, win.epoch());
    right.board.busy = true;
    until(|| {
        right.poll(&mac, mac.epoch());
        right.pending.is_some()
    });
    right.board.copy(TEXT, b"new");
    right.poll(&mac, mac.epoch());
    right.board.busy = false;
    right.poll(&mac, mac.epoch());
    until(|| {
        left.poll(&win, win.epoch());
        left.board.writes == 1
    });
    assert_eq!(left.board.bytes, b"new");
    assert_eq!(right.board.writes, 0);
}

#[test]
fn full_duplex_bulk_images_keep_control_and_window_credits_independent() {
    let (a, b) = paired();
    let (win, mac) = (a.clipboard(), b.clipboard());
    win.enable(true);
    mac.enable(true);
    until(|| win.epoch().is_some() && mac.epoch().is_some());
    let mut left = worker(&win, false);
    let mut right = worker(&mac, true);
    let mut seed = 97u32;
    let pixels: Vec<u8> = (0..1024 * 768 * 4)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        })
        .collect();
    let mut data = vec![];
    image::codecs::png::PngEncoder::new(&mut data)
        .write_image(&pixels, 1024, 768, image::ExtendedColorType::Rgba8)
        .unwrap();
    left.board.copy(PNG, &data);
    left.poll(&win, win.epoch());
    a.send(Msg::Leave(37));
    assert_eq!(
        b.rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        Msg::Leave(37)
    );
    until(|| {
        right.poll(&mac, mac.epoch());
        right.board.writes == 1
    });
    assert_eq!(
        image::load_from_memory(&right.board.bytes)
            .unwrap()
            .into_rgba8()
            .as_raw(),
        &pixels
    );
    right.board.copy(PNG, &data);
    right.poll(&mac, mac.epoch());
    until(|| {
        left.poll(&win, win.epoch());
        left.board.writes == 1
    });
    assert!(a.video.idle() && b.video.idle());
    let win_paste = incoming(&outgoing(PNG, left.board.bytes).unwrap(), false).unwrap();
    let mac_paste = incoming(&outgoing(DIB, win_paste.bitmap).unwrap(), true).unwrap();
    assert_eq!(
        image::load_from_memory(&mac_paste.data)
            .unwrap()
            .into_rgba8()
            .as_raw(),
        &pixels
    );
}

#[test]
fn reject_invalid_text_dimensions_and_truncated_images() {
    for item in [
        vec![TEXT],
        vec![TEXT, 0],
        vec![TEXT, 0xff],
        vec![PNG, 0],
        vec![DIB, 1],
        vec![0, 2],
        vec![TEXT; format::MAX_TEXT + 2],
    ] {
        assert!(incoming(&item, true).is_none());
    }
    let mut data = vec![0; 40];
    data[0] = 40;
    data[12] = 1;
    data[14] = 24;
    data[4] = 1;
    data[8] = 1;
    assert!(outgoing(DIB, data.clone()).is_none());
    data.extend_from_slice(&[20, 12, 90, 0]);
    let item = outgoing(DIB, data).unwrap();
    let pixel = image::load_from_memory(&item[1..]).unwrap().into_rgba8();
    assert_eq!(pixel.as_raw(), &[90, 12, 20, 255]);
    let mut bomb = item.clone();
    bomb[17..21].copy_from_slice(&8193u32.to_be_bytes());
    assert!(incoming(&bomb, true).is_none());
    assert!(incoming(&item[..34], true).is_none());
}
