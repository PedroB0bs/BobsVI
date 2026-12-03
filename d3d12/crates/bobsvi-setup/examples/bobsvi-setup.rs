//! Runs this crate's commands as bobsvi.exe hands them over, for trying them without the launcher:
//! `bobsvi-setup setup --check-only`, `bobsvi-setup get-dlss --dry-run`, `bobsvi-setup get-d3d12 --dry-run`.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(bobsvi_setup::run(&args));
}
