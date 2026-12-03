//! BobsVI's setup and download commands, in Rust in place of the PowerShell scripts they come from:
//!
//! - `setup` (scripts\setup-pc.ps1): checks this PC for what the Direct3D 12 runtime needs and installs what
//!   is missing, asking before each piece;
//! - `get-dlss` (d3d12\scripts\get-nvidia-sdks.ps1): NVIDIA's DLSS and Streamline files into d3d12\nvidia-sdk;
//! - `get-d3d12` (d3d12\scripts\get-d3d12.ps1): Microsoft's D3D12 Agility SDK into target\diag\D3D12.
//!
//! The launcher (`bobsvi.exe`) hands `bobsvi setup ...`, `bobsvi get-dlss ...` and `bobsvi get-d3d12 ...` to
//! [`run`]. Downloads go through Windows' WinHTTP, hashes through its CNG and signatures through WinTrust; the
//! archives are read by [`zip`] here.

mod args;
#[cfg_attr(not(windows), allow(dead_code))]
mod json;
#[cfg_attr(not(windows), allow(dead_code))]
mod zip;

#[cfg(windows)]
mod console;
#[cfg(windows)]
mod d3d12;
#[cfg(windows)]
mod dlss;
#[cfg(windows)]
mod http;
#[cfg(windows)]
mod runtime_build;
#[cfg(windows)]
mod setup;
#[cfg(windows)]
mod sha256;
#[cfg(windows)]
mod signature;
#[cfg(windows)]
mod system;
#[cfg(windows)]
mod tools;

use std::path::{Path, PathBuf};

const USAGE: &str = "\
bobsvi setup [--check-only] [--yes] [--game <folder>] [--no-build] [--no-dlss]
    checks this PC for the Direct3D 12 runtime and installs what is missing, asking before each piece
bobsvi get-dlss [--no-streamline] [--dlss-tag <tag>] [--streamline-tag <tag>] [--dry-run]
    fetches NVIDIA's DLSS and Streamline files into d3d12\\nvidia-sdk
bobsvi get-d3d12 [--to <folder>] [--version <version>] [--dry-run]
    fetches Microsoft's newer Direct3D 12 runtime (the Agility SDK) into d3d12\\target\\diag\\D3D12
The scripts' spellings (-CheckOnly, -NoStreamline, -To ...) are taken too.";

/// Runs one command: `args[0]` is its name (`setup`, `get-dlss` or `get-d3d12`), the rest its options. The exit
/// code: for `setup` the number of pieces still missing, as setup-pc.ps1's; 0 or 1 for the others; 2 for a
/// command line that is not understood.
pub fn run(args: &[String]) -> i32 {
    let Some((command, rest)) = args.split_first() else {
        eprintln!("{USAGE}");
        return 2;
    };
    match command.as_str() {
        "help" | "-h" | "--help" | "/?" => {
            println!("{USAGE}");
            0
        }
        #[cfg(windows)]
        "setup" => setup::run(rest),
        #[cfg(windows)]
        "get-dlss" => dlss::run(rest),
        #[cfg(windows)]
        "get-d3d12" => d3d12::run(rest),
        #[cfg(not(windows))]
        "setup" | "get-dlss" | "get-d3d12" => {
            let _ = rest;
            eprintln!("bobsvi {command}: this command is for Windows only");
            2
        }
        other => {
            eprintln!("bobsvi: no command {other}\n{USAGE}");
            2
        }
    }
}

/// The repository's folder, the one with `d3d12\` in it: looked for above this program, then above the current
/// folder, then at the place this crate was built from (scripts\setup-pc.ps1 used its own place).
#[cfg_attr(not(windows), allow(dead_code))]
fn repo_root() -> anyhow::Result<PathBuf> {
    let is_repo = |dir: &Path| dir.join("d3d12").join("rust-toolchain.toml").is_file();
    let exe = std::env::current_exe().ok();
    let starts = [
        exe.as_deref().and_then(Path::parent).map(Path::to_path_buf),
        std::env::current_dir().ok(),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(3)
            .map(Path::to_path_buf),
    ];
    for start in starts.into_iter().flatten() {
        if let Some(dir) = start.ancestors().find(|dir| is_repo(dir)) {
            return Ok(dir.to_path_buf());
        }
    }
    anyhow::bail!(
        "the repository's folder (the one with d3d12\\ in it) is not above {} or the current folder",
        exe.as_deref()
            .map_or_else(|| "this program".into(), |e| e.display().to_string())
    )
}
