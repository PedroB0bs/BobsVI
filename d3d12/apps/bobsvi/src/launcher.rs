//! The launcher's settings and the commands its buttons run (tools/bobsvi_launcher.py's pure part). The settings
//! file is the Python launcher's, %APPDATA%\BobsVI\launcher.json, with the same keys and checks, so what was saved
//! there carries over both ways.

use std::path::{Path, PathBuf};

use crate::json::{self, Value};

pub const EXPECTED_EXE: &str = "game_scarlett_master.exe";
pub const BRAND: &str = "BobsVI";

pub const RESOLUTIONS: [&str; 7] = ["", "2160", "1440", "1080", "720", "540", "480"];
pub const DLSS_MODES: [&str; 5] = ["", "quality", "balanced", "performance", "ultra"];
pub const FRAME_GEN: [i64; 6] = [0, 2, 3, 4, 5, 6];
pub const PRESENT_SCALES: [&str; 3] = ["", "fit", "stretch"];

/// The Settings page's two choices that stand for more than one key each. "Default" passes no switch: the script's
/// own default, or what the F1 menu saved.
pub const PROFILES: [&str; 3] = ["Default", "Series X", "Series S"];
pub const FRAME_CHOICES: [&str; 7] = ["Default", "DLSS 2x", "DLSS 3x", "DLSS 4x", "DLSS 5x", "DLSS 6x", "FSR 3"];

/// launcher.json, in the Python launcher's key order (DEFAULTS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub game_dir: String,
    pub data_dir: String,
    pub mods_dir: String,
    pub dlss: bool,
    pub ray_tracing: bool,
    pub smooth_motion: bool,
    pub precompile: bool,
    pub precompile_all: bool,
    pub series_x: bool,
    pub quality: bool,
    pub resolution: String,
    pub capture: bool,
    pub log: bool,
    pub series_s: bool,
    pub dlss_mode: String,
    pub frame_gen: i64,
    pub fsr_frame_gen: bool,
    pub aspect: String,
    pub present_scale: String,
    pub adapter: String,
    pub background: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            game_dir: String::new(),
            data_dir: String::new(),
            mods_dir: String::new(),
            dlss: true,
            ray_tracing: false,
            smooth_motion: false,
            precompile: true,
            precompile_all: false,
            series_x: false,
            quality: false,
            resolution: String::new(),
            capture: false,
            log: false,
            series_s: false,
            dlss_mode: String::new(),
            frame_gen: 0,
            fsr_frame_gen: false,
            aspect: String::new(),
            present_scale: String::new(),
            adapter: String::new(),
            background: String::new(),
        }
    }
}

/// The script's own pattern for -Aspect: `^(auto|\d+(\.\d+)?([:x/]\d+(\.\d+)?)?)$`.
pub fn aspect_ok(text: &str) -> bool {
    if text == "auto" {
        return true;
    }
    // A number: digits, optionally a point and digits.
    fn number(s: &str) -> Option<&str> {
        let digits = s.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let rest = &s[digits..];
        if let Some(after) = rest.strip_prefix('.') {
            let more = after.bytes().take_while(u8::is_ascii_digit).count();
            if more > 0 {
                return Some(&after[more..]);
            }
        }
        Some(rest)
    }
    let Some(rest) = number(text) else { return false };
    if rest.is_empty() {
        return true;
    }
    match rest.strip_prefix([':', 'x', '/']) {
        Some(second) => number(second).is_some_and(str::is_empty),
        None => false,
    }
}

/// Part of a card's name, or #<index>: `^[\w #.()+-]{0,64}$`.
pub fn adapter_ok(text: &str) -> bool {
    text.chars().count() <= 64
        && text.chars().all(|c| c.is_alphanumeric() || c == '_' || " #.()+-".contains(c))
}

