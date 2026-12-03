//! Building the runtime for `setup`. Where bobsvi.exe is beside this program (it runs this program, or this
//! program is it), `bobsvi build` does it, so the launcher's own build is the one used. Elsewhere cargo runs
//! as d3d12\scripts\build-nvidia.ps1 runs it for its default profile (diag): with DLSS where NVIDIA's files are
//! in d3d12\nvidia-sdk\DLSS, and built-with.txt written beside bobsvi-runtime.exe afterwards.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::tools;

/// The features build-nvidia.ps1 builds with: mimalloc is the process allocator, and diagnostics carries the
/// launcher's switches.
const FEATURES: &str = "diagnostics,mimalloc";
const FEATURES_DLSS: &str = "diagnostics,dlss,mimalloc";

/// bobsvi.exe in this program's folder.
fn bobsvi_beside() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bobsvi = exe.parent()?.join("bobsvi.exe");
    bobsvi.is_file().then_some(bobsvi)
}

/// Builds the runtime in `d3d12` (the runtime's folder); the build's exit code. `path` is PATH for the tools.
pub(crate) fn build(d3d12: &Path, no_dlss: bool, path: &OsString) -> i32 {
    match bobsvi_beside() {
        Some(bobsvi) => {
            let mut command = Command::new(&bobsvi);
            command.arg("build").env("PATH", path);
            if no_dlss {
                command.arg("--no-dlss");
            }
            run(command, &bobsvi.display().to_string())
        }
        None => cargo_build(d3d12, no_dlss, path.clone()),
    }
}

/// build-nvidia.ps1 with no options (or -NoDlss).
fn cargo_build(root: &Path, no_dlss: bool, mut path: OsString) -> i32 {
    let Some(cargo) = tools::find_cargo(&mut path) else {
        println!("No cargo: building the runtime needs Rust and Visual Studio's C++ build tools.");
        println!("Setup.bat in the repository's folder checks this PC and installs them.");
        return 1;
    };
    let dlss_sdk = root.join("nvidia-sdk").join("DLSS");
    let mut command = Command::new(cargo);
    let features = if !no_dlss
        && dlss_sdk
            .join(r"lib\Windows_x86_64\x64\nvsdk_ngx_d.lib")
            .is_file()
    {
        let sdk = std::path::absolute(&dlss_sdk).unwrap_or(dlss_sdk);
        println!("Building with DLSS (SDK: {})", sdk.display());
        command.env("BOBSVI_DLSS_SDK", sdk);
        FEATURES_DLSS
    } else {
        println!(
            "Building without DLSS (Get-NVIDIA-DLSS.cmd fetches its files; without them the picture is stretched to the screen)"
        );
        FEATURES
    };
    command
        .args([
            "build",
            "--locked",
            "--profile",
            "diag",
            "-p",
            "bobsvi-runtime",
            "--features",
            features,
        ])
        .current_dir(root)
        .env("PATH", &path);
    let code = run(command, "cargo");
    if code == 0 {
        // As Set-Content -Encoding ascii writes it: the line and a line end.
        let built_with = root.join(r"target\diag\built-with.txt");
        if let Err(e) = std::fs::write(&built_with, format!("{features}\r\n")) {
            println!("Could not write {}: {e}", built_with.display());
        }
        println!(
            "Built: {}. Next: scripts\\play-nvidia.ps1 -Exe <your copy's executable>",
            root.join(r"target\diag\bobsvi-runtime.exe").display()
        );
    }
    code
}

/// Runs `command` in this window and returns its exit code (1 where it did not start).
fn run(mut command: Command, name: &str) -> i32 {
    match command.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            println!("{name} did not start: {e}");
            1
        }
    }
}
