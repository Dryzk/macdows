use super::*;

#[test]
fn bidirectional_scroll_and_distant_edits_reuse_only_verified_rows() {
    let (w, h) = (640, 420);
    let mut source = vec![245; w * h * 4];
    for (y, row) in source.chunks_exact_mut(w * 4).enumerate() {
        for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            p.copy_from_slice(&[(x / 64) as u8, (y / 2) as u8, y as u8, 255]);
        }
    }
    let mut enc = Encoder::default();
    let mut dec = Decoder::default();
    let update = |e: &mut Encoder, pixels: &[u8]| {
        e.encode(&Shot {
            w,
            h,
            stride: w * 4,
            bytes: pixels,
        })
        .unwrap()
        .unwrap()
    };
    let first = update(&mut enc, &source);
    assert_eq!(first[0], LZ);
    let original = dec.decode(&first).unwrap();
    let original_pixels = original.pixels.as_ref().clone();
    let stride = w * 4;
    for motion in [20, -33, 0, 1, -1] {
        if motion > 0 {
            let n = motion as usize * stride;
            source.copy_within(n.., 0);
            source[stride * h - n..].fill(170);
        } else if motion < 0 {
            let n = (-motion) as usize * stride;
            source.copy_within(..stride * h - n, n);
            source[..n].fill(211);
        }
        source[stride + 16] ^= 4;
        source[stride * (h - 2) + stride - 17] ^= 1;
        let packet = update(&mut enc, &source);
        assert_eq!(packet[0], ROWS);
        assert!(Decoder::default().decode(&packet).is_none());
        let mut bad = packet.clone();
        bad[HEADER..HEADER + 2].copy_from_slice(&i16::MAX.to_le_bytes());
        assert!(dec.decode(&bad).is_none());
        assert!(dec.decode(&packet[..HEADER + 3]).is_none());
        let pixels = dec.decode(&packet).unwrap();
        assert_eq!(*pixels.pixels, source);
    }
    assert_eq!(*original.pixels, original_pixels);
}

#[test]
fn cropped_delta_changes_only_the_dirty_pixels() {
    let mut e = Encoder::default();
    let mut d = Decoder::default();
    let (w, h) = (487, 313);
    let mut pixels = vec![250; w * h * 4];
    let encode = |e: &mut Encoder, v: &[u8]| {
        e.encode(&Shot {
            bytes: v,
            w,
            h,
            stride: w * 4,
        })
        .unwrap()
    };
    let first = encode(&mut e, &pixels).unwrap();
    let canvas = d.decode(&first).unwrap();
    assert!(encode(&mut e, &pixels).is_none());
    for (x, y) in [(0, 0), (w - 1, h - 1), (167, 209), (12, 8)] {
        pixels[(y * w + x) * 4] = 7;
        let delta = encode(&mut e, &pixels).unwrap();
        assert!(delta.len() < 140);
        assert!(Decoder::default().decode(&delta).is_none());
        let updated = d.decode(&delta).unwrap();
        assert!(
            updated
                .dirty
                .unwrap()
                .contains(macdows_core::Point::new(x as i32, y as i32))
        );
        assert_eq!(&*updated.pixels, &pixels);
    }
    assert_eq!(canvas.pixels[0], 250);
}

#[test]
fn quiet_text_stays_exact_while_a_caret_and_a_menu_toggle() {
    let (w, h) = (1250, 750);
    let mut pixels = vec![255; w * h * 4];
    for y in 0..h {
        for x in (0..100).step_by(7) {
            let pos = (y * w + x) * 4;
            pixels[pos..pos + 3].fill(31);
        }
    }
    let mut enc = Encoder::default();
    let mut dec = Decoder::default();
    let send = |enc: &mut Encoder, buf: &[u8]| {
        enc.encode(&Shot {
            w,
            h,
            bytes: buf,
            stride: w * 4,
        })
        .unwrap()
    };
    let initial = send(&mut enc, &pixels).unwrap();
    let base = dec.decode(&initial).unwrap();
    assert_eq!(*base.pixels, pixels);
    let mut largest_caret = 0;
    for pressure in 0..=3 {
        enc.set_pressure(pressure);
        for (width, height) in [(2, 24), (336, 230)] {
            for tone in [38, 255] {
                for y in 320..320 + height {
                    let start = (y * w + 720) * 4;
                    for pixel in pixels[start..start + width * 4].as_chunks_mut::<4>().0 {
                        pixel[..3].fill(tone);
                    }
                }
                enc.mark_recent();
                let packet = send(&mut enc, &pixels).unwrap();
                assert_eq!(packet[0], LZ);
                if width == 2 {
                    largest_caret = largest_caret.max(packet.len());
                }
                let decoded = dec.decode(&packet).unwrap();
                assert_eq!((decoded.w, decoded.h), (w, h));
                assert!(decoded.dirty.unwrap().x > 100);
                assert_eq!(*decoded.pixels, pixels);
                assert!(send(&mut enc, &pixels).is_none());
                assert!(enc.refine().is_none());
            }
        }
    }
    assert_eq!(*base.pixels, pixels);
    assert!(largest_caret < 256);
}