/// The defaults with every valid value of `data` laid over them; anything of the wrong type is dropped (normalise).
pub fn normalise(data: &Value) -> Settings {
    let mut s = Settings::default();
    if !matches!(data, Value::Object(_)) {
        return s;
    }
    let string = |key: &str| match data.get(key) {
        Some(Value::String(v)) => Some(v.clone()),
        _ => None,
    };
    let boolean = |key: &str, default: bool| match data.get(key) {
        Some(Value::Bool(v)) => *v,
        _ => default,
    };
    let choice = |key: &str, choices: &[&str]| match data.get(key) {
        Some(Value::String(v)) if choices.contains(&v.as_str()) => v.clone(),
        _ => String::new(),
    };
    let pattern = |key: &str, ok: fn(&str) -> bool| match data.get(key) {
        Some(Value::String(v)) if ok(v.trim()) => v.trim().to_owned(),
        _ => String::new(),
    };
    s.game_dir = string("game_dir").unwrap_or_default();
    s.data_dir = string("data_dir").unwrap_or_default();
    s.mods_dir = string("mods_dir").unwrap_or_default();
    s.background = string("background").unwrap_or_default();
    s.dlss = boolean("dlss", true);
    s.ray_tracing = boolean("ray_tracing", false);
    s.smooth_motion = boolean("smooth_motion", false);
    s.precompile = boolean("precompile", true);
    s.precompile_all = boolean("precompile_all", false);
    s.series_x = boolean("series_x", false);
    s.quality = boolean("quality", false);
    s.capture = boolean("capture", false);
    s.log = boolean("log", false);
    s.series_s = boolean("series_s", false);
    s.fsr_frame_gen = boolean("fsr_frame_gen", false);
    s.resolution = choice("resolution", &RESOLUTIONS);
    s.dlss_mode = choice("dlss_mode", &DLSS_MODES);
    s.present_scale = choice("present_scale", &PRESENT_SCALES);
    // The type is checked too: false or 2.0 is not a frame generation.
    s.frame_gen = data.get("frame_gen").and_then(Value::as_int).filter(|n| FRAME_GEN.contains(n)).unwrap_or(0);
    s.aspect = pattern("aspect", aspect_ok);
    s.adapter = pattern("adapter", adapter_ok);
    s.normalised()
}

impl Settings {
    /// What `normalise` does to values already of the right types (the window's): a choice outside its set and a
    /// pattern that does not match are dropped, and Series S wins over Series X.
    pub fn normalised(mut self) -> Self {
        if !RESOLUTIONS.contains(&self.resolution.as_str()) {
            self.resolution.clear();
        }
        if !DLSS_MODES.contains(&self.dlss_mode.as_str()) {
            self.dlss_mode.clear();
        }
        if !PRESENT_SCALES.contains(&self.present_scale.as_str()) {
            self.present_scale.clear();
        }
        if !FRAME_GEN.contains(&self.frame_gen) {
            self.frame_gen = 0;
        }
        self.aspect = if aspect_ok(self.aspect.trim()) { self.aspect.trim().to_owned() } else { String::new() };
        self.adapter = if adapter_ok(self.adapter.trim()) { self.adapter.trim().to_owned() } else { String::new() };
        if self.series_s {
            self.series_x = false;
        }
        self
    }

    pub fn to_json(&self) -> Value {
        let s = |v: &str| Value::String(v.to_owned());
        let b = Value::Bool;
        Value::Object(vec![
            ("game_dir".into(), s(&self.game_dir)),
            ("data_dir".into(), s(&self.data_dir)),
            ("mods_dir".into(), s(&self.mods_dir)),
            ("dlss".into(), b(self.dlss)),
            ("ray_tracing".into(), b(self.ray_tracing)),
            ("smooth_motion".into(), b(self.smooth_motion)),
            ("precompile".into(), b(self.precompile)),
            ("precompile_all".into(), b(self.precompile_all)),
            ("series_x".into(), b(self.series_x)),
            ("quality".into(), b(self.quality)),
            ("resolution".into(), s(&self.resolution)),
            ("capture".into(), b(self.capture)),
            ("log".into(), b(self.log)),
            ("series_s".into(), b(self.series_s)),
            ("dlss_mode".into(), s(&self.dlss_mode)),
            ("frame_gen".into(), Value::Number(self.frame_gen.to_string())),
            ("fsr_frame_gen".into(), b(self.fsr_frame_gen)),
            ("aspect".into(), s(&self.aspect)),
            ("present_scale".into(), s(&self.present_scale)),
            ("adapter".into(), s(&self.adapter)),
            ("background".into(), s(&self.background)),
        ])
    }

