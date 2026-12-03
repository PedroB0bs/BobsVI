//! `bobsvi get-dlss`: d3d12\scripts\get-nvidia-sdks.ps1 in Rust. Fetches the few NVIDIA files DLSS and DLSS
//! frame generation need (about 70 MB) from NVIDIA's own GitHub into d3d12\nvidia-sdk (git-ignored). They are
//! NVIDIA's, under NVIDIA's licences (saved beside them); this repository does not and may not carry them.
//!
//! DLSS: the library the build links and the DLL the game loads, at NVIDIA's release tag. Frame generation:
//! Streamline's five DLLs, taken out of NVIDIA's 263 MB release archive by byte ranges without downloading the
//! rest (the whole archive where the server does not give ranges), and the frame generation model.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};

use crate::args;
use crate::console::{self, Color};
use crate::http::Client;
use crate::zip::{self, Archive, FileSource, Source};

pub(crate) const DLSS_TAG: &str = "v310.9.16";
pub(crate) const STREAMLINE_TAG: &str = "v2.14.16";
/// The DLSS files, by their path in NVIDIA's DLSS repository: the licence, the library the build links (4 MB)
/// and the DLL the game loads (56 MB).
pub(crate) const DLSS_FILES: [&str; 3] = [
    "LICENSE.txt",
    "lib/Windows_x86_64/x64/nvsdk_ngx_d.lib",
    "lib/Windows_x86_64/rel/nvngx_dlss.dll",
];
/// Streamline's DLLs taken: sl.<name>.dll.
pub(crate) const STREAMLINE_DLLS: [&str; 5] = ["interposer", "common", "dlss_g", "reflex", "pcl"];
/// The frame generation model, by its path in the DLSS repository.
pub(crate) const MODEL: &str = "lib/Windows_x86_64/rel/nvngx_dlssg.dll";

const MB: f64 = (1u64 << 20) as f64;

/// What one run fetches and where it goes.
#[derive(Debug, Clone)]
pub(crate) struct Plan {
    pub(crate) dlss_tag: String,
    pub(crate) streamline_tag: String,
    /// Frame generation's files too (not -NoStreamline).
    pub(crate) streamline: bool,
    /// d3d12\nvidia-sdk.
    pub(crate) sdk: PathBuf,
}

impl Plan {
    /// The default: both, at the tags tested, into `<d3d12>\nvidia-sdk`.
    pub(crate) fn new(d3d12: &Path) -> Self {
        Self {
            dlss_tag: DLSS_TAG.into(),
            streamline_tag: STREAMLINE_TAG.into(),
            streamline: true,
            sdk: d3d12.join("nvidia-sdk"),
        }
    }

    fn raw(&self) -> String {
        format!(
            "https://raw.githubusercontent.com/NVIDIA/DLSS/{}",
            self.dlss_tag
        )
    }

    pub(crate) fn dlss_dir(&self) -> PathBuf {
        self.sdk.join("DLSS")
    }

    /// Each DLSS file: its path in the repository, its address and where it goes.
    pub(crate) fn dlss_files(&self) -> Vec<(&'static str, String, PathBuf)> {
        DLSS_FILES
            .iter()
            .map(|&f| {
                (
                    f,
                    format!("{}/{f}", self.raw()),
                    self.dlss_dir().join(f.replace('/', "\\")),
                )
            })
            .collect()
    }

    pub(crate) fn streamline_dir(&self) -> PathBuf {
        self.sdk.join("Streamline")
    }

    pub(crate) fn streamline_bin(&self) -> PathBuf {
        self.streamline_dir().join(r"bin\x64")
    }

    pub(crate) fn streamline_url(&self) -> String {
        let tag = &self.streamline_tag;
        format!(
            "https://github.com/NVIDIA-RTX/Streamline/releases/download/{tag}/streamline-sdk-{tag}.zip"
        )
    }

    /// Where the whole archive goes when it has to be downloaded (deleted afterwards).
    pub(crate) fn streamline_zip(&self) -> PathBuf {
        self.sdk
            .join(format!("streamline-sdk-{}.zip", self.streamline_tag))
    }

    /// The frame generation model's address and where it goes.
    pub(crate) fn model(&self) -> (String, PathBuf) {
        (
            format!("{}/{MODEL}", self.raw()),
            self.streamline_bin().join("nvngx_dlssg.dll"),
        )
    }
}

