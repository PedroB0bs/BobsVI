//! `bobsvi play`: scripts\play-d3d12.ps1 and d3d12\scripts\play-nvidia.ps1 in one. This file decides the start (the
//! build, the BOBSVI_* settings, the F1 menu's saved values against the command line); start.rs carries it out.
//!
//! `--game <dir>` is play-d3d12.ps1: the Series X profile unless `--series-s`, its title's own dynamic resolution from
//! 1080 lines (`--lowest 1080`) unless a height or DLSS is asked for, the caches and saves under `--data`, the
//! settings file, and the fallback from a build that is not there. `--exe <file>` is play-nvidia.ps1 started by itself
//! (Series S unless `--series-x`, nothing of the above), kept for comparing with that script.
//!
//! The last choice wins, one setting at a time: an option typed for this start wins over the F1 menu's saved value
//! of what it sets (and the menu file drops that value); every other setting keeps the menu's, which was chosen after
//! the defaults. The settings file and `--more` win over the menu too. A start the menu's SAVE AND RESTART made
//! (`--menu-restart`) replays the options of the start before, so there the menu's values win: they were chosen
//! after them.
//!
//! Every check of the machine goes through `Host`, so the rules are tested without a game, a card or a build.

use std::path::{Path, PathBuf};

use crate::psmap::{PsMap, format_scale, ieq, opt_eq, round1_text, round_even, text_lines};
use crate::repo::Repo;

pub const TITLE_EXE: &str = "game_scarlett_master.exe";
const GB: u64 = 1 << 30;
/// Separates BOBSVI_MENU_ARGS' arguments: the runtime splits on it, so no quoting is needed.
pub const ARG_SEPARATOR: char = '\u{1f}';

#[derive(clap::Args, Clone, Debug, Default)]
pub struct PlayArgs {
    /// The folder with game_scarlett_master.exe (play-d3d12.ps1).
    #[arg(long, value_name = "DIR", conflicts_with = "exe", required_unless_present = "exe")]
    pub game: Option<PathBuf>,
    /// The title's executable, as play-nvidia.ps1 -Exe: Series S by default, no data folder or fallbacks of its own.
    #[arg(long, value_name = "FILE")]
    pub exe: Option<PathBuf>,
    /// Caches and saves (default %LOCALAPPDATA%\BobsVI\d3d12). With --game.
    #[arg(long, value_name = "DIR")]
    pub data: Option<PathBuf>,
    /// The Series X profile (the default with --game).
    #[arg(long)]
    pub series_x: bool,
    /// The lighter Series S profile: the game renders 720 lines, DLSS takes them to 1080. With --game.
    #[arg(long)]
    pub series_s: bool,
    /// Fewer stretched or jumping bodies, slower (relay stage 1, no card steps).
    #[arg(long)]
    pub quality: bool,
    /// The game renders at this height and its own upscaler does the rest: 2160, 1440, 1080, 720, 540 or 480.
    #[arg(long, value_parser = parse_resolution, value_name = "HEIGHT")]
    pub resolution: Option<String>,
    /// The lowest height of the title's own dynamic resolution: 1440, 1080, 720, 540 or 480.
    #[arg(long, value_parser = parse_lowest, value_name = "HEIGHT")]
    pub lowest: Option<String>,
    /// DLSS makes the output: quality, balanced, performance or ultra. Leave --resolution and --lowest out with it.
    #[arg(long, value_parser = parse_dlss, value_name = "MODE")]
    pub dlss: Option<String>,
    /// DLSS frame generation: 2 shows twice the frames rendered (up to 6 where the card does more); 0 is not set.
    #[arg(long, value_parser = parse_frame_gen, value_name = "N")]
    pub frame_gen: Option<u32>,
    /// No DLSS frame generation at all.
    #[arg(long)]
    pub no_frame_gen: bool,
    /// The game's own motion blur (left out by default: at this frame rate it smears in blocks on turns).
    #[arg(long)]
    pub motion_blur: bool,
    /// AMD's FSR 3 frame generation instead (2x), for cards without DLSS frame generation (RTX 20 and 30).
    #[arg(long)]
    pub fsr_frame_gen: bool,
    /// The folder with AMD's two FidelityFX DLLs, if not d3d12\amd-sdk\FidelityFX\bin.
    #[arg(long = "fidelityfx-dir", value_name = "DIR")]
    pub fidelityfx_dir: Option<String>,
    /// The game's window borderless over its whole monitor (Alt+Enter switches while it runs).
    #[arg(long)]
    pub fullscreen: bool,
    /// The window's shape: 21:9, 32:9, 16:9, W:H or auto. The game still draws 16:9.
    #[arg(long, value_parser = parse_aspect, value_name = "SHAPE")]
    pub aspect: Option<String>,
    /// fit (the 16:9 picture centred, the default with --aspect) or stretch.
    #[arg(long, value_parser = parse_present_scale, value_name = "HOW")]
    pub present_scale: Option<String>,
    /// On a PC with more than one card: part of its name (5060) or its index (#1).
    #[arg(long, value_name = "CARD")]
    pub adapter: Option<String>,
    /// Another setting, BOBSVI_NAME=value (repeatable). It wins over the settings file and the F1 menu.
    #[arg(long = "more", value_name = "NAME=VALUE", value_parser = parse_more)]
    pub more: Vec<(String, String)>,
    /// A file of BOBSVI_NAME=value lines (# starts a comment), applied like --more (profiles\bobsvi.txt is BobsVI's).
    #[arg(long, value_name = "FILE")]
    pub settings_file: Option<PathBuf>,
    /// diag (the default), play, pgo, turbo or release. With --game a build that is not there falls back.
    #[arg(long, value_parser = parse_build, value_name = "BUILD")]
    pub build: Option<String>,
    /// Builds the diag build again first. With --game.
    #[arg(long)]
    pub rebuild: bool,
    /// Starts bobsvi_sm.exe, the copy NVIDIA's Smooth Motion profile is set for. With --game.
    #[arg(long)]
    pub smooth_motion: bool,
    /// Runs bobsvi-runtime.exe itself (the default with --game).
    #[arg(long)]
    pub no_smooth_motion: bool,
    /// The picture is stretched instead of going through DLSS.
    #[arg(long)]
    pub no_dlss: bool,
    /// The title's real ray tracing (slower; shaders build for minutes the first time).
    #[arg(long)]
    pub ray_tracing: bool,
    /// F9 in the game saves that frame and the pictures it drew.
    #[arg(long)]
    pub capture: bool,
    /// Starts at once: no shader and pipeline precompile before the title.
    #[arg(long)]
    pub no_precompile: bool,
    /// Precompiles every pipeline earlier runs created, not only those drawn with (an hour or more the first time).
    #[arg(long)]
    pub precompile_all: bool,
    /// The runtime's log goes to a file under %LOCALAPPDATA%\BobsVI\logs.
    #[arg(long)]
    pub log: bool,
    /// Prints the settings this start would run with and stops: nothing is built, written or started.
    #[arg(long)]
    pub dry_run: bool,
    /// A folder of your own pictures for the keyboard-and-mouse button prompts.
    #[arg(long, value_name = "DIR")]
    pub pc_glyphs: Option<PathBuf>,
    /// The folder with nvngx_dlss.dll, if not d3d12\nvidia-sdk\DLSS\lib\Windows_x86_64\rel.
    #[arg(long, value_name = "DIR")]
    pub dlss_dir: Option<String>,
    /// The folder with sl.interposer.dll, if not d3d12\nvidia-sdk\Streamline\bin\x64.
    #[arg(long, value_name = "DIR")]
    pub streamline_dir: Option<String>,
    /// Maximum MiB of title memory windows in CPU-mapped VRAM (0 turns them off).
    #[arg(long = "windows-bar-mb", value_name = "MB")]
    pub windows_bar_mb: Option<u32>,
    /// Set by the F1 menu's SAVE AND RESTART: waits 3 s for the old run to end, and the menu's values win.
    #[arg(long)]
    pub menu_restart: bool,
}

fn one_of(value: &str, choices: &[&str]) -> Result<String, String> {
    let lower = value.to_lowercase();
    if choices.contains(&lower.as_str()) { Ok(lower) } else { Err(format!("one of {}", choices.join(", "))) }
}

fn parse_resolution(v: &str) -> Result<String, String> {
    one_of(v, &["2160", "1440", "1080", "720", "540", "480"])
}

fn parse_lowest(v: &str) -> Result<String, String> {
    one_of(v, &["1440", "1080", "720", "540", "480"])
}

fn parse_dlss(v: &str) -> Result<String, String> {
    one_of(v, &["quality", "balanced", "performance", "ultra"])
}

fn parse_present_scale(v: &str) -> Result<String, String> {
    one_of(v, &["fit", "stretch"])
}

fn parse_build(v: &str) -> Result<String, String> {
    one_of(v, &["diag", "play", "pgo", "turbo", "release"])
}

fn parse_frame_gen(v: &str) -> Result<u32, String> {
    match v.trim().parse::<u32>() {
        Ok(n) if n == 0 || (2..=6).contains(&n) => Ok(n),
        _ => Err("0, 2, 3, 4, 5 or 6".into()),
    }
}

fn parse_aspect(v: &str) -> Result<String, String> {
    if crate::launcher::aspect_ok(&v.to_lowercase()) {
        Ok(v.to_owned())
    } else {
        Err("21:9, 32:9, 16:9, W:H (or WxH, W/H) or auto".into())
    }
}

fn parse_more(v: &str) -> Result<(String, String), String> {
    match v.split_once('=') {
        Some((name, value)) if !name.trim().is_empty() => Ok((name.trim().to_owned(), value.to_owned())),
        _ => Err("NAME=VALUE".into()),
    }
}

/// What a start asks of the machine, and the few changes the scripts made before their dry run stopped. The real
/// one is in start.rs; the tests' one is a table.
pub trait Host {
    fn exists(&self, path: &Path) -> bool;
    fn read(&self, path: &Path) -> Option<String>;
    /// An environment variable of this process, None when unset or empty.
    fn env(&self, name: &str) -> Option<String>;
    fn vram(&self) -> u64;
    fn ram(&self) -> u64;
    /// The display adapters' names, joined by ';'.
    fn cards(&self) -> String;
    fn windows_build(&self) -> u32;
    fn cargo(&self) -> bool;
    fn elevated(&self) -> bool;
    fn local_app_data(&self) -> PathBuf;
    fn say(&mut self, line: &str);
    /// `bobsvi build --profile <profile>`; the exit code. Never called in a dry run.
    fn build(&mut self, profile: &str) -> i32;
    /// Copies a folder's files into another (made when missing). Never called in a dry run.
    fn copy_dir(&mut self, from: &Path, to: &Path) -> Result<(), String>;
    /// Replaces a file with this text (through a temporary file). Never called in a dry run.
    fn replace_file(&mut self, path: &Path, text: &str) -> Result<(), String>;
    /// Makes folders. Never called in a dry run.
    fn make_dirs(&mut self, dirs: &[PathBuf]);
}

/// The start, decided: what start.rs carries out (or prints, in a dry run).
#[derive(Clone, Debug)]
pub struct Plan {
    /// The BOBSVI_* settings the runtime starts with.
    pub settings: PsMap,
    /// Environment set before the settings: the game, cache and data folders, the pgo record's file name.
    pub extra_env: Vec<(String, String)>,
    pub console: String,
    pub smooth: bool,
    /// target\<build>\bobsvi-runtime.exe.
    pub runtime_exe: PathBuf,
    /// The title's executable.
    pub exe: PathBuf,
    /// The build that runs, after the fallbacks (runtime_exe names its folder; the tests check it).
    #[cfg_attr(not(test), allow(dead_code))]
    pub build: String,
    pub dry_run: bool,
    pub no_precompile: bool,
    pub precompile_all: bool,
    pub capture: bool,
    pub log: bool,
    pub pc_glyphs: Option<PathBuf>,
}

/// play-nvidia.ps1's parameters, as play-d3d12.ps1 hands them over (or as typed, with --exe).
#[derive(Clone, Debug, Default)]
struct Nv {
    exe: PathBuf,
    no_smooth_motion: bool,
    no_dlss: bool,
    series_x: bool,
    quality: bool,
    ray_tracing: bool,
    resolution: Option<String>,
    lowest: Option<String>,
    dlss: Option<String>,
    frame_gen: u32,
    no_frame_gen: bool,
    motion_blur: bool,
    fsr_frame_gen: bool,
    fidelityfx_dir: Option<String>,
    fullscreen: bool,
    aspect: Option<String>,
    present_scale: Option<String>,
    adapter: Option<String>,
    build: String,
    dlss_dir: Option<String>,
    streamline_dir: Option<String>,
    no_precompile: bool,
    precompile_all: bool,
    log: bool,
    capture: bool,
    more: PsMap,
    pc_glyphs: Option<PathBuf>,
    windows_bar_mb: Option<u32>,
    dry_run: bool,
    /// The options typed for this start, by play-nvidia.ps1's names (-Typed).
    typed: Vec<&'static str>,
    menu_restart: bool,
}