    pub fn profile(&self) -> &'static str {
        if self.series_s {
            "Series S"
        } else if self.series_x {
            "Series X"
        } else {
            "Default"
        }
    }

    pub fn set_profile(&mut self, profile: &str) {
        self.series_s = profile == "Series S";
        self.series_x = profile == "Series X";
    }

    pub fn frames(&self) -> String {
        if self.fsr_frame_gen {
            "FSR 3".into()
        } else if self.frame_gen != 0 {
            format!("DLSS {}x", self.frame_gen)
        } else {
            "Default".into()
        }
    }

    pub fn set_frames(&mut self, choice: &str) {
        self.fsr_frame_gen = choice == "FSR 3";
        self.frame_gen = choice
            .strip_prefix("DLSS ")
            .and_then(|r| r.strip_suffix('x'))
            .and_then(|n| n.parse().ok())
            .filter(|n| (2..=6).contains(n))
            .unwrap_or(0);
    }
}

/// %APPDATA%\BobsVI
pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        home.join("AppData").join("Roaming")
    });
    base.join("BobsVI")
}

pub fn config_path() -> PathBuf {
    config_dir().join("launcher.json")
}

/// %LOCALAPPDATA%
pub fn local_data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        home.join("AppData").join("Local")
    })
}

pub fn logs_dir() -> PathBuf {
    local_data_dir().join("BobsVI").join("logs")
}

pub fn captures_dir() -> PathBuf {
    local_data_dir().join("BobsVI").join("captures")
}

/// Where the runtime saves pictures: the F4 menu's screenshots (next to the exe) and the F9 captures.
pub fn screenshot_dirs(repo: &Path) -> Vec<PathBuf> {
    vec![repo.join("d3d12").join("target").join("diag").join("screenshots"), captures_dir()]
}

/// The settings in `path`; the defaults when it is missing or broken.
pub fn load(path: &Path) -> Settings {
    match std::fs::read(path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => match json::parse(&text) {
                Ok(value) => normalise(&value),
                Err(_) => Settings::default(),
            },
            Err(_) => Settings::default(),
        },
        Err(_) => Settings::default(),
    }
}

/// Writes the settings as the Python launcher did: indented by two, UTF-8, LF line ends, a newline at the end.
pub fn save(settings: &Settings, path: &Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = json::to_pretty(&settings.clone().normalised().to_json()) + "\n";
    std::fs::write(path, text)
}

pub fn game_exe_present(folder: &str) -> bool {
    !folder.is_empty() && Path::new(folder).join(EXPECTED_EXE).is_file()
}

pub fn mods_dir_of(settings: &Settings, repo: &Path) -> PathBuf {
    if settings.mods_dir.is_empty() { repo.join("mods") } else { PathBuf::from(&settings.mods_dir) }
}