pub(crate) fn run(args: &[String]) -> i32 {
    let options = match args::parse(
        args,
        &["nostreamline", "dryrun"],
        &["dlsstag", "streamlinetag"],
    ) {
        Ok(options) => options,
        Err(e) => {
            eprintln!("bobsvi get-dlss: {e}");
            return 2;
        }
    };
    let repo = match crate::repo_root() {
        Ok(repo) => repo,
        Err(e) => {
            console::line(&format!("{e:#}"), Some(Color::Red));
            return 1;
        }
    };
    let mut plan = Plan::new(&repo.join("d3d12"));
    plan.streamline = !options.switch("nostreamline");
    if let Some(tag) = options.value("dlsstag") {
        plan.dlss_tag = tag.into();
    }
    if let Some(tag) = options.value("streamlinetag") {
        plan.streamline_tag = tag.into();
    }
    if options.switch("dryrun") {
        dry_run(&plan);
        return 0;
    }
    match fetch(&plan) {
        Ok(()) => 0,
        Err(e) => {
            console::line(&format!("{e:#}"), Some(Color::Red));
            1
        }
    }
}

fn there(path: &Path) -> &'static str {
    if path.exists() {
        " (there already)"
    } else {
        ""
    }
}

/// What a run would fetch and where, without fetching anything.
fn dry_run(plan: &Plan) {
    println!(
        "NVIDIA DLSS {} from github.com/NVIDIA/DLSS (about 60 MB):",
        plan.dlss_tag
    );
    for (_, url, to) in plan.dlss_files() {
        println!("  {url}\n    -> {}{}", to.display(), there(&to));
    }
    if plan.streamline {
        let (sl, bin) = (plan.streamline_dir(), plan.streamline_bin());
        println!(
            "NVIDIA Streamline {} from github.com/NVIDIA-RTX/Streamline (about 10 MB):",
            plan.streamline_tag
        );
        let dlls = STREAMLINE_DLLS.map(|d| format!("sl.{d}.dll")).join(", ");
        println!("  {}", plan.streamline_url());
        println!(
            "    bin/x64/ {dlls} and the licences there -> {}{}",
            bin.display(),
            there(&bin.join("sl.interposer.dll"))
        );
        println!("    license.txt -> {}", sl.join("license.txt").display());
        println!(
            "    (the whole archive, where taking them out in place fails: {})",
            plan.streamline_zip().display()
        );
        let (url, model) = plan.model();
        println!("  {url}\n    -> {}{}", model.display(), there(&model));
    }
    println!("Dry run: nothing was fetched.");
}

/// get-nvidia-sdks.ps1's work.
pub(crate) fn fetch(plan: &Plan) -> Result<()> {
    let client = Client::new("get-nvidia-sdks")?;
    let dlss = plan.dlss_dir();
    println!(
        "NVIDIA DLSS {} from github.com/NVIDIA/DLSS (about 60 MB):",
        plan.dlss_tag
    );
    for (f, url, to) in plan.dlss_files() {
        if to.exists() {
            println!("  {f} is there already");
            continue;
        }
        println!("  {f}");
        get_file(&client, &url, &to)?;
    }
    println!(
        "  NVIDIA's licence for these: {}",
        dlss.join("LICENSE.txt").display()
    );

    if plan.streamline {
        let (sl, bin) = (plan.streamline_dir(), plan.streamline_bin());
        println!(
            "NVIDIA Streamline {} from github.com/NVIDIA-RTX/Streamline (about 10 MB):",
            plan.streamline_tag
        );
        if bin.join("sl.interposer.dll").exists() {
            println!("  the Streamline DLLs are there already");
        } else {
            let url = plan.streamline_url();
            if let Err(e) = take_from_server(&client, &url, &sl) {
                println!("  Taking the files out of the archive in place did not work ({e:#}).");
            }
            if !bin.join("sl.interposer.dll").exists() {
                println!("  Getting the whole archive instead (263 MB) ...");
                let zip = plan.streamline_zip();
                get_file(&client, &url, &zip)?;
                let result = take_from_whole_archive(&zip, &sl, &bin);
                let _ = std::fs::remove_file(&zip);
                result?;
            }
        }
        let (url, model) = plan.model();
        if model.exists() {
            println!("  nvngx_dlssg.dll is there already");
        } else {
            println!("  nvngx_dlssg.dll");
            get_file(&client, &url, &model)?;
        }
        println!(
            "  licences: {} (Streamline) and NVIDIA's DLSS licence above (nvngx_dlssg.dll)",
            sl.join("license.txt").display()
        );
    }
    println!();
    println!(
        "Done. The next start of scripts\\play-nvidia.ps1 builds the layer with DLSS (about a minute) and uses it."
    );
    Ok(())
}

