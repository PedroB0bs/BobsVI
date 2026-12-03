//! The PNG pictures of tools/pc_prompt_glyphs.py: 8-bit, non-interlaced, grey or RGB, with or without alpha, read;
//! RGBA written.

use crate::error::{self, Error, Result, value};
use crate::zlib;

/// A picture: (width, height, RGBA bytes).
pub type Picture = (usize, usize, Vec<u8>);

fn be32(data: &[u8], at: usize) -> Result<u32> {
    match data.get(at..at + 4) {
        Some(b) => Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]])),
        None => Err(Error::Other("unpack_from requires a buffer of at least 4 bytes".into())),
    }
}

/// (width, height, RGBA bytes) of an 8-bit, non-interlaced PNG: grey or RGB, with or without alpha.
pub fn read_png(data: &[u8]) -> Result<Picture> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(value("not a PNG"));
    }
    let (mut o, mut idat, mut head) = (8usize, Vec::new(), None);
    while o + 8 <= data.len() {
        let n = be32(data, o)? as usize;
        let kind = &data[o + 4..o + 8];
        let body = error::slice(data, o + 8, o + 8 + n);
        o += 12 + n;
        match kind {
            b"IHDR" => {
                if body.len() != 13 {
                    return Err(Error::Other("unpack requires a buffer of 13 bytes".into()));
                }
                head = Some((be32(body, 0)?, be32(body, 4)?, body[8], body[9], body[12]));
            }
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
    }
    let Some((w, h, depth, colour, interlace)) = head else {
        return Err(value("a PNG without a header"));
    };
    let (w, h) = (w as usize, h as usize);
    let channels = match colour {
        0 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => 0,
    };
    if depth != 8 || channels == 0 || interlace != 0 {
        return Err(value("only 8-bit, non-interlaced grey or RGB PNGs (with or without alpha) are read"));
    }
    let raw = zlib::inflate_all(&idat)?;
    let stride = w * channels;
    let mut flat = Vec::with_capacity(stride * h);
    let mut prev = vec![0u8; stride];
    let mut o = 0;
    for _ in 0..h {
        let kind = error::byte_at(&raw, o)?;
        let mut line = error::slice(&raw, o + 1, o + 1 + stride).to_vec();
        o += 1 + stride;
        if line.len() < stride && kind != 0 {
            return Err(error::short());
        }
        match kind {
            0 => {}
            1 => {
                for i in channels..stride {
                    line[i] = line[i].wrapping_add(line[i - channels]);
                }
            }
            2 => {
                for (a, b) in line.iter_mut().zip(&prev) {
                    *a = a.wrapping_add(*b);
                }
            }
            3 => {
                for i in 0..stride {
                    let left = if i >= channels { u16::from(line[i - channels]) } else { 0 };
                    line[i] = line[i].wrapping_add(((left + u16::from(prev[i])) >> 1) as u8);
                }
            }
            4 => {
                for i in 0..stride {
                    let a = if i >= channels { i32::from(line[i - channels]) } else { 0 };
                    let b = i32::from(prev[i]);
                    let c = if i >= channels { i32::from(prev[i - channels]) } else { 0 };
                    let p = a + b - c;
                    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                    let pick = if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c };
                    line[i] = line[i].wrapping_add(pick as u8);
                }
            }
            _ => return Err(value(format!("PNG filter {kind}"))),
        }
        flat.extend_from_slice(&line);
        prev = line;
    }
    if channels == 4 {
        return Ok((w, h, flat));
    }
    if flat.len() < w * h * channels {
        return Err(Error::Other("attempt to assign bytes of size to extended slice".into()));
    }
    let mut out = vec![0u8; w * h * 4];
    for (i, px) in out.chunks_exact_mut(4).enumerate() {
        match channels {
            3 => {
                px[..3].copy_from_slice(&flat[i * 3..i * 3 + 3]);
                px[3] = 255;
            }
            2 => {
                px[..3].fill(flat[i * 2]);
                px[3] = flat[i * 2 + 1];
            }
            _ => {
                px[..3].fill(flat[i]);
                px[3] = 255;
            }
        }
    }
    Ok((w, h, out))
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    let mut both = kind.to_vec();
    both.extend_from_slice(body);
    out.extend_from_slice(&both);
    out.extend_from_slice(&zlib::crc32(&both).to_be_bytes());
}

/// The bytes of an 8-bit RGBA PNG (the image data deflated at level 9).
pub fn write_png(w: usize, h: usize, rgba: &[u8]) -> Result<Vec<u8>> {
    let mut raw = Vec::with_capacity(h * (w * 4 + 1));
    for y in 0..h {
        raw.push(0);
        raw.extend_from_slice(error::slice(rgba, y * w * 4, (y + 1) * w * 4));
    }
    let mut head = Vec::with_capacity(13);
    head.extend_from_slice(&(w as u32).to_be_bytes());
    head.extend_from_slice(&(h as u32).to_be_bytes());
    head.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &head);
    chunk(&mut out, b"IDAT", &zlib::compress(&raw, 9)?);
    chunk(&mut out, b"IEND", b"");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let rgba: Vec<u8> = (0..3 * 2 * 4).map(|i| (i * 37 % 256) as u8).collect();
        let png = write_png(3, 2, &rgba).unwrap();
        assert_eq!(read_png(&png).unwrap(), (3, 2, rgba));
        // The end chunk: no body, its CRC.
        assert_eq!(&png[png.len() - 12..], &[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]);
    }

    /// A grey-and-alpha picture of two rows, the second filtered by Paeth, the first by "up" (on zeros).
    #[test]
    fn filters_and_grey() {
        let rows = [2u8, 10, 200, 20, 100, 4, 5, 1, 6, 2];
        let packed = zlib::compress(&rows, 6).unwrap();
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        chunk(&mut png, b"IHDR", &[0, 0, 0, 2, 0, 0, 0, 2, 8, 4, 0, 0, 0]);
        chunk(&mut png, b"IDAT", &packed);
        chunk(&mut png, b"IEND", b"");
        let (w, h, rgba) = read_png(&png).unwrap();
        assert_eq!((w, h), (2, 2));
        // Row 0: (10, 200), (20, 100). Row 1 Paeth: 5 + 10 = 15, 1 + 200 = 201, then a = 15, b = 20, c = 10 ->
        // p = 25, nearest b: 6 + 20 = 26; a = 201, b = 100, c = 200 -> p = 101, nearest b: 2 + 100 = 102.
        assert_eq!(rgba, vec![10, 10, 10, 200, 20, 20, 20, 100, 15, 15, 15, 201, 26, 26, 26, 102]);
    }
}