/// The options of `bobsvi play` the settings stand for (switch_args, in kebab-case).
pub fn switch_args(s: &Settings) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut push = |items: &[&str]| args.extend(items.iter().map(|a| a.to_string()));
    if s.series_s {
        push(&["--series-s"]);
    }
    if !s.dlss {
        push(&["--no-dlss"]);
    } else if !s.dlss_mode.is_empty() {
        push(&["--dlss", &s.dlss_mode]);
    }
    if s.fsr_frame_gen {
        // One frame generator or the other: the start drops DLSS's for it.
        push(&["--fsr-frame-gen"]);
    } else if s.frame_gen != 0 {
        push(&["--frame-gen", &s.frame_gen.to_string()]);
    }
    if s.ray_tracing {
        push(&["--ray-tracing"]);
    }
    if s.smooth_motion {
        push(&["--smooth-motion"]);
    }
    if !s.precompile {
        push(&["--no-precompile"]);
    } else if s.precompile_all {
        push(&["--precompile-all"]);
    }
    if s.series_x && !s.series_s {
        push(&["--series-x"]);
    }
    if s.quality {
        push(&["--quality"]);
    }
    if !s.resolution.is_empty() && !(s.dlss && !s.dlss_mode.is_empty()) {
        // The start wants it left out with a DLSS mode.
        push(&["--resolution", &s.resolution]);
    }
    if !s.aspect.is_empty() {
        push(&["--aspect", &s.aspect]);
        if !s.present_scale.is_empty() {
            push(&["--present-scale", &s.present_scale]);
        }
    }
    if !s.adapter.is_empty() {
        push(&["--adapter", &s.adapter]);
    }
    if s.capture {
        push(&["--capture"]);
    }
    if s.log {
        push(&["--log"]);
    }
    args
}

/// The settings file BobsVI's starts apply (profiles\bobsvi.txt as --settings-file), when it is there. Launcher.bat
/// sets BOBSVI_PLAIN=1 to start without it.
pub fn brand_settings_file(repo: &Path) -> Option<PathBuf> {
    if std::env::var("BOBSVI_PLAIN").is_ok_and(|v| v.trim() == "1") {
        return None;
    }
    let path = repo.join("profiles").join("bobsvi.txt");
    path.is_file().then_some(path)
}

/// Whether the play build is there (Cargo.toml's `play` profile: thin LTO, one code generation unit).
pub fn play_built(repo: &Path) -> bool {
    repo.join("d3d12").join("target").join("play").join("bobsvi-runtime.exe").is_file()
}

/// The build BobsVI's starts run: play once it is built, else none named (diag). The turbo build is not taken on its
/// own: it made no frame shorter than play's on the PC it was made for (docs/bobsvi.md), and one left from older code
/// would win over a play build made since.
pub fn brand_build(repo: &Path) -> Option<&'static str> {
    play_built(repo).then_some("play")
}

/// The arguments PLAY gives `bobsvi play`. Err when the game folder is not set.
pub fn play_args(s: &Settings, settings_file: Option<&Path>, build: Option<&str>) -> Result<Vec<String>, String> {
    let game = s.game_dir.trim();
    if game.is_empty() {
        return Err("Choose the game folder in Settings first.".into());
    }
    let mut args = vec!["play".to_owned(), "--game".to_owned(), game.to_owned()];
    if !s.data_dir.trim().is_empty() {
        args.extend(["--data".to_owned(), s.data_dir.trim().to_owned()]);
    }
    if let Some(file) = settings_file {
        args.extend(["--settings-file".to_owned(), file.display().to_string()]);
    }
    if let Some(build) = build {
        args.extend(["--build".to_owned(), build.to_owned()]);
    }
    args.extend(switch_args(s));
    Ok(args)
}

/// The arguments of a Tools button: `check` (installs nothing; with the game folder it also checks), `get_dlss`,
/// `build` and `build_play`.
pub fn tool_args(name: &str, game: &str) -> Result<Vec<String>, String> {
    let words: &[&str] = match name {
        "check" => &["setup", "--check-only"],
        "get_dlss" => &["get-dlss"],
        "build" => &["build"],
        "build_play" => &["build", "--profile", "play"],
        _ => return Err(format!("unknown tool {name}")),
    };
    let mut args: Vec<String> = words.iter().map(|w| w.to_string()).collect();
    if name == "check" && !game.trim().is_empty() {
        args.extend(["--game".to_owned(), game.trim().to_owned()]);
    }
    Ok(args)
}