/// The settings each typed option makes; an option not listed makes none the F1 menu holds.
fn switch_settings(name: &str) -> &'static [&'static str] {
    const SCALE: &[&str] = &[
        "BOBSVI_RENDER_SCALE",
        "BOBSVI_RENDER_SCALE_MIN",
        "BOBSVI_OWN_UPSCALER",
        "BOBSVI_UPSCALE",
        "BOBSVI_FSR_UPSCALER",
        "BOBSVI_OUTPUT",
    ];
    match name {
        "SeriesX" => &["BOBSVI_MENU_CONSOLE"],
        "NoSmoothMotion" => &["BOBSVI_MENU_SMOOTH_MOTION"],
        "Resolution" | "Lowest" => SCALE,
        "Dlss" => &[
            "BOBSVI_RENDER_SCALE",
            "BOBSVI_RENDER_SCALE_MIN",
            "BOBSVI_UPSCALE",
            "BOBSVI_OWN_UPSCALER",
            "BOBSVI_FSR_UPSCALER",
            "BOBSVI_OUTPUT",
        ],
        "NoDlss" => &["BOBSVI_UPSCALE"],
        // DLSS's and FSR 3's frame generation are one choice (never both): a typed one replaces the menu's other.
        "FrameGen" => &["BOBSVI_FRAME_GEN", "BOBSVI_FSR_FRAMEGEN"],
        "NoFrameGen" => &["BOBSVI_FRAME_GEN"],
        "FsrFrameGen" => &["BOBSVI_FSR_FRAMEGEN", "BOBSVI_FRAME_GEN"],
        "Fullscreen" => &["BOBSVI_FULLSCREEN"],
        "Aspect" => &["BOBSVI_ASPECT"],
        "PresentScale" => &["BOBSVI_PRESENT_SCALE"],
        "Adapter" => &["BOBSVI_ADAPTER"],
        "RayTracing" => &["BOBSVI_BVH_BUILDER", "BOBSVI_AMBIENT"],
        "Quality" => &["BOBSVI_RELAY", "BOBSVI_CARD_STEPS"],
        _ => &[],
    }
}

/// The options typed, by the scripts' names (`$PSBoundParameters.Keys`, with play-d3d12.ps1's -SeriesS and
/// -SmoothMotion as the console's and Smooth Motion's switches).
fn typed_names(a: &PlayArgs) -> Vec<&'static str> {
    let mut typed = Vec::new();
    let mut add = |on: bool, name: &'static str| {
        if on {
            typed.push(name);
        }
    };
    add(a.series_x || a.series_s, "SeriesX");
    add(a.smooth_motion || a.no_smooth_motion, "NoSmoothMotion");
    add(a.quality, "Quality");
    add(a.resolution.is_some(), "Resolution");
    add(a.lowest.is_some(), "Lowest");
    add(a.dlss.is_some(), "Dlss");
    add(a.frame_gen.is_some(), "FrameGen");
    add(a.no_frame_gen, "NoFrameGen");
    add(a.motion_blur, "MotionBlur");
    add(a.fsr_frame_gen, "FsrFrameGen");
    add(a.fullscreen, "Fullscreen");
    add(a.aspect.is_some(), "Aspect");
    add(a.present_scale.is_some(), "PresentScale");
    add(a.adapter.is_some(), "Adapter");
    add(a.no_dlss, "NoDlss");
    add(a.ray_tracing, "RayTracing");
    add(a.capture, "Capture");
    add(a.no_precompile, "NoPrecompile");
    add(a.precompile_all, "PrecompileAll");
    add(a.log, "Log");
    typed
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// A settings file's line, comment taken off and trimmed: `^(BOBSVI_[A-Z0-9_]+)\s*=\s*(.*)$`, case ignored.
fn profile_line(text: &str) -> Option<(String, &str)> {
    let (name, rest) = settings_name(text)?;
    let rest = rest.trim_start().strip_prefix('=')?;
    Some((name, rest.trim_start()))
}

/// The prefix of the settings' names under the project's older name (before 2026-12-03), assembled so that a rename
/// script does not rewrite it. A settings file written then still reads: its names are taken as the BOBSVI_ ones.
const OLDER_PREFIX: &str = concat!("LEON", "IDA_");

/// A BOBSVI_NAME at the start of `text` (letters of either case, digits, underscores), and what follows it. A name
/// under the older prefix comes back as the BOBSVI_ one.
fn settings_name(text: &str) -> Option<(String, &str)> {
    for (prefix, now) in [("BOBSVI_", None), (OLDER_PREFIX, Some("BOBSVI_"))] {
        let n = prefix.len();
        if text.len() <= n || !text.is_char_boundary(n) || !text[..n].eq_ignore_ascii_case(prefix) {
            continue;
        }
        let end = n + text[n..].bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count();
        if end == n {
            return None;
        }
        let name = match now {
            Some(now) => format!("{now}{}", &text[n..end]),
            None => text[..end].to_owned(),
        };
        return Some((name, &text[end..]));
    }
    None
}

/// The F1 menu's file (Read-SettingsFile): `^\s*(BOBSVI_[A-Z0-9_]+)\s*=(.*)$`, the value trimmed; a name given
/// twice keeps its first place and its last value.
pub fn read_menu(text: &str) -> PsMap {
    let mut read = PsMap::new();
    for line in text_lines(text) {
        let Some((name, rest)) = settings_name(line.trim_start()) else { continue };
        if let Some(value) = rest.trim_start().strip_prefix('=') {
            read.set(&name, value.trim());
        }
    }
    read
}

/// The arguments the F1 menu's SAVE AND RESTART starts this exe with again (BOBSVI_MENU_ARGS): `play`, the options
/// this start was given (not the settings they made: play-nvidia.ps1's `$again`), and `--menu-restart`. Paths are
/// made whole, as the restart starts in another folder. The settings file and --more are replayed too (the script
/// let them go, and a restart then lost BobsVI's profile).
pub fn restart_args(a: &PlayArgs, build: &str, repo_given: Option<&Path>) -> Vec<String> {
    let mut args = vec!["play".to_owned()];
    let mut push = |items: &[&str]| args.extend(items.iter().map(|s| s.to_string()));
    let path = |p: &Path| absolute(p).display().to_string();
    if let Some(repo) = repo_given {
        push(&["--repo", &path(repo)]);
    }
    if let Some(game) = &a.game {
        push(&["--game", &path(game)]);
    }
    if let Some(exe) = &a.exe {
        push(&["--exe", &path(exe)]);
    }
    if let Some(data) = &a.data {
        push(&["--data", &path(data)]);
    }
    push(&["--build", build]);
    for (on, flag) in [
        (a.series_s, "--series-s"),
        (a.series_x, "--series-x"),
        (a.smooth_motion, "--smooth-motion"),
        (a.no_smooth_motion, "--no-smooth-motion"),
        (a.motion_blur, "--motion-blur"),
        (a.no_dlss, "--no-dlss"),
        (a.no_frame_gen, "--no-frame-gen"),
        (a.quality, "--quality"),
        (a.ray_tracing, "--ray-tracing"),
        (a.fsr_frame_gen, "--fsr-frame-gen"),
        (a.no_precompile, "--no-precompile"),
        (a.precompile_all, "--precompile-all"),
        (a.log, "--log"),
        (a.capture, "--capture"),
        (a.fullscreen, "--fullscreen"),
    ] {
        if on {
            push(&[flag]);
        }
    }
    let frame_gen = a.frame_gen.map(|n| n.to_string());
    let windows_bar = a.windows_bar_mb.map(|n| n.to_string());
    for (value, flag) in [
        (a.resolution.as_deref(), "--resolution"),
        (a.lowest.as_deref(), "--lowest"),
        (a.dlss.as_deref(), "--dlss"),
        (frame_gen.as_deref(), "--frame-gen"),
        (a.aspect.as_deref(), "--aspect"),
        (a.present_scale.as_deref(), "--present-scale"),
        (a.adapter.as_deref(), "--adapter"),
        (a.dlss_dir.as_deref(), "--dlss-dir"),
        (a.streamline_dir.as_deref(), "--streamline-dir"),
        (a.fidelityfx_dir.as_deref(), "--fidelityfx-dir"),
        (windows_bar.as_deref(), "--windows-bar-mb"),
    ] {
        // The runtime drops empty arguments, so an empty value is left out with its option.
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            push(&[flag, value]);
        }
    }
    if let Some(file) = &a.settings_file {
        push(&["--settings-file", &path(file)]);
    }
    if let Some(dir) = &a.pc_glyphs {
        push(&["--pc-glyphs", &path(dir)]);
    }
    for (name, value) in &a.more {
        push(&["--more", &format!("{name}={value}")]);
    }
    push(&["--menu-restart"]);
    args
}

/// play-d3d12.ps1: the title, the build's fallback, the data folder, the settings file, and play-nvidia.ps1's
/// parameters with the Series X default.
fn from_game(a: &PlayArgs, game: &Path, repo: &Repo, host: &mut dyn Host, extra_env: &mut Vec<(String, String)>) -> Result<Nv, i32> {
    let title = game.join(TITLE_EXE);
    if !host.exists(&title) {
        host.say(&format!("missing: {}", title.display()));
        return Err(1);
    }
    // The play build is never made here (it takes far longer than a start should): without it, diag runs.
    let mut build = a.build.clone().unwrap_or_else(|| "diag".into());
    if build == "turbo" && !host.exists(&repo.runtime_exe("turbo")) {
        host.say(
            "No turbo build yet (bobsvi build --profile pgo, one start of it with --build pgo, then --profile turbo; docs\\bobsvi.md): this start runs the play build.",
        );
        build = "play".into();
    }
    if build == "pgo" && !host.exists(&repo.runtime_exe("pgo")) {
        host.say("No pgo build yet (bobsvi build --profile pgo): this start runs the play build.");
        build = "play".into();
    }
    if build == "play" && !host.exists(&repo.runtime_exe("play")) {
        host.say("No play build yet (bobsvi build --profile play, or the launcher's Tools page makes it): this start runs the diag build.");
        build = "diag".into();
    }
    // NVIDIA's driver keeps the shader cache of a program run as administrator in another folder than a normal
    // start's: what one kind of start compiled, the other compiles again in the game.
    if host.elevated() {
        host.say(
            "WARNING: Started as administrator: NVIDIA's shader cache is then kept in another folder, and shaders made in normal starts are compiled again while the game runs (frames of seconds). Close this and open the launcher with a plain double-click.",
        );
    }
    if !a.dry_run && (a.rebuild || !host.exists(&repo.runtime_exe("diag"))) {
        if !host.cargo() {
            host.say("The runtime is not built yet, and building it needs Rust and Visual Studio's C++ build tools. `bobsvi setup` checks this PC and installs them.");
            return Err(1);
        }
        let code = host.build("diag");
        if code != 0 {
            host.say(&format!("cargo build failed ({code})"));
            return Err(1);
        }
    }
    // A shader cache of its own: one filled before the renderer changed (cache\) does not fit its pipelines.
    let data = match &a.data {
        Some(dir) => absolute(dir),
        None => host.local_app_data().join("BobsVI").join("d3d12"),
    };
    if !a.dry_run {
        host.make_dirs(&[data.join("cache-2"), data.join("data")]);
    }
    extra_env.push(("BOBSVI_GAME_DIR".into(), absolute(game).display().to_string()));
    extra_env.push(("BOBSVI_CACHE_DIR".into(), data.join("cache-2").display().to_string()));
    extra_env.push(("BOBSVI_DATA_DIR".into(), data.join("data").display().to_string()));

    let mut more = PsMap::new();
    for (name, value) in &a.more {
        more.set(name, value.clone());
    }
    if let Some(file) = &a.settings_file {
        if !host.exists(file) {
            host.say(&format!("missing: {}", file.display()));
            return Err(1);
        }
        let text = host.read(file).unwrap_or_default();
        let mut from_profile = Vec::new();
        for line in text_lines(&text) {
            let bare = line.split('#').next().unwrap_or("").trim();
            if bare.is_empty() {
                continue;
            }
            let Some((name, value)) = profile_line(bare) else {
                host.say(&format!("{}: not a BOBSVI_NAME=value line: {line}", file.display()));
                return Err(1);
            };
            if !more.contains(&name) {
                more.set(&name, value);
                from_profile.push(format!("{name}={value}"));
            }
        }
        if !from_profile.is_empty() {
            let leaf = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            host.say(&format!("Profile {leaf}: {}", from_profile.join(", ")));
        }
    }
    let pc_glyphs = match &a.pc_glyphs {
        Some(dir) if !host.exists(dir) => {
            host.say(&format!("missing: {}", dir.display()));
            return Err(1);
        }
        Some(dir) => Some(absolute(dir)),
        None => None,
    };
    // The Series X profile is the default (the user's call: 1080p-1440p as on the bigger consoles), from 1080 lines
    // by the title's own dynamic resolution and its own upscaler, unless a height is held (--resolution) or DLSS
    // (which --frame-gen brings with it) makes the output. Nobody typed that default: the menu's choice stands over it.
    let series_x = !a.series_s;
    let frame_gen = a.frame_gen.unwrap_or(0);
    let mut lowest = a.lowest.clone();
    if series_x && a.resolution.is_none() && lowest.is_none() && a.dlss.is_none() && frame_gen == 0 {
        lowest = Some("1080".into());
    }
    Ok(Nv {
        exe: absolute(&title),
        no_smooth_motion: !a.smooth_motion,
        no_dlss: a.no_dlss,
        series_x,
        quality: a.quality,
        ray_tracing: a.ray_tracing,
        resolution: a.resolution.clone(),
        lowest,
        dlss: a.dlss.clone(),
        frame_gen,
        no_frame_gen: a.no_frame_gen,
        motion_blur: a.motion_blur,
        fsr_frame_gen: a.fsr_frame_gen,
        fidelityfx_dir: a.fidelityfx_dir.clone(),
        fullscreen: a.fullscreen,
        aspect: a.aspect.clone(),
        present_scale: a.present_scale.clone(),
        adapter: a.adapter.clone(),
        build,
        dlss_dir: a.dlss_dir.clone(),
        streamline_dir: a.streamline_dir.clone(),
        no_precompile: a.no_precompile,
        precompile_all: a.precompile_all,
        log: a.log,
        capture: a.capture,
        more,
        pc_glyphs,
        windows_bar_mb: a.windows_bar_mb,
        dry_run: a.dry_run,
        typed: typed_names(a),
        menu_restart: a.menu_restart,
    })
}

