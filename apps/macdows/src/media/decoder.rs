//! Checked frame reconstruction on an ordered stream.

use super::{
    Change, Frame, HEADER, JPEG, LZ, MAX_AREA, MAX_BODY, MAX_HEIGHT, MAX_WIDTH, ROWS, rows,
};
use std::sync::Arc;
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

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
