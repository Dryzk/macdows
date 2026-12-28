use super::*;
use crate::{media::Encoder, native::Shot};
const WAIT: Duration = Duration::from_secs(5);
pub fn pair() -> (Link, Link) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let peer =
        thread::spawn(move || Link::open(listener.accept().unwrap().0, Some(&listener)).unwrap());
    let a = Link::open(TcpStream::connect(addr).unwrap(), None).unwrap();
    let b = peer.join().unwrap();
    assert_eq!(a.code, b.code);
    (a, b)
}

pub fn paired() -> (Link, Link) {
    let (mut a, mut b) = pair();
    a.approve();
    b.approve();
    assert_eq!(a.rx.recv_timeout(WAIT).unwrap(), Msg::Approve);
    a.agreed = true;
    assert_eq!(b.rx.recv_timeout(WAIT).unwrap(), Msg::Approve);
    b.agreed = true;
    // Model the Ready announcements sent by Session::new on real clients.
    a.clipboard().ready();
    b.clipboard().ready();
    (a, b)
}

#[test]
fn requires_both_approvals() {
    let (mut a, mut b) = pair();
    a.send(Msg::Leave(5));
    a.approve();
    assert_eq!(b.rx.recv_timeout(WAIT).unwrap(), Msg::Approve);
    b.agreed = true;
    b.send(Msg::Leave(6));
    b.approve();
    assert_eq!(a.rx.recv_timeout(WAIT).unwrap(), Msg::Approve);
    a.agreed = true;
    b.send(Msg::Leave(7));
    assert_eq!(a.rx.recv_timeout(WAIT).unwrap(), Msg::Leave(7));
    drop(a);
    assert!(matches!(
        b.rx.recv_timeout(WAIT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
}

#[test]
fn blocks_untrusted_data_before_approval() {
    let (a, b) = pair();
    a.dispatch(Msg::Action(5, Input::Text("not approved".into())));
    assert!(matches!(
        b.rx.recv_timeout(WAIT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
}

fn image(w: usize, h: usize, seed: usize) -> Vec<u8> {
    let mut v = vec![0; w * h * 4];
    for (i, p) in v.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = i % w;
        let y = (i / w) + seed;
        let color = if y % 50 < 3 {
            [72, 88, 183, 255]
        } else if x < 90 {
            [13, 26, 48, 255]
        } else if y % 35 < 16 && x % 13 < 9 {
            [52, 46, 28, 255]
        } else {
            [255, 255, 255, 255]
        };
        p.copy_from_slice(&color);
    }
    v
}

#[test]
fn interleaved_deltas_never_reuse_a_sibling_frame() {
    let pool = frames::Incoming::default();
    let mut encoders = [Encoder::default(), Encoder::default()];
    let (w, h) = (200, 100);
    for step in 0..4 {
        for (i, enc) in encoders.iter_mut().enumerate() {
            let id = 1 + 2 * i as u64;
            let base = if i == 0 { 36 } else { 208 };
            let mut bytes = vec![base; w * h * 4];
            for pixel in bytes.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
            bytes[1000..1200].fill(45 + step);
            let packet = enc
                .encode(&Shot {
                    bytes: &bytes,
                    w,
                    h,
                    stride: w * 4,
                })
                .unwrap()
                .unwrap();
            assert!(pool.decode(id, &packet));
        }
        if step == 2 {
            continue;
        }
        for id in [3, 1] {
            let f = pool.take(id).unwrap();
            assert_eq!(f.pixels[0], if id == 1 { 36 } else { 208 });
            assert_eq!(f.pixels[1000], 45 + step);
        }
    }
    pool.retire(1);
    assert!(pool.decode(1, &[]));
    assert!(pool.take(1).is_none());
}

#[test]
fn interleaves_small_commands_and_full_images() {
    let (a, b) = paired();
    // Keep the synthetic keyframe larger than a full media fragment.
    let (w, h) = (2560, 1440);
    let source = image(w, h, 2);
    let mut enc = Encoder::default();
    let frame = enc
        .encode(&Shot {
            bytes: &source,
            w,
            h,
            stride: w * 4,
        })
        .unwrap()
        .unwrap();
    assert!(frame.len() > FRAGMENT);
    assert!(a.video.push(1, frame));
    for i in 0..140 {
        a.send(Msg::Move(3, Point::new(i, i * 2)));
    }
    for i in 0..140 {
        assert_eq!(
            b.rx.recv_timeout(WAIT).unwrap(),
            Msg::Move(3, Point::new(i, i * 2))
        );
    }
    let start = Instant::now();
    loop {
        if let Some((id, f)) = b.take_frame() {
            assert_eq!(id, 1);
            assert_eq!((f.w, f.h), (w, h));
            break;
        }
        assert!(start.elapsed() < WAIT);
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
#[ignore = "opt-in two-machine synthetic test; no user input or real windows"]
fn lan_roundtrip() {
    let discovery = discover(|| {});
    eprintln!("local {}", local_ip());
    let timeout = Duration::from_secs(22);
    let mut link = if cfg!(target_os = "macos") {
        listen(|| {})
            .unwrap()
            .recv_timeout(timeout)
            .unwrap()
            .unwrap()
    } else {
        let ip: Ipv4Addr = std::env::var("MACDOWS_TEST_IP").unwrap().parse().unwrap();
        assert!(lan(ip));
        let until = Instant::now() + WAIT;
        while let Ok(change) =
            discovery.recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            if let NetworkChange::Peer(addr) = change {
                eprintln!("discovery {addr}");
                break;
            }
        }
        dial(ip).recv_timeout(timeout).unwrap().unwrap()
    };
    link.approve();
    assert_eq!(link.rx.recv_timeout(WAIT).unwrap(), Msg::Approve);
    link.agreed = true;
    let complex = std::env::var_os("MACDOWS_TEST_COMPLEX").is_some();
    let (w, h) = if std::env::var_os("MACDOWS_TEST_RETINA").is_some() {
        (2940, 1912)
    } else if complex {
        (1920, 1080)
    } else {
        (1440, 900)
    };
    let frames: Vec<_> = (0..6)
        .map(|n| {
            let mut bgra = image(w, h, n * 4);
            if complex {
                // Moving full-screen detail, without capturing a user's display.
                let mut noise = 19_u32;
                for (at, p) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
                    let x = at % w + n * 8;
                    let y = at / w + n * 6;
                    let grain = (noise >> 28) as usize;
                    p[0] = (x / 3 + y / 12 + grain) as u8;
                    p[1] = (y / 4 + grain + (x / 151) * 47) as u8;
                    p[2] = (x / 8 + grain + ((x + y) / 147) * 89) as u8;
                }
            }
            bgra
        })
        .collect();
    link.send(Msg::Granted(89));
    assert_eq!(link.rx.recv_timeout(WAIT).unwrap(), Msg::Granted(89));
    // Exchange an in-memory fixture alongside the video and input probes.
    // No OS clipboard adapter runs in this test.
    let channel = link.clipboard();
    channel.ready();
    channel.enable(true);
    let clipboard = thread::spawn(move || {
        let start = Instant::now();
        while channel.epoch().is_none() {
            assert!(start.elapsed() < WAIT);
            thread::sleep(Duration::from_millis(1));
        }
        let epoch = channel.epoch().unwrap();
        let fixture = vec![0x31; 1024 * 1024];
        let publish = || {
            let id = channel.change(epoch, crate::MAC).unwrap();
            channel.publish(epoch, id, fixture.clone());
        };
        if !crate::MAC {
            publish();
        }
        loop {
            if let Some((_, packet)) = channel.take(epoch) {
                assert!(packet == fixture);
                if crate::MAC {
                    publish();
                }
                eprintln!(
                    "Synthetic clipboard received 1 MiB at {:?}",
                    start.elapsed()
                );
                return;
            }
            assert!(start.elapsed() < WAIT);
            thread::sleep(Duration::from_millis(1));
        }
    });
    let send = link.video.clone();
    let encoder = thread::spawn(move || {
        let mut enc = Encoder::default();
        let mut n = 0;
        let mut total = 0;
        let mut work = Duration::ZERO;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(4) {
            if !send.ready() {
                thread::sleep(Duration::from_millis(1));
                continue;
            }
            let t = Instant::now();
            enc.set_pressure(send.pressure());
            let v = enc
                .encode(&Shot {
                    bytes: &frames[n % 6],
                    w,
                    h,
                    stride: w * 4,
                })
                .unwrap()
                .unwrap();
            work += t.elapsed();
            total += v.len();
            assert!(send.push(9, v));
            n += 1;
            if let Some(delay) = Duration::from_micros(16667).checked_sub(t.elapsed()) {
                thread::sleep(delay);
            }
        }
        eprintln!(
            "{} frames in {:?}, {} bytes avg, {:?} encode",
            n,
            start.elapsed(),
            total / n,
            work / n as u32
        );
    });
    let start = Instant::now();
    let mut processed = 0;
    let mut delay = Vec::new();
    let mut seq = 0;
    let mut received = 0;
    // Exercise the exact three message shapes used during a swipe over
    // a remote desktop and an imported window. Nothing reaches an OS.
    let probe = |id, n: usize| match n % 3 {
        0 => Msg::Move(id, Point::new(n as i32, 42)),
        1 => Msg::Action(
            id,
            Input::Scroll(if n.is_multiple_of(2) { 120 } else { -120 }, n as i32),
        ),
        _ => Msg::Point(id, n as u16, 30000, Some(Input::Scroll(12, -3))),
    };
    let mut ping = Instant::now();
    let mut got = false;
    let mut acknowledged = false;
    let mut sent = false;
    loop {
        if delay.len() == seq
            && ping.elapsed() > Duration::from_millis(8)
            && start.elapsed() < Duration::from_millis(3900)
        {
            ping = Instant::now();
            link.send(probe(7, seq));
            seq += 1;
        }
        if let Some((_, f)) = link.take_frame() {
            assert!(
                (f.w, f.h) == (w, h)
                    || (complex && w * h > 3_000_000 && (f.w, f.h) == (w / 2, h / 2))
            );
            processed += 1;
        }
        match link.rx.recv_timeout(Duration::from_millis(1)) {
            Ok(msg @ (Msg::Move(7, _) | Msg::Action(7, _) | Msg::Point(7, ..))) => {
                assert_eq!(msg, probe(7, received));
                link.send(probe(8, received));
                received += 1;
            }
            Ok(msg @ (Msg::Move(8, _) | Msg::Action(8, _) | Msg::Point(8, ..))) => {
                assert_eq!(msg, probe(8, delay.len()));
                delay.push(ping.elapsed());
            }
            Ok(Msg::End(7)) => {
                got = true;
                link.send(Msg::End(8));
            }
            Ok(Msg::End(8)) => acknowledged = true,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) if got && sent => break,
            other => panic!("{other:?}"),
        }
        if !sent && encoder.is_finished() && clipboard.is_finished() && delay.len() == seq {
            link.send(Msg::End(7));
            sent = true;
        }
        if sent && got && acknowledged {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
    }
    encoder.join().unwrap();
    clipboard.join().unwrap();
    assert_eq!(delay.len(), seq);
    for (i, path) in ["move", "scroll-desktop", "scroll-window"]
        .iter()
        .enumerate()
    {
        let mut rtt: Vec<_> = delay.iter().skip(i).step_by(3).collect();
        assert!(!rtt.is_empty());
        rtt.sort();
        eprintln!(
            "{path} {} verified, median {:?}, p95 {:?}",
            rtt.len(),
            rtt[rtt.len() / 2],
            rtt[rtt.len() * 95 / 100]
        );
    }
    delay.sort();
    assert!(processed > 10 && delay.len() > 20);
    eprintln!(
        "{processed} frames received; {} control round trips median {:?}, p95 {:?}, max {:?}",
        delay.len(),
        delay[delay.len() / 2],
        delay[delay.len() * 95 / 100],
        delay.last().unwrap()
    );
}