/// One file from `url` into `to`: downloaded beside it as `<to>.part`, then put in its place.
fn get_file(client: &Client, url: &str, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("could not make {}", parent.display()))?;
    }
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    if let Err(e) = client.download(url, &part) {
        let _ = std::fs::remove_file(&part);
        return Err(e.context(format!("could not get {url}")));
    }
    std::fs::rename(&part, to).with_context(|| format!("could not put {} in place", to.display()))
}

/// A file on a server, read by byte ranges.
struct Remote<'a> {
    client: &'a Client,
    url: String,
    size: u64,
}

impl Source for Remote<'_> {
    fn size(&self) -> u64 {
        self.size
    }

    fn range(&mut self, first: u64, last: u64) -> Result<Vec<u8>> {
        self.client.range(&self.url, first, last)
    }
}

/// The script's Get-FromZip: the wanted files out of the zip at `url` without downloading the whole of it,
/// first asking where it really is (the address redirects) and how long it is.
fn take_from_server(client: &Client, url: &str, into: &Path) -> Result<usize> {
    let (real, size) = client.head(url)?;
    take_from_zip(
        Remote {
            client,
            url: real,
            size,
        },
        into,
    )
}

/// Each entry of the archive that [`wanted`] takes goes into `into` under [`relative`] of its name.
fn take_from_zip<S: Source>(source: S, into: &Path) -> Result<usize> {
    let mut archive = Archive::open(source)?;
    let mut got = 0;
    for index in 0..archive.entries().len() {
        let entry = &archive.entries()[index];
        if !wanted(&entry.name) {
            continue;
        }
        let (rel, size) = (relative(&entry.name), entry.size);
        let to = into.join(zip::safe_path(&rel)?);
        let bytes = archive.read(index)?;
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&to, bytes).with_context(|| format!("could not write {}", to.display()))?;
        println!("  {rel}  {} MB", console::n1(size as f64 / MB));
        got += 1;
    }
    Ok(got)
}

/// Whether an entry of the Streamline archive is taken: a DLL of [`STREAMLINE_DLLS`] or a licence text in a
/// bin/x64 folder, or the licence at the top (the script's
/// '(^|/)bin/x64/(sl\.(interposer|common|dlss_g|reflex|pcl)\.dll|[^/]*license[^/]*\.txt)$|^([^/]+/)?license\.txt$',
/// case ignored).
pub(crate) fn wanted(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split('/').collect();
    let n = parts.len();
    if lower == "license.txt" || (n == 2 && !parts[0].is_empty() && parts[1] == "license.txt") {
        return true;
    }
    n >= 3
        && parts[n - 3] == "bin"
        && parts[n - 2] == "x64"
        && (is_streamline_dll(parts[n - 1]) || is_licence(parts[n - 1]))
}

/// sl.<one of STREAMLINE_DLLS>.dll, case ignored.
fn is_streamline_dll(file: &str) -> bool {
    let file = file.to_ascii_lowercase();
    STREAMLINE_DLLS
        .iter()
        .any(|d| file == format!("sl.{d}.dll"))
}

/// A .txt with "license" in its name before the extension, case ignored.
fn is_licence(file: &str) -> bool {
    let file = file.to_ascii_lowercase();
    file.strip_suffix(".txt")
        .is_some_and(|stem| stem.contains("license"))
}

/// Where an entry goes below the Streamline folder: its name from its first "bin/x64/", or its closing
/// "license.txt", on (the script's -replace '^.*?(?=(bin/x64/|license\.txt$))', case ignored), with '\'.
pub(crate) fn relative(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let cut = (0..=bytes.len())
        .find(|&i| bytes[i..].starts_with(b"bin/x64/") || &bytes[i..] == b"license.txt");
    // The place found is at an ASCII letter, so a character boundary of the name too.
    cut.map_or(name, |i| &name[i..]).replace('/', "\\")
}

