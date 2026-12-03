//! The build tools as setup-pc.ps1 and build-nvidia.ps1 looked for them: a program on PATH (Get-Command),
//! cargo's own folder, Visual Studio's C++ tools (vswhere), the Windows SDK and the Rust version
//! d3d12\rust-toolchain.toml pins.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The program `name` on `path` as Get-Command finds it: each folder in turn, with each of PATHEXT's
/// extensions.
pub(crate) fn which(name: &str, path: &OsStr) -> Option<PathBuf> {
    let extensions = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    for dir in std::env::split_paths(path).filter(|d| !d.as_os_str().is_empty()) {
        for extension in extensions.split(';').filter(|e| !e.is_empty()) {
            let candidate = dir.join(format!("{name}{extension}"));
            // Not metadata(): winget is an app execution alias, a link metadata() cannot follow.
            if std::fs::symlink_metadata(&candidate).is_ok_and(|m| !m.is_dir()) {
                return Some(candidate);
            }
        }
    }
    None
}

/// `dir` put first on `path`.
pub(crate) fn prepend(dir: &Path, path: &OsStr) -> OsString {
    let mut joined = dir.as_os_str().to_owned();
    if !path.is_empty() {
        joined.push(";");
        joined.push(path);
    }
    joined
}

/// Where rustup puts cargo: %CARGO_HOME%\bin, or %USERPROFILE%\.cargo\bin.
pub(crate) fn cargo_bin() -> PathBuf {
    match std::env::var_os("CARGO_HOME").filter(|h| !h.is_empty()) {
        Some(home) => PathBuf::from(home).join("bin"),
        None => PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
            .join(".cargo")
            .join("bin"),
    }
}

/// cargo on `path`, or in cargo's own folder where a window opened before Rust was installed does not have
/// that on PATH yet (the folder is then put first on `path`, as the scripts put it on theirs).
pub(crate) fn find_cargo(path: &mut OsString) -> Option<PathBuf> {
    let bin = cargo_bin();
    if which("cargo", path).is_none() && bin.join("cargo.exe").is_file() {
        *path = prepend(&bin, path);
    }
    which("cargo", path)
}

fn program_files_x86() -> PathBuf {
    std::env::var_os("ProgramFiles(x86)")
        .map_or_else(|| PathBuf::from(r"C:\Program Files (x86)"), PathBuf::from)
}

/// The installation folder of the newest Visual Studio with the x64 C++ tools, as vswhere gives it.
pub(crate) fn find_vc_tools() -> Option<String> {
    let vswhere = program_files_x86().join(r"Microsoft Visual Studio\Installer\vswhere.exe");
    if !vswhere.is_file() {
        return None;
    }
    let output = Command::new(vswhere)
        .args([
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
        ])
        .args(["-property", "installationPath", "-utf8"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string)
}

/// The newest Windows 10/11 SDK whose x64 libraries are there (its folder name, e.g. 10.0.26100.0).
pub(crate) fn find_windows_sdk() -> Option<String> {
    let kits = program_files_x86().join(r"Windows Kits\10\Lib");
    let mut names: Vec<String> = std::fs::read_dir(&kits)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    // Sort-Object Name -Descending.
    names.sort_by_key(|n| std::cmp::Reverse(n.to_lowercase()));
    names
        .into_iter()
        .find(|n| kits.join(n).join(r"um\x64\kernel32.lib").is_file())
}

/// The channel rust-toolchain.toml pins: the first line `channel = "..."` (the script's
/// '^\s*channel\s*=\s*"([^"]+)"').
pub(crate) fn pinned_channel(toml: &str) -> Option<String> {
    toml.lines().find_map(|line| {
        let line = line.trim_start();
        let rest = line
            .get(..7)
            .filter(|w| w.eq_ignore_ascii_case("channel"))
            .map(|_| &line[7..])?;
        let rest = rest
            .trim_start()
            .strip_prefix('=')?
            .trim_start()
            .strip_prefix('"')?;
        let value = &rest[..rest.find('"')?];
        (!value.is_empty()).then(|| value.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_of_the_real_pin() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(3)
            .unwrap();
        let toml = std::fs::read_to_string(repo.join(r"d3d12\rust-toolchain.toml")).unwrap();
        assert_eq!(pinned_channel(&toml).as_deref(), Some("1.98.1"));
    }

    #[test]
    fn channel_lines() {
        assert_eq!(
            pinned_channel("[toolchain]\n  Channel  =  \"nightly-2026-01-01\"\n").as_deref(),
            Some("nightly-2026-01-01")
        );
        assert_eq!(
            pinned_channel("channels = \"x\"\nchannel = \"1.2.3\"").as_deref(),
            Some("1.2.3")
        );
        assert_eq!(pinned_channel("# channel = \"1\"\n"), None);
        assert_eq!(pinned_channel("channel = \"\"\n"), None);
        assert_eq!(pinned_channel("channel = 1.2\n"), None);
    }

    #[test]
    fn which_finds_programs() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tool.exe"), b"").unwrap();
        std::fs::create_dir(dir.path().join("folder.exe")).unwrap();
        let path = prepend(dir.path(), OsStr::new(r"C:\nowhere"));
        // PATHEXT spells the extension in capitals; the file system ignores that.
        let found = which("tool", &path).unwrap();
        assert_eq!(
            found.to_string_lossy().to_lowercase(),
            dir.path().join("tool.exe").to_string_lossy().to_lowercase()
        );
        assert_eq!(which("folder", &path), None);
        assert_eq!(which("missing", &path), None);
    }
}