/// play-nvidia.ps1 started by itself (--exe).
fn from_exe(a: &PlayArgs, exe: &Path, host: &mut dyn Host) -> Result<Nv, i32> {
    if a.data.is_some() || a.series_s || a.smooth_motion || a.rebuild {
        host.say("--data, --series-s, --smooth-motion and --rebuild go with --game (play-d3d12.ps1's options).");
        return Err(1);
    }
    let mut more = PsMap::new();
    for (name, value) in &a.more {
        more.set(name, value.clone());
    }
    if let Some(file) = &a.settings_file {
        // play-nvidia.ps1 has no settings file; the same lines are taken as play-d3d12.ps1 takes them.
        let Some(text) = host.read(file) else {
            host.say(&format!("missing: {}", file.display()));
            return Err(1);
        };
        for line in text_lines(&text) {
            let bare = line.split('#').next().unwrap_or("").trim();
            if bare.is_empty() {
                continue;
            }
            let Some((name, value)) = profile_line(bare) else {
                host.say(&format!("{}: not a BOBSVI_NAME=value line: {line}", file.display()));
                return Err(1);
            };
            if !more.contains(&name) {
                more.set(&name, value);
            }
        }
    }
    Ok(Nv {
        exe: exe.to_path_buf(),
        no_smooth_motion: a.no_smooth_motion,
        no_dlss: a.no_dlss,
        series_x: a.series_x,
        quality: a.quality,
        ray_tracing: a.ray_tracing,
        resolution: a.resolution.clone(),
        lowest: a.lowest.clone(),
        dlss: a.dlss.clone(),
        frame_gen: a.frame_gen.unwrap_or(0),
        no_frame_gen: a.no_frame_gen,
        motion_blur: a.motion_blur,
        fsr_frame_gen: a.fsr_frame_gen,
        fidelityfx_dir: a.fidelityfx_dir.clone(),
        fullscreen: a.fullscreen,
        aspect: a.aspect.clone(),
        present_scale: a.present_scale.clone(),
        adapter: a.adapter.clone(),
        build: a.build.clone().unwrap_or_else(|| "diag".into()),
        dlss_dir: a.dlss_dir.clone(),
        streamline_dir: a.streamline_dir.clone(),
        no_precompile: a.no_precompile,
        precompile_all: a.precompile_all,
        log: a.log,
        capture: a.capture,
        more,
        pc_glyphs: a.pc_glyphs.as_deref().map(absolute),
        windows_bar_mb: a.windows_bar_mb,
        dry_run: a.dry_run,
        typed: typed_names(a),
        menu_restart: a.menu_restart,
    })
}

/// The play set: the settings every start runs with before the options, the menu and the settings file change them.
/// Each was measured (play-nvidia.ps1 kept the runs, dates and numbers beside it; docs/findings.md has more).
const PLAY_SET: &[(&str, &str)] = &[
    // Textures are waited for: one loaded once at the start could stay empty for the run otherwise.
    ("BOBSVI_TEXTURE_NO_WAIT", "0"),
    ("BOBSVI_RELAY", "2"),
    ("BOBSVI_CARD_STEPS", "2"),
    ("BOBSVI_WIDE_BACK", "1"),
    ("BOBSVI_CARD_REHASH_RUNS", "1"),
    ("BOBSVI_JOIN_COPIES", "1"),
    ("BOBSVI_INDIRECT_WINDOW", "1"),
    ("BOBSVI_RELAY_COPY", "1"),
    // Copy-backs caught half-written are fetched again (torn.rs).
    ("BOBSVI_FETCH_CHECK", "1"),
    // An indirect batch stays open past a program only if all it can store goes through views its bind declares
    // (4; 1 ended a batch at every storing program, 2 clamped the culling passes' arguments before they were written
    // and the sea's surface went missing for a frame). Waterside save, RTX 4060 Ti: -2.15 ms a frame standing.
    ("BOBSVI_INDIRECT_BATCH", "4"),
    ("BOBSVI_MAP_THREADS", "1"),
    ("BOBSVI_TITLE_PRIORITIES", "0"),
    // Renderer port #6: the guards' lock shared by the title's write faults (watch.rs). The title's threads waited
    // 76 ms a frame for that lock; with it the frame's median -0.47 ms.
    ("BOBSVI_PORT_GUARD", "1"),
    // The card is not kept awake between submissions: it is 86 to 99 % busy here, and the keep-awake loop took its
    // share of a busy card (+0.4 to +2.1 ms a frame with it). '1' in --more keeps it awake as before.
    ("BOBSVI_CARD_AWAKE", "0"),
    // A title store that faults on a guarded block is done beside the guard and the block stays read-only, instead
    // of two changes of protection (titlewrite.rs): -0.6 to -2.4 ms a frame, nothing missing in the standard moves.
    ("BOBSVI_STORE_BESIDE", "1"),
    // The copy behind an aliased view goes texture to texture, not through a buffer: 2.6 ms shorter frames, the same
    // picture in every frame of the standard moves.
    ("BOBSVI_ALIAS_DIRECT", "1"),
    // Programs translated in the paired form (one host wave of 32 threads for a console wave of 64): the sun's tiled
    // cascade shadows, the decals' tile classification, the opaque temporal resolves, the shadow masks, the lights'
    // clusters, the 22 others the chain gave an approximate form, the decal heap's relocations and the particle
    // emitters whose lane branches hold LDS reads and writes. Each was compared picture against picture (runs d33,
    // d34, d37-d39, pf0, pf1; voidopcode/vilocity add4873, 324fe01, 4244b51).
    ("BOBSVI_PAIRED_FOR", PAIRED_FOR),
    // Memory outside buffers is looked up through windows remembered per thread (shadow.rs quick_windows): -2.4 and
    // -0.9 ms a frame on an RX 6800.
    ("BOBSVI_QUICK_FIND_WINDOWS", "1"),
    // Renderer port 2: the title's descriptor stores tell which slots they wrote (port_descriptors.rs): -3.4 ms.
    ("BOBSVI_PORT_DESCRIPTORS", "1"),
    // A title copy forgets only the copies refreshed ahead that it touches (host.rs title_written_at): -2.2 ms.
    ("BOBSVI_COPY_SCOPED", "1"),
    // The buffer range each host copy covers is kept up to date as its heap slots change: -4.8 and -3.7 ms.
    ("BOBSVI_INDEX_HEAP_SPANS", "1"),
    // The list ahead of each frame recorded by two threads: -0.22 and -0.73 ms on an RTX 4060 Ti.
    ("BOBSVI_AHEAD_SPLIT", "1"),
    // The light stand-in stays on while the rays are off (ambient.rs): without it shade went black and the sky white.
    // Device-removed data: the faulting address only ('light' kept the card 89 % busy against 83).
    ("BOBSVI_SHOW_AFTER", "1"),
    ("BOBSVI_AMBIENT", "0.8"),
    ("BOBSVI_AMBIENT_MOST", "2"),
    ("BOBSVI_D3D12_DRED", "faults"),
    ("BOBSVI_THIN", "1"),
    ("BOBSVI_JOIN_PARTS", "8"),
    ("BOBSVI_UPLOAD_AHEAD", "1"),
    // Six threads translate the title's lists, not eight: the eight stood idle 39 % of their time while the title's
    // threads waited for a core (list\thin.rs): -0.83 and -0.94 ms a frame.
    ("BOBSVI_THIN_THREADS", "6"),
    // A texture whose bytes hashed the same four turns running is hashed one turn in 16 (texture.rs).
    ("BOBSVI_TEXTURE_HASH_BACKOFF", "1"),
    // Fog bounded by 1.5 times the light around; a NaN a shader writes is made 0 before blur and upscaler spread it.
    ("BOBSVI_AMBIENT_AIR", "1.5"),
    ("BOBSVI_NAN_SCRUB", "1"),
    // Reflections no brighter than half the room's light: without rays every glossy texel held the sky (eyes glowed
    // white, floors had an oily white sheen).
    ("BOBSVI_REFLECT_MOST", "0.5"),
    // Glass, particles and dust in a room's air no more than 4 times the light around: white specks otherwise.
    ("BOBSVI_AMBIENT_ALPHA", "4"),
    // The tonemap's programs (PS_Composite*) filter their grading tables linearly: read point-sampled the grading
    // came out in bands. Only those: the title point-samples on purpose elsewhere ('1' is every program, '0' none).
    ("BOBSVI_STATIC_SAMPLERS_LINEAR", "PS_Composite"),
    // Pixel programs keep the console's early depth test (emit/mod.rs).
    ("BOBSVI_EARLY_DEPTH", "1"),
    // A copy at its place in a list into bytes no shader wrote lately is the title's own (host.rs placed_is_titles).
    ("BOBSVI_PLACED_TITLE", "1"),
    // Wait for new shaders rather than skip their draws (each pipeline at most once); the F1 menu's SHADER WAIT MS.
    ("BOBSVI_PIPELINE_WAIT_MS", "10000"),
    // NVIDIA caps the shader-visible view heap at 1,000,000: without more dynamic slots draws are dropped.
    ("BOBSVI_DYNAMIC_SLOTS", "524288"),
    // Every title buffer of 64 KiB and more gets its copy in the card's memory: 120.7 -> 94.7 ms a frame.
    ("BOBSVI_CARD_BUFFERS_MIN_MB", "1"),
    ("BOBSVI_CARD_BUFFERS_MIN_KB", "64"),
    ("BOBSVI_CARD_BUFFERS_MB", "1536"),
    // A small fill of upload memory the title wrote goes on without waiting for flights around it (fill_is_titles).
    ("BOBSVI_FILL_TITLE", "1"),
    // What shaders write into host copies of write-combined title memory is not copied back: the title does not read
    // such memory on the CPU (after trustno1-coder/VIctory-NVIDIA 50c15a1 and 2f81d0c).
    ("BOBSVI_WC_NO_BACK", "1"),
    // The diag build's walk of the whole address space for its "memory map" log line is left out: 1.06 s every 30 s.
    ("BOBSVI_MEMORY_MAP", "0"),
    // The title's physical pages in sections of 16 MiB, not one section per allocation of gigabytes: 105.1 -> 91.7 ms.
    ("BOBSVI_SECTION_MB", "16"),
];

