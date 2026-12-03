//! Command-line options in this crate's spelling (`--check-only`, `--game D:\copy`, `--to=D:\x`) or the
//! PowerShell scripts' (`-CheckOnly`, `-Game D:\copy`), since Setup.bat and the .cmd files pass theirs through.

use std::collections::HashMap;

/// The options given: switches that were there, and the values of the others.
#[derive(Debug, Default)]
pub(crate) struct Options {
    switches: Vec<&'static str>,
    values: HashMap<&'static str, String>,
}

impl Options {
    pub(crate) fn switch(&self, key: &str) -> bool {
        self.switches.contains(&key)
    }

    pub(crate) fn value(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }
}

/// An option's name as one key: without its dashes, in lower case and without inner dashes or underscores, so
/// `--check-only`, `-CheckOnly` and `-checkonly` are all `checkonly`.
fn key_of(arg: &str) -> Option<String> {
    let name = arg.strip_prefix('-')?;
    let name = name.strip_prefix('-').unwrap_or(name);
    (!name.is_empty()).then(|| name.replace(['-', '_'], "").to_ascii_lowercase())
}

/// Reads `args` against the switches and the options with a value that a command takes (keys as [`key_of`]
/// makes them). Anything else is an error that names it.
pub(crate) fn parse(
    args: &[String],
    switches: &[&'static str],
    with_value: &[&'static str],
) -> Result<Options, String> {
    let mut options = Options::default();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with('-') => (name, Some(value.to_string())),
            _ => (arg.as_str(), None),
        };
        let Some(key) = key_of(name) else {
            return Err(format!("{arg} is not an option here"));
        };
        if let Some(&known) = switches.iter().find(|&&s| s == key) {
            if inline.is_some() {
                return Err(format!("{name} takes no value"));
            }
            options.switches.push(known);
        } else if let Some(&known) = with_value.iter().find(|&&s| s == key) {
            let value = match inline {
                Some(value) => value,
                None => rest
                    .next()
                    .cloned()
                    .ok_or_else(|| format!("{name} needs a value"))?,
            };
            options.values.insert(known, value);
        } else {
            return Err(format!("{name} is not an option here"));
        }
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn both_spellings() {
        for line in [
            &["--check-only", "--game", "D:\\copy"][..],
            &["-CheckOnly", "-Game", "D:\\copy"],
            &["-checkonly", "--game=D:\\copy"],
        ] {
            let options = parse(&strings(line), &["checkonly", "yes"], &["game"]).unwrap();
            assert!(options.switch("checkonly"), "{line:?}");
            assert!(!options.switch("yes"));
            assert_eq!(options.value("game"), Some("D:\\copy"));
        }
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        assert!(parse(&strings(&["--nope"]), &["yes"], &[]).is_err());
        assert!(parse(&strings(&["stray"]), &["yes"], &[]).is_err());
        assert!(parse(&strings(&["--game"]), &[], &["game"]).is_err());
        assert!(parse(&strings(&["--yes=1"]), &["yes"], &[]).is_err());
    }
}
