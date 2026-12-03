//! The few PowerShell semantics the start scripts lean on, kept so that the port gives the same settings: hashtables
//! whose keys ignore case (`@{}`, `[ordered]@{}`), `-eq` that ignores case, a string that counts as set when it is
//! not empty, and `Sort-Object`'s order of names (the culture's, not the bytes').

use std::cmp::Ordering;

/// `-eq` on two strings: case is ignored.
pub fn ieq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.chars().zip(b.chars()).all(|(x, y)| x == y || x.to_lowercase().eq(y.to_lowercase()))
}

/// `$value -eq 'text'` where the value may be missing (`$null -eq 'x'` is false).
pub fn opt_eq(value: Option<&str>, text: &str) -> bool {
    value.is_some_and(|v| ieq(v, text))
}

/// A hashtable of strings as PowerShell keeps one: a key is found whatever its case, and keeps the case it was first
/// added with. The order is the order of insertion (`[ordered]`); plain hashtables are printed sorted anyway.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PsMap {
    entries: Vec<(String, String)>,
}

impl PsMap {
    pub fn new() -> Self {
        Self::default()
    }

    fn index(&self, key: &str) -> Option<usize> {
        self.entries.iter().position(|(k, _)| ieq(k, key))
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.index(key).map(|i| self.entries[i].1.as_str())
    }

    /// The value, "" when missing (`"$($map[$key])"`).
    pub fn text(&self, key: &str) -> &str {
        self.get(key).unwrap_or("")
    }

    /// `if ($map.KEY)`: set and not empty.
    pub fn truthy(&self, key: &str) -> bool {
        self.get(key).is_some_and(|v| !v.is_empty())
    }

    pub fn contains(&self, key: &str) -> bool {
        self.index(key).is_some()
    }

    /// `$map[$key] = $value`: an existing key (in any case) keeps its place and its case.
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        match self.index(key) {
            Some(i) => self.entries[i].1 = value,
            None => self.entries.push((key.to_owned(), value)),
        }
    }

    pub fn remove(&mut self, key: &str) {
        if let Some(i) = self.index(key) {
            self.entries.remove(i);
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    // With len, as clippy wants; only the tests ask.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    pub fn keys(&self) -> Vec<String> {
        self.entries.iter().map(|(k, _)| k.clone()).collect()
    }

    /// The entries in `Sort-Object Name`'s order.
    pub fn sorted(&self) -> Vec<(&str, &str)> {
        let mut all: Vec<(&str, &str)> = self.iter().collect();
        all.sort_by(|a, b| culture_cmp(a.0, b.0));
        all
    }
}

/// The order `Sort-Object` gives names in (Windows PowerShell 5.1, the culture's comparison with case ignored):
/// hyphens and apostrophes count for nothing, other punctuation comes before digits and digits before letters.
/// `LEONIDA_A_B` sorts before `LEONIDA_A1` and `LEONIDA_AB` (checked against Sort-Object on 2026-12-02); a plain byte
/// order would put the underscore after every capital letter.
pub fn culture_cmp(a: &str, b: &str) -> Ordering {
    fn weights(s: &str) -> Vec<(u8, u32)> {
        s.chars()
            .filter(|c| *c != '-' && *c != '\'')
            .map(|c| {
                if c.is_ascii_digit() {
                    (1, c as u32)
                } else if c.is_alphabetic() {
                    (2, c.to_lowercase().next().unwrap_or(c) as u32)
                } else {
                    (0, c as u32)
                }
            })
            .collect()
    }
    // Names equal but for their hyphens: the one without comes first, then the one whose hyphen is further along
    // (AB, AB-, A-B, as Sort-Object gave them).
    fn hyphens(s: &str) -> Vec<std::cmp::Reverse<usize>> {
        s.chars().enumerate().filter(|(_, c)| *c == '-' || *c == '\'').map(|(i, _)| std::cmp::Reverse(i)).collect()
    }
    weights(a).cmp(&weights(b)).then_with(|| hyphens(a).cmp(&hyphens(b))).then_with(|| a.cmp(b))
}