const PAIRED_FOR: &str = "ae0deeafe219c15c,407eca669212d400,18d957e62926ed3e,5e3dd99e0f067aee,57f1b81de55c2842,02384a60fda6f2d0,339d476c267c03c7,39998898c90889b2,c042a10ed3428758,c85cb6bc1cd8e2ad,c80d02ddc38ef279,be6ce5d849d51127,922e1d0ee1e19a85,1f1fbd86759b3da2,0ffd3b911e35e7d0,71883e40620a567a,3c9d23fa83d63d43,4031c6c05fa7ec48,bc76c37f9fa3672b,0a5ecfee6b79e13b,d3e5b737ea7cc150,55d2bce91ec9abcc,f8f712930c606707,40bc5fd052acfdf4,294e7cdd91ebd1f1,b7953a05b189dfc1,a53a7977fe762268,be14e72d86362031,0a5d4f9047b3dce4,8dd8d739047fe557,12b0005a30bc18a9,2620618869072a85,eb9a057a81d18c42,89ed0b981f99573c,b2711644ca5566cc,0903802745985664,ce2378e5e8711aad,136986812880cead,3c196d81eca7ff15,acf14a70f37fb012,f79824724d8e2daf,f0aa2b1e79275592,c4183d3cbee28e8e,2e92491c2ae5472b";

/// The water's transmission family (BOBSVI_WATER_TRANSMISSION=0 in the window's environment drops it).
const WATER_TRANSMISSION: [&str; 5] =
    ["6f225b641c5b0708", "5dc3b25986622949", "926c46bab3b86bd6", "6871d6e4b3ac9a10", "a10179ab7eda0dc3"];
/// The sun's shadow mask where hair is sampled on screen (BOBSVI_HAIR_SHADOW_MASKS=0 drops them).
const HAIR_SHADOW_MASKS: [&str; 2] = ["2889c21328c69e58", "888af37a584acf98"];
/// The motion blur's downsample, four variants: left out, the later passes find no movement and blur nothing.
const MOTION_BLUR: &str = "51e19585b4753814,aaabcd7a8ec90db8,9f3ecb8d133084bf,2a00e6082220d9a5";

/// The render scale of each DLSS mode (rendered lines over output lines; the layer picks DLSS's own mode by it).
fn dlss_scale(mode: &str) -> &'static str {
    match mode {
        "balanced" => "0.6",
        "performance" => "0.5",
        "ultra" => "0.3333",
        _ => "0.6667",
    }
}

/// Decides the start. Err is the exit code of a start that stops here, its reason already said.
pub fn plan(a: &PlayArgs, repo: &Repo, self_exe: &Path, repo_given: Option<&Path>, host: &mut dyn Host) -> Result<Plan, i32> {
    let mut extra_env = Vec::new();
    let nv = match (&a.game, &a.exe) {
        (Some(game), _) => from_game(a, game, repo, host, &mut extra_env)?,
        (None, Some(exe)) => from_exe(a, exe, host)?,
        (None, None) => {
            host.say("--game <folder> (or --exe <file>) is needed.");
            return Err(1);
        }
    };
    let restart = restart_args(a, &nv.build, repo_given);
    nvidia(nv, repo, self_exe, &restart, extra_env, host)
}

