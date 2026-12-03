//! `bobsvi build`: d3d12\scripts\build-nvidia.ps1. Builds the runtime the way `bobsvi play` expects it: the diag
//! profile with diagnostics (the F1 menu, the F3 panel and several NVIDIA settings are diagnostics switches), with
//! DLSS when NVIDIA's SDK is in d3d12\nvidia-sdk\DLSS (`bobsvi get-dlss` fetches it).
//!
//! - `--profile play`: the same code optimized across crates (Cargo.toml's `play`: thin LTO, one code generation unit
//!   per crate), into target\play; it takes far longer to build than diag. BobsVI's starts take it once it is there.
//! - `--profile pgo`: BobsVI turbo, step 1: the play build instrumented to record which code the title runs
//!   (-Cprofile-generate), into target\pgo. Played once (`bobsvi play --build pgo`) it writes target\pgo-data.
//! - `--profile turbo`: step 2: merges that record (llvm-profdata, from rustup's llvm-tools) and builds the play build
//!   from it (-Cprofile-use), into target\turbo.
//! - Both are compiled for this PC's processor (`--target-cpu`, native by default: the build may not start on another
//!   processor) and leave out the diagnostics build's counting allocator (feature lean-alloc).
//!
//! A build with DLSS links NVIDIA's loader library: it is for your own use, not for passing on.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::repo::Repo;

#[derive(clap::Args, Clone, Debug)]
pub struct BuildArgs {
    /// diag (the default), play, pgo, turbo or release.
    #[arg(long, default_value = "diag", value_parser = parse_profile)]
    pub profile: String,
    /// Your checkout of github.com/NVIDIA/DLSS, if not d3d12\nvidia-sdk\DLSS.
    #[arg(long, value_name = "DIR")]
    pub dlss_sdk: Option<PathBuf>,
    /// Without DLSS even when its SDK is there.
    #[arg(long)]
    pub no_dlss: bool,
    /// The processor pgo and turbo are compiled for.
    #[arg(long, default_value = "native", value_name = "CPU")]
    pub target_cpu: String,
    /// Prints the cargo command (and its environment) and stops: nothing is built, merged or written.
    #[arg(long)]
    pub dry_run: bool,
}

impl BuildArgs {
    pub fn profile(profile: &str) -> Self {
        Self { profile: profile.to_owned(), dlss_sdk: None, no_dlss: false, target_cpu: "native".into(), dry_run: false }
    }
}

fn parse_profile(value: &str) -> Result<String, String> {
    let lower = value.to_ascii_lowercase();
    match lower.as_str() {
        "diag" | "play" | "pgo" | "turbo" | "release" => Ok(lower),
        _ => Err("diag, play, pgo, turbo or release".into()),
    }
}

/// Where rustup puts cargo: %CARGO_HOME%\bin, else %USERPROFILE%\.cargo\bin.
pub fn cargo_bin_dir() -> PathBuf {
    match std::env::var_os("CARGO_HOME") {
        Some(home) if !home.is_empty() => PathBuf::from(home).join("bin"),
        _ => PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".cargo").join("bin"),
    }
}

/// A program on PATH, as `Get-Command` finds it.
pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for ext in ["exe", "cmd", "bat", "com"] {
            let file = dir.join(format!("{name}.{ext}"));
            if file.is_file() {
                return Some(file);
            }
        }
    }
    None
}

/// PATH with rustup's folder in front, when cargo is not on PATH but is there: a window opened before Rust was
/// installed does not have it.
pub fn path_with_cargo() -> Option<OsString> {
    if which("cargo").is_some() || !cargo_bin_dir().join("cargo.exe").is_file() {
        return None;
    }
    let mut dirs = vec![cargo_bin_dir()];
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    std::env::join_paths(dirs).ok()
}

/// Whether cargo can build the runtime: on PATH, or where rustup puts it.
pub fn cargo_found() -> bool {
    which("cargo").is_some() || cargo_bin_dir().join("cargo.exe").is_file()
}

/// A command run with rustup's folder on PATH when it was missing there.
fn tool(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    if let Some(path) = path_with_cargo() {
        command.env("PATH", path);
    }
    command
}

fn quote(arg: &str) -> String {
    if arg.is_empty() || arg.contains([' ', '"', '\t']) { format!("\"{arg}\"") } else { arg.to_owned() }
}

