//! The tools from the command line: `glyph_tools [ps|pc|live] <arguments>`, or the arguments of
//! tools/prompt_glyph_movies.py alone.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("ps") => bobsvi_glyphs::ps_prompt_glyphs(&args[1..]),
        Some("pc") => bobsvi_glyphs::pc_prompt_glyphs(&args[1..]),
        Some("live") => bobsvi_glyphs::live_prompt_glyphs(&args[1..]),
        Some("movies") => bobsvi_glyphs::run(&args[1..]),
        _ => bobsvi_glyphs::run(&args),
    };
    std::process::exit(code);
}
