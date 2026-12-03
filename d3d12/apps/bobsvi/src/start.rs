//! Carrying out what play.rs decided: the part of play-nvidia.ps1 after its dry run stops. The Smooth Motion copy,
//! the start's environment, the button prompts, the title's settings.xml, the shader and pipeline precompile, and
//! the game itself. Also the real `Host` the plan asks the machine through.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use crate::play::{self, Host, Plan, PlayArgs};
use crate::psmap::{ieq, text_lines};
use crate::repo::Repo;
use crate::{build, hooks, launcher, sys};

const GB: u64 = 1 << 30;

/// The machine as it is.
pub struct RealHost<'a> {
    pub repo: &'a Repo,
}

impl Host for RealHost<'_> {
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }
    fn read(&self, path: &Path) -> Option<String> {
        std::fs::read(path).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
    }
    fn env(&self, name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.is_empty())
    }
    fn vram(&self) -> u64 {
        sys::largest_vram()
    }
    fn ram(&self) -> u64 {
        sys::total_ram()
    }
    fn cards(&self) -> String {
        sys::display_adapter_names().join(";")
    }
    fn windows_build(&self) -> u32 {
        sys::windows_build()
    }
    fn cargo(&self) -> bool {
        build::cargo_found()
    }
    fn elevated(&self) -> bool {
        sys::elevated()
    }
    fn local_app_data(&self) -> PathBuf {
        launcher::local_data_dir()
    }
    fn say(&mut self, line: &str) {
        println!("{line}");
    }
    fn build(&mut self, profile: &str) -> i32 {
        build::run(self.repo, &build::BuildArgs::profile(profile))
    }
    fn copy_dir(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        copy_tree(from, to).map_err(|e| e.to_string())
    }
    fn replace_file(&mut self, path: &Path, text: &str) -> Result<(), String> {
        let tmp = PathBuf::from(format!("{}.tmp", path.display()));
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        // Only the file this start wrote goes when the move fails: whatever stood at that name is left alone.
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })
    }
    fn make_dirs(&mut self, dirs: &[PathBuf]) {
        for dir in dirs {
            if let Err(e) = std::fs::create_dir_all(dir) {
                println!("Could not make {}: {e}", dir.display());
            }
        }
    }
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// `bobsvi play`: decides the start, prints it (a dry run stops there) or carries it out. The exit code is the game's.
pub fn run(a: &PlayArgs, repo: &Repo, repo_given: Option<&Path>) -> i32 {
    if a.menu_restart && !a.dry_run {
        // The F1 menu's SAVE AND RESTART started this, and its own run is still ending.
        println!("Starting again in 3 s (the F1 menu's SAVE AND RESTART) ...");
        std::thread::sleep(Duration::from_secs(3));
    }
    let self_exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("bobsvi.exe"));
    let mut host = RealHost { repo };
    let plan = match play::plan(a, repo, &self_exe, repo_given, &mut host) {
        Ok(plan) => plan,
        Err(code) => return code,
    };
    if plan.dry_run {
        return 0;
    }
    execute(&plan, repo)
}

fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().and_then(|m| m.modified()).ok()
}

