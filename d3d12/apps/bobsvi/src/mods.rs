//! The Mods page's part of tools/leonida_mods.py: every mods\*\mod.json with its name, whether it is enabled and how
//! many archetype swaps it has, checked as that tool (and the runtime) checks it; and switching `enabled`, written
//! back as that tool writes it.

use std::path::{Path, PathBuf};

use crate::json::{self, Value};

pub const MANIFEST: &str = "mod.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModRow {
    pub folder: String,
    pub name: String,
    pub enabled: bool,
    pub swaps: usize,
    pub path: PathBuf,
}

/// RAGE's joaat over the lowercased latin-1 bytes (characters outside latin-1 hash as '?'), as `joaat` there.
pub fn joaat(name: &str) -> u32 {
    let mut h: u32 = 0;
    for c in name.chars().flat_map(char::to_lowercase) {
        let byte = if (c as u32) < 0x100 { c as u32 as u8 } else { b'?' };
        h = h.wrapping_add(byte as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// A model name or a 0x-hash, as `parse_model_id`.
pub fn parse_model_id(text: &str) -> Result<u32, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("empty model name".into());
    }
    if let Some(digits) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        if digits.is_empty() {
            return Err("0x has no hash digits".into());
        }
        if digits.len() > 8 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("{text} is not a 32-bit hash"));
        }
        return u32::from_str_radix(digits, 16).map_err(|e| e.to_string());
    }
    Ok(joaat(text))
}

/// A JSON number that is a whole value in [0, maximum]: 4.0 counts, true and "4" do not.
fn whole_number(value: &Value, maximum: f64) -> bool {
    matches!(value, Value::Number(_)) && value.as_f64().is_some_and(|v| (0.0..=maximum).contains(&v) && v.fract() == 0.0)
}

/// The "camera" section's checks (`parse_camera`).
fn check_camera(data: &Value, folder: &str) -> Result<(), String> {
    let Some(section) = data.get("camera") else { return Ok(()) };
    if !matches!(section, Value::Object(_)) {
        return Err(format!("{folder}: \"camera\" must be an object"));
    }
    match section.get("view_mode") {
        Some(Value::String(v)) if v == "first_person" || v == "default" => {}
        _ => return Err(format!("{folder}: \"camera\": \"view_mode\" must be \"first_person\" or \"default\"")),
    }
    if let Some(v) = section.get("first_person_value")
        && !whole_number(v, 255.0)
    {
        return Err(format!("{folder}: \"camera\": \"first_person_value\" must be a whole number 0-255"));
    }
    if let Some(contexts) = section.get("contexts") {
        let Value::Array(items) = contexts else {
            return Err(format!("{folder}: \"camera\": \"contexts\" must be a list of numbers"));
        };
        if !items.iter().all(|c| whole_number(c, u32::MAX as f64)) {
            return Err(format!("{folder}: \"camera\": \"contexts\" must be a list of whole numbers from 0 to 4294967295"));
        }
    }
    Ok(())
}

/// One manifest checked as `validate_manifest` checks it (the warnings it only notes are left out here).
pub fn validate(data: &Value, folder: &str, path: &Path) -> Result<ModRow, String> {
    if !matches!(data, Value::Object(_)) {
        return Err(format!("{folder}: {MANIFEST} is not a JSON object"));
    }
    let name = match data.get("name") {
        Some(Value::String(n)) if !n.trim().is_empty() => n.clone(),
        _ => folder.to_owned(),
    };
    let enabled = match data.get("enabled") {
        None => true,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(format!("{folder}: \"enabled\" must be true or false")),
    };
    let swaps = match data.get("archetype_swaps") {
        None => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => return Err(format!("{folder}: \"archetype_swaps\" must be a list")),
    };
    for (index, item) in swaps.iter().enumerate() {
        let label = format!("archetype_swaps[{index}]");
        let (Some(Value::String(from)), Some(Value::String(to))) = (item.get("from"), item.get("to")) else {
            return Err(format!("{folder}: {label} needs \"from\" and \"to\" model names"));
        };
        let ids = parse_model_id(from).and_then(|f| parse_model_id(to).map(|t| (f, t)));
        let (from_id, to_id) = ids.map_err(|e| format!("{folder}: {label} {from} -> {to}: {e}"))?;
        match item.get("when") {
            None => {}
            Some(Value::String(w)) if w == "always" => {}
            Some(_) => {
                return Err(format!(
                    "{folder}: {label} \"when\" can only be \"always\" until a game hook provides mission state (docs/modding.md)"
                ));
            }
        }
        if from_id == to_id {
            return Err(format!("{folder}: {label} swaps a model with itself"));
        }
    }
    check_camera(data, folder)?;
    Ok(ModRow { folder: folder.to_owned(), name, enabled, swaps: swaps.len(), path: path.to_path_buf() })
}