/// Whether the build PLAY falls back to (d3d12\target\diag\bobsvi-runtime.exe) is there.
pub fn runtime_built(repo: &Path) -> bool {
    repo.join("d3d12").join("target").join("diag").join("bobsvi-runtime.exe").is_file()
}

/// The state shown after a line of output (a heuristic over the start's own messages).
pub fn state_for_line(state: &str, line: &str) -> String {
    let text = line.trim();
    if text.contains("Building the layer") || text.starts_with("Compiling ") {
        return "Building the runtime".into();
    }
    if text.contains("Precompiling") {
        return "Preparing shaders".into();
    }
    if state == "Preparing shaders" && !text.is_empty() && !line.starts_with(' ') {
        return "Running".into();
    }
    if text.starts_with("Series ") && text.contains("F1 in the game") {
        return if state != "Starting" { "Running".into() } else { state.into() };
    }
    state.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_game() -> Settings {
        Settings { game_dir: "D:/Games/GTA".into(), ..Settings::default() }
    }

    #[test]
    fn round_trip_and_line_endings() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("sub").join("launcher.json");
        let s = Settings { dlss: false, resolution: "1080".into(), data_dir: "E:/d".into(), ..with_game() };
        save(&s, &path).unwrap();
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.contains(&b'\r'));
        assert!(raw.ends_with(b"}\n"));
        let loaded = load(&path);
        assert!(!loaded.dlss);
        assert_eq!((loaded.resolution.as_str(), loaded.data_dir.as_str()), ("1080", "E:/d"));
    }

    #[test]
    fn the_python_launchers_file_reads_back_the_same() {
        // What bobsvi_launcher.py's save_settings writes, byte for byte.
        let python = "{\n  \"game_dir\": \"C:\\\\Games\\\\GTA6\",\n  \"data_dir\": \"\",\n  \"mods_dir\": \"\",\n  \"dlss\": true,\n  \"ray_tracing\": false,\n  \"smooth_motion\": false,\n  \"precompile\": true,\n  \"precompile_all\": false,\n  \"series_x\": false,\n  \"quality\": false,\n  \"resolution\": \"\",\n  \"capture\": false,\n  \"log\": true,\n  \"series_s\": true,\n  \"dlss_mode\": \"\",\n  \"frame_gen\": 0,\n  \"fsr_frame_gen\": true,\n  \"aspect\": \"\",\n  \"present_scale\": \"\",\n  \"adapter\": \"\",\n  \"background\": \"\"\n}\n";
        let s = normalise(&json::parse(python).unwrap());
        assert_eq!(s.game_dir, r"C:\Games\GTA6");
        assert!(s.log && s.series_s && s.fsr_frame_gen);
        assert_eq!(json::to_pretty(&s.to_json()) + "\n", python);
    }

    #[test]
    fn missing_or_broken_file_gives_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(&tmp.path().join("none.json")), Settings::default());
        let bad = tmp.path().join("bad.json");
        std::fs::write(&bad, "{not json").unwrap();
        assert_eq!(load(&bad), Settings::default());
    }

    #[test]
    fn wrong_types_and_unknown_keys_are_dropped() {
        let got = normalise(&json::parse(r#"{"dlss": "yes", "resolution": "999", "game_dir": 5, "extra": 1, "log": true}"#).unwrap());
        assert!(got.dlss);
        assert_eq!(got.resolution, "");
        assert_eq!(got.game_dir, "");
        assert!(got.log);
        assert_eq!(normalise(&json::parse("[1]").unwrap()), Settings::default());
        let got = normalise(&json::parse(r#"{"frame_gen": false, "dlss_mode": "max", "aspect": "21:9; calc", "adapter": "a\"b", "present_scale": "fill", "series_s": true, "series_x": true}"#).unwrap());
        assert_eq!((got.frame_gen, got.dlss_mode.as_str(), got.aspect.as_str(), got.adapter.as_str(), got.present_scale.as_str()), (0, "", "", "", ""));
        assert_eq!((got.series_s, got.series_x), (true, false));
        let kept = normalise(&json::parse(r##"{"frame_gen": 4, "dlss_mode": "ultra", "aspect": " auto ", "adapter": "#1"}"##).unwrap());
        assert_eq!((kept.frame_gen, kept.dlss_mode.as_str(), kept.aspect.as_str(), kept.adapter.as_str()), (4, "ultra", "auto", "#1"));
        assert_eq!(normalise(&json::parse(r#"{"frame_gen": 2.0}"#).unwrap()).frame_gen, 0);
    }

    #[test]
    fn patterns() {
        for ok in ["auto", "21:9", "32:9", "16x9", "2.39/1", "1.5"] {
            assert!(aspect_ok(ok), "{ok}");
        }
        for bad in ["", "21:", ":9", "21:9:1", "1.:2", "wide", "21:9; calc"] {
            assert!(!aspect_ok(bad), "{bad}");
        }
        assert!(adapter_ok("NVIDIA GeForce RTX 3080 (2)") && adapter_ok("#1") && adapter_ok(""));
        assert!(!adapter_ok("a\"b") && !adapter_ok(&"x".repeat(65)));
    }

    #[test]
    fn default_command() {
        let args = play_args(&with_game(), None, None).unwrap();
        assert_eq!(args, ["play", "--game", "D:/Games/GTA"]);
        assert!(play_args(&Settings { game_dir: "  ".into(), ..Settings::default() }, None, None).is_err());
    }

    #[test]
    fn every_option_maps_to_its_switch() {
        let s = Settings {
            data_dir: "E:/d".into(),
            dlss: false,
            ray_tracing: true,
            smooth_motion: true,
            precompile: false,
            series_x: true,
            quality: true,
            resolution: "1440".into(),
            capture: true,
            log: true,
            ..with_game()
        };
        assert_eq!(
            play_args(&s, None, None).unwrap()[1..],
            ["--game", "D:/Games/GTA", "--data", "E:/d", "--no-dlss", "--ray-tracing", "--smooth-motion", "--no-precompile", "--series-x", "--quality", "--resolution", "1440", "--capture", "--log"]
        );
    }

    #[test]
    fn the_newer_switches() {
        let s = Settings {
            series_s: true,
            series_x: true,
            dlss_mode: "balanced".into(),
            frame_gen: 3,
            resolution: "1080".into(),
            aspect: "21:9".into(),
            present_scale: "stretch".into(),
            adapter: "5070".into(),
            ..with_game()
        };
        // Series S wins over Series X, and --resolution is left out with a DLSS mode.
        assert_eq!(switch_args(&s), ["--series-s", "--dlss", "balanced", "--frame-gen", "3", "--aspect", "21:9", "--present-scale", "stretch", "--adapter", "5070"]);
        let s = Settings { dlss: false, dlss_mode: "quality".into(), resolution: "1080".into(), ..with_game() };
        assert_eq!(switch_args(&s), ["--no-dlss", "--resolution", "1080"]);
        assert!(switch_args(&Settings { present_scale: "stretch".into(), ..with_game() }).is_empty());
        let fsr = switch_args(&Settings { fsr_frame_gen: true, frame_gen: 2, ..with_game() });
        assert!(fsr.contains(&"--fsr-frame-gen".to_owned()) && !fsr.contains(&"--frame-gen".to_owned()));
        let off = switch_args(&Settings { precompile: false, precompile_all: true, ..with_game() });
        assert!(off.contains(&"--no-precompile".to_owned()) && !off.contains(&"--precompile-all".to_owned()));
    }

    #[test]
    fn profile_and_frame_choices_round_trip() {
        for profile in PROFILES {
            let mut s = Settings { series_x: true, ..with_game() };
            s.set_profile(profile);
            assert_eq!(s.clone().normalised().profile(), profile);
        }
        for choice in FRAME_CHOICES {
            let mut s = Settings { frame_gen: 3, fsr_frame_gen: true, ..with_game() };
            s.set_frames(choice);
            assert_eq!(s.normalised().frames(), choice);
        }
        let mut s = Settings { frame_gen: 2, ..with_game() };
        s.set_frames("nonsense");
        assert_eq!(s.frame_gen, 0);
    }

    #[test]
    fn bobsvi_settings_file_and_build() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path();
        assert_eq!(brand_settings_file(repo), None);
        assert_eq!(brand_build(repo), None);
        std::fs::create_dir_all(repo.join("profiles")).unwrap();
        std::fs::write(repo.join("profiles").join("bobsvi.txt"), "BOBSVI_X=1\n").unwrap();
        assert_eq!(brand_settings_file(repo), Some(repo.join("profiles").join("bobsvi.txt")));
        let play = repo.join("d3d12").join("target").join("play");
        std::fs::create_dir_all(&play).unwrap();
        std::fs::write(play.join("bobsvi-runtime.exe"), b"").unwrap();
        assert_eq!(brand_build(repo), Some("play"));
        // A turbo build is never taken on its own.
        let turbo = repo.join("d3d12").join("target").join("turbo");
        std::fs::create_dir_all(&turbo).unwrap();
        std::fs::write(turbo.join("bobsvi-runtime.exe"), b"").unwrap();
        assert_eq!(brand_build(repo), Some("play"));
        let file = repo.join("profiles").join("bobsvi.txt");
        let args = play_args(&with_game(), Some(&file), Some("play")).unwrap();
        assert_eq!(args[3..7], ["--settings-file", &file.display().to_string(), "--build", "play"]);
    }

    #[test]
    fn the_real_profile_file_is_lines_of_settings() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("..");
        let text = std::fs::read_to_string(repo.join("profiles").join("bobsvi.txt")).unwrap();
        let lines: Vec<&str> = text.lines().map(|l| l.split('#').next().unwrap_or("").trim()).filter(|l| !l.is_empty()).collect();
        assert!(!lines.is_empty());
        for line in lines {
            let (name, value) = line.split_once('=').unwrap();
            assert!(name.starts_with("BOBSVI_") && name["BOBSVI_".len()..].bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'), "{line}");
            assert!(!value.contains(char::is_whitespace), "{line}");
        }
    }

    #[test]
    fn tools() {
        assert_eq!(tool_args("check", "").unwrap(), ["setup", "--check-only"]);
        assert_eq!(tool_args("check", " G ").unwrap(), ["setup", "--check-only", "--game", "G"]);
        assert_eq!(tool_args("get_dlss", "").unwrap(), ["get-dlss"]);
        assert_eq!(tool_args("build", "").unwrap(), ["build"]);
        assert_eq!(tool_args("build_play", "").unwrap(), ["build", "--profile", "play"]);
        assert!(tool_args("nope", "").is_err());
    }

    #[test]
    fn state_follows_the_starts_messages() {
        let mut state = "Starting".to_owned();
        for (line, want) in [
            ("Series S, 720p. F1 in the game: settings.\n", "Starting"),
            ("Precompiling shaders (minutes) ...\n", "Preparing shaders"),
            ("  1000 shaders\n", "Preparing shaders"),
            ("log: x.log\n", "Running"),
        ] {
            state = state_for_line(&state, line);
            assert_eq!(state, want, "{line}");
        }
        assert_eq!(state_for_line("Starting", "Building the layer (a few minutes) ...\n"), "Building the runtime");
    }

    #[test]
    fn game_folder_check() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_str().unwrap().to_owned();
        assert!(!game_exe_present(&dir));
        std::fs::write(tmp.path().join(EXPECTED_EXE), b"").unwrap();
        assert!(game_exe_present(&dir));
        assert!(!game_exe_present(""));
    }
}
