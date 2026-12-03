//! BobsVI's D3D12 runtime (the repository's `d3d12/`, built as `bobsvi-runtime.exe`).
//!
//! Its settings are `BOBSVI_*`. Older names still work, each standing for `BOBSVI_*` where that is not set itself:
//! `LEONIDA_*`, from before the project was named BobsVI (the Leonida runtime, ProjectLeonida/mandy, GPL-3.0), and
//! `VICTORY_*`, from the VIctory runtime this code grew from (GPL-3.0, Marvisak and the forks credited in README.md).

/// The prefixes older scripts and settings files use, the newer first: where both name a setting, the newer wins.
/// Assembled so that a rename script does not rewrite them.
const OLD_PREFIXES: [&str; 2] = [concat!("LEON", "IDA_"), concat!("VIC", "TORY_")];

/// The `BOBSVI_` settings to set for the environment `vars`, as (name, value, older name it came from): one per older
/// name (`LEONIDA_X`, `VICTORY_X`) whose `BOBSVI_X` is not set, from the newer prefix where both are.
pub fn settings_names<I>(vars: I) -> Vec<(String, String, String)>
where
    I: IntoIterator<Item = (String, String)>,
{
    let vars: Vec<(String, String)> = vars.into_iter().collect();
    let set: std::collections::HashSet<&str> = vars.iter().map(|(k, _)| k.as_str()).collect();
    let mut out: std::collections::BTreeMap<String, (String, String)> = std::collections::BTreeMap::new();
    for prefix in OLD_PREFIXES {
        for (k, v) in &vars {
            let Some(rest) = k.strip_prefix(prefix) else { continue };
            let name = format!("BOBSVI_{rest}");
            if rest.is_empty() || set.contains(name.as_str()) {
                continue;
            }
            out.entry(name).or_insert_with(|| (v.clone(), k.clone()));
        }
    }
    out.into_iter().map(|(name, (value, old))| (name, value, old)).collect()
}

/// Applies [`settings_names`] to this process, and returns the `BOBSVI_` names it set with the older names they came
/// from. Called first thing in `main`, before any thread starts.
pub fn apply_settings_names() -> Vec<(String, String)> {
    let mut set = Vec::new();
    for (k, v, old) in settings_names(std::env::vars()) {
        // SAFETY: called at the start of `main`, before the runtime starts any thread, so nothing reads the
        // environment concurrently.
        unsafe { std::env::set_var(&k, v) };
        set.push((k, old));
    }
    set
}

/// The most of a value [`settings_line`] shows.
const SHOWN: usize = 120;

/// The line `run` logs at start: every `BOBSVI_` setting of `vars`, sorted, as `NAME=value`, so that a run's log
/// says what it ran with. A value with any character other than letters, digits, space and `._,:+=*-` (a folder,
/// which names the user, a file, a command line) shows only its length; one longer than [`SHOWN`] is cut. The
/// names in `renamed` came from an older name ([`apply_settings_names`]) and say which.
pub fn settings_line<I>(vars: I, renamed: &[(String, String)]) -> String
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut set: Vec<(String, String)> = vars.into_iter().filter(|(k, _)| k.starts_with("BOBSVI_")).collect();
    if set.is_empty() {
        return "no BOBSVI_ settings".to_owned();
    }
    set.sort();
    let shown: Vec<String> = set
        .iter()
        .map(|(k, v)| {
            let n = v.chars().count();
            let plain = v.chars().all(|c| c.is_ascii_alphanumeric() || " ._,:+=*-".contains(c));
            let value = if !plain {
                format!("<hidden, {n} chars>")
            } else if n > SHOWN {
                format!("{}... ({n} chars)", v.chars().take(SHOWN).collect::<String>())
            } else {
                v.clone()
            };
            let from = match renamed.iter().find(|(name, _)| name == k) {
                Some((_, old)) => format!(" (from {old})"),
                None => String::new(),
            };
            format!("{k}={value}{from}")
        })
        .collect();
    format!("{} BOBSVI_ settings: {}", set.len(), shown.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    /// `rest` under the older prefix `which` (0 the newer).
    fn old(which: usize, rest: &str) -> String {
        format!("{}{rest}", OLD_PREFIXES[which])
    }

    #[test]
    fn older_names_stand_for_bobsvi_ones() {
        for which in 0..OLD_PREFIXES.len() {
            let got = settings_names(vec![(old(which, "RENDER_SCALE"), "0.5".into()), ("PATH".into(), "x".into())]);
            assert_eq!(got, vec![("BOBSVI_RENDER_SCALE".to_owned(), "0.5".to_owned(), old(which, "RENDER_SCALE"))]);
        }
    }

    #[test]
    fn bobsvi_name_wins() {
        for which in 0..OLD_PREFIXES.len() {
            let got = settings_names(vec![(old(which, "RELAY"), "1".into()), ("BOBSVI_RELAY".into(), "2".into())]);
            assert!(got.is_empty());
        }
    }

    #[test]
    fn the_newer_older_name_wins() {
        let got = settings_names(vec![(old(1, "RELAY"), "1".into()), (old(0, "RELAY"), "2".into())]);
        assert_eq!(got, vec![("BOBSVI_RELAY".to_owned(), "2".to_owned(), old(0, "RELAY"))]);
    }

    #[test]
    fn bare_prefix_is_ignored() {
        assert!(settings_names(vec![(old(0, ""), "1".into()), (old(1, ""), "1".into())]).is_empty());
    }

    #[test]
    fn the_settings_line_lists_bobsvi_settings_in_order() {
        let line = settings_line(
            vars(&[("PATH", "x"), ("BOBSVI_RELAY", "2"), ("BOBSVI_AB", "4,BOBSVI_X"), ("RUST_LOG", "info")]),
            &[],
        );
        assert_eq!(line, "2 BOBSVI_ settings: BOBSVI_AB=4,BOBSVI_X BOBSVI_RELAY=2");
        assert_eq!(settings_line(vars(&[("PATH", "x")]), &[]), "no BOBSVI_ settings");
    }

    #[test]
    fn the_settings_line_hides_folders_and_files() {
        let line = settings_line(
            vars(&[
                ("BOBSVI_GAME_DIR", r"C:\Users\someone\game"),
                ("BOBSVI_DLSS_DIR", r"\\server\share\dlss"),
                ("BOBSVI_CAPTURE", "/home/someone/capture"),
                ("BOBSVI_KEYS", "5:Enter,10-20:W"),
            ]),
            &[],
        );
        assert_eq!(
            line,
            "4 BOBSVI_ settings: BOBSVI_CAPTURE=<hidden, 21 chars> BOBSVI_DLSS_DIR=<hidden, 19 chars> \
             BOBSVI_GAME_DIR=<hidden, 21 chars> BOBSVI_KEYS=5:Enter,10-20:W"
        );
        assert!(!line.contains("someone"));
    }

    #[test]
    fn the_settings_line_cuts_long_values_and_names_older_names() {
        let long = "1,".repeat(100);
        let line = settings_line(
            vec![("BOBSVI_LONG".to_owned(), long.clone()), ("BOBSVI_RELAY".to_owned(), "1".to_owned())],
            &[("BOBSVI_RELAY".to_owned(), old(0, "RELAY"))],
        );
        assert_eq!(
            line,
            format!("2 BOBSVI_ settings: BOBSVI_LONG={}... (200 chars) BOBSVI_RELAY=1 (from {})", &long[..120], old(0, "RELAY"))
        );
    }
}
