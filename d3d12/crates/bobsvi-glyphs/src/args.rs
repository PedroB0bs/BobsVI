//! The tools' command lines, as Python's `argparse` reads them: `--name value` or `--name=value`, a unique
//! beginning of a name for the whole name, `-h`/`--help`, the last of a repeated option, and on a mistake the usage
//! and the error on standard error with exit code 2.

use std::collections::HashMap;

use crate::out;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Flag,
    Text,
    Int,
    Float(f64),
}

/// One option of a command line.
pub struct Opt {
    name: &'static str,
    kind: Kind,
    help: &'static str,
}

impl Opt {
    /// `action="store_true"`.
    pub fn flag(name: &'static str, help: &'static str) -> Opt {
        Opt { name, kind: Kind::Flag, help }
    }

    /// A string value, None by default.
    pub fn value(name: &'static str, help: &'static str) -> Opt {
        Opt { name, kind: Kind::Text, help }
    }

    /// `type=int`, None by default.
    pub fn int(name: &'static str, help: &'static str) -> Opt {
        Opt { name, kind: Kind::Int, help }
    }

    /// `type=float` with a default.
    pub fn float(name: &'static str, default: f64, help: &'static str) -> Opt {
        Opt { name, kind: Kind::Float(default), help }
    }

    fn metavar(&self) -> String {
        self.name.trim_start_matches('-').replace('-', "_").to_uppercase()
    }
}

#[derive(Clone, Debug)]
enum Value {
    Text(String),
    Int(i64),
    Float(f64),
}

/// The options given.
#[derive(Default, Debug)]
pub struct Args {
    flags: Vec<&'static str>,
    values: HashMap<&'static str, Value>,
}

impl Args {
    pub fn flag(&self, name: &str) -> bool {
        self.flags.contains(&name)
    }

    /// The value of a string option, when it is given and not empty (Python tests them for truth).
    pub fn text(&self, name: &str) -> Option<&str> {
        match self.values.get(name) {
            Some(Value::Text(s)) if !s.is_empty() => Some(s),
            _ => None,
        }
    }