/// The fallback: the Streamline DLLs and licences out of the whole archive on disk. The archive's
/// bin/x64/sl.interposer.dll (not a development one) marks its top folder; the files the script copied from
/// that top's bin\x64 go into `bin`, and the top's license.txt into `sl`.
fn take_from_whole_archive(zip: &Path, sl: &Path, bin: &Path) -> Result<()> {
    let mut archive = Archive::open(FileSource::open(zip)?)?;
    let names: Vec<String> = archive
        .entries()
        .iter()
        .map(|e| e.name.replace('\\', "/"))
        .collect();
    let marker = "bin/x64/sl.interposer.dll";
    let found = names
        .iter()
        .find(|n| {
            let full = format!("/{}", n.to_ascii_lowercase());
            full.ends_with(&format!("/{marker}")) && !full.contains("/development/")
        })
        .ok_or_else(|| anyhow!("The Streamline archive has no bin\\x64\\sl.interposer.dll."))?;
    let top = found[..found.len() - marker.len()].to_ascii_lowercase();
    std::fs::create_dir_all(bin)?;
    for (index, name) in names.iter().enumerate() {
        let lower = name.to_ascii_lowercase();
        let Some(file) = lower
            .strip_prefix(&top)
            .and_then(|rest| rest.strip_prefix("bin/x64/"))
        else {
            continue;
        };
        if file.contains('/') || !(is_streamline_dll(file) || is_licence(file)) {
            continue;
        }
        let file_name = &name[name.len() - file.len()..];
        let to = bin.join(zip::safe_path(file_name)?);
        std::fs::write(&to, archive.read(index)?)
            .with_context(|| format!("could not write {}", to.display()))?;
    }
    // The top's licence, where there is one (the script went on without it).
    if let Some(index) = names
        .iter()
        .position(|n| n.eq_ignore_ascii_case(&format!("{top}license.txt")))
        && let Ok(bytes) = archive.read(index)
    {
        let _ = std::fs::write(sl.join("license.txt"), bytes);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip::tests::build_zip;

    #[test]
    fn folders() {
        let plan = Plan::new(Path::new(r"C:\repo\d3d12"));
        let files = plan.dlss_files();
        assert_eq!(
            files[0].1,
            "https://raw.githubusercontent.com/NVIDIA/DLSS/v310.9.16/LICENSE.txt"
        );
        assert_eq!(
            files[0].2,
            Path::new(r"C:\repo\d3d12\nvidia-sdk\DLSS\LICENSE.txt")
        );
        assert_eq!(
            files[1].1,
            "https://raw.githubusercontent.com/NVIDIA/DLSS/v310.9.16/lib/Windows_x86_64/x64/nvsdk_ngx_d.lib"
        );
        assert_eq!(
            files[1].2,
            Path::new(r"C:\repo\d3d12\nvidia-sdk\DLSS\lib\Windows_x86_64\x64\nvsdk_ngx_d.lib")
        );
        assert_eq!(
            files[2].1,
            "https://raw.githubusercontent.com/NVIDIA/DLSS/v310.9.16/lib/Windows_x86_64/rel/nvngx_dlss.dll"
        );
        assert_eq!(
            files[2].2,
            Path::new(r"C:\repo\d3d12\nvidia-sdk\DLSS\lib\Windows_x86_64\rel\nvngx_dlss.dll")
        );
        assert_eq!(
            plan.streamline_dir(),
            Path::new(r"C:\repo\d3d12\nvidia-sdk\Streamline")
        );
        assert_eq!(
            plan.streamline_bin(),
            Path::new(r"C:\repo\d3d12\nvidia-sdk\Streamline\bin\x64")
        );
        assert_eq!(
            plan.streamline_zip(),
            Path::new(r"C:\repo\d3d12\nvidia-sdk\streamline-sdk-v2.14.16.zip")
        );
        let (url, model) = plan.model();
        assert_eq!(
            url,
            "https://raw.githubusercontent.com/NVIDIA/DLSS/v310.9.16/lib/Windows_x86_64/rel/nvngx_dlssg.dll"
        );
        assert_eq!(
            model,
            Path::new(r"C:\repo\d3d12\nvidia-sdk\Streamline\bin\x64\nvngx_dlssg.dll")
        );
    }

    #[test]
    fn entries_taken() {
        for name in [
            "streamline-sdk-v2.14.16/bin/x64/sl.interposer.dll",
            "bin/x64/sl.common.dll",
            "top/bin/x64/SL.DLSS_G.DLL",
            "bin/x64/sl.reflex.dll",
            "bin/x64/sl.pcl.dll",
            "bin/x64/nvngx_dlss.license.txt",
            "bin/x64/reflex.LICENSE.txt",
            "license.txt",
            "streamline-sdk-v2.14.16/license.txt",
            "a/b/bin/x64/sl.common.dll",
        ] {
            assert!(wanted(name), "{name} was not taken");
        }
        for name in [
            "bin/x64/development/sl.interposer.dll",
            "bin/x64/sl.dlss.dll",
            "bin/x64/sl.interposer.pdb",
            "bin/x64/readme.txt",
            "bin/x64/license.md",
            "xbin/x64/sl.common.dll",
            "a/b/license.txt",
            "/license.txt",
            "docs/LICENSE",
            "bin/x64/",
        ] {
            assert!(!wanted(name), "{name} was taken");
        }
    }

    #[test]
    fn where_entries_go() {
        assert_eq!(
            relative("streamline-sdk-v2.14.16/bin/x64/sl.interposer.dll"),
            r"bin\x64\sl.interposer.dll"
        );
        assert_eq!(relative("bin/x64/sl.common.dll"), r"bin\x64\sl.common.dll");
        assert_eq!(relative("Top/BIN/X64/sl.pcl.dll"), r"BIN\X64\sl.pcl.dll");
        assert_eq!(relative("license.txt"), "license.txt");
        assert_eq!(
            relative("streamline-sdk-v2.14.16/License.txt"),
            "License.txt"
        );
        assert_eq!(
            relative("top/bin/x64/nis.license.txt"),
            r"bin\x64\nis.license.txt"
        );
    }

    /// A Streamline archive's layout, in memory.
    fn streamline_like() -> (Vec<u8>, Vec<u8>) {
        let dll: Vec<u8> = (0..100_000u32).map(|i| (i * 31 % 251) as u8).collect();
        let zip = build_zip(
            &[
                ("streamline-sdk-v2.14.16/license.txt", b"licence", false),
                (
                    "streamline-sdk-v2.14.16/bin/x64/sl.interposer.dll",
                    &dll,
                    true,
                ),
                (
                    "streamline-sdk-v2.14.16/bin/x64/sl.common.dll",
                    b"common",
                    true,
                ),
                (
                    "streamline-sdk-v2.14.16/bin/x64/nis.license.txt",
                    b"nis",
                    false,
                ),
                (
                    "streamline-sdk-v2.14.16/bin/x64/sl.dlss.dll",
                    b"not taken",
                    true,
                ),
                (
                    "streamline-sdk-v2.14.16/bin/x64/development/sl.interposer.dll",
                    b"development",
                    true,
                ),
                ("streamline-sdk-v2.14.16/docs/readme.md", b"not taken", true),
            ],
            b"",
        );
        (zip, dll)
    }

    #[test]
    fn takes_the_wanted_entries_by_ranges() {
        let (zip, dll) = streamline_like();
        let dir = tempfile::tempdir().unwrap();
        let sl = dir.path().join("Streamline");
        assert_eq!(take_from_zip(zip.as_slice(), &sl).unwrap(), 4);
        assert_eq!(
            std::fs::read(sl.join(r"bin\x64\sl.interposer.dll")).unwrap(),
            dll
        );
        assert_eq!(
            std::fs::read(sl.join(r"bin\x64\sl.common.dll")).unwrap(),
            b"common"
        );
        assert_eq!(
            std::fs::read(sl.join(r"bin\x64\nis.license.txt")).unwrap(),
            b"nis"
        );
        assert_eq!(std::fs::read(sl.join("license.txt")).unwrap(), b"licence");
        assert!(!sl.join(r"bin\x64\sl.dlss.dll").exists());
        assert!(!sl.join(r"bin\x64\development").exists());
    }

    #[test]
    fn takes_them_from_the_whole_archive() {
        let (zip, dll) = streamline_like();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("streamline.zip");
        std::fs::write(&path, zip).unwrap();
        let sl = dir.path().join("Streamline");
        let bin = sl.join(r"bin\x64");
        take_from_whole_archive(&path, &sl, &bin).unwrap();
        assert_eq!(std::fs::read(bin.join("sl.interposer.dll")).unwrap(), dll);
        assert_eq!(std::fs::read(bin.join("sl.common.dll")).unwrap(), b"common");
        assert_eq!(std::fs::read(bin.join("nis.license.txt")).unwrap(), b"nis");
        assert_eq!(std::fs::read(sl.join("license.txt")).unwrap(), b"licence");
        assert!(!bin.join("sl.dlss.dll").exists());
        let mut names: Vec<String> = std::fs::read_dir(&bin)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            ["nis.license.txt", "sl.common.dll", "sl.interposer.dll"]
        );
    }

    #[test]
    fn a_hostile_name_is_refused() {
        // An entry the pattern takes whose place would leave the folder.
        let zip = build_zip(
            &[(
                "bin/x64/../../../../outside/bin/x64/sl.common.dll",
                b"x",
                false,
            )],
            b"",
        );
        let dir = tempfile::tempdir().unwrap();
        let err = take_from_zip(zip.as_slice(), &dir.path().join("Streamline"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("refused"), "{err}");
        assert!(!dir.path().join("outside").exists());
    }
}
