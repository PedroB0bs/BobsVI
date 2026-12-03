//! `bobsvi get-d3d12`: d3d12\scripts\get-d3d12.ps1 in Rust. Fetches Microsoft's newer Direct3D 12 runtime (the
//! D3D12 Agility SDK's D3D12Core.dll, from Microsoft's NuGet package Microsoft.Direct3D.D3D12, about 22 MB) into
//! a D3D12 folder: by default d3d12\target\diag\D3D12, beside the bobsvi-runtime.exe that play-nvidia.ps1 runs.
//! Windows 10's own Direct3D 12 stops at shader model 6.5 and refuses every pipeline the layer translates.
//! The package and the DLL are checked against the SHA-256 of the copies tested, and the DLL against
//! Microsoft's signature; a file that fails either is not kept. It is Microsoft's, under Microsoft's licence
//! (saved beside it); this repository does not carry it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::console::{self, Color};
use crate::http::Client;
use crate::zip::{Archive, FileSource};
use crate::{args, sha256, signature};

/// The Agility SDK version fetched.
pub(crate) const VERSION: &str = "1.614.1";
/// The SHA-256 of D3D12Core.dll 1.614.1.0 as tested.
pub(crate) const CORE_SHA256: &str =
    "8A23D826B25B4329522FF451CB52B7F2B34D7F2913CFEB878371CE8BD765FE2D";
/// The SHA-256 of the package it comes in, Microsoft.Direct3D.D3D12 1.614.1.
pub(crate) const PACKAGE_SHA256: &str =
    "9880AA91602DD51DD6CF7911A2BCA7A2323513B15338573CDE014B3356EEAFF2";
/// The DLL's place in the package.
pub(crate) const DLL_ENTRY: &str = "build/native/bin/x64/D3D12Core.dll";
/// Microsoft's licence's place in the package, and its name beside the DLL.
pub(crate) const LICENSE_ENTRY: &str = "LICENSE.txt";
pub(crate) const LICENSE_FILE: &str = "microsoft-d3d12-license.txt";

/// What one run fetches and where it goes.
#[derive(Debug, Clone)]
pub(crate) struct Plan {
    pub(crate) version: String,
    pub(crate) dir: PathBuf,
}

impl Plan {
    /// The default: version 1.614.1 into `<d3d12>\target\diag\D3D12`.
    pub(crate) fn new(d3d12: &Path) -> Self {
        Self {
            version: VERSION.into(),
            dir: default_dir(d3d12),
        }
    }

    pub(crate) fn url(&self) -> String {
        let v = &self.version;
        format!(
            "https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/{v}/microsoft.direct3d.d3d12.{v}.nupkg"
        )
    }

    /// The package while it downloads (deleted afterwards).
    pub(crate) fn package_part(&self) -> PathBuf {
        self.dir.join(format!(
            "microsoft.direct3d.d3d12.{}.nupkg.part",
            self.version
        ))
    }

    pub(crate) fn target(&self) -> PathBuf {
        self.dir.join("D3D12Core.dll")
    }

    pub(crate) fn license(&self) -> PathBuf {
        self.dir.join(LICENSE_FILE)
    }

    /// The DLL while it is checked.
    fn target_part(&self) -> PathBuf {
        self.dir.join("D3D12Core.dll.part")
    }
}

/// The D3D12 folder beside the bobsvi-runtime.exe of the diag build.
pub(crate) fn default_dir(d3d12: &Path) -> PathBuf {
    d3d12.join("target").join("diag").join("D3D12")
}

