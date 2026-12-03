//! Messages and files, as the Python tools' `print`, `sys.exit(message)` and `open`.

use std::io::Write;
use std::path::Path;

use crate::error::{Error, Result};

/// A line to standard output (a closed output is not a failure, as Python's `errors="replace"` output).
pub fn say(text: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{text}");
    let _ = stdout.flush();
}

/// Text to standard output as it is (`out.write`).
pub fn write_text(text: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(text.as_bytes());
    let _ = stdout.flush();
}

/// A line to standard error.
pub fn complain(text: &str) {
    let _ = writeln!(std::io::stderr(), "{text}");
}

pub fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| Error::os(path, &e))
}

pub fn write(path: &Path, data: &[u8]) -> Result<()> {
    std::fs::write(path, data).map_err(|e| Error::os(path, &e))
}

/// The exit code of a tool's `main`: an error that Python would have let through ends the run with 1.
pub fn finish(result: Result<i32>) -> i32 {
    match result {
        Ok(code) => code,
        Err(error) => {
            complain(&format!("error: {error}"));
            1
        }
    }
}
