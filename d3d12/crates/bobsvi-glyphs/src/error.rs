//! The failures of the tools, by the Python exception each one stands for: the builders fall back to a standalone
//! movie on an `OSError`, `ValueError` or `TypeError` (`Error::is_caught`), and report anything else.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Python's `ValueError`: something that is not what the tool expects.
    Value(String),
    /// Python's `OSError`: a file that cannot be read or written.
    Os(String),
    /// Python's `TypeError`: here, a movie asked of no archive.
    Type(String),
    /// Anything else (a damaged zlib stream, a record cut short).
    Other(String),
}

impl Error {
    /// Whether a builder's `except (OSError, ValueError, TypeError)` catches it.
    pub fn is_caught(&self) -> bool {
        !matches!(self, Error::Other(_))
    }

    /// The message alone.
    pub fn message(&self) -> &str {
        match self {
            Error::Value(m) | Error::Os(m) | Error::Type(m) | Error::Other(m) => m,
        }
    }

    /// An `OSError` of `open` and the reads and writes on what it opened, worded as Python words it on Windows
    /// (the C library's `errno`): `[Errno 2] No such file or directory: 'C:\\x'`.
    pub fn os(path: &std::path::Path, error: &std::io::Error) -> Error {
        let errno = match error.raw_os_error() {
            Some(2 | 3 | 15 | 53 | 67 | 161) => Some((2, "No such file or directory")),
            Some(5 | 19 | 32 | 33 | 65 | 82 | 86) => Some((13, "Permission denied")),
            Some(80 | 183) => Some((17, "File exists")),
            Some(112) => Some((28, "No space left on device")),
            Some(4) => Some((24, "Too many open files")),
            Some(123 | 87) => Some((22, "Invalid argument")),
            _ => None,
        };
        match errno {
            Some((n, text)) => Error::Os(format!("[Errno {n}] {text}: {}", repr(path))),
            None => Error::win(path, error),
        }
    }

    /// An `OSError` of one of the `os` functions (`listdir`, `makedirs`, `stat`...), as Python words it on Windows:
    /// `[WinError 3] The system cannot find the path specified: 'C:\\x'`.
    pub fn win(path: &std::path::Path, error: &std::io::Error) -> Error {
        Error::Os(format!("{}: {}", win_text(error), repr(path)))
    }

    /// `os.replace`'s `OSError`, which names both paths.
    pub fn win2(from: &std::path::Path, to: &std::path::Path, error: &std::io::Error) -> Error {
        Error::Os(format!("{}: {} -> {}", win_text(error), repr(from), repr(to)))
    }
}

/// `[WinError N] text` of a system error (the message without its trailing dot, as Python trims it).
fn win_text(error: &std::io::Error) -> String {
    let text = error.to_string();
    match error.raw_os_error() {
        Some(code) => {
            let text = text.strip_suffix(&format!(" (os error {code})")).unwrap_or(&text);
            format!("[WinError {code}] {}", text.trim_end_matches(|c: char| c <= ' ' || c == '.'))
        }
        None => text,
    }
}

/// Python's `repr` of a path's text: quoted, its backslashes doubled.
pub fn repr(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7F => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// A `ValueError`.
pub fn value(message: impl Into<String>) -> Error {
    Error::Value(message.into())
}

/// A record cut short (Python's `IndexError` or `struct.error`).
pub fn short() -> Error {
    Error::Other("index out of range".into())
}

/// `struct.unpack_from("<H", data, at)`.
pub fn u16_at(data: &[u8], at: usize) -> Result<u16> {
    match data.get(at..at.wrapping_add(2)) {
        Some(b) => Ok(u16::from_le_bytes([b[0], b[1]])),
        None => Err(Error::Other("unpack_from requires a buffer of at least 2 bytes".into())),
    }
}

/// `struct.unpack_from("<I", data, at)`.
pub fn u32_at(data: &[u8], at: usize) -> Result<u32> {
    match data.get(at..at.wrapping_add(4)) {
        Some(b) => Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        None => Err(Error::Other("unpack_from requires a buffer of at least 4 bytes".into())),
    }
}

/// `data[at]`.
pub fn byte_at(data: &[u8], at: usize) -> Result<u8> {
    data.get(at).copied().ok_or_else(short)
}

/// `data[start:end]`, which Python clamps to the data.
pub fn slice(data: &[u8], start: usize, end: usize) -> &[u8] {
    let end = end.min(data.len());
    &data[start.min(end)..end]
}
