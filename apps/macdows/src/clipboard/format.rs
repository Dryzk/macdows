//! The network payload is one UTF-8 string (LF) or one PNG. Never pass a
//! peer-supplied image container straight to another application.
use crate::wire::MAX_ITEM;
use image::{
    ImageEncoder,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};

pub(super) const TEXT: u8 = 1;
pub(super) const PNG: u8 = 2;
pub(super) const DIB: u8 = 3;
pub(super) const MAX_TEXT: usize = 1024 * 1024;
const MAX_PIXELS: usize = 16 * 1024 * 1024;
pub(super) const MAX_DIB: usize = MAX_PIXELS * 4 + 4096;

fn pixels(w: u32, h: u32) -> Option<usize> {
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) {
        return None;
    }
    let count = w as usize * h as usize;
    (count <= MAX_PIXELS).then_some(count)
}

fn png_size(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 33 || data.len() >= MAX_ITEM || &data[..16] != b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"
    {
        return None;
    }
    let w = u32::from_be_bytes(data[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(data[20..24].try_into().ok()?);
    pixels(w, h)?;
    Some((w, h))
}

fn png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut encoded = vec![PNG];
    PngEncoder::new_with_quality(&mut encoded, CompressionType::Fast, FilterType::Adaptive)
        .write_image(rgba, w, h, image::ExtendedColorType::Rgba8)
        .ok()?;
    (encoded.len() <= MAX_ITEM).then_some(encoded)
}

fn text(bytes: &[u8]) -> Option<&str> {
    if bytes.is_empty() || bytes.len() > MAX_TEXT || bytes.contains(&0) {
        return None;
    }
    std::str::from_utf8(bytes).ok()
}

pub(super) fn outgoing(kind: u8, mut data: Vec<u8>) -> Option<Vec<u8>> {
    match kind {
        TEXT => {
            let value = text(&data)?;
            if value.contains("\r\n") {
                data = value.replace("\r\n", "\n").into_bytes();
            }
        }
        PNG => {
            png_size(&data)?;
        }
        DIB => {
            let (w, h, rgba) = unpack_bitmap(&data)?;
            return png(w, h, &rgba);
        }
        _ => return None,
    }
    data.insert(0, kind);
    Some(data)
}

pub(super) struct Paste {
    pub kind: u8,
    pub data: Vec<u8>,
    pub bitmap: Vec<u8>,
}

pub(super) fn incoming(packet: &[u8], mac: bool) -> Option<Paste> {
    let (&kind, data) = packet.split_first()?;
    if kind == TEXT {
        let value = text(data)?;
        let bytes = if mac {
            data.to_vec()
        } else {
            value
                .replace("\r\n", "\n")
                .replace('\n', "\r\n")
                .into_bytes()
        };
        return Some(Paste {
            kind,
            data: bytes,
            bitmap: vec![],
        });
    }
    if kind != PNG {
        return None;
    }
    let (w, h) = png_size(data)?;
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(data), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(w);
    limits.max_image_height = Some(h);
    limits.max_alloc = Some(160 * 1024 * 1024);
    reader.limits(limits);
    let rgba = reader.decode().ok()?.into_rgba8();
    if rgba.dimensions() != (w, h) {
        return None;
    }
    let mut data = png(w, h, &rgba)?;
    data.remove(0);
    let bitmap = if mac {
        vec![]
    } else {
        pack_bitmap(w, h, &rgba)
    };
    Some(Paste { kind, data, bitmap })
}

// CF_DIB(V5) rows are DWORD-aligned, BGR(A), and normally bottom-up.
// Accept only known layouts. Never use offsets or dimensions unchecked.
fn unpack_bitmap(dib: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if !(40..=MAX_DIB).contains(&dib.len()) {
        return None;
    }
    let u32_at = |at| u32::from_le_bytes(dib[at..at + 4].try_into().unwrap());
    let header = u32_at(0) as usize;
    let width = u32_at(4);
    let height = u32_at(8) as i32;
    let rows = height.unsigned_abs();
    let len = pixels(width, rows)?;
    let depth = u16::from_le_bytes([dib[14], dib[15]]);
    let compression = u32_at(16);
    if !matches!(header, 40 | 52 | 56 | 108 | 124)
        || header > dib.len()
        || dib[12..14] != [1, 0]
        || !matches!(depth, 24 | 32)
        || !matches!(compression, 0 | 3)
        || u32_at(32) != 0
    {
        return None;
    }
    let masks = if compression == 3 && header == 40 {
        12
    } else {
        0
    };
    if compression == 3
        && (dib.len() < 52 || u32_at(40) != 0xff0000 || u32_at(44) != 0xff00 || u32_at(48) != 0xff)
    {
        return None;
    }
    let alpha = depth == 32 && header >= 56 && u32_at(52) == 0xff000000;
    let bpp = usize::from(depth / 8);
    let stride = (width as usize * bpp + 3) & !3;
    let start = header + masks;
    let body = dib.get(start..start + stride * rows as usize)?;
    let mut out = Vec::with_capacity(len * 4);
    for y in 0..rows as usize {
        let row = if height > 0 { rows as usize - 1 - y } else { y };
        let line = &body[row * stride..row * stride + width as usize * bpp];
        for pixel in line.chunks_exact(bpp) {
            out.extend_from_slice(&[
                pixel[2],
                pixel[1],
                pixel[0],
                if alpha { pixel[3] } else { 255 },
            ]);
        }
    }
    Some((width, rows, out))
}

fn pack_bitmap(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut data = Vec::with_capacity(124 + rgba.len());
    data.resize(124, 0);
    for (at, value) in [
        (0, 124),
        (4, w),
        (8, h),
        (12, 0x0020_0001),
        (16, 3),
        (20, rgba.len() as u32),
        (40, 0xff0000),
        (44, 0xff00),
        (48, 0xff),
        (52, 0xff000000),
        (56, 0x73524742),
        (108, 4),
    ] {
        data[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    for row in rgba.chunks_exact(w as usize * 4).rev() {
        for p in row.as_chunks::<4>().0 {
            data.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    data
}
