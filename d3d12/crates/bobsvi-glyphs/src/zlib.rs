//! zlib streams through `zlib-rs`, in the forms the Python tools use from their `zlib` module.

use crate::error::{Error, Result};
use zlib_rs::{Inflate, InflateFlush, Status};

fn inflate_error(inflate: &Inflate, error: zlib_rs::InflateError) -> Error {
    let code = match error {
        zlib_rs::InflateError::NeedDict { .. } => 2,
        zlib_rs::InflateError::StreamError => -2,
        zlib_rs::InflateError::DataError => -3,
        zlib_rs::InflateError::MemError => -4,
    };
    let why = inflate.error_message().unwrap_or(error.as_str());
    Error::Other(format!("Error {code} while decompressing data: {why}"))
}

/// What a zlib stream inflates to, at most `max_out` bytes (`zlib.decompressobj().decompress(raw, max_out)`): a
/// stream cut short gives what it has, a damaged one fails.
pub fn inflate_some(raw: &[u8], max_out: usize) -> Result<Vec<u8>> {
    let mut inflate = Inflate::new(true, 15);
    let mut out = vec![0u8; max_out];
    loop {
        let (in_pos, out_pos) = (inflate.total_in() as usize, inflate.total_out() as usize);
        if out_pos == out.len() {
            break;
        }
        let status = inflate
            .decompress(&raw[in_pos..], &mut out[out_pos..], InflateFlush::NoFlush)
            .map_err(|e| inflate_error(&inflate, e))?;
        let progress = inflate.total_in() as usize != in_pos || inflate.total_out() as usize != out_pos;
        if status == Status::StreamEnd || !progress {
            break;
        }
    }
    out.truncate(inflate.total_out() as usize);
    Ok(out)
}

/// The whole of a zlib stream (`zlib.decompress`): it must end.
pub fn inflate_all(raw: &[u8]) -> Result<Vec<u8>> {
    let mut inflate = Inflate::new(true, 15);
    let mut out = vec![0u8; (raw.len() * 4).max(1 << 12)];
    loop {
        let (in_pos, out_pos) = (inflate.total_in() as usize, inflate.total_out() as usize);
        if out_pos == out.len() {
            out.resize(out.len() * 2, 0);
        }
        let status = inflate
            .decompress(&raw[in_pos..], &mut out[out_pos..], InflateFlush::NoFlush)
            .map_err(|e| inflate_error(&inflate, e))?;
        if status == Status::StreamEnd {
            break;
        }
        let progress = inflate.total_in() as usize != in_pos || inflate.total_out() as usize != out_pos;
        if !progress && inflate.total_out() as usize != out.len() {
            return Err(Error::Other("Error -5 while decompressing data: incomplete or truncated stream".into()));
        }
    }
    out.truncate(inflate.total_out() as usize);
    Ok(out)
}

/// `zlib.compress(data, level)`: a zlib stream (window 15, memory level 8, the default strategy). zlib-rs is a
/// port of zlib-ng, not of the zlib 1.3.1 Python links: the stream inflates to the same bytes, but its own bytes
/// can differ from Python's.
pub fn compress(data: &[u8], level: i32) -> Result<Vec<u8>> {
    let mut out = vec![0u8; zlib_rs::compress_bound(data.len())];
    let (packed, rc) = zlib_rs::compress_slice(&mut out, data, zlib_rs::DeflateConfig::new(level));
    if rc != zlib_rs::ReturnCode::Ok {
        return Err(Error::Other(format!("Error {} while compressing data", rc as i32)));
    }
    let n = packed.len();
    out.truncate(n);
    Ok(out)
}

/// `zlib.crc32(data)`.
pub fn crc32(data: &[u8]) -> u32 {
    zlib_rs::crc32::crc32(0, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_limits() {
        let data: Vec<u8> = (0..20000u32).map(|i| (i * 7 % 251) as u8).collect();
        let packed = compress(&data, 9).unwrap();
        assert_eq!(inflate_all(&packed).unwrap(), data);
        assert_eq!(inflate_some(&packed, 100).unwrap(), &data[..100]);
        let mut with_tail = packed.clone();
        with_tail.extend_from_slice(b"anything after the stream");
        assert_eq!(inflate_some(&with_tail, data.len() + 1).unwrap(), data);
        assert!(inflate_some(&packed[..packed.len() / 2], data.len()).unwrap().len() < data.len());
        assert!(inflate_all(&packed[..packed.len() / 2]).is_err());
        assert!(inflate_some(b"not a zlib stream", 10).is_err());
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
    }
}
