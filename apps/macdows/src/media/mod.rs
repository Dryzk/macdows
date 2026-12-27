//! Bounded screen codec. Keep text and small updates lossless. For high-entropy
//! regions send independent JPEG rectangles. The transport delivers all deltas
//! in order, applying backpressure *before* sampling a new frame.
use crate::native::Shot;
use jpeg_encoder::{ColorType, Encoder as JpegEncoder};
use std::sync::Arc;
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

const MAX_WIDTH: usize = 4096;
const MAX_HEIGHT: usize = 4096;
const MAX_AREA: usize = 4096 * 2160;
const LZ: u8 = 1;
const JPEG: u8 = 2;
const ROWS: u8 = 3;
mod rows;
const HEADER: usize = 13;
pub const MAX_BODY: usize = 4_500_000;

#[derive(Default, Debug, Clone)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    /// Valid only when the renderer also received the preceding frame.
    pub dirty: Option<macdows_core::Rect>,
    pub pixels: Arc<Vec<u8>>,
}
impl Frame {
    pub fn prepare(&mut self, src: &Shot<'_>) {
        let factor = (MAX_WIDTH as f64 / src.w as f64)
            .min(MAX_HEIGHT as f64 / src.h as f64)
            .min((MAX_AREA as f64 / (src.w * src.h) as f64).sqrt())
            .min(1.);
        let (w, h) = (
            ((src.w as f64 * factor) as usize).max(1),
            ((src.h as f64 * factor) as usize).max(1),
        );
        self.w = w;
        self.h = h;
        let dst = Arc::make_mut(&mut self.pixels);
        dst.resize(w * h * 4, 0);
        if w == src.w && h == src.h {
            for (out, input) in dst
                .chunks_exact_mut(w * 4)
                .zip(src.bytes.chunks(src.stride))
            {
                out.copy_from_slice(&input[..w * 4]);
            }
            return;
        }
        // A two-tap box filter is sufficient for our usual 1.25–2x shrink.
        let lut: Vec<(usize, usize)> = (0..w)
            .map(|i| {
                (
                    (i * 4 + 1) * src.w / (4 * w) * 4,
                    (i * 4 + 3) * src.w / (4 * w) * 4,
                )
            })
            .collect();
        for (y, row) in dst.chunks_exact_mut(w * 4).enumerate() {
            let top = &src.bytes[(4 * y + 1) * src.h / (4 * h) * src.stride..];
            let bottom = &src.bytes[(4 * y + 3) * src.h / (4 * h) * src.stride..];
            for (&(a, b), p) in lut.iter().zip(row.as_chunks_mut::<4>().0) {
                for k in 0..3 {
                    p[k] = ((top[a + k] as u16
                        + top[b + k] as u16
                        + bottom[a + k] as u16
                        + bottom[b + k] as u16
                        + 2)
                        >> 2) as u8;
                }
                p[3] = 255;
            }
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
struct Change {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}
impl Change {
    fn whole(f: &Frame) -> Self {
        Self {
            x: 0,
            y: 0,
            w: f.w,
            h: f.h,
        }
    }
    fn between(old: &Frame, new: &Frame) -> Option<Self> {
        if old.w != new.w || old.h != new.h {
            return Some(Self::whole(new));
        }
        let (w, h) = (new.w, new.h);
        let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
        for (y, (row, prev)) in new
            .pixels
            .chunks_exact(w * 4)
            .zip(old.pixels.chunks_exact(w * 4))
            .enumerate()
        {
            if row == prev {
                continue;
            }
            t = t.min(y);
            b = y + 1;
            if l > 0 && row[..l * 4] != prev[..l * 4] {
                let mut x = 0;
                while x + 16 < l && row[x * 4..x * 4 + 64] == prev[x * 4..x * 4 + 64] {
                    x += 16;
                }
                l = x;
            }
            if r < w && row[r * 4..] != prev[r * 4..] {
                let mut x = w;
                while x > r + 16 && row[x * 4 - 64..x * 4] == prev[x * 4 - 64..x * 4] {
                    x -= 16;
                }
                r = x;
            }
        }
        if b == 0 {
            None
        } else {
            Some(Self {
                x: l,
                y: t,
                w: r - l,
                h: b - t,
            })
        }
    }
}

fn detailed(frame: &Frame) -> bool {
    let mut flat = 0;
    let mut n = 0;
    for p in frame.pixels.as_chunks::<12>().0.iter().step_by(347) {
        flat += usize::from(p[..3] == p[4..7] && p[..3] == p[8..11]);
        n += 1;
    }
    n > 0 && flat * 100 < n * 48
}
fn preview(frame: &Frame, buf: &mut Vec<u8>, pressure: usize) -> Result<Vec<u8>, &'static str> {
    // A 2x2 box filter retains the four contributing pixels and has a fixed
    // CPU budget. Only large, rapidly changing photograph-like frames use it.
    let w = frame.w / 2;
    let h = frame.h / 2;
    buf.resize(w * h * 4, 0);
    for (src, dst) in frame
        .pixels
        .chunks_exact(frame.w * 8)
        .zip(buf.chunks_exact_mut(w * 4))
    {
        let (upper, lower) = src.split_at(frame.w * 4);
        for ((a, b), p) in upper
            .as_chunks::<8>()
            .0
            .iter()
            .zip(lower.as_chunks::<8>().0)
            .zip(dst.as_chunks_mut::<4>().0)
        {
            for c in 0..4 {
                p[c] = ((a[c] as u16 + a[c + 4] as u16 + b[c] as u16 + b[c + 4] as u16 + 2) >> 2)
                    as u8;
            }
        }
    }
    let mut packet = vec![JPEG];
    for n in [w, h, 0, 0, w, h] {
        packet.extend_from_slice(&(n as u16).to_le_bytes());
    }
    JpegEncoder::new(&mut packet, [82, 75, 65, 55][pressure])
        .encode(buf, w as u16, h as u16, ColorType::Bgra)
        .map_err(|_| "动态图编码失败")?;
    if packet.len() > MAX_BODY {
        return Err("预览帧过大");
    }
    Ok(packet)
}

#[derive(Default)]
pub struct Encoder {
    last: Frame,
    next: Frame,
    crop: Vec<u8>,
    // Full-width bands still containing JPEG pixels. A quiet screen becomes
    // bit-exact again without ever queuing a single giant lossless frame.
    pending: Option<(usize, usize)>,
    previewing: bool,
    pressure: usize,
    updated: Option<std::time::Instant>,
}
impl Encoder {
    pub fn set_pressure(&mut self, level: usize) {
        self.pressure = level.min(3);
    }
    /// Called only with a transport credit in hand so the encoded base frame
    /// is always delivered before any update that depends on it.
    pub fn encode(&mut self, shot: &Shot<'_>) -> Result<Option<Vec<u8>>, &'static str> {
        self.next.prepare(shot);
        let Some(rect) = Change::between(&self.last, &self.next) else {
            return Ok(None);
        };
        let recent = self
            .updated
            .replace(std::time::Instant::now())
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(160));
        if self.pending.is_none()
            && !self.previewing
            && let Some(bytes) = rows::encode(&self.last, &self.next, rect, &mut self.crop)
        {
            std::mem::swap(&mut self.last, &mut self.next);
            return Ok(Some(bytes));
        }
        // A rolling resize of a photographic window is also motion. Keep
        // the first image and all text frames at the native pixel size.
        // refine() intentionally clears last before rebuilding a full base.
        if recent
            && self.last.w != 0
            && rect.w * rect.h > 3_000_000
            && rect.w * rect.h * 2 >= self.next.w * self.next.h
            && detailed(&self.next)
        {
            let bytes = preview(&self.next, &mut self.crop, self.pressure)?;
            std::mem::swap(&mut self.last, &mut self.next);
            self.pending = None;
            self.previewing = true;
            return Ok(Some(bytes));
        }
        // A smaller moving frame is never the base for a full-size delta.
        let rect = if std::mem::take(&mut self.previewing) {
            Change::whole(&self.next)
        } else {
            rect
        };
        let mut bytes = Vec::with_capacity(HEADER + 16384);
        bytes.push(LZ);
        for value in [self.next.w, self.next.h, rect.x, rect.y, rect.w, rect.h] {
            bytes.extend_from_slice(&(value as u16).to_le_bytes());
        }
        let raw = if rect.w == self.next.w {
            &self.next.pixels[rect.y * rect.w * 4..(rect.y + rect.h) * rect.w * 4]
        } else {
            self.crop.clear();
            for row in rect.y..rect.y + rect.h {
                let off = (row * self.next.w + rect.x) * 4;
                self.crop
                    .extend_from_slice(&self.next.pixels[off..off + rect.w * 4]);
            }
            &self.crop
        };
        let small = raw.len() <= 160 * 1024;
        // Sample every ~4 KiB to distinguish large flat UI regions from photos.
        let mut samples = 0;
        let mut uniform = 0;
        if !small {
            for group in raw.as_chunks::<12>().0.iter().step_by(347) {
                uniform += usize::from(group[0..3] == group[4..7] && group[0..3] == group[8..11]);
                samples += 1;
            }
        }
        if small || uniform * 10 >= samples * 7 {
            let data = lz4_flex::block::compress(raw);
            if small || data.len() < raw.len() / 4 && data.len() < 980_000 {
                bytes.extend_from_slice(&data);
            }
        }
        if bytes.len() == HEADER {
            bytes[0] = JPEG;
            let quality = if uniform * 2 >= samples {
                92
            } else if recent && rect.w * rect.h > 480_000 {
                // Only moving photographic content adapts to transport
                // pressure. Text, stills and lossless refinement keep
                // their original size and quality.
                let base = if rect.w * rect.h > 1_650_000 { 74 } else { 84 };
                base - [0, 8, 16, 23][self.pressure]
            } else {
                84
            };
            for q in [quality, quality.min(64), 44, 25] {
                bytes.truncate(HEADER);
                JpegEncoder::new(&mut bytes, q)
                    .encode(raw, rect.w as u16, rect.h as u16, ColorType::Bgra)
                    .map_err(|_| "图像编码失败")?;
                if bytes.len() <= MAX_BODY {
                    break;
                }
            }
        }
        if bytes.len() > MAX_BODY {
            return Err("画面过大");
        }
        if rect == Change::whole(&self.next) {
            self.pending = None;
        }
        if bytes[0] == JPEG {
            let (start, end) = self.pending.unwrap_or((rect.y, rect.y + rect.h));
            self.pending = Some((start.min(rect.y), end.max(rect.y + rect.h)));
        }
        std::mem::swap(&mut self.last, &mut self.next);
        Ok(Some(bytes))
    }
    /// Send only when the latest capture is idle and transport credit exists.
    /// Always read the newest pixels so an old refinement can never undo a
    /// later edit, mouse selection, or change of window size.
    pub fn refine(&mut self) -> Option<Vec<u8>> {
        if self.previewing {
            // ScreenCaptureKit can stop producing buffers when the scene is
            // still. Rebuild from the retained native image without waiting.
            let f = std::mem::take(&mut self.last);
            return self
                .encode(&Shot {
                    w: f.w,
                    h: f.h,
                    stride: f.w * 4,
                    bytes: f.pixels.as_slice(),
                })
                .ok()
                .flatten();
        }
        let (y, end) = self.pending?;
        let (w, h) = (self.last.w, self.last.h);
        let budget = [384, 256, 160, 96][self.pressure] * 1024;
        let lines = (budget / (w * 4)).max(1).min(end - y);
        let data = &self.last.pixels[y * w * 4..(y + lines) * w * 4];
        let mut packet = Vec::with_capacity(HEADER + data.len());
        packet.push(LZ);
        for value in [w, h, 0, y, w, lines] {
            packet.extend_from_slice(&(value as u16).to_le_bytes());
        }
        packet.extend_from_slice(&lz4_flex::block::compress(data));
        self.pending = (y + lines < end).then_some((y + lines, end));
        Some(packet)
    }
}

#[derive(Default)]
pub struct Decoder {
    canvas: Frame,
    patch: Vec<u8>,
}
impl Decoder {
    pub fn decode(&mut self, packet: &[u8]) -> Option<Frame> {
        if packet.len() <= HEADER || packet.len() > MAX_BODY {
            return None;
        }
        let n = |i: usize| u16::from_le_bytes([packet[2 * i + 1], packet[2 * i + 2]]) as usize;
        let (w, h, x, y, dw, dh) = (n(0), n(1), n(2), n(3), n(4), n(5));
        if w > MAX_WIDTH
            || h > MAX_HEIGHT
            || w * h > MAX_AREA
            || dw == 0
            || dh == 0
            || x + dw > w
            || y + dh > h
        {
            return None;
        }
        let full = w == dw && h == dh;
        if (!full || packet[0] == ROWS) && (self.canvas.w != w || self.canvas.h != h) {
            return None;
        }
        self.canvas.dirty = (!full).then_some(macdows_core::Rect::new(
            x as i32, y as i32, dw as i32, dh as i32,
        ));
        if packet[0] == ROWS {
            return rows::apply(
                &mut self.canvas,
                Change { x, y, w: dw, h: dh },
                packet,
                &mut self.patch,
            );
        }
        let compressed = &packet[HEADER..];
        let dst = if full {
            // A full replacement never reads old pixels. Avoid copying
            // the previous Retina frame while the renderer still owns it.
            if Arc::get_mut(&mut self.canvas.pixels).is_none() {
                self.canvas.pixels = Arc::default();
            }
            Arc::make_mut(&mut self.canvas.pixels)
        } else {
            &mut self.patch
        };
        dst.resize(dw * dh * 4, 0);
        match packet[0] {
            LZ => {
                if lz4_flex::block::decompress_into(compressed, dst).ok()? != dst.len() {
                    return None;
                }
            }
            JPEG => {
                let options = DecoderOptions::default()
                    .set_max_width(MAX_WIDTH)
                    .set_max_height(MAX_HEIGHT)
                    .jpeg_set_out_colorspace(ColorSpace::BGRA);
                let mut decoder = JpegDecoder::new_with_options(ZCursor::new(compressed), options);
                decoder.decode_headers().ok()?;
                let info = decoder.info()?;
                if info.width as usize != dw || info.height as usize != dh {
                    return None;
                }
                decoder.decode_into(dst).ok()?;
            }
            _ => return None,
        }
        if !full {
            let pixels = Arc::make_mut(&mut self.canvas.pixels);
            for (row, src) in self.patch.chunks_exact(dw * 4).enumerate() {
                let offset = ((row + y) * w + x) * 4;
                pixels[offset..offset + src.len()].copy_from_slice(src);
            }
        }
        self.canvas.w = w;
        self.canvas.h = h;
        Some(self.canvas.clone())
    }
}
#[cfg(test)]
mod tests {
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
    fn incomplete_rows_cannot_modify_the_existing_canvas() {
        let mut decoder = Decoder {
            canvas: Frame {
                dirty: None,
                w: 2,
                h: 2,
                pixels: Arc::new(vec![8; 16]),
            },
            ..Decoder::default()
        };
        for kinds in [vec![0, 1], vec![1, 2], vec![0, 3], vec![0, 0, 0]] {
            let mut pkt = vec![ROWS, 2, 0, 2, 0, 0, 0, 0, 0, 2, 0, 2, 0, 1, 0];
            pkt.extend_from_slice(&lz4_flex::block::compress(&kinds));
            assert!(decoder.decode(&pkt).is_none());
            assert_eq!(*decoder.canvas.pixels, vec![8; 16]);
        }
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
        enc.updated = Some(std::time::Instant::now());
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
            e.updated = Some(std::time::Instant::now());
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
}
