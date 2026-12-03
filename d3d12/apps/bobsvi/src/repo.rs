//! Where the repository is: bobsvi.exe usually sits in d3d12\target\<profile>\, so the folders above it are walked
//! until one holds both `profiles\` and `d3d12\` (the checkout's root). `--repo <dir>` names it instead.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// The repository's root and the runtime's folder in it (play-nvidia.ps1's `$root`).
#[derive(Clone, Debug)]
pub struct Repo {
    pub root: PathBuf,
    pub d3d12: PathBuf,
}

impl Repo {
    pub fn at(root: &Path) -> Self {
        Self { root: root.to_path_buf(), d3d12: root.join("d3d12") }
    }

    /// `--repo`, else the first folder above this exe that looks like the checkout.
    pub fn find(given: Option<&Path>) -> Result<Self> {
        if let Some(dir) = given {
            let dir = std::path::absolute(dir).with_context(|| format!("--repo {}", dir.display()))?;
            if !is_checkout(&dir) {
                bail!("--repo {}: no profiles\\ and d3d12\\ folders there", dir.display());
            }
            return Ok(Self::at(&dir));
        }
        let exe = std::env::current_exe().context("where bobsvi.exe is")?;
        match walk_up(&exe) {
            Some(root) => Ok(Self::at(&root)),
            None => bail!(
                "{} is not inside the repository (no folder above it holds profiles\\ and d3d12\\): pass --repo <folder>",
                exe.display()
            ),
        }
    }

    pub fn target(&self, build: &str) -> PathBuf {
        self.d3d12.join("target").join(build)
    }

    pub fn runtime_exe(&self, build: &str) -> PathBuf {
        self.target(build).join("bobsvi-runtime.exe")
    }
}

fn is_checkout(dir: &Path) -> bool {
    dir.join("profiles").is_dir() && dir.join("d3d12").is_dir()
}

/// The nearest folder above `start` that holds `profiles\` and `d3d12\`.
pub fn walk_up(start: &Path) -> Option<PathBuf> {
    start.ancestors().skip(1).find(|dir| is_checkout(dir)).map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_up_from_the_exe_to_the_checkout() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("mandy");
        std::fs::create_dir_all(root.join("profiles")).unwrap();
        let exe_dir = root.join("d3d12").join("target").join("play");
        std::fs::create_dir_all(&exe_dir).unwrap();
        assert_eq!(walk_up(&exe_dir.join("bobsvi.exe")), Some(root.clone()));
        // A folder with only d3d12\ is not the checkout.
        let other = tmp.path().join("other").join("d3d12").join("target");
        std::fs::create_dir_all(&other).unwrap();
        assert_eq!(walk_up(&other.join("bobsvi.exe")), None);
        assert!(Repo::find(Some(&root)).is_ok());
        assert!(Repo::find(Some(&tmp.path().join("other"))).is_err());
    }
}