/// Builds; returns the exit code (cargo's, or 1 when something it needs is missing).
pub fn run(repo: &Repo, a: &BuildArgs) -> i32 {
    let root = &repo.d3d12;
    if !cargo_found() {
        println!("No cargo: building the runtime needs Rust and Visual Studio's C++ build tools.");
        println!("`bobsvi setup` checks this PC and installs them.");
        return 1;
    }
    let sdk = a.dlss_sdk.clone().unwrap_or_else(|| root.join("nvidia-sdk").join("DLSS"));
    // mimalloc is the process allocator: with the system heap a quarter of the submitting thread's running time was
    // in the heap (profile of 2026-11-27), and the same view took 95 ms a frame against 78 with it.
    let mut features = String::from("diagnostics,mimalloc");
    let mut env: Vec<(&str, String)> = Vec::new();
    if !a.no_dlss && sdk.join(r"lib\Windows_x86_64\x64\nvsdk_ngx_d.lib").is_file() {
        let sdk = std::path::absolute(&sdk).unwrap_or(sdk);
        println!("Building with DLSS (SDK: {})", sdk.display());
        env.push(("BOBSVI_DLSS_SDK", sdk.display().to_string()));
        features = "diagnostics,dlss,mimalloc".into();
    } else {
        println!("Building without DLSS (bobsvi get-dlss fetches its files; without them the picture is stretched to the screen)");
    }
    // BobsVI turbo: the code generation flags go to the layer's crates only. With an explicit --target, RUSTFLAGS do
    // not reach build scripts and procedural macros (which would be instrumented and write records of the build
    // itself); the result lands in target\<triple>\<profile> and is copied to target\<profile>, where the starts look.
    // The flags go through CARGO_ENCODED_RUSTFLAGS (one flag per field), so a path with a space stays one flag.
    let pgo_data = root.join("target").join("pgo-data");
    let triple = "x86_64-pc-windows-msvc";
    let profile = a.profile.as_str();
    let mut target_args: Vec<String> = Vec::new();
    if profile == "pgo" || profile == "turbo" {
        features.push_str(",lean-alloc");
        let mut flags = vec![format!("-Ctarget-cpu={}", a.target_cpu)];
        if profile == "pgo" {
            features.push_str(",pgo-dump");
            if !a.dry_run
                && let Err(e) = std::fs::create_dir_all(&pgo_data)
            {
                println!("Could not make {}: {e}", pgo_data.display());
                return 1;
            }
            flags.push(format!("-Cprofile-generate={}", pgo_data.display()));
        } else {
            let sysroot = tool("rustc").args(["--print", "sysroot"]).output();
            let sysroot = match sysroot {
                Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_owned(),
                _ => String::new(),
            };
            let profdata = Path::new(&sysroot).join(format!(r"lib\rustlib\{triple}\bin\llvm-profdata.exe"));
            if sysroot.is_empty() || !profdata.is_file() {
                println!("No llvm-profdata: rustup component add llvm-tools (in the d3d12 folder), then this again.");
                return 1;
            }
            let raw: Vec<PathBuf> = std::fs::read_dir(&pgo_data)
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("profraw")))
                        .collect()
                })
                .unwrap_or_default();
            if raw.is_empty() {
                println!(
                    "No record in {} yet: build --profile pgo and play it once (bobsvi play --build pgo) first.",
                    pgo_data.display()
                );
                return 1;
            }
            let merged = pgo_data.join("merged.profdata");
            let bytes: u64 = raw.iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum();
            if a.dry_run {
                println!("Would merge: {} merge -o {} ({} file(s))", profdata.display(), merged.display(), raw.len());
            } else {
                let status = Command::new(&profdata).arg("merge").arg("-o").arg(&merged).args(&raw).status();
                if !status.is_ok_and(|s| s.success()) {
                    println!("llvm-profdata could not merge the record.");
                    return 1;
                }
                let mb = crate::psmap::round_even(bytes as f64 / (1u64 << 20) as f64);
                println!("Record merged: {} file(s), {mb} MB -> {}", raw.len(), merged.display());
            }
            flags.push(format!("-Cprofile-use={}", merged.display()));
        }
        println!("Code generation: {} (features {features})", flags.join(" "));
        env.push(("CARGO_ENCODED_RUSTFLAGS", flags.join("\u{1f}")));
        target_args = vec!["--target".into(), triple.into()];
    }
    let mut args: Vec<String> =
        ["build", "--locked", "--profile", profile, "-p", "bobsvi-runtime", "--features", &features].map(String::from).to_vec();
    args.extend(target_args.iter().cloned());
    if a.dry_run {
        println!("In {}:", root.display());
        for (name, value) in &env {
            println!("  {name}={}", value.replace('\u{1f}', " "));
        }
        println!("  cargo {}", args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" "));
        return 0;
    }
    let mut cargo = tool("cargo");
    cargo.args(&args).current_dir(root);
    for (name, value) in &env {
        cargo.env(name, value);
    }
    let code = match cargo.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            println!("Could not start cargo: {e}");
            return 1;
        }
    };
    if code != 0 {
        return code;
    }
    let out = repo.target(profile);
    if !target_args.is_empty() {
        if let Err(e) = std::fs::create_dir_all(&out) {
            println!("Could not make {}: {e}", out.display());
            return 1;
        }
        for file in ["bobsvi-runtime.exe", "bobsvi-runtime.pdb"] {
            let from = root.join("target").join(triple).join(profile).join(file);
            if let Err(e) = std::fs::copy(&from, out.join(file)) {
                println!("Could not copy {}: {e}", from.display());
                return 1;
            }
        }
    }
    // What the build was made with, for the starts: a diag build without DLSS is made again once the SDK is there.
    if let Err(e) = std::fs::write(out.join("built-with.txt"), format!("{features}\r\n")) {
        println!("Could not write {}: {e}", out.join("built-with.txt").display());
    }
    let next = if profile == "diag" { String::new() } else { format!(" --build {profile}") };
    println!("Built: {}. Next: bobsvi play --game <your game folder>{next}", out.join("bobsvi-runtime.exe").display());
    0
}
