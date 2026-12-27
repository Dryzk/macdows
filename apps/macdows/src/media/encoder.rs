//! Motion previews and idle lossless refinement.

use super::{Change, Frame, HEADER, JPEG, LZ, MAX_BODY, rows};
use crate::native::Shot;
use jpeg_encoder::{ColorType, Encoder as JpegEncoder};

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
    #[cfg(test)]
    pub(super) fn mark_recent(&mut self) {
        self.updated = Some(std::time::Instant::now());
    }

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
