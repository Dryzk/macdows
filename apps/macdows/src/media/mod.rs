//! Bounded screen codec. Keep text and small updates lossless. For high-entropy
//! regions send independent JPEG rectangles. The transport delivers all deltas
//! in order, applying backpressure *before* sampling a new frame.

mod decoder;
mod encoder;
mod rows;
#[cfg(test)]
mod tests;

pub use decoder::Decoder;
pub use encoder::Encoder;

use crate::native::Shot;
use std::sync::Arc;

const MAX_WIDTH: usize = 4096;
const MAX_HEIGHT: usize = 4096;
const MAX_AREA: usize = 4096 * 2160;
const LZ: u8 = 1;
const JPEG: u8 = 2;
const ROWS: u8 = 3;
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