pub(crate) fn run(args: &[String]) -> i32 {
    let options = match args::parse(args, &["dryrun"], &["version", "to"]) {
        Ok(options) => options,
        Err(e) => {
            eprintln!("bobsvi get-d3d12: {e}");
            return 2;
        }
    };
    let dir = match options.value("to").filter(|t| !t.is_empty()) {
        Some(to) => PathBuf::from(to),
        None => match crate::repo_root() {
            Ok(repo) => default_dir(&repo.join("d3d12")),
            Err(e) => {
                console::line(&format!("{e:#}"), Some(Color::Red));
                return 1;
            }
        },
    };
    let plan = Plan {
        version: options.value("version").unwrap_or(VERSION).to_string(),
        dir,
    };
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

/// Whether the DLL there is the one tested.
fn is_tested(target: &Path) -> bool {
    target.is_file() && sha256::of_file(target).is_ok_and(|h| h.eq_ignore_ascii_case(CORE_SHA256))
}

/// What a run would do, without fetching anything.
fn dry_run(plan: &Plan) {
    let target = plan.target();
    println!(
        "Microsoft's Direct3D 12 runtime {} (the Agility SDK), from nuget.org (about 22 MB):",
        plan.version
    );
    println!("  {}", plan.url());
    println!(
        "    -> {} (SHA-256 {PACKAGE_SHA256}; deleted afterwards)",
        plan.package_part().display()
    );
    println!("  {DLL_ENTRY} in it");
    println!(
        "    -> {} (SHA-256 {CORE_SHA256}, signed by Microsoft){}",
        target.display(),
        if is_tested(&target) {
            "; there already, so nothing would be fetched"
        } else {
            ""
        }
    );
    println!("  {LICENSE_ENTRY} in it");
    println!("    -> {}", plan.license().display());
    println!("Dry run: nothing was fetched.");
}

/// get-d3d12.ps1's work.
pub(crate) fn fetch(plan: &Plan) -> Result<()> {
    let (dir, target) = (&plan.dir, plan.target());
    if is_tested(&target) {
        println!(
            "Microsoft's Direct3D 12 runtime {} is already in {}",
            plan.version,
            dir.display()
        );
        return Ok(());
    }
    println!(
        "Microsoft's Direct3D 12 runtime {} (the Agility SDK), from nuget.org (about 22 MB):",
        plan.version
    );
    std::fs::create_dir_all(dir).with_context(|| format!("could not make {}", dir.display()))?;
    let part = plan.package_part();
    let result = fetch_package(plan, &part);
    let _ = std::fs::remove_file(&part);
    if result.is_err() {
        let _ = std::fs::remove_file(plan.target_part());
    }
    result?;
    let size = std::fs::metadata(&target)?.len();
    println!(
        "  D3D12Core.dll  {} MB, signed by Microsoft",
        console::n1(size as f64 / (1u64 << 20) as f64)
    );
    println!("  in {} (licence: {LICENSE_FILE} beside it)", dir.display());
    Ok(())
}

/// Downloads the package to `part`, checks it, and puts the checked DLL in place.
fn fetch_package(plan: &Plan, part: &Path) -> Result<()> {
    let url = plan.url();
    let client = Client::new("get-d3d12")?;
    client
        .download(&url, part)
        .with_context(|| format!("could not get {url}"))?;
    let hash = sha256::of_file(part)?;
    if !hash.eq_ignore_ascii_case(PACKAGE_SHA256) {
        bail!("the package is not the one this build was tested with (SHA-256 {hash}); not kept");
    }
    let dll = plan.target_part();
    {
        let mut archive = Archive::open(FileSource::open(part)?)?;
        let index = archive
            .find(DLL_ENTRY)
            .with_context(|| format!("the package has no {DLL_ENTRY}"))?;
        let bytes = archive.read(index)?;
        std::fs::write(&dll, bytes)
            .with_context(|| format!("could not write {}", dll.display()))?;
        if let Some(index) = archive.find(LICENSE_ENTRY) {
            std::fs::write(plan.license(), archive.read(index)?)?;
        }
    }
    let hash = sha256::of_file(&dll)?;
    if !hash.eq_ignore_ascii_case(CORE_SHA256) {
        let _ = std::fs::remove_file(&dll);
        bail!(
            "D3D12Core.dll is not the file this build was tested with (SHA-256 {hash}); not kept"
        );
    }
    let signature = signature::check(&dll);
    if !signature.is_microsoft() {
        let _ = std::fs::remove_file(&dll);
        bail!(
            "D3D12Core.dll is not validly signed by Microsoft ({}); not kept",
            signature.status
        );
    }
    std::fs::rename(&dll, plan.target())
        .with_context(|| format!("could not put {} in place", plan.target().display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders() {
        let plan = Plan::new(Path::new(r"C:\repo\d3d12"));
        assert_eq!(plan.dir, Path::new(r"C:\repo\d3d12\target\diag\D3D12"));
        assert_eq!(
            plan.target(),
            Path::new(r"C:\repo\d3d12\target\diag\D3D12\D3D12Core.dll")
        );
        assert_eq!(
            plan.license(),
            Path::new(r"C:\repo\d3d12\target\diag\D3D12\microsoft-d3d12-license.txt")
        );
        assert_eq!(
            plan.package_part(),
            Path::new(
                r"C:\repo\d3d12\target\diag\D3D12\microsoft.direct3d.d3d12.1.614.1.nupkg.part"
            )
        );
        assert_eq!(
            plan.target_part(),
            Path::new(r"C:\repo\d3d12\target\diag\D3D12\D3D12Core.dll.part")
        );
    }

    #[test]
    fn the_tested_dll_where_it_is() {
        // Read only: where an earlier get-d3d12 put the DLL, it is the tested one.
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(3)
            .unwrap();
        let target = default_dir(&repo.join("d3d12")).join("D3D12Core.dll");
        if target.is_file() {
            assert!(
                is_tested(&target),
                "{} is not the tested D3D12Core.dll",
                target.display()
            );
        }
    }
}