#[test]
fn text_survives_full_retina_at_native_resolution() {
    let (w, h) = (2940, 1912);
    let mut v = vec![255u8; w * h * 4];
    for n in (4..h).step_by(33) {
        for x in (0..w).step_by(2) {
            v[(n * w + x) * 4..(n * w + x) * 4 + 3].copy_from_slice(&[3, 14, 127]);
        }
    }
    let mut enc = Encoder::default();
    let packet = enc
        .encode(&Shot {
            w,
            h,
            stride: w * 4,
            bytes: &v,
        })
        .unwrap()
        .unwrap();
    assert_eq!(packet[0], LZ);
    let received = Decoder::default().decode(&packet).unwrap();
    assert_eq!((received.w, received.h), (w, h));
    assert_eq!(received.pixels.as_slice(), &v);
}

#[test]
fn quiet_picture_becomes_lossless_and_never_rolls_back_newer_patches() {
    let (w, h) = (1281, 720);
    let mut v: Vec<u8> = (0..(w * h * 4))
        .map(|i| ((i * 13 + i / 53) % 249) as u8)
        .collect();
    let mut e = Encoder::default();
    let mut d = Decoder::default();
    let send = |e: &mut Encoder, b: &[u8]| {
        e.encode(&Shot {
            w,
            h,
            bytes: b,
            stride: w * 4,
        })
        .unwrap()
        .unwrap()
    };
    let packet = send(&mut e, &v);
    assert_eq!(packet[0], JPEG);
    d.decode(&packet).unwrap();
    let first = e.refine().unwrap();
    d.decode(&first).unwrap();
    v[w * (h - 2) * 4] = 216;
    let edited = send(&mut e, &v);
    d.decode(&edited).unwrap();
    let mut result = None;
    while let Some(p) = e.refine() {
        assert!(p.len() < 410_000);
        result = d.decode(&p);
    }
    assert_eq!(&**result.unwrap().pixels, &v);
    let _ = send(&mut e, &v.iter().map(|p| !p).collect::<Vec<_>>());
    let flat = vec![82; 450 * 130 * 4];
    e.encode(&Shot {
        w: 450,
        h: 130,
        bytes: &flat,
        stride: 450 * 4,
    })
    .unwrap();
    assert!(e.refine().is_none());
}

#[test]
fn high_detail_motion_recovers_native_resolution_without_another_capture() {
    let (w, h) = (2120, 1440);
    let mut v: Vec<u8> = (0..(w * h * 4))
        .map(|i| ((i * 13 + i / 53) % 249) as u8)
        .collect();
    let mut enc = Encoder::default();
    let mut dec = Decoder::default();
    let first = enc
        .encode(&Shot {
            w,
            h,
            stride: w * 4,
            bytes: &v,
        })
        .unwrap()
        .unwrap();
    assert_eq!(dec.decode(&first).unwrap().w, w);
    for p in v.iter_mut().step_by(13) {
        *p = !*p;
    }
    enc.mark_recent();
    let motion = enc
        .encode(&Shot {
            w,
            h,
            stride: w * 4,
            bytes: &v,
        })
        .unwrap()
        .unwrap();
    assert_eq!(dec.decode(&motion).unwrap().w, w / 2);
    let full = enc.refine().unwrap();
    let mut final_frame = dec.decode(&full).unwrap();
    assert_eq!((final_frame.w, final_frame.h), (w, h));
    while let Some(p) = enc.refine() {
        final_frame = dec.decode(&p).unwrap();
    }
    assert_eq!(&**final_frame.pixels, &v);
}

#[test]
fn a_resizing_photo_recovers_the_final_dimensions_even_on_an_idle_stream() {
    let (w, h) = (2149, 1411);
    let pixels: Vec<u8> = (0..w * h * 4)
        .map(|n| ((n * 17 + n / 235) % 251) as u8)
        .collect();
    let mut e = Encoder::default();
    let mut d = Decoder::default();
    let seed = [120; 32 * 32 * 4];
    let b = e
        .encode(&Shot {
            bytes: &seed,
            w: 32,
            h: 32,
            stride: 32 * 4,
        })
        .unwrap()
        .unwrap();
    d.decode(&b).unwrap();
    for height in [h - 2, h] {
        e.mark_recent();
        let p = e
            .encode(&Shot {
                bytes: &pixels,
                w,
                h: height,
                stride: w * 4,
            })
            .unwrap()
            .unwrap();
        let f = d.decode(&p).unwrap();
        assert_eq!((f.w, f.h), (w / 2, height / 2));
    }
    let mut f = d.decode(&e.refine().unwrap()).unwrap();
    assert_eq!((f.w, f.h), (w, h));
    while let Some(b) = e.refine() {
        f = d.decode(&b).unwrap();
    }
    assert_eq!(&**f.pixels, &pixels);
}

#[test]
fn accepts_stride_resize_and_jpeg_rejects_damaged_layouts() {
    let w = 2407;
    let h = 295;
    let v: Vec<u8> = (0..((w + 4) * 4 * h)).map(|i| (i % 241) as u8).collect();
    let mut e = Encoder::default();
    let mut d = Decoder::default();
    let mut bytes = e
        .encode(&Shot {
            bytes: &v,
            w,
            h,
            stride: (w + 4) * 4,
        })
        .unwrap()
        .unwrap();
    assert_eq!(bytes[0], JPEG);
    assert_eq!(d.decode(&bytes).unwrap().w, w);
    assert!(d.decode(&bytes[..13]).is_none());
    bytes[2] = 255;
    assert!(d.decode(&bytes).is_none());
}
