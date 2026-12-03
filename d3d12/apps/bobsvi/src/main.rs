//! BobsVI: the launcher window, and starting and building the D3D12 runtime, in one program in place of
//! tools/bobsvi_launcher.py, scripts/play-d3d12.ps1, d3d12/scripts/play-nvidia.ps1 and build-nvidia.ps1.
//!
//! - `bobsvi` (no command): the launcher window.
//! - `bobsvi play [options]`: the start (both play scripts); `--dry-run` prints what it would set and stops.
//! - `bobsvi build [--profile diag|play|pgo|turbo|release]`: the runtime's build.
//! - `bobsvi setup`, `get-dlss`, `get-d3d12`, `glyphs`: handed to the hooks in hooks.rs.
//!
//! It is a console program, so that a start from a terminal prints there and waits, and the F1 menu's restart
//! (which starts this exe in a console of its own) has one. Double-clicked, the window it gets is let go at once.

mod build;
mod gui;
mod hooks;
mod json;
mod launcher;
mod mods;
mod older;
mod play;
mod psmap;
mod repo;
mod start;
mod sys;

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(name = "bobsvi", version, about = "BobsVI: the launcher, and starting and building the D3D12 runtime")]
struct Cli {
    /// The repository's folder (the one with profiles\ and d3d12\), when bobsvi.exe is not inside it.
    #[arg(long, global = true, value_name = "DIR")]
    repo: Option<PathBuf>,
    /// What BobsVI.bat gave the Python launcher to show the BobsVI name; this program is always BobsVI.
    #[arg(long, hide = true)]
    bobsvi: bool,
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Starts the title on the runtime (what scripts\play-d3d12.ps1 and play-nvidia.ps1 did).
    Play(Box<play::PlayArgs>),
    /// Builds the runtime, bobsvi-runtime.exe (what d3d12\scripts\build-nvidia.ps1 did).
    Build(build::BuildArgs),
    /// Checks this PC and installs what is missing.
    #[command(disable_help_flag = true)]
    Setup(Rest),
    /// Fetches NVIDIA's DLSS and Streamline files into d3d12\nvidia-sdk.
    #[command(disable_help_flag = true, name = "get-dlss")]
    GetDlss(Rest),
    /// Fetches Microsoft's newer Direct3D 12 runtime (the Agility SDK).
    #[command(disable_help_flag = true, name = "get-d3d12")]
    GetD3d12(Rest),
    /// Builds the keyboard and PlayStation button-prompt movies.
    #[command(disable_help_flag = true)]
    Glyphs(Rest),
    /// The launcher window (what no command opens).
    #[command(hide = true)]
    Gui,
}

/// A hook's arguments, handed over as they were typed.
#[derive(Args)]
struct Rest {
    #[arg(trailing_var_arg = true, allow_hyphen_values = true, num_args = 0..)]
    args: Vec<String>,
}

fn main() {
    let cli = Cli::parse();
    let repo_given = cli.repo.as_deref();
    if matches!(cli.command, None | Some(Cmd::Gui)) {
        sys::leave_own_console();
    }
    let repo = match repo::Repo::find(repo_given) {
        Ok(repo) => repo,
        Err(e) => {
            if matches!(cli.command, None | Some(Cmd::Gui)) {
                gui::fatal(&format!("{e:#}"));
            } else {
                eprintln!("bobsvi: {e:#}");
            }
            std::process::exit(1);
        }
    };
    // What was kept under the project's older name moves to BobsVI's places first, before anything opens them.
    for line in older::move_all(&repo.root) {
        eprintln!("bobsvi: {line}");
    }
    let code = match &cli.command {
        None | Some(Cmd::Gui) => gui::run(&repo),
        Some(Cmd::Play(a)) => start::run(a, &repo, repo_given),
        Some(Cmd::Build(a)) => build::run(&repo, a),
        Some(Cmd::Setup(r)) => hooks::setup(&repo.root, &r.args),
        Some(Cmd::GetDlss(r)) => hooks::get_dlss(&repo.root, &r.args),
        Some(Cmd::GetD3d12(r)) => hooks::get_d3d12(&repo.root, &r.args),
        Some(Cmd::Glyphs(r)) => hooks::glyphs(&repo.root, &r.args),
    };
    std::process::exit(code);
}
