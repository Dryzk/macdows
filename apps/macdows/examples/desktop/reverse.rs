//! Real NSTextView → real Direct2D window. This fixture drives the shared
//! session engine, with the Mac app drawing and editing only its own view.
use super::*;

#[repr(C)]
#[derive(Default)]
pub(super) struct LabPixels {
    base: *const u8,
    w: i32,
    h: i32,
    stride: i32,
}
#[cfg(target_os = "macos")]
impl Isolated {
    pub(super) fn picture(&mut self) {
        let (id, video, encoder) = self.mac_stream.as_mut().unwrap();
        let mut p = LabPixels::default();
        assert_eq!(unsafe { md_lab_capture(&mut p) }, 1);
        assert!(
            !p.base.is_null()
                && p.stride == p.w * 4
                && p.h <= 4096
                && p.w <= 4096
                && p.w > 0
                && p.h > 0
        );
        let bytes = unsafe { std::slice::from_raw_parts(p.base, (p.h * p.stride) as usize) };
        let shot = native::Shot {
            bytes,
            w: p.w as usize,
            h: p.h as usize,
            stride: p.stride as usize,
        };
        let packet = encoder
            .encode(&shot)
            .unwrap()
            .expect("NSTextView did not repaint");
        assert!(video.push(*id, packet));
    }
}

#[cfg(target_os = "macos")]
pub(super) fn run(s: &mut Lab) {
    let src = s.d.ours();
    let rect = src.geometry().expect("editor");
    eprintln!("AppKit editor {rect:?}");
    let place = |x: i32| rect.at(x - 230, 378);
    let pos = |x: i32| Point::new(x, 394);
    assert!(s.d.place(src, place(470), Placement::Follow));
    s.d.sample = pos(470);
    s.d.buttons = 1;
    run_ms(s, 60);
    for i in 1..=13 {
        let x = 470 - i * 30;
        assert!(s.d.place(src, place(x), Placement::Follow));
        s.d.sample = pos(x);
        run_ms(s, 12);
    }
    run_until(s, 1500, |x| x.status().sending.is_some());
    run_ms(s, 250);
    assert!(s.d.place(src, place(0), Placement::Follow));
    s.d.sample = pos(0);
    run_until(s, 1500, |x| x.status().activity == Activity::Driving);
    for _ in 0..22 {
        s.d.delta = Point::new(-40, 0);
        run_ms(s, 9);
    }
    s.d.buttons = 0;
    run_ms(s, 220);
    let parked = src.geometry().unwrap();
    eprintln!("AppKit editor while on Windows {parked:?} {:?}", s.status());
    assert!(parked.x >= s.d.screen().w);
    s.d.delta = Point::new(0, 114);
    run_ms(s, 48);
    s.d.buttons = 1;
    run_ms(s, 48);
    s.d.buttons = 0;
    run_ms(s, 61);
    let now = Instant::now();
    s.event(NativeEvent {
        view: false,
        kind: native::TEXT,
        a: 0,
        b: 0,
        p: Point::default(),
        text: REVERSE_TEXT.into(),
        at: now,
    });
    run_until(s, 1000, |x| x.d.hits >= 3);
    eprintln!("Text reached own NSTextView in {:?}", now.elapsed());
    run_ms(s, 750);
    s.d.delta = Point::new(0, -114);
    run_ms(s, 50);
    s.d.buttons = 1;
    run_ms(s, 45);
    for _ in 0..21 {
        s.d.delta = Point::new(40, 0);
        run_ms(s, 9);
    }
    run_until(s, 1200, |x| {
        x.d.ours().geometry().is_some_and(|r| r.x < x.d.screen().w)
    });
    s.d.delta = Point::new(160, 0);
    run_ms(s, 80);
    s.d.sample = Point::new(612, 333);
    run_ms(s, 100);
    s.d.buttons = 0;
    run_until(s, 1500, |x| x.status().sending.is_none());
    let arrived = src.geometry().unwrap();
    assert!(arrived.contains(Point::new(612, 333)));
    eprintln!("AppKit editor returned {arrived:?}");
    let finishing = Instant::now();
    while s.step() {
        pump();
        assert!(finishing.elapsed() < Duration::from_secs(3));
    }
}

#[cfg(windows)]
pub(super) fn run(s: &mut Lab) {
    run_until(s, 3000, |x| {
        matches!(x.d.placed, Some((_, ViewState::Transit)))
    });
    eprintln!("native borderless split {:?}", s.d.placed);
    run_until(s, 2000, |x| {
        matches!(x.d.placed, Some((_, ViewState::Drop)))
    });
    let view = unsafe { md_lab_view() };
    assert_ne!(view.window, 0);
    assert_eq!(view.pid, std::process::id());
    let r = view.geometry().unwrap();
    eprintln!("Direct2D desktop surface {r:?}");
    assert!(r.origin().distance(s.d.placed.unwrap().0.origin()) < 4);
    let before = s.d.pixels.clone();
    run_until(s, 2000, |x| x.d.frames >= 2);
    let changed =
        s.d.pixels
            .iter()
            .zip(&before)
            .filter(|(a, b)| a != b)
            .count();
    eprintln!("visible changed bytes {changed}");
    assert!(changed > 500);
    run_ms(s, 65);
    // Address only our own borderless HWND, even if the window is occluded.
    let mut camera = native::Camera::new(view).unwrap();
    let img = camera.next_frame().unwrap().unwrap();
    let mut pixels = Vec::with_capacity(img.w * img.h * 4);
    for row in img.bytes.chunks(img.stride) {
        pixels.extend_from_slice(&row[..img.w * 4]);
    }
    for b in pixels.as_chunks_mut::<4>().0 {
        b.swap(0, 2);
        b[3] = 255;
    }
    let out = std::path::Path::new(&std::env::current_exe().unwrap())
        .parent()
        .unwrap()
        .join("appkit-editor.png");
    image::save_buffer(
        out,
        &pixels,
        img.w as u32,
        img.h as u32,
        image::ColorType::Rgba8,
    )
    .unwrap();
    assert!(pixels.iter().filter(|b| **b > 230).count() > pixels.len() / 2);
    drop(camera);
    run_until(s, 4000, |x| x.status().receiving.is_none());
    assert_eq!(unsafe { md_lab_view() }.window, 0);
}
