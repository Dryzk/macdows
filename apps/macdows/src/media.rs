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

const MAX_WIDTH: usize = 2048;
const MAX_HEIGHT: usize = 1600;
const MAX_AREA: usize = 2_400_000;
const LZ: u8 = 1;
const JPEG: u8 = 2;
const HEADER: usize = 13;
pub const MAX_BODY: usize = 2_500_000;

#[derive(Default, Debug, Clone)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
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

#[derive(Default)]
pub struct Encoder {
    last: Frame,
    next: Frame,
    crop: Vec<u8>,
}
impl Encoder {
    /// Called only with a transport credit in hand so the encoded base frame
    /// is always delivered before any update that depends on it.
    pub fn encode(&mut self, shot: &Shot<'_>) -> Result<Option<Vec<u8>>, &'static str> {
        self.next.prepare(shot);
        let Some(rect) = Change::between(&self.last, &self.next) else {
            return Ok(None);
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
        let small = raw.len() <= 96 * 1024;
        // Sample every ~4 KiB to distinguish large flat UI regions from photos.
        let mut samples = 0;
        let mut uniform = 0;
        if !small {
            for group in raw.as_chunks::<12>().0.iter().step_by(347) {
                uniform += usize::from(group[0..3] == group[4..7] && group[0..3] == group[8..11]);
                samples += 1;
            }
        }
        if small || uniform * 4 >= samples * 3 {
            let data = lz4_flex::block::compress(raw);
            if small || data.len() < raw.len() / 6 && data.len() < 480_000 {
                bytes.extend_from_slice(&data);
            }
        }
        if bytes.len() == HEADER {
            bytes[0] = JPEG;
            for q in [85, 65, 47] {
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
        std::mem::swap(&mut self.last, &mut self.next);
        Ok(Some(bytes))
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
        if !full && (self.canvas.w != w || self.canvas.h != h) {
            return None;
        }
        let compressed = &packet[HEADER..];
        let dst = if full {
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
            assert_eq!(&*updated.pixels, &pixels);
        }
        assert_eq!(canvas.pixels[0], 250);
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
        assert_eq!(d.decode(&bytes).unwrap().w, MAX_WIDTH);
        assert!(d.decode(&bytes[..13]).is_none());
        bytes[2] = 255;
        assert!(d.decode(&bytes).is_none());
    }
}