    pub fn int(&self, name: &str) -> Option<i64> {
        match self.values.get(name) {
            Some(Value::Int(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn float(&self, name: &str) -> Option<f64> {
        match self.values.get(name) {
            Some(Value::Float(v)) => Some(*v),
            _ => None,
        }
    }
}

/// A command line: its program name, what it does, and its options.
pub struct Parser {
    prog: &'static str,
    description: &'static str,
    opts: Vec<Opt>,
}

/// Python's `float()` of a string.
fn python_float(text: &str) -> Option<f64> {
    let t = text.trim();
    let lower = t.to_ascii_lowercase();
    let bare = lower.trim_start_matches(['+', '-']);
    if ["inf", "infinity", "nan"].contains(&bare) {
        let sign = if lower.starts_with('-') { -1.0 } else { 1.0 };
        return Some(if bare == "nan" { f64::NAN } else { sign * f64::INFINITY });
    }
    if t.contains("__") || t.starts_with('_') || t.ends_with('_') {
        return None;
    }
    let clean: String = t.chars().filter(|&c| c != '_').collect();
    if clean.chars().any(|c| !(c.is_ascii_digit() || "+-.eE".contains(c))) {
        return None;
    }
    clean.parse().ok()
}

/// The pieces `textwrap` may break a word into: after a hyphen between letters ("built-" "in").
fn hyphen_pieces(word: &str) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    let letter = |i: usize| chars.get(i).is_some_and(|c| c.is_alphabetic() || *c == '_');
    let mut pieces = Vec::new();
    let mut piece = String::new();
    for (k, &c) in chars.iter().enumerate() {
        piece.push(c);
        let after_letters = (k >= 2 && letter(k - 1) && letter(k - 2))
            || (k >= 3 && letter(k - 1) && chars[k - 2] == '-' && letter(k - 3));
        let before_letters = letter(k + 1) && (letter(k + 2) || (chars.get(k + 2) == Some(&'-') && letter(k + 3)));
        if c == '-' && after_letters && before_letters {
            pieces.push(std::mem::take(&mut piece));
        }
    }
    if !piece.is_empty() {
        pieces.push(piece);
    }
    pieces
}

/// `textwrap.wrap(text, width)`: the words, and the pieces of hyphenated ones, put on lines greedily.
fn fill(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        for (i, piece) in hyphen_pieces(word).into_iter().enumerate() {
            let gap = usize::from(i == 0 && !line.is_empty());
            if !line.is_empty() && line.chars().count() + gap + piece.chars().count() > width {
                lines.push(std::mem::take(&mut line));
            } else if gap == 1 {
                line.push(' ');
            }
            line.push_str(&piece);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Whether an argument reads as an option rather than a value.
fn looks_like_option(arg: &str) -> bool {
    if !arg.starts_with('-') || arg == "-" || arg.contains(' ') {
        return false;
    }
    let rest = &arg[1..];
    let negative_number = !rest.is_empty()
        && (rest.bytes().all(|b| b.is_ascii_digit())
            || rest.split_once('.').is_some_and(|(a, b)| {
                a.bytes().all(|c| c.is_ascii_digit()) && !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit())
            }));
    !negative_number
}

impl Parser {
    pub fn new(prog: &'static str, description: &'static str, opts: Vec<Opt>) -> Parser {
        Parser { prog, description, opts }
    }

    fn usage(&self) -> String {
        let mut parts = vec!["[-h]".to_string()];
        for o in &self.opts {
            parts.push(match o.kind {
                Kind::Flag => format!("[{}]", o.name),
                _ => format!("[{} {}]", o.name, o.metavar()),
            });
        }
        let head = format!("usage: {} ", self.prog);
        let mut lines = vec![head.clone()];
        for part in parts {
            let last = lines.last_mut().expect("a line");
            if last.len() > head.len() && last.len() + part.len() > 78 {
                lines.push(" ".repeat(head.len()));
            }
            let last = lines.last_mut().expect("a line");
            if !last.ends_with(' ') {
                last.push(' ');
            }
            last.push_str(&part);
        }
        lines.join("\n")
    }

    /// The help, as `argparse` prints it for `-h` without a terminal (80 columns less 2): the description filled
    /// to 78 columns, each option's help to 54 beside it (from column 24), or below it when its name and value
    /// take more than 20.
    pub fn print_help(&self) {
        let mut text = format!("{}\n\n{}\n\noptions:\n", self.usage(), fill(self.description, 78).join("\n"));
        let mut entries = vec![("-h, --help".to_string(), "show this help message and exit")];
        for o in &self.opts {
            let left = match o.kind {
                Kind::Flag => o.name.to_string(),
                _ => format!("{} {}", o.name, o.metavar()),
            };
            entries.push((left, o.help));
        }
        for (left, help) in entries {
            let lines = fill(help, 54);
            if lines.is_empty() {
                text.push_str(&format!("  {left}\n"));
                continue;
            }
            if left.chars().count() <= 20 {
                text.push_str(&format!("  {left:<20}  {}\n", lines[0]));
            } else {
                text.push_str(&format!("  {left}\n{:24}{}\n", "", lines[0]));
            }
            for line in &lines[1..] {
                text.push_str(&format!("{:24}{line}\n", ""));
            }
        }
        out::write_text(&text);
    }

    /// The usage and an error on standard error: exit code 2 (`ap.error`).
    pub fn error(&self, message: &str) -> i32 {
        out::complain(&format!("{}\n{}: error: {message}", self.usage(), self.prog));
        2
    }

    fn find(&self, name: &str) -> Result<Option<&Opt>, String> {
        if name == "--help" || name == "-h" {
            return Ok(None);
        }
        if let Some(o) = self.opts.iter().find(|o| o.name == name) {
            return Ok(Some(o));
        }
        if name.starts_with("--") {
            let mut names: Vec<&str> = self.opts.iter().map(|o| o.name).filter(|n| n.starts_with(name)).collect();
            if "--help".starts_with(name) {
                names.insert(0, "--help");
            }
            match names.as_slice() {
                [] => {}
                ["--help"] => return Ok(None),
                [one] => return Ok(self.opts.iter().find(|o| o.name == *one)),
                many => return Err(format!("ambiguous option: {name} could match {}", many.join(", "))),
            }
        }
        Err(String::new())
    }

    /// The options of `argv`, or the exit code when the run ends here (help, or a mistake).
    pub fn parse(&self, argv: &[String]) -> Result<Args, i32> {
        let mut args = Args::default();
        let mut unknown: Vec<String> = Vec::new();
        let mut i = 0;
        let mut only_values = false;
        while i < argv.len() {
            let arg = &argv[i];
            i += 1;
            if only_values || !looks_like_option(arg) {
                if arg == "--" && !only_values {
                    only_values = true;
                    continue;
                }
                unknown.push(arg.clone());
                continue;
            }
            let (name, inline) = match arg.split_once('=') {
                Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
                _ => (arg.as_str(), None),
            };
            let opt = match self.find(name) {
                Ok(Some(opt)) => opt,
                Ok(None) => {
                    self.print_help();
                    return Err(0);
                }
                Err(why) if !why.is_empty() => return Err(self.error(&why)),
                Err(_) => {
                    unknown.push(arg.clone());
                    continue;
                }
            };
            if opt.kind == Kind::Flag {
                if let Some(v) = inline {
                    return Err(self.error(&format!("argument {}: ignored explicit argument '{v}'", opt.name)));
                }
                if !args.flags.contains(&opt.name) {
                    args.flags.push(opt.name);
                }
                continue;
            }
            let text = match inline {
                Some(v) => v,
                None => match argv.get(i) {
                    Some(v) if !looks_like_option(v) => {
                        i += 1;
                        v.clone()
                    }
                    _ => return Err(self.error(&format!("argument {}: expected one argument", opt.name))),
                },
            };
            let value = match opt.kind {
                Kind::Int => match crate::ps::python_int(&text) {
                    Ok(v) => Value::Int(v),
                    Err(_) => return Err(self.error(&format!("argument {}: invalid int value: '{text}'", opt.name))),
                },
                Kind::Float(_) => match python_float(&text) {
                    Some(v) => Value::Float(v),
                    None => {
                        return Err(self.error(&format!("argument {}: invalid float value: '{text}'", opt.name)));
                    }
                },
                _ => Value::Text(text),
            };
            args.values.insert(opt.name, value);
        }
        if !unknown.is_empty() {
            return Err(self.error(&format!("unrecognized arguments: {}", unknown.join(" "))));
        }
        for o in &self.opts {
            if let Kind::Float(default) = o.kind {
                args.values.entry(o.name).or_insert(Value::Float(default));
            }
        }
        Ok(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parser() -> Parser {
        Parser::new("t.py", "A test.", vec![
            Opt::value("--game", "g"),
            Opt::value("--glyphs", "p"),
            Opt::int("--pad-to", "n"),
            Opt::float("--tolerance", 0.03, "t"),
            Opt::flag("--verbose", "v"),
        ])
    }

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn values_flags_and_abbreviations() {
        let a = parser().parse(&strings(&["--game", "x", "--verb", "--pad-to=5", "--gl", "-1", "--game=y"])).unwrap();
        assert_eq!(a.text("--game"), Some("y"));
        assert_eq!(a.text("--glyphs"), Some("-1"));
        assert_eq!(a.int("--pad-to"), Some(5));
        assert!(a.flag("--verbose"));
        assert_eq!(a.float("--tolerance"), Some(0.03));
        let empty = parser().parse(&strings(&["--game", ""])).unwrap();
        assert_eq!(empty.text("--game"), None);
    }

    #[test]
    fn help_text_breaks_as_textwrap_does() {
        let pieces: Vec<Vec<String>> =
            ["built-in", "--glyphs", "keyboard-and-mouse", "(read-only)", "a-b-c", "x-1", "ab-c"]
                .iter()
                .map(|w| hyphen_pieces(w))
                .collect();
        assert_eq!(pieces, [
            vec!["built-", "in"],
            vec!["--glyphs"],
            vec!["keyboard-", "and-", "mouse"],
            vec!["(read-", "only)"],
            vec!["a-b-c"],
            vec!["x-1"],
            vec!["ab-c"],
        ]);
        assert_eq!(fill("a folder of the built-in key caps", 18), ["a folder of the", "built-in key caps"]);
        assert_eq!(fill("see the built-in key caps", 14), ["see the built-", "in key caps"]);
    }

    #[test]
    fn mistakes_end_with_code_2() {
        assert_eq!(parser().parse(&strings(&["--g", "x"])).unwrap_err(), 2); // ambiguous
        assert_eq!(parser().parse(&strings(&["--game"])).unwrap_err(), 2);
        assert_eq!(parser().parse(&strings(&["stray"])).unwrap_err(), 2);
        assert_eq!(parser().parse(&strings(&["--pad-to", "x"])).unwrap_err(), 2);
        assert_eq!(parser().parse(&strings(&["--verbose=1"])).unwrap_err(), 2);
    }
}
