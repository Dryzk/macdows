//! Reuse exact rows for a scrolled viewport or distant small edits. Each
//! row either stays put, copies from one common vertical offset, or carries
//! fresh lossless pixels. References are only valid against a lossless base.

use super::{Change, Frame, HEADER, ROWS};
use std::sync::Arc;

const KEEP: u8 = 0;
const COPY: u8 = 1;
const LITERAL: u8 = 2;
const MAX_SHIFT: usize = 384;
const MAX_LITERAL: usize = 512 * 1024;

fn row(frame: &Frame, r: Change, y: usize) -> &[u8] {
    let start = ((r.y + y) * frame.w + r.x) * 4;
    &frame.pixels[start..start + r.w * 4]
}

// Probe a few rows before scanning the whole viewport. Prefer the nearest
// exact shift, including on periodic UI patterns. A mistaken guess only
// reduces compression, because every reused row is independently checked.
fn predict(previous: &Frame, current: &Frame, r: Change) -> Option<isize> {
    let sample = |i: usize| r.h * (i * 2 + 1) / 16;
    let mut same = 0;
    let mut changed = 0;
    let mut probes = [0; 8];
    for i in 0..8 {
        let start = sample(i);
        if let Some(y) =
            (start..(start + 16).min(r.h)).find(|&n| row(previous, r, n) != row(current, r, n))
        {
            probes[changed] = y;
            changed += 1;
        } else {
            same += 1;
        }
    }
    if same >= 6 {
        return Some(0);
    }
    if changed < 2 {
        return None;
    }
    let probes = &probes[..changed];
    let mut best = 0;
    let mut score = 0;
    for shift in 1..=MAX_SHIFT.min(r.h / 2) {
        for d in [shift as isize, -(shift as isize)] {
            let mut hits = 0;
            for &y in probes {
                if let Some(prev) = y.checked_add_signed(d).filter(|&v| v < r.h)
                    && row(previous, r, prev) == row(current, r, y)
                    && (prev == 0 || y == 0 || row(previous, r, prev - 1) == row(current, r, y - 1))
                {
                    hits += 1;
                }
            }
            if hits > score {
                best = d;
                score = hits;
                if score + same == 8 {
                    return Some(best);
                }
            }
        }
    }
    (score >= 2 && score + same >= 5).then_some(best)
}

pub(super) fn encode(
    previous: &Frame,
    current: &Frame,
    r: Change,
    scratch: &mut Vec<u8>,
) -> Option<Vec<u8>> {
    if r.w * r.h < 64 * 1024 || r.h < 32 || (previous.w, previous.h) != (current.w, current.h) {
        return None;
    }
    let shift = predict(previous, current, r)?;
    scratch.clear();
    scratch.resize(r.h, KEEP);
    let limit = MAX_LITERAL.min(r.w * r.h * 2);
    for y in 0..r.h {
        let pixels = row(current, r, y);
        if shift != 0
            && let Some(from) = y.checked_add_signed(shift).filter(|&v| v < r.h)
            && pixels == row(previous, r, from)
        {
            scratch[y] = COPY;
        } else if pixels != row(previous, r, y) {
            if scratch.len() + pixels.len() > limit {
                return None;
            }
            scratch[y] = LITERAL;
            scratch.extend_from_slice(pixels);
        }
    }
    let mut packet = vec![ROWS];
    for value in [current.w, current.h, r.x, r.y, r.w, r.h] {
        packet.extend_from_slice(&(value as u16).to_le_bytes());
    }
    packet.extend_from_slice(&(shift as i16).to_le_bytes());
    packet.extend_from_slice(&lz4_flex::block::compress(scratch));
    Some(packet)
}

pub(super) fn apply(
    canvas: &mut Frame,
    r: Change,
    packet: &[u8],
    scratch: &mut Vec<u8>,
) -> Option<Frame> {
    let (offset, body) = packet.get(HEADER..)?.split_at_checked(2)?;
    let shift = i16::from_le_bytes(offset.try_into().ok()?) as isize;
    if shift.unsigned_abs() > MAX_SHIFT {
        return None;
    }
    scratch.resize(r.h + MAX_LITERAL.min(r.w * r.h * 4), 0);
    let size = lz4_flex::block::decompress_into(body, scratch).ok()?;
    let (kinds, data) = scratch[..size].split_at_checked(r.h)?;
    let mut fresh = 0;
    // Validate all references and lengths before mutating the shared canvas.
    for (y, &kind) in kinds.iter().enumerate() {
        match kind {
            KEEP => {}
            COPY if shift != 0 && y.checked_add_signed(shift)? < r.h => {}
            LITERAL => fresh += r.w * 4,
            _ => return None,
        }
    }
    if fresh != data.len() {
        return None;
    }
    let pixels = Arc::make_mut(&mut canvas.pixels);
    let stride = canvas.w * 4;
    let start = r.y * stride + r.x * 4;
    // A negative offset reads earlier rows, so copy bottom-up. Fresh
    // rows are applied last to avoid overwriting any source of a copy.
    for i in 0..r.h {
        let y = if shift < 0 { r.h - 1 - i } else { i };
        if kinds[y] == COPY {
            let from = start + y.checked_add_signed(shift)? * stride;
            pixels.copy_within(from..from + r.w * 4, start + y * stride);
        }
    }
    let mut literals = data.chunks_exact(r.w * 4);
    for (y, &kind) in kinds.iter().enumerate() {
        if kind == LITERAL {
            let off = start + y * stride;
            pixels[off..off + r.w * 4].copy_from_slice(literals.next()?);
        }
    }
    Some(canvas.clone())
}