/// The values of `^\s*<key>\s*=\s*['"]([^'"]+)['"]` in bobsvi.toml (a backslash written twice is one).
fn toml_path(text: &str, key: &str) -> Option<String> {
    for line in text_lines(text) {
        let line = line.trim_start();
        let Some(rest) = line.get(..key.len()).filter(|k| k.eq_ignore_ascii_case(key)).map(|_| &line[key.len()..]) else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix('=') else { continue };
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix(['\'', '"']) else { continue };
        let end = rest.find(['\'', '"'])?;
        if end > 0 {
            return Some(rest[..end].replace(r"\\", r"\"));
        }
    }
    None
}

/// Whether bobsvi.toml names a cache folder (`^\s*cache_dir\s*=`).
fn toml_has_cache_dir(text: &str) -> bool {
    text_lines(text).iter().any(|line| {
        let line = line.trim_start();
        line.get(..9).is_some_and(|k| k.eq_ignore_ascii_case("cache_dir")) && line[9..].trim_start().starts_with('=')
    })
}

/// The start's environment, set on this process as the script set it on its window: other BOBSVI_* left over in
/// it go (where the files are stays), then the folders and the settings. The button-prompt hook runs in this process
/// and the game and the precompile inherit it, so all of them see what the script's tool and game saw.
fn apply_env(plan: &Plan, root: &Path) {
    const KEPT: [&str; 4] = ["CONFIG", "GAME_DIR", "CACHE_DIR", "DATA_DIR"];
    // BOBSVI_* and the same names under the project's older name, which the runtime reads as BOBSVI_* (names.rs).
    const PREFIXES: [&str; 2] = ["BOBSVI_", concat!("LEON", "IDA_")];
    let stale: Vec<OsString> = std::env::vars_os()
        .map(|(name, _)| name)
        .filter(|name| {
            let text = name.to_string_lossy();
            PREFIXES.iter().any(|p| {
                text.get(..p.len()).is_some_and(|head| head.eq_ignore_ascii_case(p))
                    && !KEPT.iter().any(|k| ieq(k, &text[p.len()..]))
            })
        })
        .collect();
    let mut set: Vec<(String, String)> = plan.extra_env.clone();
    set.extend(plan.settings.iter().map(|(k, v)| (k.to_owned(), v.to_owned())));
    // A shader cache of its own: one an earlier version of this fork filled does not fit this renderer's pipelines.
    let toml = std::fs::read_to_string(root.join("bobsvi.toml")).ok();
    let cache_set = set.iter().any(|(k, v)| ieq(k, "BOBSVI_CACHE_DIR") && !v.is_empty())
        || std::env::var_os("BOBSVI_CACHE_DIR").is_some_and(|v| !v.is_empty());
    if !cache_set && !toml.as_deref().is_some_and(toml_has_cache_dir) {
        set.push(("BOBSVI_CACHE_DIR".into(), launcher::local_data_dir().join(r"BobsVI\cache-nvidia-2").display().to_string()));
    }
    // SAFETY: `bobsvi play` runs on this one thread up to here (the hook's thread is started after this), so nothing
    // reads or writes the environment while it changes.
    unsafe {
        for name in stale {
            std::env::remove_var(name);
        }
        for (name, value) in set {
            // An empty value unsets, as `Set-Item Env:NAME ''` does.
            if value.is_empty() {
                std::env::remove_var(name);
            } else {
                std::env::set_var(name, value);
            }
        }
    }
}

/// Replaces `(<block>\s*<width value=")[^"]*(" />\s*<height value=")[^"]*(" />)` with the output size.
fn set_size_block(text: &str, block: &str, width: &str, height: &str) -> String {
    let open = format!("<{block}>");
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        let parsed = (|| {
            let s = after.trim_start().strip_prefix("<width value=\"")?;
            let w_end = s.find('"')?;
            let s = s[w_end..].strip_prefix("\" />")?.trim_start().strip_prefix("<height value=\"")?;
            let h_end = s.find('"')?;
            let s = s[h_end..].strip_prefix("\" />")?;
            Some(s)
        })();
        match parsed {
            Some(tail) => {
                let ws1 = &after[..after.len() - after.trim_start().len()];
                let mid_start = after.trim_start();
                let w_len = mid_start["<width value=\"".len()..].find('"').unwrap_or(0);
                let after_w = &mid_start["<width value=\"".len() + w_len + "\" />".len()..];
                let ws2 = &after_w[..after_w.len() - after_w.trim_start().len()];
                out.push_str(&rest[..at]);
                out.push_str(&format!("{open}{ws1}<width value=\"{width}\" />{ws2}<height value=\"{height}\" />"));
                rest = tail;
            }
            None => {
                out.push_str(&rest[..at + 1]);
                rest = &rest[at + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Replaces `(<name value=")[^"]*(" />)` with the value.
fn set_value(text: &str, name: &str, value: &str) -> String {
    let open = format!("<{name} value=\"");
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        match after.find('"').filter(|&end| after[end..].starts_with("\" />")) {
            Some(end) => {
                out.push_str(&rest[..at]);
                out.push_str(&format!("{open}{value}\" />"));
                rest = &after[end + "\" />".len()..];
            }
            None => {
                out.push_str(&rest[..at + 1]);
                rest = &rest[at + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Each `<data>\*\storage\settings\settings.xml`, rewritten by `change`; the first file is kept as .original.
fn rewrite_title_settings(data_dir: &Path, change: &dyn Fn(&str) -> String, said: &dyn Fn(&Path)) {
    let Ok(entries) = std::fs::read_dir(data_dir) else { return };
    for entry in entries.flatten() {
        let file = entry.path().join(r"storage\settings\settings.xml");
        let Ok(bytes) = std::fs::read(&file) else { continue };
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        let text = String::from_utf8_lossy(bytes).into_owned();
        let new = change(&text);
        if new != text {
            let original = PathBuf::from(format!("{}.original", file.display()));
            if !original.exists()
                && let Err(e) = std::fs::copy(&file, &original)
            {
                println!("Could not keep {}: {e}", original.display());
                continue;
            }
            match std::fs::write(&file, new) {
                Ok(()) => said(&file),
                Err(e) => println!("Could not write {}: {e}", file.display()),
            }
        }
    }
}

/// Runs one of the precompile's commands, quiet (BOBSVI_LOG=error), printing the lines of its own output `keep`
/// takes, indented.
fn precompile_step(runtime_exe: &Path, args: &[String], root: &Path, keep: &dyn Fn(&str) -> bool) {
    let child = Command::new(runtime_exe)
        .args(args)
        .current_dir(root)
        .env("BOBSVI_LOG", "error")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(e) => {
            println!("  could not start {}: {e}", runtime_exe.display());
            return;
        }
    };
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if keep(&line) {
                println!("  {line}");
            }
        }
    }
    let _ = child.wait();
}

fn contains_ci(line: &str, word: &str) -> bool {
    line.to_lowercase().contains(&word.to_lowercase())
}

/// NVIDIA's driver cache files (*.nvph) with their sizes and times.
fn driver_cache_files(dir: &Path) -> Vec<(String, u64, Option<SystemTime>)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("nvph")))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            meta.is_file().then(|| (e.file_name().to_string_lossy().into_owned(), meta.len(), meta.modified().ok()))
        })
        .collect()
}

fn execute(plan: &Plan, repo: &Repo) -> i32 {
    let root = &repo.d3d12;
    let local = launcher::local_data_dir();
    let mut runtime_exe = plan.runtime_exe.clone();
    if plan.smooth {
        // A copy under the name the NVIDIA App's Smooth Motion profile is set for, refreshed when the build changes.
        let sm = runtime_exe.with_file_name("bobsvi_sm.exe");
        if (!sm.exists() || modified(&sm) < modified(&runtime_exe)) && std::fs::copy(&runtime_exe, &sm).is_err() {
            // Still held by a game that has not quite gone: Windows lets it be renamed out of the way.
            let _ = std::fs::rename(&sm, sm.with_file_name(format!("bobsvi_sm.exe.old-{}", sys::clock())));
            if let Err(e) = std::fs::copy(&runtime_exe, &sm) {
                println!("Could not copy {} to {}: {e}", runtime_exe.display(), sm.display());
                return 1;
            }
        }
        runtime_exe = sm;
    }
    if let Some(dir) = runtime_exe.parent()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().contains(".old-") && entry.path().is_file() {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    apply_env(plan, root);

    // The keyboard-and-mouse and PlayStation button prompts: the title has only Xbox glyphs, and the layer serves
    // movies of the others in their place (docs/prompt_glyphs.md), which `bobsvi glyphs` builds when one is missing.
    // Two minutes at most: a start that waits for nobody stood still there once (2026-11-30).
    let exe_dir = plan.exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut glyph_args = vec!["--game".to_owned(), exe_dir.display().to_string()];
    if let Some(dir) = &plan.pc_glyphs {
        glyph_args.extend(["--pc-glyphs".to_owned(), dir.display().to_string()]);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let repo_root = repo.root.clone();
    std::thread::spawn(move || {
        let _ = tx.send(hooks::glyphs(&repo_root, &glyph_args));
    });
    // An exit code other than 0 is the hook's to explain (the script printed nothing for the tool's either). A thread
    // cannot be ended from outside as taskkill ended the tool: one still at work after two minutes is left to finish
    // while the game runs, and goes with this process.
    if rx.recv_timeout(Duration::from_secs(120)).is_err() {
        println!("Button prompts: not built (the tool had not finished after two minutes); the title shows its Xbox glyphs.");
    }

    // The title's own settings file (storage\settings\settings.xml in the data folder). With another output size than
    // the console's, it is told that size as its UI and fullscreen resolution: left at 0x0 it lays the UI out for
    // 3840x2160 and the weapon wheel and menus come out half again too big in a 2560x1440 picture (2026-11-27).
    // The data folder: the variable, else `data_dir` of bobsvi.toml beside the layer.
    let toml = std::fs::read_to_string(root.join("bobsvi.toml")).ok();
    let data_dir = std::env::var("BOBSVI_DATA_DIR")
        .ok()
        .filter(|d| !d.is_empty())
        .or_else(|| toml.as_deref().and_then(|t| toml_path(t, "data_dir")));
    let output = plan.settings.text("BOBSVI_OUTPUT").to_lowercase();
    if let (Some(dir), Some((w, h))) = (&data_dir, output.split_once('x'))
        && !w.is_empty()
        && !h.is_empty()
        && w.bytes().all(|b| b.is_ascii_digit())
        && h.bytes().all(|b| b.is_ascii_digit())
    {
        let (w, h) = (w.to_owned(), h.to_owned());
        rewrite_title_settings(
            Path::new(dir),
            &|text| {
                let text = set_size_block(text, "uiResolution", &w, &h);
                set_size_block(&text, "resolutionFullscreen", &w, &h)
            },
            &|file| {
                println!(
                    "The title's UI and fullscreen resolution: {w}x{h} written to its settings (the first file is {}.original).",
                    file.display()
                )
            },
        );
    }
    // --more BOBSVI_TITLE_GRAPHICS=performance writes the lighter set aki-runtime uses (Apply-LowVramSettings.ps1)
    // into the title's settings: off by default, on the Series X profile it changed nothing that could be measured.
    let graphics = plan.settings.get("BOBSVI_TITLE_GRAPHICS").filter(|v| !v.is_empty()).unwrap_or("keep");
    if ieq(graphics, "performance")
        && let Some(dir) = &data_dir
    {
        const LIGHTER: [(&str, &str); 13] = [
            ("rtDynamicShadows", "false"),
            ("rtLODLightShadows", "false"),
            ("ssroSampleCount", "0"),
            ("motionBlur", "false"),
            ("shadowParticleShadows", "false"),
            ("sharpenEnabled", "false"),
            ("grassLod", "0.300000"),
            ("lodScale", "0.600000"),
            ("vehicleHDCount", "0"),
            ("directionalScreenSpaceShadowQuality", "0.000000"),
            ("worldHeightShadowQuality", "0.000000"),
            ("anisotropicFiltering", "16"),
            ("vSync", "0"),
        ];
        rewrite_title_settings(
            Path::new(dir),
            &|text| LIGHTER.iter().fold(text.to_owned(), |t, (name, value)| set_value(&t, name, value)),
            &|file| println!("The title's graphics settings: the lighter set written (the first file is {}.original).", file.display()),
        );
    }

    // Shaders and pipelines are made before the title starts, not while it plays: every shader of the title's
    // archive is translated into the cache with this start's settings, then the host pipelines earlier runs drew
    // with are made in processes of their own, so that the driver's cache on disk has them.
    if !plan.no_precompile {
        let archive = exe_dir.join("shaders.rpf");
        let from = if archive.exists() { archive } else { exe_dir.clone() };
        println!("Precompiling shaders (minutes the first time, seconds after; --no-precompile skips it) ...");
        precompile_step(&runtime_exe, &["shaders".into(), from.display().to_string()], root, &|l| {
            contains_ci(l, "shaders in the cache") || contains_ci(l, "do not translate")
        });
        println!("Precompiling the pipelines earlier runs drew with ...");
        // The driver keeps what these processes compile in its own files, of at most its "Shader Cache Size" each.
        // Which files are this game's is told by which ones the precompile touches.
        let dx_cache = local.join(r"NVIDIA\DXCache");
        let before: HashMap<String, Option<SystemTime>> =
            driver_cache_files(&dx_cache).into_iter().map(|(name, _, time)| (name.to_lowercase(), time)).collect();
        let changed = |name: &str, time: &Option<SystemTime>| before.get(&name.to_lowercase()) != Some(time);
        // The pipelines made before are not made again (warm-done.txt), so a driver cache emptied since left them all
        // to be compiled in the game. The files the last precompile wrote are noted with their sizes; if one of them
        // is gone, or smaller than it was, every pipeline is made again.
        let cache_root = std::env::var("BOBSVI_CACHE_DIR")
            .ok()
            .filter(|d| !d.is_empty())
            .or_else(|| toml.as_deref().and_then(|t| toml_path(t, "cache_dir")));
        let pipeline_dir = cache_root.map(|c| PathBuf::from(c).join("pipelines"));
        let noted_file = pipeline_dir.as_ref().map(|d| d.join("driver-cache-files.txt"));
        // --precompile-all makes every pipeline the title has created in any earlier run (known-pipelines.bin), not
        // only those drawn with: some 88,000 against 4,000, an hour or more the first time.
        let mut warm: Vec<String> = vec!["warm".into()];
        if !plan.precompile_all {
            warm.push("--used".into());
        } else {
            println!("  --precompile-all: every pipeline the title has created, into the driver's cache. An hour or more the");
            println!("  first time; set NVIDIA's Shader Cache Size to Unlimited, or what does not fit is compiled in the game.");
        }
        let noted_text = noted_file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        let mut gone = Vec::new();
        if let Some(text) = &noted_text {
            // Lines are "<file>" (older launchers) or "<file> <bytes>".
            for line in text_lines(text).into_iter().filter(|l| !l.is_empty()) {
                let (name, bytes) = line.split_once(' ').unwrap_or((line, ""));
                let size = dx_cache.join(name).metadata().ok().map(|m| m.len());
                let smaller = !bytes.is_empty() && size.is_some_and(|s| s < bytes.trim().parse::<u64>().unwrap_or(0));
                if size.is_none() || smaller {
                    gone.push(name.to_owned());
                }
            }
            if !gone.is_empty() {
                println!("  NVIDIA's shader cache for this game was emptied ({}): its pipelines are made again (minutes).", gone.join(", "));
                warm.push("--again".into());
            }
        }
        precompile_step(&runtime_exe, &warm, root, &|l| {
            let digits = l.bytes().take_while(u8::is_ascii_digit).count();
            contains_ci(l, "pipelines known")
                || (digits > 0 && l[digits..].starts_with(" of "))
                || contains_ci(l, "made in")
                || contains_ci(l, "pipeline library")
        });
        let after = driver_cache_files(&dx_cache);
        if let (Some(file), Some(dir)) = (&noted_file, &pipeline_dir)
            && dir.exists()
        {
            // The files this precompile wrote, at their sizes now, and those noted before that it left alone (a
            // precompile with nothing to make writes few of them). After pipelines made again, the old note goes.
            let mut noted: Vec<(String, String)> = Vec::new();
            if gone.is_empty()
                && let Some(text) = &noted_text
            {
                for line in text_lines(text).into_iter().filter(|l| !l.is_empty()) {
                    let (name, bytes) = line.split_once(' ').unwrap_or((line, ""));
                    noted.push((name.to_owned(), bytes.to_owned()));
                }
            }
            for (name, size, time) in &after {
                if changed(name, time) {
                    match noted.iter_mut().find(|(n, _)| ieq(n, name)) {
                        Some(entry) => entry.1 = size.to_string(),
                        None => noted.push((name.clone(), size.to_string())),
                    }
                }
            }
            if !noted.is_empty() {
                let text: String = noted.iter().map(|(n, b)| format!("{}\r\n", format!("{n} {b}").trim_end())).collect();
                if let Err(e) = std::fs::write(file, text) {
                    println!("  Could not write {}: {e}", file.display());
                }
            }
        }
        if let Some((name, _, _)) = after.iter().find(|(name, size, time)| *size >= 4 * GB && changed(name, time)) {
            println!(
                "WARNING: NVIDIA's shader cache for this game is full ({}, 4 GB): what was compiled just now is not kept, and the game will compile it again while it runs. Set 'Shader Cache Size' to Unlimited in the NVIDIA Control Panel (Manage 3D settings), or delete that file while the game is closed.",
                dx_cache.join(name).display()
            );
        }
    }

    let stamp = sys::stamp();
    let mut game = Command::new(&runtime_exe);
    game.args(["run".as_ref(), plan.exe.as_os_str(), "--execute".as_ref(), "--console".as_ref(), plan.console.as_ref()]);
    // bobsvi.toml is looked for here.
    game.current_dir(root);
    if plan.capture {
        let dir = local.join(r"BobsVI\captures").join(&stamp);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            println!("Could not make {}: {e}", dir.display());
        }
        println!("F9 saves a frame to {}", dir.display());
        game.env("BOBSVI_CAPTURE", &dir).env("BOBSVI_DUMP_TARGETS", "1");
    }
    if plan.log {
        let logs = launcher::logs_dir();
        if let Err(e) = std::fs::create_dir_all(&logs) {
            println!("Could not make {}: {e}", logs.display());
        }
        // The newest four logs stay (with this start's, five).
        let mut old: Vec<(Option<SystemTime>, PathBuf)> = std::fs::read_dir(&logs)
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|e| {
                        let name = e.file_name().to_string_lossy().to_lowercase();
                        name.starts_with("play-") && name.ends_with(".log")
                    })
                    .map(|e| (modified(&e.path()), e.path()))
                    .collect()
            })
            .unwrap_or_default();
        old.sort_by_key(|entry| std::cmp::Reverse(entry.0));
        for (_, path) in old.into_iter().skip(4) {
            let _ = std::fs::remove_file(path);
        }
        let file = logs.join(format!("play-{stamp}.log"));
        println!("log: {}", file.display());
        match std::fs::File::create(&file) {
            Ok(f) => {
                game.stderr(f);
            }
            Err(e) => println!("Could not make {}: {e}", file.display()),
        }
    }
    match game.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            println!("Could not start {}: {e}", runtime_exe.display());
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_titles_sizes_are_rewritten_as_the_regex_did() {
        let xml = "<a>\r\n  <uiResolution>\r\n    <width value=\"0\" />\r\n    <height value=\"0\" />\r\n  </uiResolution>\r\n  <resolutionFullscreen><width value=\"3840\" /><height value=\"2160\" /></resolutionFullscreen>\r\n  <uiResolution><width value=\"1\" /></uiResolution>\r\n</a>";
        let got = set_size_block(xml, "uiResolution", "2560", "1440");
        let got = set_size_block(&got, "resolutionFullscreen", "2560", "1440");
        assert_eq!(
            got,
            "<a>\r\n  <uiResolution>\r\n    <width value=\"2560\" />\r\n    <height value=\"1440\" />\r\n  </uiResolution>\r\n  <resolutionFullscreen><width value=\"2560\" /><height value=\"1440\" /></resolutionFullscreen>\r\n  <uiResolution><width value=\"1\" /></uiResolution>\r\n</a>"
        );
        assert_eq!(set_value("<motionBlur value=\"true\" /><motionBlurX value=\"1\" />", "motionBlur", "false"), "<motionBlur value=\"false\" /><motionBlurX value=\"1\" />");
    }

    #[test]
    fn bobsvi_toml_paths() {
        let toml = "# x\r\n  Data_Dir = \"D:\\\\BobsVI\\\\data\"\r\ncache_dir='C:\\c'\r\n";
        assert_eq!(toml_path(toml, "data_dir"), Some(r"D:\BobsVI\data".into()));
        assert_eq!(toml_path(toml, "cache_dir"), Some(r"C:\c".into()));
        assert!(toml_has_cache_dir(toml));
        assert!(!toml_has_cache_dir("cache_dirs = 1"));
    }
}