/// play-nvidia.ps1.
fn nvidia(
    mut p: Nv,
    repo: &Repo,
    self_exe: &Path,
    restart: &[String],
    mut extra_env: Vec<(String, String)>,
    host: &mut dyn Host,
) -> Result<Plan, i32> {
    let root = &repo.d3d12;
    if !host.exists(&p.exe) {
        host.say(&format!("No {}.", p.exe.display()));
        return Err(1);
    }
    if p.dlss.is_some() && (p.resolution.is_some() || p.lowest.is_some()) {
        host.say("--dlss sets the render height by its mode: leave --resolution and --lowest out with it.");
        return Err(1);
    }
    if p.resolution.is_some() && p.lowest.is_some() {
        host.say("--resolution holds one height, --lowest lets the title pick from a lowest one: one or the other.");
        return Err(1);
    }
    if p.dlss.is_some() && p.no_dlss {
        host.say("--dlss and --no-dlss: one or the other.");
        return Err(1);
    }
    p.exe = absolute(&p.exe);
    let dlss = p.dlss.clone().unwrap_or_default();
    let fixed_height = p.resolution.is_some() || p.lowest.is_some();

    // NVIDIA's own files: where they are (`bobsvi get-dlss` puts them in nvidia-sdk\). Nothing is downloaded here.
    let mut dlss_dir = p.dlss_dir.clone().filter(|d| !d.is_empty()).or_else(|| host.env("BOBSVI_DLSS_DIR"));
    let mut streamline_dir =
        p.streamline_dir.clone().filter(|d| !d.is_empty()).or_else(|| host.env("BOBSVI_STREAMLINE_DIR"));
    let sdk_dlss = root.join("nvidia-sdk").join("DLSS");
    let sdk_dlss_lib = sdk_dlss.join(r"lib\Windows_x86_64\x64\nvsdk_ngx_d.lib");
    let sdk_streamline = root.join(r"nvidia-sdk\Streamline\bin\x64");
    // DLSS by default on Series S; on Series X when --dlss or --frame-gen asks for it.
    let want_dlss = !p.no_dlss && !fixed_height && (!p.series_x || !dlss.is_empty() || p.frame_gen != 0);
    let rel = sdk_dlss.join(r"lib\Windows_x86_64\rel");
    if dlss_dir.is_none() && host.exists(&rel.join("nvngx_dlss.dll")) {
        dlss_dir = Some(rel.display().to_string());
    }
    if streamline_dir.is_none() && host.exists(&sdk_streamline.join("sl.interposer.dll")) {
        streamline_dir = Some(sdk_streamline.display().to_string());
    }
    if want_dlss && dlss_dir.is_none() {
        host.say("No DLSS files here: the picture is stretched to the screen instead. `bobsvi get-dlss` fetches them");
        host.say("from NVIDIA once, about 70 MB, with frame generation's.");
    }

    // The build: made here if there is none, and made again with DLSS once its SDK is there (the diag build only),
    // whatever this start's options ask for: the F1 menu's saved settings are read further down, and a DLSS choice
    // saved there stands behind a replayed --resolution too (D3D12-F1-DLSS-REBUILD). --no-dlss: not for this start.
    let runtime_exe = repo.runtime_exe(&p.build);
    let built = repo.target(&p.build).join("built-with.txt");
    let built_with_dlss = |host: &dyn Host| host.exists(&built) && host.read(&built).is_some_and(|t| t.to_lowercase().contains("dlss"));
    let mut has_dlss = built_with_dlss(host);
    let can_dlss = !p.no_dlss && host.exists(&sdk_dlss_lib);
    // A build noted as made without DLSS, and the SDK here: it is made again.
    let stale = p.build == "diag" && can_dlss && !has_dlss && host.exists(&built);
    let no_cargo = !host.cargo();
    if stale && no_cargo && host.exists(&runtime_exe) {
        // The build that is here still runs: only DLSS waits for cargo.
        host.say("NVIDIA's SDK is here, but there is no cargo to build the layer again with DLSS (README.md): the build that is here runs.");
    } else if stale && p.dry_run && !no_cargo {
        // Nothing is built in a dry run: it says what a start does first, and prints the settings of the start after.
        host.say("NVIDIA's SDK is here: a start builds the layer again with DLSS first.");
        has_dlss = true;
    } else if !p.dry_run && p.build == "diag" && (!host.exists(&runtime_exe) || stale) {
        if no_cargo {
            host.say("No build and no cargo: install Rust (`bobsvi setup`), then start this again.");
            return Err(1);
        }
        host.say("Building the layer (a few minutes the first time) ...");
        host.build("diag");
        has_dlss = built_with_dlss(host);
    }
    if !p.dry_run && !host.exists(&runtime_exe) {
        let profile = if ["play", "pgo", "turbo"].contains(&p.build.as_str()) { format!(" --profile {}", p.build) } else { String::new() };
        host.say(&format!("No {}. Build it first (bobsvi build{profile}).", runtime_exe.display()));
        return Err(1);
    }
    // BobsVI: the instrumented build writes what the title ran into target\pgo-data, which `bobsvi build --profile
    // turbo` reads. %m makes every write merge into that file, so a start adds to the record of the starts before it.
    if p.build == "pgo" {
        let file = root.join(r"target\pgo-data\bobsvi-runtime-%m.profraw").display().to_string();
        host.say(&format!("Recording which code the title runs (the pgo build): {file}"));
        extra_env.push(("LLVM_PROFILE_FILE".into(), file));
    }
    // Windows 10's own Direct3D 12 stops at shader model 6.5 and refuses every translated pipeline (6.6): there the
    // exe needs Microsoft's newer runtime beside it (apps\bobsvi-runtime\src\agility.rs). Nothing is downloaded here:
    // `bobsvi get-d3d12` fetches it once, beside the diag build; another build takes the same signed files from there.
    let windows_build = host.windows_build();
    let agility_dir = repo.target(&p.build).join("D3D12");
    let agility = agility_dir.join("D3D12Core.dll");
    let diag_agility = repo.target("diag").join("D3D12");
    if !p.dry_run && p.build != "diag" && !host.exists(&agility) && host.exists(&diag_agility.join("D3D12Core.dll"))
        && let Err(e) = host.copy_dir(&diag_agility, &agility_dir)
    {
        host.say(&format!("Could not copy {} to {}: {e}", diag_agility.display(), agility_dir.display()));
    }
    if windows_build < 22000 && !host.exists(&agility) {
        host.say(&format!("Windows 10 (build {windows_build}): its own Direct3D 12 refuses the game's shaders (shader model 6.6)."));
        host.say("`bobsvi get-d3d12` fetches Microsoft's newer runtime (about 22 MB, from nuget.org) into");
        host.say(&format!("{}; then start this again.", agility_dir.display()));
        if !p.dry_run {
            return Err(1);
        }
    }
    // A build nobody noted the making of (cargo by hand) is taken at its word: with DLSS if the files are there.
    // dlss_can: DLSS can run (its files and a build with it), whoever asks for it: this start, or the F1 menu later.
    let dlss_can = !p.no_dlss && dlss_dir.is_some() && (has_dlss || !host.exists(&built));
    let dlss_on = want_dlss && dlss_can;

    let mut settings = PsMap::new();
    for (name, value) in PLAY_SET {
        settings.set(name, *value);
    }
    // The card's own memory. Under 6 GB of it (a 4 GB card) the limits above, measured on large cards, are more than
    // the card has: 1536 MiB of buffer copies and 3 GB of windows on a 3.2 GB budget put 5.5 GB on the card, which
    // the system pages out (GTX 1050 Ti). There the runtime sizes the copies to its budget and no windows go to it.
    let vram = host.vram();
    let small_card = vram > 0 && vram < 6 * GB;
    if small_card {
        settings.remove("BOBSVI_CARD_BUFFERS_MB");
        host.say(&format!(
            "{} GB of video memory: buffer copies sized by the runtime, no title memory windows in it",
            round1_text(vram as f64 / GB as f64)
        ));
    }
    let mut console = if p.series_x { "series-x".to_owned() } else { "series-s".to_owned() };
    if let Some(dir) = &dlss_dir {
        settings.set("BOBSVI_DLSS_DIR", dir.clone());
    }
    if fixed_height {
        // The older path: a render scale and the title's own upscaler (rendered height over output height). --lowest
        // sets the lowest scale of the title's own dynamic resolution instead, which picks the scale above it itself.
        let height_text = p.resolution.clone().or_else(|| p.lowest.clone()).unwrap_or_default();
        let height: u32 = height_text.parse().unwrap_or(0);
        let mut out_height = if p.series_x { 2160 } else { 1080 };
        // Series X at 1440 lines or fewer: the title's own output is 2560x1440 (BOBSVI_OUTPUT), not 3840x2160 shrunk
        // into the window afterwards: the frame takes as long and the card and the PC hold about 1.5 GB less.
        // --more BOBSVI_OUTPUT=3840x2160 is the 4K output as before.
        if p.series_x && height <= 1440 && !p.more.contains("BOBSVI_OUTPUT") {
            settings.set("BOBSVI_OUTPUT", "2560x1440");
            out_height = 1440;
        }
        if height > out_height {
            host.say(&format!("That console outputs {out_height}p: {height_text}p is above it."));
            return Err(1);
        }
        let scale = format_scale(height as f64 / out_height as f64);
        if p.resolution.is_some() {
            settings.set("BOBSVI_RENDER_SCALE", scale);
        } else {
            settings.set("BOBSVI_RENDER_SCALE_MIN", scale);
        }
        settings.set("BOBSVI_OWN_UPSCALER", "1");
    } else if dlss_on {
        settings.set("BOBSVI_UPSCALE", "dlss");
        // Series S renders 2/3 of its output by itself: quality needs no scale there. Series X renders 1.0 through
        // FidelityFX unless told (the scale is set below, quality if no mode was given).
        if !dlss.is_empty() && (p.series_x || dlss != "quality") {
            settings.set("BOBSVI_RENDER_SCALE", dlss_scale(&dlss));
        }
    } else if !p.series_x {
        settings.set("BOBSVI_UPSCALE", "stretch");
        if !dlss.is_empty() && dlss != "quality" {
            settings.set("BOBSVI_RENDER_SCALE", dlss_scale(&dlss));
        }
    }
    if !dlss.is_empty() && !dlss_on {
        host.say(&format!("--dlss {dlss}: no DLSS here (its files, or a build with it): the title's picture is not made by DLSS."));
    }
    if p.frame_gen != 0 {
        settings.set("BOBSVI_FRAME_GEN", p.frame_gen.to_string());
    }
    if p.fsr_frame_gen {
        settings.set("BOBSVI_FSR_FRAMEGEN", "1");
    }
    // DLSS frame generation twice the frames shown by default on cards that make it (RTX 40 and 50) when its
    // Streamline files are here and the title upscales by itself (its depth and motion vectors are the G-buffer
    // pass's, fg.rs). Reflex holds the frames shown to 28 a second (14 rendered, 71.4 ms apart) so that the made
    // frames fall evenly between the rendered ones (fg.rs, limit_us): the p90 3.2 ms over the median with 28 and 4.8
    // to 10.6 with other limits. --no-frame-gen leaves it off; --more BOBSVI_FG_LIMIT_FPS=0 has no limit.
    if p.frame_gen == 0 && !p.no_frame_gen && fixed_height && !p.ray_tracing && streamline_dir.is_some()
        && rtx_40_or_50(&host.cards())
    {
        settings.set("BOBSVI_FRAME_GEN", "2");
        settings.set("BOBSVI_FG_LIMIT_FPS", "28");
    }
    if p.fullscreen {
        settings.set("BOBSVI_FULLSCREEN", "1");
    }
    if let Some(aspect) = &p.aspect {
        settings.set("BOBSVI_ASPECT", aspect.clone());
    }
    if let Some(scale) = &p.present_scale {
        settings.set("BOBSVI_PRESENT_SCALE", scale.clone());
    }
    if let Some(dir) = &streamline_dir {
        settings.set("BOBSVI_STREAMLINE_DIR", dir.clone());
    }
    if p.quality {
        settings.set("BOBSVI_RELAY", "1");
        settings.set("BOBSVI_CARD_STEPS", "0");
    }
    if p.ray_tracing {
        // The title's own rays light the picture: no stand-in beside them.
        settings.set("BOBSVI_BVH_BUILDER", "1");
        settings.set("BOBSVI_AMBIENT", "0");
        settings.remove("BOBSVI_AMBIENT_MOST");
    } else {
        // Ray tracing mostly off: ray walks end at the root (emit/intersect.rs). The resolve and ray-activation
        // passes run (every ray a miss): skipped, foliage in shade, blinds and the deck showed magenta blocks
        // (klbf-lab 64ff6a0). BOBSVI_SKIP_RT_RESOLVE=1 in the window's environment skips them as before.
        settings.set("BOBSVI_BVH_MISS", "1");
        settings.set("BOBSVI_RT_RESOLVE", "1");
        settings.set("BOBSVI_ACTIVATE_RAYS", "1");
        let rt_list = root.join(r"scripts\rt_off_hashes.txt");
        if host.env("BOBSVI_SKIP_RT_RESOLVE").as_deref() == Some("1") && host.exists(&rt_list) {
            settings.set("BOBSVI_SKIP_PIPELINES", host.read(&rt_list).unwrap_or_default().trim().to_owned());
        }
    }
    // The two opt-outs below are kept in the settings too: the window's BOBSVI_* go before the start, and the
    // restart from F1 runs this again in that environment.
    let mut skip: Vec<String> = Vec::new();
    // The water's transmission family runs since the translator's loop convergence fixed its tile list on 32-lane
    // hosts (the water clear from above, the seabed seen under it).
    if host.env("BOBSVI_WATER_TRANSMISSION").is_some_and(|v| ieq(&v, "0")) {
        skip.extend(WATER_TRANSMISSION.iter().map(|s| s.to_string()));
        settings.set("BOBSVI_WATER_TRANSMISSION", "0");
    }
    // The sun's shadow mask where hair is sampled on screen: dropped, it kept an old mask (blocky, lit hair).
    if host.env("BOBSVI_HAIR_SHADOW_MASKS").is_some_and(|v| ieq(&v, "0")) {
        skip.extend(HAIR_SHADOW_MASKS.iter().map(|s| s.to_string()));
        settings.set("BOBSVI_HAIR_SHADOW_MASKS", "0");
    }
    if !skip.is_empty() {
        if settings.truthy("BOBSVI_SKIP_PIPELINES") {
            skip.insert(0, settings.text("BOBSVI_SKIP_PIPELINES").to_owned());
        }
        settings.set("BOBSVI_SKIP_PIPELINES", skip.join(","));
    }
    // The title's motion blur is left out unless --motion-blur: it blurs by the movement of one frame, so at this
    // port's frame rate its smears are twice as long as at 30 and break into blocks on camera turns.
    if !p.motion_blur {
        let joined = if settings.truthy("BOBSVI_SKIP_PIPELINES") {
            format!("{},{MOTION_BLUR}", settings.text("BOBSVI_SKIP_PIPELINES"))
        } else {
            MOTION_BLUR.to_owned()
        };
        settings.set("BOBSVI_SKIP_PIPELINES", joined);
    }
    if let Some(adapter) = &p.adapter {
        settings.set("BOBSVI_ADAPTER", adapter.clone());
    }
    match p.windows_bar_mb {
        Some(mb) => settings.set("BOBSVI_WINDOWS_BAR_MB", mb.to_string()),
        None => {
            // PCs with under 48 GB of RAM get 3072: Windows lets a card share at most half the RAM, and the windows
            // filled that on a 16 GB PC about a minute into the world (0x8007000E, then a driver fault); on 32 GB the
            // PC read 100-200 pages a second from the page file without it. Only a card with resizable BAR has that
            // memory; without it the runtime says so once and the cap does nothing.
            let ram = host.ram();
            if ram > 0 && ram < 48 * GB && !small_card {
                settings.set("BOBSVI_WINDOWS_BAR_MB", "3072");
                host.say(&format!(
                    "{} GB of RAM: title memory windows in the card's memory the CPU maps, up to 3 GB, if the card has resizable BAR (--windows-bar-mb 0 turns this off)",
                    round_even(ram as f64 / GB as f64)
                ));
            }
        }
    }

    // What the F1 menu saved (bobsvi-settings.txt) and the command line: the user's last choice wins, one setting
    // at a time. A setting an option typed for this start makes was chosen now: it wins over the menu's, and the menu
    // file drops that value, so F1 shows and saves the command line's. --more wins over the menu like a typed option.
    let mut chosen_now = PsMap::new();
    if !p.menu_restart {
        for name in &p.typed {
            let said = match *name {
                "SeriesX" => "--series-s/--series-x".to_owned(),
                "NoSmoothMotion" => "--smooth-motion/--no-smooth-motion".to_owned(),
                other => format!("--{}", kebab(other)),
            };
            for key in switch_settings(name) {
                chosen_now.set(key, said.clone());
            }
        }
        for key in p.more.keys() {
            chosen_now.set(&key, "--more");
        }
    }
    let menu_file = root.join("bobsvi-settings.txt");
    let mut smooth = !p.no_smooth_motion;
    // The menu's console and Smooth Motion lines stand for the console and Smooth Motion here.
    let mut from_line = settings.clone();
    from_line.set("BOBSVI_MENU_CONSOLE", console.clone());
    from_line.set("BOBSVI_MENU_SMOOTH_MOTION", if smooth { "1" } else { "0" });
    for (key, value) in p.more.iter() {
        from_line.set(key, value);
    }
    let mut menu = if host.exists(&menu_file) { read_menu(&host.read(&menu_file).unwrap_or_default()) } else { PsMap::new() };
    let menu_read = menu.len();
    let (mut from_menu, mut replaced) = (Vec::new(), Vec::new());
    let unset = |v: &str| if v.is_empty() { "(unset)".to_owned() } else { v.to_owned() };
    for key in menu.keys() {
        let value = menu.text(&key).to_owned();
        if let Some(said) = chosen_now.get(&key) {
            let now = from_line.text(&key);
            if !ieq(now, &value) {
                replaced.push(format!("{key} {} -> {} ({said})", unset(&value), unset(now)));
            }
            menu.remove(&key);
            continue;
        }
        from_menu.push(format!("{key}={}", unset(&value)));
        if ieq(&key, "BOBSVI_MENU_SMOOTH_MOTION") {
            smooth = !ieq(&value, "0");
            continue;
        }
        if ieq(&key, "BOBSVI_MENU_CONSOLE") {
            if !value.is_empty() {
                console = value;
            }
            continue;
        }
        if value.is_empty() {
            settings.remove(&key);
        } else {
            settings.set(&key, value);
        }
    }
    if !from_menu.is_empty() {
        host.say(&format!("F1 menu settings (bobsvi-settings.txt, for what the command line did not set): {}", from_menu.join(", ")));
    }
    if !replaced.is_empty() {
        host.say(&format!("Command line over the F1 menu's saved values: {}", replaced.join(", ")));
    }
    // The menu file keeps the rest as it was; a value the command line set leaves it. If the file cannot be written,
    // this start still runs with the command line's values and the file stays whole, so nothing saved is lost.
    if !p.dry_run && menu.len() != menu_read {
        // CRLF, as the menu writes the file (host/menu.rs).
        let mut text = String::from("# Saved by the F1 menu; play.ps1 applies these after its own settings (an empty value: unset).\r\n");
        for (key, value) in menu.iter() {
            text.push_str(&format!("{key}={value}\r\n"));
        }
        if let Err(e) = host.replace_file(&menu_file, &text) {
            host.say(&format!(
                "The F1 menu file was not updated ({e}): this start runs with the command line's values, and the file keeps the menu's."
            ));
        }
    }
    // The runs write down the pipelines the title creates (pipeline/known.rs), for the precompile.
    if !p.no_precompile {
        settings.set("BOBSVI_PIPELINE_BOOK", "1");
    }
    for (key, value) in p.more.iter() {
        settings.set(key, value);
    }
    // DLSS only where it can be: a menu choice of it without the files or the build falls back to the stretch
    // (Series X: to the title's own upscaler, which is sharper than a stretch to 3840x2160).
    if opt_eq(settings.get("BOBSVI_UPSCALE"), "dlss") && !dlss_can {
        if ieq(&console, "series-x") {
            settings.remove("BOBSVI_UPSCALE");
        } else {
            settings.set("BOBSVI_UPSCALE", "stretch");
        }
    }
    // A saved DLSS choice can replace the game upscaler implied by a fixed resolution on Series S: the stock
    // 720p-to-1080p path, which needs neither the explicit scale nor its FidelityFX size patch. An explicitly
    // overridden scale is left alone, even when it equals the stock ratio.
    if ieq(&console, "series-s")
        && opt_eq(menu.get("BOBSVI_UPSCALE"), "dlss")
        && opt_eq(settings.get("BOBSVI_UPSCALE"), "dlss")
        && opt_eq(settings.get("BOBSVI_OWN_UPSCALER"), "1")
        && opt_eq(settings.get("BOBSVI_RENDER_SCALE"), dlss_scale("quality"))
        && !settings.truthy("BOBSVI_RENDER_SCALE_MIN")
        && !p.more.contains("BOBSVI_RENDER_SCALE")
        && (!settings.truthy("BOBSVI_OUTPUT") || opt_eq(settings.get("BOBSVI_OUTPUT"), "1920x1080"))
        && !menu.contains("BOBSVI_OWN_UPSCALER")
        && !p.more.contains("BOBSVI_OWN_UPSCALER")
    {
        settings.remove("BOBSVI_OWN_UPSCALER");
        settings.remove("BOBSVI_RENDER_SCALE");
    }
    // DLSS frame generation and real ray tracing do not work together yet (0.1 frames a second): with ray tracing on,
    // frame generation is left off and Smooth Motion can do the extra frames.
    let rt_on = |s: &PsMap| opt_eq(s.get("BOBSVI_BVH_BUILDER"), "1") && !opt_eq(s.get("BOBSVI_FG_WITH_RT"), "1");
    if rt_on(&settings) && settings.truthy("BOBSVI_FRAME_GEN") {
        host.say("Ray tracing is on: DLSS frame generation is left off (the two together do not work yet).");
        settings.remove("BOBSVI_FRAME_GEN");
    }
    if settings.truthy("BOBSVI_FRAME_GEN") && streamline_dir.is_none() {
        host.say("Frame generation needs the Streamline files (`bobsvi get-dlss`): left off.");
        settings.remove("BOBSVI_FRAME_GEN");
    }
    // AMD's FSR 3 frame generation (--fsr-frame-gen, or the F1 menu's FSR 3 FRAME GEN), in place of DLSS's: never
    // both, and not with ray tracing. Its DLLs are checked for here; the layer checks their signatures.
    if opt_eq(settings.get("BOBSVI_FSR_FRAMEGEN"), "1") {
        let dir = p
            .fidelityfx_dir
            .clone()
            .filter(|d| !d.is_empty())
            .or_else(|| host.env("BOBSVI_FIDELITYFX_DIR"))
            .unwrap_or_else(|| root.join(r"amd-sdk\FidelityFX\bin").display().to_string());
        let files = ["amd_fidelityfx_loader_dx12.dll", "amd_fidelityfx_framegeneration_dx12.dll"];
        if files.iter().any(|f| !host.exists(&Path::new(&dir).join(f))) {
            host.say("FSR 3 frame generation needs AMD's amd_fidelityfx_loader_dx12.dll and amd_fidelityfx_framegeneration_dx12.dll");
            host.say(&format!("in {dir} (the FidelityFX SDK's bin folder, from AMD's GitHub): left off."));
            settings.remove("BOBSVI_FSR_FRAMEGEN");
        } else if rt_on(&settings) {
            host.say("Ray tracing is on: FSR 3 frame generation is left off (as DLSS frame generation is).");
            settings.remove("BOBSVI_FSR_FRAMEGEN");
        } else {
            settings.set("BOBSVI_FIDELITYFX_DIR", dir);
            if settings.truthy("BOBSVI_FRAME_GEN") {
                host.say("FSR 3 frame generation asked for: DLSS frame generation is left off (one or the other).");
                settings.remove("BOBSVI_FRAME_GEN");
            }
            // Generation's own buffers take 1.5 to 2 GB of the card, which the layer otherwise fills with textures:
            // they are left a fifth of its budget, unless a share is set.
            if !settings.truthy("BOBSVI_TEXTURE_ROOM_PERCENT") {
                settings.set("BOBSVI_TEXTURE_ROOM_PERCENT", "80");
            }
        }
    }
    // Series X: the title upscales with its own upscaler. DLSS (or the stretch) can stand in for its FidelityFX
    // upscale instead (BOBSVI_FSR_UPSCALER): only when --dlss asks for it, because that path lights nothing yet.
    // Frame generation alone keeps the title's own upscaler: its depth and motion vectors are the G-buffer pass's.
    if ieq(&console, "series-x") {
        if opt_eq(settings.get("BOBSVI_UPSCALE"), "dlss") && dlss.is_empty() && !p.more.contains("BOBSVI_UPSCALE") {
            // Asked for by --frame-gen alone (want_dlss above), not by --dlss: the title's own upscaler stays.
            settings.remove("BOBSVI_UPSCALE");
            if !settings.truthy("BOBSVI_RENDER_SCALE") {
                settings.set("BOBSVI_RENDER_SCALE", dlss_scale("quality"));
            }
            settings.set("BOBSVI_OWN_UPSCALER", "1");
        }
        if opt_eq(settings.get("BOBSVI_UPSCALE"), "dlss") || opt_eq(settings.get("BOBSVI_UPSCALE"), "stretch") {
            host.say("Series X with DLSS: experimental, the world is not lit on this path yet (leave --dlss out for the picture).");
            settings.set("BOBSVI_FSR_UPSCALER", "1");
            settings.remove("BOBSVI_OWN_UPSCALER");
            // Through FidelityFX the title renders 1.0 of its output there: 1440 lines (quality) unless a scale is set.
            if !settings.truthy("BOBSVI_RENDER_SCALE") {
                settings.set("BOBSVI_RENDER_SCALE", dlss_scale("quality"));
            }
        } else {
            settings.remove("BOBSVI_FSR_UPSCALER");
        }
    }
    // Smooth Motion is a second frame generator: off while DLSS's or FSR 3's frame generation is on.
    if settings.truthy("BOBSVI_FRAME_GEN") && !opt_eq(settings.get("BOBSVI_FRAME_GEN"), "1") {
        smooth = false;
    }
    if opt_eq(settings.get("BOBSVI_FSR_FRAMEGEN"), "1") {
        smooth = false;
    }
    // For the menu: what it shows as the current values, where it saves, and how it starts the game again (this exe,
    // its arguments split on U+001F: menu.rs restart).
    settings.set("BOBSVI_MENU_SMOOTH_MOTION", if smooth { "1" } else { "0" });
    settings.set("BOBSVI_MENU_CONSOLE", console.clone());
    settings.set("BOBSVI_MENU_FILE", menu_file.display().to_string());
    settings.set("BOBSVI_MENU_PLAY", self_exe.display().to_string());
    settings.set("BOBSVI_MENU_ARGS", restart.join(&ARG_SEPARATOR.to_string()));

    host.say(&summary(&settings, &console));
    if p.dry_run {
        for (key, value) in settings.sorted() {
            host.say(&format!("{key}={value}"));
        }
    }
    Ok(Plan {
        settings,
        extra_env,
        console,
        smooth,
        runtime_exe,
        exe: p.exe,
        build: p.build,
        dry_run: p.dry_run,
        no_precompile: p.no_precompile,
        precompile_all: p.precompile_all,
        capture: p.capture,
        log: p.log,
        pc_glyphs: p.pc_glyphs,
    })
}

