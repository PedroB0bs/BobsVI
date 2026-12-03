//! The console: lines in Write-Host's colours where the output is a console (plain text where it is a pipe or
//! the launcher's log box), questions answered on it, and numbers as "{0:N1}" formats them.

use std::io::{BufRead, IsTerminal, Write};
use std::sync::OnceLock;

use windows_sys::Win32::System::Console::{
    CONSOLE_SCREEN_BUFFER_INFO, GetConsoleScreenBufferInfo, GetStdHandle, STD_OUTPUT_HANDLE,
    SetConsoleTextAttribute,
};

/// Write-Host's -ForegroundColor values used here.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Color {
    Green,
    Red,
    Yellow,
    Cyan,
    DarkGray,
    White,
}

impl Color {
    /// The console's foreground attribute bits.
    fn attribute(self) -> u16 {
        match self {
            Color::Green => 0xa,
            Color::Red => 0xc,
            Color::Yellow => 0xe,
            Color::Cyan => 0xb,
            Color::DarkGray => 0x8,
            Color::White => 0xf,
        }
    }
}

/// Writes `text` in `color` where standard output is a console, without a line end.
pub(crate) fn write(text: &str, color: Option<Color>) {
    let mut out = std::io::stdout().lock();
    let _ = out.flush();
    let restore = color.and_then(set_color);
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
    if let Some((handle, attributes)) = restore {
        // SAFETY: the console handle the colour was set on, and its earlier attributes.
        unsafe { SetConsoleTextAttribute(handle, attributes) };
    }
}

/// Writes `text` and a line end.
pub(crate) fn line(text: &str, color: Option<Color>) {
    write(text, color);
    println!();
}

/// Sets the console's text colour, keeping its background: the handle and the attributes to put back, or None
/// where standard output is not a console.
fn set_color(color: Color) -> Option<(windows_sys::Win32::Foundation::HANDLE, u16)> {
    // SAFETY: a plain query.
    let handle = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // SAFETY: the process's standard output handle and a structure to fill; fails where it is not a console.
    if handle.is_null() || unsafe { GetConsoleScreenBufferInfo(handle, &mut info) } == 0 {
        return None;
    }
    // SAFETY: the console handle checked above.
    unsafe { SetConsoleTextAttribute(handle, (info.wAttributes & 0xfff0) | color.attribute()) };
    Some((handle, info.wAttributes))
}

/// Whether there is a console to answer questions in: standard input is not redirected
/// ([Console]::IsInputRedirected in the script).
pub(crate) fn interactive() -> bool {
    std::io::stdin().is_terminal()
}

/// Asks `prompt` as Read-Host does (the prompt, then ": ") and returns the line typed, or None at the end of
/// the input.
pub(crate) fn read_answer(prompt: &str) -> Option<String> {
    write(&format!("{prompt}: "), None);
    let mut answer = String::new();
    match std::io::stdin().lock().read_line(&mut answer) {
        Ok(0) | Err(_) => {
            println!();
            None
        }
        Ok(_) => Some(answer),
    }
}

/// Whether an answer is a yes: an empty line, y, yes, s or sim, in any case.
pub(crate) fn is_yes(answer: &str) -> bool {
    let answer = answer.trim().to_ascii_lowercase();
    matches!(answer.as_str(), "" | "y" | "yes" | "s" | "sim")
}

/// `value` as "{0:N1}" formats it in this user's culture: one decimal, rounded half away from zero, with the
/// culture's decimal and thousands separators (1,5 in Portuguese, 1.5 in English).
pub(crate) fn n1(value: f64) -> String {
    static SEPARATORS: OnceLock<(String, String)> = OnceLock::new();
    let (decimal, group) = SEPARATORS.get_or_init(crate::system::number_separators);
    n1_with(value, decimal, group)
}

/// [`n1`] with the separators given.
pub(crate) fn n1_with(value: f64, decimal: &str, group: &str) -> String {
    let tenths = (value.abs() * 10.0).round() as u64;
    let (whole, tenth) = (tenths / 10, tenths % 10);
    let digits = whole.to_string();
    let mut grouped = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push_str(group);
        }
        grouped.push(digit);
    }
    let sign = if value < 0.0 && tenths > 0 { "-" } else { "" };
    format!("{sign}{grouped}{decimal}{tenth}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n1_as_dotnet_formats_it() {
        assert_eq!(n1_with(5.4321, ",", "."), "5,4");
        assert_eq!(n1_with(1.0, ".", ","), "1.0");
        assert_eq!(n1_with(0.25, ".", ","), "0.3");
        assert_eq!(n1_with(0.04, ".", ","), "0.0");
        assert_eq!(n1_with(1234.56, ",", "."), "1.234,6");
        assert_eq!(n1_with(999.96, ".", ","), "1,000.0");
        assert_eq!(n1_with(-2.25, ".", ","), "-2.3");
    }

    #[test]
    fn yes_answers() {
        for yes in ["", "  ", "y\r\n", "YES", "s", "Sim\n"] {
            assert!(is_yes(yes), "{yes:?}");
        }
        for no in ["n", "no", "nao", "yep", "x"] {
            assert!(!is_yes(no), "{no:?}");
        }
    }
}