/// mod.json's text: a UTF-8 byte-order mark is skipped, UTF-16 is named instead of being reported as broken JSON.
fn manifest_text(path: &Path) -> Result<String, String> {
    let raw = std::fs::read(path).map_err(|e| format!("cannot read {MANIFEST}: {e}"))?;
    let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw);
    if raw.len() >= 2 && (raw.starts_with(b"\xff\xfe") || raw.starts_with(b"\xfe\xff") || raw[..2].contains(&0)) {
        return Err(format!("{MANIFEST} is UTF-16; save it as UTF-8"));
    }
    String::from_utf8(raw.to_vec()).map_err(|e| format!("{MANIFEST} is not UTF-8 ({e})"))
}

/// Every mods\*\mod.json, sorted by folder, and the errors of those that did not pass.
pub fn list_mods(mods_dir: &Path) -> (Vec<ModRow>, Vec<String>) {
    let (mut rows, mut errors) = (Vec::new(), Vec::new());
    let Ok(entries) = std::fs::read_dir(mods_dir) else { return (rows, errors) };
    let mut names: Vec<String> = entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    for folder in names {
        let manifest = mods_dir.join(&folder).join(MANIFEST);
        if !mods_dir.join(&folder).is_dir() || !manifest.is_file() {
            continue;
        }
        let row = manifest_text(&manifest)
            .and_then(|text| {
                json::parse(&text).map_err(|e| format!("{MANIFEST} is not valid JSON ({e})"))
            })
            .map_err(|e| format!("{folder}: {e}"))
            .and_then(|data| validate(&data, &folder, &manifest));
        match row {
            Ok(row) => rows.push(row),
            Err(e) => errors.push(e),
        }
    }
    (rows, errors)
}

/// Writes `enabled` into the manifest the way the mod manager does (indented by two, LF, a newline at the end).
pub fn set_enabled(manifest: &Path, enabled: bool) -> Result<(), String> {
    let fail = |e: String| format!("cannot update {}: {e}", manifest.display());
    let mut data = json::parse(&manifest_text(manifest).map_err(fail)?).map_err(fail)?;
    if !matches!(data, Value::Object(_)) {
        return Err(format!("{} is not a JSON object", manifest.display()));
    }
    data.set("enabled", Value::Bool(enabled));
    std::fs::write(manifest, json::to_pretty(&data) + "\n").map_err(|e| fail(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_and_toggle_mods() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        std::fs::create_dir(dir.join("alpha")).unwrap();
        let manifest = dir.join("alpha").join(MANIFEST);
        std::fs::write(&manifest, r#"{"name": "Alpha", "archetype_swaps": [{"from": "a_b", "to": "c_d"}]}"#).unwrap();
        std::fs::create_dir(dir.join("broken")).unwrap();
        std::fs::write(dir.join("broken").join(MANIFEST), "{").unwrap();
        std::fs::create_dir(dir.join("notamod")).unwrap();
        let (rows, errors) = list_mods(dir);
        assert_eq!(rows.iter().map(|r| (r.folder.as_str(), r.name.as_str(), r.enabled, r.swaps)).collect::<Vec<_>>(), [("alpha", "Alpha", true, 1)]);
        assert_eq!(errors.len(), 1);
        set_enabled(&rows[0].path, false).unwrap();
        let text = std::fs::read_to_string(&manifest).unwrap();
        assert!(!text.contains('\r'));
        assert_eq!(json::parse(&text).unwrap().get("enabled"), Some(&Value::Bool(false)));
        assert!(!list_mods(dir).0[0].enabled);
        assert_eq!(list_mods(&dir.join("missing")), (vec![], vec![]));
    }

    #[test]
    fn checks_as_the_mod_manager() {
        let p = Path::new("m.json");
        let check = |text: &str| validate(&json::parse(text).unwrap(), "m", p);
        assert!(check(r#"{"enabled": "yes"}"#).is_err());
        assert!(check(r#"{"archetype_swaps": null}"#).is_err());
        assert!(check(r#"{"archetype_swaps": [{"from": "a", "to": "A"}]}"#).is_err());
        assert!(check(r#"{"archetype_swaps": [{"from": "0x", "to": "b"}]}"#).is_err());
        assert!(check(r#"{"archetype_swaps": [{"from": "a", "to": "b", "when": "night"}]}"#).is_err());
        assert!(check(r#"{"camera": {"view_mode": "first_person", "first_person_value": 4.0, "contexts": [1, 2]}}"#).is_ok());
        assert!(check(r#"{"camera": {"view_mode": "first_person", "first_person_value": true}}"#).is_err());
        assert_eq!(check(r#"{"name": " "}"#).unwrap().name, "m");
        // RAGE's joaat of a known name.
        assert_eq!(joaat("adder"), 0xb779a091);
        assert_eq!(parse_model_id("0XB779A091").unwrap(), 0xb779a091);
    }
}
