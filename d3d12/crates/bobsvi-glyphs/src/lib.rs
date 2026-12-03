//! The button prompt movies of the D3D12 runtime, ported from the Python tools that build them:
//! tools/prompt_glyph_movies.py (`movies`, the entry point: `run`), tools/ps_prompt_glyphs.py (`ps`),
//! tools/pc_prompt_glyphs.py (`pc`), tools/live_prompt_glyphs.py (`live`) and tools/abc_file.py (`abc`). The
//! movies come out byte for byte as the Python tools write them; see docs/prompt_glyphs.md for what they hold.

pub mod abc;
pub mod args;
pub mod error;
pub mod live;
pub mod movies;
pub mod out;
pub mod pc;
pub mod ps;
pub mod py;
pub mod sha256;
pub mod swf;
pub mod zlib;

/// `python tools/prompt_glyph_movies.py` with these arguments (without the program name): builds the keyboard,
/// PlayStation and live movies where the runtime looks for them. The exit code: 0, 1 when a set failed, 2 on a
/// mistake in the command line or the pictures' folder.
pub fn run(args: &[String]) -> i32 {
    movies::main(args)
}

/// `python tools/ps_prompt_glyphs.py` with these arguments: the exit code.
pub fn ps_prompt_glyphs(args: &[String]) -> i32 {
    ps::main(args)
}

/// `python tools/pc_prompt_glyphs.py` with these arguments: the exit code.
pub fn pc_prompt_glyphs(args: &[String]) -> i32 {
    pc::main(args)
}

/// `python tools/live_prompt_glyphs.py` with these arguments: the exit code.
pub fn live_prompt_glyphs(args: &[String]) -> i32 {
    live::main(args)
}