/// `-match 'RTX\s*(40|50)\d\d'`, case ignored.
fn rtx_40_or_50(cards: &str) -> bool {
    let upper = cards.to_uppercase();
    let b = upper.as_bytes();
    (0..b.len()).any(|i| {
        if !b[i..].starts_with(b"RTX") {
            return false;
        }
        let mut j = i + 3;
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        b.len() >= j + 4
            && (b[j..j + 2] == *b"40" || b[j..j + 2] == *b"50")
            && b[j + 2].is_ascii_digit()
            && b[j + 3].is_ascii_digit()
    })
}

/// A PowerShell parameter name as this command's option ("PresentScale" -> "present-scale").
fn kebab(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('-');
        }
        out.extend(c.to_lowercase());
    }
    out
}

/// The one line that says what this start runs with ("Series X, the title's dynamic resolution ... F1 in the game").
fn summary(settings: &PsMap, console: &str) -> String {
    let scale = settings.text("BOBSVI_RENDER_SCALE");
    let scaled = if scale.is_empty() { String::new() } else { format!(" from render scale {scale}") };
    // With the title's own upscaler forced, DLSS and the stretch are never asked: the title upscales by itself.
    let own = settings.truthy("BOBSVI_OWN_UPSCALER") && settings.text("BOBSVI_OWN_UPSCALER") != "0";
    let upscale = settings.get("BOBSVI_UPSCALE");
    let picture = if own && !scale.is_empty() {
        format!("render scale {scale}, the title's upscaler")
    } else if own && settings.truthy("BOBSVI_RENDER_SCALE_MIN") {
        format!(
            "the title's dynamic resolution from render scale {} up, its upscaler",
            settings.text("BOBSVI_RENDER_SCALE_MIN")
        )
    } else if own {
        "the title's upscaler".to_owned()
    } else if opt_eq(upscale, "dlss") {
        format!("DLSS{scaled}")
    } else if opt_eq(upscale, "stretch") {
        format!("stretched{scaled} (no DLSS)")
    } else if !scale.is_empty() {
        format!("render scale {scale}, the title's upscaler")
    } else {
        "the title's upscaler".to_owned()
    };
    let mut extras = String::new();
    if settings.truthy("BOBSVI_ASPECT") {
        extras += &format!(", window {}", settings.text("BOBSVI_ASPECT"));
    }
    if settings.truthy("BOBSVI_FRAME_GEN") {
        extras += &format!(", frame generation {}x", settings.text("BOBSVI_FRAME_GEN"));
    }
    if opt_eq(settings.get("BOBSVI_FSR_FRAMEGEN"), "1") {
        extras += ", FSR 3 frame generation 2x";
    }
    if opt_eq(settings.get("BOBSVI_BVH_BUILDER"), "1") {
        extras += ", ray tracing";
    }
    let series = if ieq(console, "series-x") { "X" } else { "S" };
    format!("Series {series}, {picture}{extras}. F1 in the game: settings.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// A machine described by a table: which files are there and what they hold.
    struct Fake {
        files: HashMap<PathBuf, String>,
        dirs: HashSet<PathBuf>,
        env: HashMap<String, String>,
        vram: u64,
        ram: u64,
        cards: String,
        windows_build: u32,
        cargo: bool,
        said: Vec<String>,
        built: Vec<String>,
        written: Vec<(PathBuf, String)>,
    }

    const ROOT: &str = r"R:\repo";
    const GAME: &str = r"G:\game";

    fn d3d12(rest: &str) -> PathBuf {
        Path::new(ROOT).join("d3d12").join(rest)
    }

    impl Fake {
        /// This PC as it is: every build there with DLSS, NVIDIA's and AMD's files, an RTX 3080 of 10 GB, 32 GB of
        /// RAM, Windows 10 with the Agility SDK beside every build.
        fn this_pc() -> Self {
            let mut f = Fake {
                files: HashMap::new(),
                dirs: HashSet::new(),
                env: HashMap::new(),
                vram: 10 * GB,
                ram: 34_260_000_768,
                cards: "NVIDIA GeForce RTX 3080".into(),
                windows_build: 19045,
                cargo: true,
                said: Vec::new(),
                built: Vec::new(),
                written: Vec::new(),
            };
            f.file(&Path::new(GAME).join(TITLE_EXE), "");
            for build in ["diag", "play", "pgo", "turbo"] {
                f.file(&d3d12(&format!(r"target\{build}\bobsvi-runtime.exe")), "");
                f.file(&d3d12(&format!(r"target\{build}\built-with.txt")), "diagnostics,dlss,mimalloc\r\n");
                f.file(&d3d12(&format!(r"target\{build}\D3D12\D3D12Core.dll")), "");
            }
            f.file(&d3d12(r"nvidia-sdk\DLSS\lib\Windows_x86_64\rel\nvngx_dlss.dll"), "");
            f.file(&d3d12(r"nvidia-sdk\DLSS\lib\Windows_x86_64\x64\nvsdk_ngx_d.lib"), "");
            f.file(&d3d12(r"nvidia-sdk\Streamline\bin\x64\sl.interposer.dll"), "");
            f.file(&d3d12(r"amd-sdk\FidelityFX\bin\amd_fidelityfx_loader_dx12.dll"), "");
            f.file(&d3d12(r"amd-sdk\FidelityFX\bin\amd_fidelityfx_framegeneration_dx12.dll"), "");
            f
        }

        fn file(&mut self, path: &Path, text: &str) {
            self.files.insert(path.to_path_buf(), text.to_owned());
        }

        fn remove(&mut self, path: &Path) {
            self.files.remove(path);
        }

        fn menu(&mut self, text: &str) {
            self.file(&d3d12("bobsvi-settings.txt"), text);
        }
    }

    impl Host for Fake {
        fn exists(&self, path: &Path) -> bool {
            self.files.contains_key(path) || self.dirs.contains(path)
        }
        fn read(&self, path: &Path) -> Option<String> {
            self.files.get(path).cloned()
        }
        fn env(&self, name: &str) -> Option<String> {
            self.env.get(name).cloned().filter(|v| !v.is_empty())
        }
        fn vram(&self) -> u64 {
            self.vram
        }
        fn ram(&self) -> u64 {
            self.ram
        }
        fn cards(&self) -> String {
            self.cards.clone()
        }
        fn windows_build(&self) -> u32 {
            self.windows_build
        }
        fn cargo(&self) -> bool {
            self.cargo
        }
        fn elevated(&self) -> bool {
            false
        }
        fn local_app_data(&self) -> PathBuf {
            PathBuf::from(r"L:\local")
        }
        fn say(&mut self, line: &str) {
            self.said.push(line.to_owned());
        }
        fn build(&mut self, profile: &str) -> i32 {
            self.built.push(profile.to_owned());
            self.file(&d3d12(&format!(r"target\{profile}\built-with.txt")), "diagnostics,dlss,mimalloc\r\n");
            self.file(&d3d12(&format!(r"target\{profile}\bobsvi-runtime.exe")), "");
            0
        }
        fn copy_dir(&mut self, _from: &Path, to: &Path) -> Result<(), String> {
            self.file(&to.join("D3D12Core.dll"), "");
            Ok(())
        }
        fn replace_file(&mut self, path: &Path, text: &str) -> Result<(), String> {
            self.written.push((path.to_path_buf(), text.to_owned()));
            Ok(())
        }
        fn make_dirs(&mut self, dirs: &[PathBuf]) {
            self.dirs.extend(dirs.iter().cloned());
        }
    }

    fn game() -> PlayArgs {
        PlayArgs { game: Some(PathBuf::from(GAME)), dry_run: true, ..PlayArgs::default() }
    }

    fn run(f: &mut Fake, a: &PlayArgs) -> Result<Plan, i32> {
        plan(a, &Repo::at(Path::new(ROOT)), Path::new(r"R:\repo\d3d12\target\play\bobsvi.exe"), None, f)
    }

    fn settings(f: &mut Fake, a: &PlayArgs) -> PsMap {
        run(f, a).expect("the start goes on").settings
    }

    #[test]
    fn the_play_set_is_the_scripts() {
        // The table above against play-nvidia.ps1's own lines, while that script is there to compare with.
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\scripts\play-nvidia.ps1");
        let Ok(text) = std::fs::read_to_string(script) else { return };
        for (name, value) in PLAY_SET {
            assert!(text.contains(&format!("{name} = '{value}'")), "{name}");
        }
        assert!(text.contains(&format!("'{}'", WATER_TRANSMISSION.join("', '"))));
        assert!(text.contains(&format!("'{MOTION_BLUR}'")));
    }

    #[test]
    fn defaults_are_series_x_from_1080_lines() {
        let mut f = Fake::this_pc();
        let s = settings(&mut f, &game());
        assert_eq!(s.get("BOBSVI_MENU_CONSOLE"), Some("series-x"));
        assert_eq!(s.get("BOBSVI_RENDER_SCALE_MIN"), Some("0.75"));
        assert_eq!(s.get("BOBSVI_OUTPUT"), Some("2560x1440"));
        assert_eq!(s.get("BOBSVI_OWN_UPSCALER"), Some("1"));
        assert_eq!(s.get("BOBSVI_UPSCALE"), None);
        // An RTX 3080 makes no DLSS frames by itself; 32 GB of RAM gets the windows in the card's memory.
        assert_eq!(s.get("BOBSVI_FRAME_GEN"), None);
        assert_eq!(s.get("BOBSVI_WINDOWS_BAR_MB"), Some("3072"));
        assert_eq!(s.get("BOBSVI_MENU_SMOOTH_MOTION"), Some("0"));
        assert_eq!(s.get("BOBSVI_PIPELINE_BOOK"), Some("1"));
        assert_eq!(s.get("BOBSVI_SKIP_PIPELINES"), Some(MOTION_BLUR));
        assert!(f.said.contains(&"Series X, the title's dynamic resolution from render scale 0.75 up, its upscaler. F1 in the game: settings.".to_owned()));
        // A dry run writes nothing and builds nothing.
        assert!(f.built.is_empty() && f.written.is_empty() && f.dirs.is_empty());
    }

    #[test]
    fn an_rtx_40_makes_frames_by_itself_at_a_fixed_height() {
        let mut f = Fake::this_pc();
        f.cards = "NVIDIA GeForce RTX 4060 Ti".into();
        let s = settings(&mut f, &game());
        assert_eq!((s.get("BOBSVI_FRAME_GEN"), s.get("BOBSVI_FG_LIMIT_FPS")), (Some("2"), Some("28")));
        let s = settings(&mut f, &PlayArgs { no_frame_gen: true, ..game() });
        assert_eq!(s.get("BOBSVI_FRAME_GEN"), None);
        // Without Streamline's files there is none.
        f.remove(&d3d12(r"nvidia-sdk\Streamline\bin\x64\sl.interposer.dll"));
        assert_eq!(settings(&mut f, &game()).get("BOBSVI_FRAME_GEN"), None);
        assert!(rtx_40_or_50("x;rtx  5070") && !rtx_40_or_50("RTX 3080") && !rtx_40_or_50("RTX 40"));
    }

    #[test]
    fn the_users_own_start() {
        // --series-s --fsr-frame-gen --settings-file profiles\bobsvi.txt --build play --log
        let mut f = Fake::this_pc();
        let profile = PathBuf::from(r"R:\repo\profiles\bobsvi.txt");
        f.file(&profile, "# a comment\r\nBOBSVI_PIPELINE_WAIT_MS=1000\r\n\r\nBOBSVI_D3D12_DRED = light # why\r\n");
        let a = PlayArgs {
            series_s: true,
            fsr_frame_gen: true,
            settings_file: Some(profile.clone()),
            build: Some("play".into()),
            log: true,
            ..game()
        };
        let s = settings(&mut f, &a);
        assert_eq!(s.get("BOBSVI_MENU_CONSOLE"), Some("series-s"));
        assert_eq!(s.get("BOBSVI_UPSCALE"), Some("dlss"));
        assert_eq!(s.get("BOBSVI_FSR_FRAMEGEN"), Some("1"));
        assert_eq!(s.get("BOBSVI_TEXTURE_ROOM_PERCENT"), Some("80"));
        assert_eq!(s.get("BOBSVI_FIDELITYFX_DIR"), Some(d3d12(r"amd-sdk\FidelityFX\bin").to_str().unwrap()));
        assert_eq!(s.get("BOBSVI_PIPELINE_WAIT_MS"), Some("1000"));
        assert_eq!(s.get("BOBSVI_D3D12_DRED"), Some("light"));
        assert_eq!(s.get("BOBSVI_RENDER_SCALE_MIN"), None);
        assert!(f.said.contains(&"Profile bobsvi.txt: BOBSVI_PIPELINE_WAIT_MS=1000, BOBSVI_D3D12_DRED=light".to_owned()));
        // The restart replays the options, the play build and the profile, then --menu-restart.
        let args: Vec<&str> = s.text("BOBSVI_MENU_ARGS").split(ARG_SEPARATOR).collect();
        assert_eq!(
            args,
            ["play", "--game", GAME, "--build", "play", "--series-s", "--fsr-frame-gen", "--log", "--settings-file", r"R:\repo\profiles\bobsvi.txt", "--menu-restart"]
        );
        assert_eq!(s.get("BOBSVI_MENU_PLAY"), Some(r"R:\repo\d3d12\target\play\bobsvi.exe"));
    }

    #[test]
    fn a_bad_profile_line_stops_the_start() {
        let mut f = Fake::this_pc();
        let profile = PathBuf::from(r"R:\p.txt");
        f.file(&profile, "BOBSVI_X 1\n");
        assert_eq!(run(&mut f, &PlayArgs { settings_file: Some(profile.clone()), ..game() }).err(), Some(1));
        // --more wins over the file: the file's value of the same name is not taken.
        f.file(&profile, "bobsvi_x=file\n");
        let s = settings(&mut f, &PlayArgs { settings_file: Some(profile), more: vec![("BOBSVI_X".into(), "more".into())], ..game() });
        assert_eq!(s.get("BOBSVI_X"), Some("more"));
        assert_eq!(run(&mut f, &PlayArgs { settings_file: Some("R:\\none.txt".into()), ..game() }).err(), Some(1));
    }

    #[test]
    fn series_x_dlss_quality() {
        let mut f = Fake::this_pc();
        let s = settings(&mut f, &PlayArgs { series_x: true, dlss: Some("quality".into()), ..game() });
        assert_eq!(s.get("BOBSVI_UPSCALE"), Some("dlss"));
        assert_eq!(s.get("BOBSVI_FSR_UPSCALER"), Some("1"));
        assert_eq!(s.get("BOBSVI_RENDER_SCALE"), Some("0.6667"));
        assert_eq!(s.get("BOBSVI_OWN_UPSCALER"), None);
        assert_eq!(s.get("BOBSVI_RENDER_SCALE_MIN"), None);
        assert!(f.said.iter().any(|l| l.starts_with("Series X with DLSS: experimental")));
    }

    #[test]
    fn series_x_frame_generation_keeps_the_titles_upscaler() {
        let mut f = Fake::this_pc();
        let s = settings(&mut f, &PlayArgs { frame_gen: Some(2), ..game() });
        assert_eq!(s.get("BOBSVI_UPSCALE"), None);
        assert_eq!(s.get("BOBSVI_OWN_UPSCALER"), Some("1"));
        assert_eq!(s.get("BOBSVI_RENDER_SCALE"), Some("0.6667"));
        assert_eq!(s.get("BOBSVI_FRAME_GEN"), Some("2"));
        assert_eq!(s.get("BOBSVI_FSR_UPSCALER"), None);
    }

    #[test]
    fn resolutions() {
        let mut f = Fake::this_pc();
        let s = settings(&mut f, &PlayArgs { resolution: Some("1440".into()), ..game() });
        assert_eq!((s.get("BOBSVI_RENDER_SCALE"), s.get("BOBSVI_OUTPUT")), (Some("1"), Some("2560x1440")));
        let s = settings(&mut f, &PlayArgs { resolution: Some("2160".into()), ..game() });
        assert_eq!((s.get("BOBSVI_RENDER_SCALE"), s.get("BOBSVI_OUTPUT")), (Some("1"), None));
        let s = settings(&mut f, &PlayArgs { series_s: true, resolution: Some("720".into()), ..game() });
        assert_eq!(s.get("BOBSVI_RENDER_SCALE"), Some("0.6667"));
        // Series S outputs 1080 lines: 1440 is above it.
        assert_eq!(run(&mut f, &PlayArgs { series_s: true, resolution: Some("1440".into()), ..game() }).err(), Some(1));
        // --more BOBSVI_OUTPUT keeps the 4K output: 1080 of 2160.
        let s = settings(&mut f, &PlayArgs { resolution: Some("1080".into()), more: vec![("BOBSVI_OUTPUT".into(), "3840x2160".into())], ..game() });
        assert_eq!((s.get("BOBSVI_RENDER_SCALE"), s.get("BOBSVI_OUTPUT")), (Some("0.5"), Some("3840x2160")));
        // One or the other.
        assert!(run(&mut f, &PlayArgs { resolution: Some("1080".into()), lowest: Some("720".into()), ..game() }).is_err());
        assert!(run(&mut f, &PlayArgs { resolution: Some("1080".into()), dlss: Some("ultra".into()), ..game() }).is_err());
        assert!(run(&mut f, &PlayArgs { no_dlss: true, dlss: Some("ultra".into()), ..game() }).is_err());
    }

    #[test]
    fn no_dlss_and_series_s() {
        let mut f = Fake::this_pc();
        let s = settings(&mut f, &PlayArgs { series_s: true, ..game() });
        assert_eq!((s.get("BOBSVI_UPSCALE"), s.get("BOBSVI_RENDER_SCALE")), (Some("dlss"), None));
        let s = settings(&mut f, &PlayArgs { series_s: true, no_dlss: true, ..game() });
        assert_eq!(s.get("BOBSVI_UPSCALE"), Some("stretch"));
        let s = settings(&mut f, &PlayArgs { series_s: true, dlss: Some("performance".into()), ..game() });
        assert_eq!((s.get("BOBSVI_UPSCALE"), s.get("BOBSVI_RENDER_SCALE")), (Some("dlss"), Some("0.5")));
        // Series X, --no-dlss: the default fixed height stays.
        let s = settings(&mut f, &PlayArgs { no_dlss: true, ..game() });
        assert_eq!(s.get("BOBSVI_RENDER_SCALE_MIN"), Some("0.75"));
        // Without DLSS's files a Series S start is stretched.
        f.remove(&d3d12(r"nvidia-sdk\DLSS\lib\Windows_x86_64\rel\nvngx_dlss.dll"));
        let s = settings(&mut f, &PlayArgs { series_s: true, ..game() });
        assert_eq!(s.get("BOBSVI_UPSCALE"), Some("stretch"));
        assert_eq!(s.get("BOBSVI_DLSS_DIR"), None);
    }

    #[test]
    fn typed_options_win_over_the_menu_and_leave_its_file() {
        let mut f = Fake::this_pc();
        f.menu("# Saved by the F1 menu\r\nBOBSVI_FULLSCREEN=1\r\nBOBSVI_MENU_CONSOLE=series-s\r\nBOBSVI_PANEL=1\r\nBOBSVI_AMBIENT=\r\n");
        // Nothing typed: the menu's values stand, over the Series X default nobody typed.
        let s = settings(&mut f, &game());
        assert_eq!(s.get("BOBSVI_FULLSCREEN"), Some("1"));
        assert_eq!(s.get("BOBSVI_MENU_CONSOLE"), Some("series-s"));
        assert_eq!(s.get("BOBSVI_PANEL"), Some("1"));
        assert_eq!(s.get("BOBSVI_AMBIENT"), None, "an empty value unsets");
        assert!(f.said.iter().any(|l| l.starts_with("F1 menu settings (bobsvi-settings.txt") && l.contains("BOBSVI_AMBIENT=(unset)")));
        // --series-x typed: the command line's console wins and the menu file loses that line (not in a dry run).
        let mut a = PlayArgs { series_x: true, dry_run: false, ..game() };
        let s = settings(&mut f, &a);
        assert_eq!(s.get("BOBSVI_MENU_CONSOLE"), Some("series-x"));
        assert!(f.said.contains(&"Command line over the F1 menu's saved values: BOBSVI_MENU_CONSOLE series-s -> series-x (--series-s/--series-x)".to_owned()));
        let (path, text) = f.written.last().unwrap().clone();
        assert_eq!(path, d3d12("bobsvi-settings.txt"));
        assert_eq!(text, "# Saved by the F1 menu; play.ps1 applies these after its own settings (an empty value: unset).\r\nBOBSVI_FULLSCREEN=1\r\nBOBSVI_PANEL=1\r\nBOBSVI_AMBIENT=\r\n");
        // The same start from the menu's SAVE AND RESTART: the menu's values win, the file stays.
        f.written.clear();
        a.menu_restart = true;
        let s = settings(&mut f, &a);
        assert_eq!(s.get("BOBSVI_MENU_CONSOLE"), Some("series-s"));
        assert!(f.written.is_empty());
        // --more wins over the menu too, and its value leaves the file.
        let s = settings(&mut f, &PlayArgs { more: vec![("bobsvi_panel".into(), "0".into())], ..game() });
        assert_eq!(s.get("BOBSVI_PANEL"), Some("0"));
    }

    #[test]
    fn the_menus_scale_against_a_typed_height() {
        let mut f = Fake::this_pc();
        f.menu("BOBSVI_RENDER_SCALE=0.5\r\nBOBSVI_OWN_UPSCALER=1\r\n");
        // Typed --resolution: its scale, not the menu's.
        let s = settings(&mut f, &PlayArgs { resolution: Some("1440".into()), ..game() });
        assert_eq!(s.get("BOBSVI_RENDER_SCALE"), Some("1"));
        // Replayed by the menu's restart: the menu's.
        let s = settings(&mut f, &PlayArgs { resolution: Some("1440".into()), menu_restart: true, ..game() });
        assert_eq!(s.get("BOBSVI_RENDER_SCALE"), Some("0.5"));
    }

    #[test]
    fn a_saved_dlss_on_series_s_takes_the_stock_path() {
        let mut f = Fake::this_pc();
        f.menu("BOBSVI_UPSCALE=dlss\r\n");
        let s = settings(&mut f, &PlayArgs { series_s: true, resolution: Some("720".into()), menu_restart: true, ..game() });
        assert_eq!(s.get("BOBSVI_UPSCALE"), Some("dlss"));
        assert_eq!(s.get("BOBSVI_OWN_UPSCALER"), None);
        assert_eq!(s.get("BOBSVI_RENDER_SCALE"), None);
        // A saved DLSS without the files falls back: Series S to the stretch, Series X to the title's upscaler.
        f.remove(&d3d12(r"nvidia-sdk\DLSS\lib\Windows_x86_64\rel\nvngx_dlss.dll"));
        let s = settings(&mut f, &PlayArgs { series_s: true, ..game() });
        assert_eq!(s.get("BOBSVI_UPSCALE"), Some("stretch"));
        let s = settings(&mut f, &game());
        assert_eq!(s.get("BOBSVI_UPSCALE"), None);
    }

    #[test]
    fn frame_generation_rules() {
        let mut f = Fake::this_pc();
        // FSR 3 over DLSS's frame generation: never both, and Smooth Motion off.
        let s = settings(&mut f, &PlayArgs { fsr_frame_gen: true, frame_gen: Some(3), smooth_motion: true, ..game() });
        assert_eq!((s.get("BOBSVI_FSR_FRAMEGEN"), s.get("BOBSVI_FRAME_GEN")), (Some("1"), None));
        assert_eq!(s.get("BOBSVI_MENU_SMOOTH_MOTION"), Some("0"));
        // Ray tracing leaves both off.
        let s = settings(&mut f, &PlayArgs { ray_tracing: true, frame_gen: Some(2), ..game() });
        assert_eq!(s.get("BOBSVI_FRAME_GEN"), None);
        assert_eq!((s.get("BOBSVI_BVH_BUILDER"), s.get("BOBSVI_AMBIENT"), s.get("BOBSVI_AMBIENT_MOST")), (Some("1"), Some("0"), None));
        let s = settings(&mut f, &PlayArgs { ray_tracing: true, fsr_frame_gen: true, ..game() });
        assert_eq!(s.get("BOBSVI_FSR_FRAMEGEN"), None);
        // ... unless BOBSVI_FG_WITH_RT=1.
        let s = settings(&mut f, &PlayArgs { ray_tracing: true, frame_gen: Some(2), more: vec![("BOBSVI_FG_WITH_RT".into(), "1".into())], ..game() });
        assert_eq!(s.get("BOBSVI_FRAME_GEN"), Some("2"));
        // Without AMD's DLLs FSR 3 is left off.
        f.remove(&d3d12(r"amd-sdk\FidelityFX\bin\amd_fidelityfx_loader_dx12.dll"));
        let s = settings(&mut f, &PlayArgs { fsr_frame_gen: true, ..game() });
        assert_eq!(s.get("BOBSVI_FSR_FRAMEGEN"), None);
        // A typed --frame-gen replaces the menu's FSR 3.
        f.menu("BOBSVI_FSR_FRAMEGEN=1\r\n");
        let s = settings(&mut f, &PlayArgs { frame_gen: Some(2), ..game() });
        assert_eq!((s.get("BOBSVI_FSR_FRAMEGEN"), s.get("BOBSVI_FRAME_GEN")), (None, Some("2")));
        // Smooth Motion runs the copy, and stays off while frames are generated.
        let p = run(&mut f, &PlayArgs { smooth_motion: true, ..game() }).unwrap();
        assert!(p.smooth && p.runtime_exe.ends_with("bobsvi-runtime.exe"));
        assert_eq!(p.settings.get("BOBSVI_MENU_SMOOTH_MOTION"), Some("1"));
        // Without Streamline's files a DLSS frame generation is dropped.
        f.remove(&d3d12(r"nvidia-sdk\Streamline\bin\x64\sl.interposer.dll"));
        let s = settings(&mut f, &PlayArgs { frame_gen: Some(2), ..game() });
        assert_eq!(s.get("BOBSVI_FRAME_GEN"), None);
    }

    #[test]
    fn the_build_choice() {
        let mut f = Fake::this_pc();
        assert_eq!(run(&mut f, &PlayArgs { build: Some("turbo".into()), ..game() }).unwrap().build, "turbo");
        f.remove(&d3d12(r"target\turbo\bobsvi-runtime.exe"));
        assert_eq!(run(&mut f, &PlayArgs { build: Some("turbo".into()), ..game() }).unwrap().build, "play");
        f.remove(&d3d12(r"target\play\bobsvi-runtime.exe"));
        assert_eq!(run(&mut f, &PlayArgs { build: Some("turbo".into()), ..game() }).unwrap().build, "diag");
        f.remove(&d3d12(r"target\pgo\bobsvi-runtime.exe"));
        assert_eq!(run(&mut f, &PlayArgs { build: Some("pgo".into()), ..game() }).unwrap().build, "diag");
        // With --exe there is no fallback.
        let exe = PlayArgs { exe: Some(Path::new(GAME).join(TITLE_EXE)), build: Some("play".into()), dry_run: true, ..PlayArgs::default() };
        assert_eq!(run(&mut f, &exe).unwrap().build, "play");
    }

    #[test]
    fn a_build_without_dlss_is_made_again() {
        let mut f = Fake::this_pc();
        f.file(&d3d12(r"target\diag\built-with.txt"), "diagnostics,mimalloc\r\n");
        // A dry run says so and prints the start after it.
        let s = settings(&mut f, &PlayArgs { series_s: true, ..game() });
        assert_eq!(s.get("BOBSVI_UPSCALE"), Some("dlss"));
        assert!(f.said.contains(&"NVIDIA's SDK is here: a start builds the layer again with DLSS first.".to_owned()));
        assert!(f.built.is_empty());
        // A start builds it.
        settings(&mut f, &PlayArgs { series_s: true, dry_run: false, ..game() });
        assert_eq!(f.built, ["diag"]);
        // Without cargo the build that is here runs, without DLSS.
        f.file(&d3d12(r"target\diag\built-with.txt"), "diagnostics,mimalloc\r\n");
        f.cargo = false;
        let s = settings(&mut f, &PlayArgs { series_s: true, ..game() });
        assert_eq!(s.get("BOBSVI_UPSCALE"), Some("stretch"));
    }

    #[test]
    fn windows_10_needs_the_agility_sdk() {
        let mut f = Fake::this_pc();
        f.remove(&d3d12(r"target\diag\D3D12\D3D12Core.dll"));
        // A dry run says so and goes on; a start stops.
        assert!(run(&mut f, &game()).is_ok());
        assert!(f.said.iter().any(|l| l.starts_with("Windows 10 (build 19045)")));
        assert_eq!(run(&mut f, &PlayArgs { dry_run: false, ..game() }).err(), Some(1));
        // Another build takes the diag build's files.
        f.file(&d3d12(r"target\diag\D3D12\D3D12Core.dll"), "");
        f.remove(&d3d12(r"target\play\D3D12\D3D12Core.dll"));
        assert!(run(&mut f, &PlayArgs { build: Some("play".into()), dry_run: false, ..game() }).is_ok());
        assert!(f.exists(&d3d12(r"target\play\D3D12\D3D12Core.dll")));
    }

    #[test]
    fn small_cards_and_ram() {
        let mut f = Fake::this_pc();
        f.vram = 4 * GB;
        let s = settings(&mut f, &game());
        assert_eq!((s.get("BOBSVI_CARD_BUFFERS_MB"), s.get("BOBSVI_WINDOWS_BAR_MB")), (None, None));
        f.vram = 10 * GB;
        f.ram = 64 * GB;
        assert_eq!(settings(&mut f, &game()).get("BOBSVI_WINDOWS_BAR_MB"), None);
        assert_eq!(settings(&mut f, &PlayArgs { windows_bar_mb: Some(0), ..game() }).get("BOBSVI_WINDOWS_BAR_MB"), Some("0"));
    }

    #[test]
    fn window_environment_opt_outs() {
        let mut f = Fake::this_pc();
        f.env.insert("BOBSVI_WATER_TRANSMISSION".into(), "0".into());
        f.env.insert("BOBSVI_HAIR_SHADOW_MASKS".into(), "0".into());
        let s = settings(&mut f, &PlayArgs { motion_blur: true, ..game() });
        assert_eq!(s.get("BOBSVI_SKIP_PIPELINES"), Some(format!("{},{}", WATER_TRANSMISSION.join(","), HAIR_SHADOW_MASKS.join(",")).as_str()));
        assert_eq!(s.get("BOBSVI_WATER_TRANSMISSION"), Some("0"));
    }

    #[test]
    fn exe_mode_is_play_nvidia_by_itself() {
        let mut f = Fake::this_pc();
        let exe = PlayArgs { exe: Some(Path::new(GAME).join(TITLE_EXE)), dry_run: true, ..PlayArgs::default() };
        let s = settings(&mut f, &exe);
        assert_eq!(s.get("BOBSVI_MENU_CONSOLE"), Some("series-s"));
        assert_eq!(s.get("BOBSVI_UPSCALE"), Some("dlss"));
        assert_eq!(s.get("BOBSVI_MENU_SMOOTH_MOTION"), Some("1"));
        assert!(run(&mut f, &PlayArgs { series_s: true, ..exe }).is_err());
    }

    #[test]
    fn menu_file_lines() {
        let m = read_menu("# x\r\n  bobsvi_a = 1 \r\nBOBSVI_B=\r\nnot=1\r\nBOBSVI_=2\r\nBOBSVI_A=3\r\n");
        assert_eq!(m.iter().collect::<Vec<_>>(), [("bobsvi_a", "3"), ("BOBSVI_B", "")]);
        assert_eq!(profile_line("BOBSVI_X =  a b"), Some(("BOBSVI_X".to_owned(), "a b")));
        let older = format!("{OLDER_PREFIX}Y=2");
        assert_eq!(profile_line(&older), Some(("BOBSVI_Y".to_owned(), "2")));
        assert_eq!(profile_line("BOBSVI_X: 1"), None);
        assert_eq!(kebab("PresentScale"), "present-scale");
    }
}