/// Lines as `Get-Content` reads them: split at CR LF, LF or a lone CR, a UTF-8 byte-order mark dropped.
pub fn text_lines(text: &str) -> Vec<&str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        match rest.find(['\r', '\n']) {
            Some(i) => {
                lines.push(&rest[..i]);
                let skip = if rest[i..].starts_with("\r\n") { 2 } else { 1 };
                rest = &rest[i + skip..];
            }
            None => {
                lines.push(rest);
                break;
            }
        }
    }
    lines
}

/// `[math]::Round($x)`: to the nearest whole number, a half to the even one.
pub fn round_even(x: f64) -> f64 {
    let r = x.round();
    if (x - x.trunc()).abs() == 0.5 { 2.0 * (x / 2.0).round() } else { r }
}

/// `[math]::Round($x, 1)`, printed as PowerShell prints a double ("9.5", "10").
pub fn round1_text(x: f64) -> String {
    let tenths = round_even(x * 10.0);
    let v = tenths / 10.0;
    if tenths % 10.0 == 0.0 { format!("{}", v as i64) } else { format!("{v:.1}") }
}

/// `$x.ToString('0.####', InvariantCulture)`: up to four decimals, rounded half away from zero, no trailing zeros.
pub fn format_scale(x: f64) -> String {
    let n = (x * 10000.0).round() as i64;
    let whole = n / 10000;
    let frac = n % 10000;
    if frac == 0 {
        return whole.to_string();
    }
    let digits = format!("{frac:04}");
    format!("{whole}.{}", digits.trim_end_matches('0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_ignore_case_and_keep_the_first_case() {
        let mut m = PsMap::new();
        m.set("LEONIDA_RELAY", "2");
        m.set("leonida_relay", "1");
        assert_eq!(m.len(), 1);
        assert_eq!(m.sorted(), vec![("LEONIDA_RELAY", "1")]);
        assert!(m.contains("Leonida_Relay"));
        m.remove("LEONIDA_relay");
        assert!(m.is_empty());
    }

    #[test]
    fn sort_order_is_sort_objects() {
        // Sort-Object's output on this PC (pt-BR) for the same names.
        let mut names = vec!["LEONIDA_AB", "LEONIDA_A_B", "LEONIDA_A1", "LEONIDA_a_c", "LEONIDA_A-Z", "LEONIDA_AZ", "LEONIDA_A.B", "LEONIDA_A"];
        names.sort_by(|a, b| culture_cmp(a, b));
        assert_eq!(names, vec!["LEONIDA_A", "LEONIDA_A.B", "LEONIDA_A_B", "LEONIDA_a_c", "LEONIDA_A1", "LEONIDA_AB", "LEONIDA_AZ", "LEONIDA_A-Z"]);
        let mut names = vec!["A-C", "AC", "A-B", "AB-", "AB"];
        names.sort_by(|a, b| culture_cmp(a, b));
        assert_eq!(names, vec!["AB", "AB-", "A-B", "AC", "A-C"]);
    }

    #[test]
    fn scales_print_as_the_script_prints_them() {
        assert_eq!(format_scale(1080.0 / 1440.0), "0.75");
        assert_eq!(format_scale(720.0 / 1080.0), "0.6667");
        assert_eq!(format_scale(1440.0 / 1440.0), "1");
        assert_eq!(format_scale(480.0 / 1080.0), "0.4444");
        assert_eq!(format_scale(540.0 / 1440.0), "0.375");
        assert_eq!(round1_text(10.0), "10");
        assert_eq!(round1_text(3.95), "4");
        assert_eq!(round_even(2.5), 2.0);
        assert_eq!(round_even(3.5), 4.0);
    }

    #[test]
    fn lines_split_as_get_content_does() {
        assert_eq!(text_lines("\u{feff}a\r\nb\rc\n\nd"), vec!["a", "b", "c", "", "d"]);
        assert_eq!(text_lines(""), Vec::<&str>::new());
        assert_eq!(text_lines("x\r\n"), vec!["x"]);
    }
}
