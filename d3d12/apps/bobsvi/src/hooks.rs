//! The subcommands other crates provide: checking and setting up this PC, fetching NVIDIA's DLSS files and
//! Microsoft's newer Direct3D 12 runtime (`bobsvi-setup`), and building the button-prompt movies (`bobsvi-glyphs`).
//! Each takes the repository and the arguments after its name, and returns the exit code.
//!
//! - `setup`: `bobsvi setup [--check-only] [--game <dir>] ...` (Setup.bat). The launcher's "Check this PC" runs
//!   `setup --check-only` (with `--game` when the game folder is set) and "Install what is missing" runs `setup` in a
//!   console window of its own, to answer in.
//! - `get_dlss`: `bobsvi get-dlss` (d3d12\Get-NVIDIA-DLSS.cmd): DLSS and Streamline into d3d12\nvidia-sdk\.
//! - `get_d3d12`: `bobsvi get-d3d12` (d3d12\Get-D3D12.cmd): the Agility SDK into d3d12\target\diag\D3D12\.
//! - `glyphs`: `bobsvi glyphs --game <folder of the title's exe> [--pc-glyphs <dir>]`. `bobsvi play` calls it before
//!   every start, with those arguments, on a thread of its own in this process, and waits two minutes at most. By then
//!   the start's environment is set on this process, so it reads LEONIDA_PC_GLYPHS, LEONIDA_PS_GLYPHS and
//!   LEONIDA_PS_LIVE_GLYPHS from `std::env`. It never calls `std::process::exit`: the game is started after it returns.
//!
//! Both crates find the repository above this program (d3d12\target\<profile>\bobsvi.exe), as `repo` is found.

use std::path::Path;

/// `bobsvi_setup::run` takes the command's name first.
fn setup_command(name: &str, args: &[String]) -> i32 {
    let mut all = Vec::with_capacity(args.len() + 1);
    all.push(name.to_owned());
    all.extend_from_slice(args);
    bobsvi_setup::run(&all)
}

pub fn setup(_repo: &Path, args: &[String]) -> i32 {
    setup_command("setup", args)
}

pub fn get_dlss(_repo: &Path, args: &[String]) -> i32 {
    setup_command("get-dlss", args)
}

pub fn get_d3d12(_repo: &Path, args: &[String]) -> i32 {
    setup_command("get-d3d12", args)
}

pub fn glyphs(_repo: &Path, args: &[String]) -> i32 {
    bobsvi_glyphs::run(args)
}
