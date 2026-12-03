//! tools/prompt_glyph_movies.py: builds the button prompt movies the D3D12 runtime serves, where it looks for them.
//!
//! The runtime (bobsvi-hle, `modules/glyphs.rs`; docs/prompt_glyphs.md) answers the title's read of its Xbox glyph
//! movie with `pc_prompt_glyphs.gfx` while the keyboard and mouse are in use, `ps_prompt_glyphs.gfx` for a
//! PlayStation pad and `ps_live_prompt_glyphs.gfx` to follow a device switch during play, looked for beside
//! bobsvi-runtime.exe and in the six folders above it (or named by `BOBSVI_PC_GLYPHS`, `BOBSVI_PS_GLYPHS` and
//! `BOBSVI_PS_LIVE_GLYPHS`). This writes them into `d3d12/target` of the repository, each over the title's own
//! movie read from `<game>/data.rpf` (read-only), the first two standalone when that cannot be read.
//!
//! A movie of the player's is never touched: a set is skipped when its variable is set, or when a movie file that
//! this step did not write is anywhere the runtime looks (this step's own copy is then removed, so it cannot come
//! first). What this step wrote is told by a stamp beside it (`<movie>.stamp`, holding the movie's SHA-256); a
//! movie it wrote is written again only when what it was built from changes. The Python tool and this port write
//! the same movies and the same stamps, so each takes the other's movies for its own.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use crate::args::{Opt, Parser};
use crate::error::{Error, Result, value};
use crate::pc::{self, GlyphSet};
use crate::sha256::{self, Sha256};
use crate::{live, out, ps};

pub const MOVIE_SIZE: usize = 28148;
/// Who wrote a movie, in its stamp: the Python tool's name, which both write.
pub const MADE_BY: &str = "tools/prompt_glyph_movies.py";
/// What the movies are built by, in their inputs digest in place of the Python tools' sources: a movie this step
/// wrote is built again when it changes. Raise the number when a change here changes the movies.
pub const REVISION: &str = concat!("bobsvi-glyphs ", env!("CARGO_PKG_VERSION"), " movies 1");

/// (set, file, variable), as glyphs.rs names them, in the order they are built.
pub const SETS: [(&str, &str, &str); 3] = [
    ("keyboard", "pc_prompt_glyphs.gfx", "BOBSVI_PC_GLYPHS"),
    ("PlayStation", "ps_prompt_glyphs.gfx", "BOBSVI_PS_GLYPHS"),
    ("live", "ps_live_prompt_glyphs.gfx", "BOBSVI_PS_LIVE_GLYPHS"),
];

/// What the runtime shows when a set is not built.
fn fallback(which: &str) -> &'static str {
    match which {
        "live" => "the prompts keep the device in use at start",
        _ => "the title shows its Xbox glyphs for it",
    }
}

// ---------------------------------------------------------------- paths

/// `ntpath.normpath`: forward slashes made backslashes, repeated ones and `.` dropped, `..` taken back.
pub fn normpath(path: &Path) -> PathBuf {
    let text = path.to_string_lossy().replace('/', "\\");
    if text.is_empty() {
        return PathBuf::from(".");
    }
    // The prefix: a drive (`C:`), a share (`\\server\share`) or a device path, then the root.
    let bytes = text.as_bytes();
    let (prefix, rest) = if text.starts_with("\\\\") {
        let mut cut = 2;
        for _ in 0..2 {
            cut = text[cut..].find('\\').map_or(text.len(), |i| cut + i + 1);
        }
        let cut = cut.min(text.len());
        (text[..cut].trim_end_matches('\\').to_string(), &text[cut..])
    } else if bytes.len() >= 2 && bytes[1] == b':' {
        (text[..2].to_string(), &text[2..])
    } else {
        (String::new(), &text[..])
    };
    let rooted = rest.starts_with('\\') || prefix.starts_with("\\\\");
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split('\\') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|p| *p != "..") {
                    parts.pop();
                } else if !rooted {
                    parts.push("..");
                }
            }
            _ => parts.push(part),
        }
    }
    let mut out = prefix;
    if rooted {
        out.push('\\');
    }
    out.push_str(&parts.join("\\"));
    if out.is_empty() {
        out.push('.');
    }
    PathBuf::from(out)
}

/// `os.path.abspath`.
pub fn abspath(path: &Path) -> PathBuf {
    let normal = normpath(path);
    std::path::absolute(&normal).unwrap_or(normal)
}

/// The repository: the folder holding `d3d12/Cargo.toml` above the running program, else the one this crate was
/// built in (the Python tool's `REPO`, the folder above its own).
pub fn repo_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        for dir in exe.ancestors().skip(1) {
            if dir.join("d3d12").join("Cargo.toml").is_file() {
                return dir.to_path_buf();
            }
        }
    }
    let mut repo = PathBuf::new();
    for part in Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("..").components() {
        match part {
            Component::ParentDir => {
                repo.pop();
            }
            Component::CurDir => {}
            other => repo.push(other),
        }
    }
    repo
}

pub fn default_dest(repo: &Path) -> PathBuf {
    repo.join("d3d12").join("target")
}

/// The folders the runtime looks in for a movie, for either build of bobsvi-runtime.exe (glyphs.rs `candidates`: beside
/// the exe and six folders above it, then the working folder, which the launchers set to d3d12/).
pub fn search_dirs(repo: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    let mut add = |at: &Path| {
        if !found.iter().any(|f| f.as_os_str() == at.as_os_str()) {
            found.push(at.to_path_buf());
        }
    };
    for build in ["diag", "release"] {
        let mut at = repo.join("d3d12").join("target").join(build);
        for _ in 0..7 {
            add(&at);
            match at.parent() {
                Some(parent) if parent != at => at = parent.to_path_buf(),
                _ => break,
            }
        }
    }
    add(&repo.join("d3d12"));
    found
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut text: OsString = path.as_os_str().to_owned();
    text.push(suffix);
    PathBuf::from(text)
}

// ---------------------------------------------------------------- stamps

/// A JSON value, as much of one as a stamp is read for.
#[derive(Debug, PartialEq)]
enum Json {
    Other,
    Str(String),
    Obj(Vec<(String, Json)>),
}

/// A JSON document as Python's `json.loads` reads it (its `NaN` and `Infinity` too), or None where it fails.
fn parse_json(text: &str) -> Option<Json> {
    struct P<'a> {
        s: &'a [u8],
        at: usize,
    }
    impl P<'_> {
        fn space(&mut self) {
            while self.s.get(self.at).is_some_and(|c| b" \t\n\r".contains(c)) {
                self.at += 1;
            }
        }
        fn eat(&mut self, word: &str) -> bool {
            if self.s[self.at..].starts_with(word.as_bytes()) {
                self.at += word.len();
                true
            } else {
                false
            }
        }
        fn hex4(&mut self) -> Option<u32> {
            let digits = std::str::from_utf8(self.s.get(self.at..self.at + 4)?).ok()?;
            if !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            self.at += 4;
            u32::from_str_radix(digits, 16).ok()
        }
        fn string(&mut self) -> Option<String> {
            self.at += 1;
            let mut out = String::new();
            loop {
                let c = *self.s.get(self.at)?;
                match c {
                    b'"' => {
                        self.at += 1;
                        return Some(out);
                    }
                    b'\\' => {
                        let e = *self.s.get(self.at + 1)?;
                        self.at += 2;
                        match e {
                            b'"' => out.push('"'),
                            b'\\' => out.push('\\'),
                            b'/' => out.push('/'),
                            b'b' => out.push('\u{8}'),
                            b'f' => out.push('\u{c}'),
                            b'n' => out.push('\n'),
                            b'r' => out.push('\r'),
                            b't' => out.push('\t'),
                            b'u' => {
                                let mut u = self.hex4()?;
                                if (0xD800..0xDC00).contains(&u) && self.s[self.at..].starts_with(b"\\u") {
                                    let back = self.at;
                                    self.at += 2;
                                    match self.hex4() {
                                        Some(low) if (0xDC00..0xE000).contains(&low) => {
                                            u = 0x10000 + ((u - 0xD800) << 10) + (low - 0xDC00);
                                        }
                                        _ => self.at = back,
                                    }
                                }
                                out.push(char::from_u32(u).unwrap_or('\u{FFFD}'));
                            }
                            _ => return None,
                        }
                    }
                    0..=0x1F => return None,
                    _ => {
                        let len = match c {
                            0xF0.. => 4,
                            0xE0.. => 3,
                            0xC0.. => 2,
                            _ => 1,
                        };
                        out.push_str(std::str::from_utf8(self.s.get(self.at..self.at + len)?).ok()?);
                        self.at += len;
                    }
                }
            }
        }
        fn number(&mut self) -> Option<()> {
            let start = self.at;
            self.eat("-");
            if self.eat("Infinity") {
                return Some(());
            }
            match self.s.get(self.at)? {
                b'0' => self.at += 1,
                b'1'..=b'9' => {
                    while self.s.get(self.at).is_some_and(u8::is_ascii_digit) {
                        self.at += 1;
                    }
                }
                _ => {
                    self.at = start;
                    return None;
                }
            }
            let digits = |p: &mut Self| {
                let from = p.at;
                while p.s.get(p.at).is_some_and(u8::is_ascii_digit) {
                    p.at += 1;
                }
                p.at > from
            };
            if self.s.get(self.at) == Some(&b'.') && self.s.get(self.at + 1).is_some_and(u8::is_ascii_digit) {
                self.at += 1;
                digits(self);
            }
            if matches!(self.s.get(self.at), Some(b'e' | b'E')) {
                let back = self.at;
                self.at += 1;
                if matches!(self.s.get(self.at), Some(b'+' | b'-')) {
                    self.at += 1;
                }
                if !digits(self) {
                    self.at = back;
                }
            }
            Some(())
        }
        fn value(&mut self, depth: usize) -> Option<Json> {
            if depth > 900 {
                return None;
            }
            self.space();
            match *self.s.get(self.at)? {
                b'"' => self.string().map(Json::Str),
                b'{' => {
                    self.at += 1;
                    let mut items: Vec<(String, Json)> = Vec::new();
                    self.space();
                    if self.eat("}") {
                        return Some(Json::Obj(items));
                    }
                    loop {
                        self.space();
                        if self.s.get(self.at) != Some(&b'"') {
                            return None;
                        }
                        let key = self.string()?;
                        self.space();
                        if !self.eat(":") {
                            return None;
                        }
                        let v = self.value(depth + 1)?;
                        // A key given twice keeps its place and takes the last value, as a dict does.
                        match items.iter_mut().find(|(k, _)| *k == key) {
                            Some(item) => item.1 = v,
                            None => items.push((key, v)),
                        }
                        self.space();
                        if self.eat("}") {
                            return Some(Json::Obj(items));
                        }
                        if !self.eat(",") {
                            return None;
                        }
                    }
                }
                b'[' => {
                    self.at += 1;
                    self.space();
                    if self.eat("]") {
                        return Some(Json::Other);
                    }
                    loop {
                        self.value(depth + 1)?;
                        self.space();
                        if self.eat("]") {
                            return Some(Json::Other);
                        }
                        if !self.eat(",") {
                            return None;
                        }
                    }
                }
                _ => {
                    if self.eat("true") || self.eat("false") || self.eat("null") || self.eat("NaN") {
                        return Some(Json::Other);
                    }
                    self.number().map(|_| Json::Other)
                }
            }
        }
    }
    let mut p = P { s: text.as_bytes(), at: 0 };
    let v = p.value(0)?;
    p.space();
    (p.at == p.s.len()).then_some(v)
}

/// A stamp's string field (`stamp.get(key)`, when it is a string).
fn field<'a>(stamp: &'a Json, key: &str) -> Option<&'a str> {
    match stamp {
        Json::Obj(items) => items.iter().find(|(k, _)| k == key).and_then(|(_, v)| match v {
            Json::Str(s) => Some(s.as_str()),
            _ => None,
        }),
        _ => None,
    }
}

/// The stamp this step left beside a movie it wrote, or None (no stamp, or the movie changed since).
fn stamp_of(path: &Path) -> Option<Json> {
    let raw = std::fs::read(with_suffix(path, ".stamp")).ok()?;
    let stamp = parse_json(std::str::from_utf8(&raw).ok()?)?;
    if !matches!(stamp, Json::Obj(_)) || field(&stamp, "made_by") != Some(MADE_BY) {
        return None;
    }
    let movie = std::fs::read(path).ok()?;
    (field(&stamp, "sha256") == Some(sha256::hex(&sha256::digest(&movie)).as_str())).then_some(stamp)
}

/// A JSON string, as `json.dump` writes it (`ensure_ascii`).
fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
    out
}

/// A stamp's text: `json.dump(stamp, indent=1, sort_keys=True)` and a newline.
fn stamp_text(fields: &[(&str, &str)]) -> String {
    let mut sorted = fields.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let lines: Vec<String> = sorted.iter().map(|(k, v)| format!(" {}: {}", json_string(k), json_string(v))).collect();
    format!("{{\n{}\n}}\n", lines.join(",\n"))
}

// ---------------------------------------------------------------- what a movie is built from

/// Adds what identifies a file (its name, size and time) to `h`; a missing one counts as missing.
fn file_digest(h: &mut Sha256, path: &Path) {
    let name = abspath(path).to_string_lossy().into_owned();
    let line = match std::fs::metadata(path) {
        Ok(meta) => {
            let ns = meta.modified().map_or(0, |t| match t.duration_since(std::time::UNIX_EPOCH) {
                Ok(d) => d.as_nanos() as i128,
                Err(e) => -(e.duration().as_nanos() as i128),
            });
            format!("{name}|{}|{ns}\n", meta.len())
        }
        Err(_) => format!("{name}|missing\n"),
    };
    h.update(line.as_bytes());
}

/// What a movie is built from: this crate's revision, the archive, and the player's pictures if any.
fn inputs_digest(which: &str, archive: Option<&Path>, pictures: Option<&Path>) -> Result<String> {
    let mut h = Sha256::new();
    h.update(which.as_bytes());
    h.update(b"\n");
    h.update(&sha256::digest(REVISION.as_bytes()));
    match archive {
        Some(archive) => file_digest(&mut h, archive),
        None => h.update(b"no archive\n"),
    }
    if let Some(pictures) = pictures.filter(|_| which == "keyboard" || which == "live") {
        h.update(b"pictures\n");
        let mut names = Vec::new();
        for entry in std::fs::read_dir(pictures).map_err(|e| Error::win(pictures, &e))? {
            names.push(entry.map_err(|e| Error::win(pictures, &e))?.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        for name in names.iter().filter(|n| pc::is_picture_name(n)) {
            file_digest(&mut h, &pictures.join(name));
        }
    }
    Ok(sha256::hex(&h.finish()))
}

// ---------------------------------------------------------------- the builders

/// The keyboard set traced, once for the keyboard and the live movie.
struct Traced<'a> {
    pictures: Option<&'a Path>,
    glyphs: Option<GlyphSet>,
}

impl Traced<'_> {
    fn get(&mut self) -> Result<&mut GlyphSet> {
        if self.glyphs.is_none() {
            let pictures = match self.pictures {
                Some(folder) => pc::read_folder(folder)?,
                None => pc::builtin::builtin(4),
            };
            self.glyphs = Some(pc::trace(&pictures, pc::TOLERANCE)?);
        }
        Ok(self.glyphs.get_or_insert_with(|| GlyphSet::new(pc::TOLERANCE)))
    }
}

const OVER: &str = "over the title's movie";
const STANDALONE: &str = "standalone";

/// (movie, how it was built) of the keyboard-and-mouse set.
fn build_keyboard(archive: Option<&Path>, traced: &mut Traced) -> Result<(Vec<u8>, &'static str)> {
    let glyphs = traced.get()?;
    match ps::read_archive_movie(archive).and_then(|base| pc::build_over(&base, glyphs)) {
        Ok(data) => Ok((data, OVER)),
        Err(error) if error.is_caught() => Ok((pc::build(glyphs, Some(MOVIE_SIZE as i64))?, STANDALONE)),
        Err(error) => Err(error),
    }
}

fn build_playstation(archive: Option<&Path>) -> Result<(Vec<u8>, &'static str)> {
    match ps::read_archive_movie(archive).and_then(|base| ps::build_over(&base, &ps::COLOUR)) {
        Ok(data) => Ok((data, OVER)),
        Err(error) if error.is_caught() => Ok((ps::pad_movie(&ps::build(&ps::COLOUR)?, MOVIE_SIZE)?, STANDALONE)),
        Err(error) => Err(error),
    }
}

/// The PlayStation and keyboard sets in one, with the code that shows the one in use; only over the title's.
fn build_live(archive: Option<&Path>, traced: &mut Traced) -> Result<(Vec<u8>, &'static str)> {
    let base = ps::read_archive_movie(archive)?;
    Ok((live::build_over(&base, Some(traced.get()?))?, OVER))
}

/// The movie and its stamp, each written whole before it takes the place of the old one.
fn write_movie(path: &Path, data: &[u8], stamp: &str) -> Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| Error::win(dir, &e))?;
    }
    for (file, bytes) in [(path.to_path_buf(), data), (with_suffix(path, ".stamp"), stamp.as_bytes())] {
        let tmp = with_suffix(&file, ".tmp");
        out::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &file).map_err(|e| Error::win2(&tmp, &file, &e))?;
    }
    Ok(())
}

fn remove_ours(path: &Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(with_suffix(path, ".stamp"));
}

/// Where a run looks and what it is given: the Python tool's `build_movies` arguments.
pub struct Run<'a> {
    /// The package folder (the one with data.rpf); without it, standalone movies.
    pub game: Option<&'a Path>,
    /// Where to write them (default: d3d12/target of the repository).
    pub dest: Option<&'a Path>,
    /// A folder of the player's own pictures for the keyboard set.
    pub pc_pictures: Option<&'a Path>,
    /// The folders the runtime looks in (default: `search_dirs` of the repository).
    pub dirs: Option<Vec<PathBuf>>,
    /// The environment (default: the process's).
    pub env: Option<&'a dyn Fn(&str) -> Option<OsString>>,
}

/// Builds one set if it is this step's to build: what happened, in a few words.
fn build_one(
    which: &str,
    file: &str,
    variable: &str,
    run: &Run,
    dest: &Path,
    dirs: &[PathBuf],
    traced: &mut Traced,
) -> Result<String> {
    let set = match run.env {
        Some(env) => env(variable),
        None => std::env::var_os(variable),
    };
    if set.is_some_and(|v| !v.is_empty()) {
        return Ok(format!("left alone: {variable} is set"));
    }
    let target = dest.join(file);
    let ours = if target.is_file() { stamp_of(&target) } else { None };
    // A movie without this step's stamp, wherever the runtime looks (the target itself included), is the player's.
    let mut looked: Vec<PathBuf> = Vec::new();
    for p in dirs.iter().map(|d| d.join(file)).chain([target.clone()]) {
        if !looked.iter().any(|l| l.as_os_str() == p.as_os_str()) {
            looked.push(p);
        }
    }
    if let Some(theirs) = looked.iter().find(|p| p.is_file() && stamp_of(p).is_none()) {
        if ours.is_some() {
            remove_ours(&target);
        }
        return Ok(format!("left alone: your own movie is {}", theirs.display()));
    }
    let archive = run.game.map(|g| g.join("data.rpf")).filter(|a| a.is_file());
    if which == "live" && archive.is_none() {
        if ours.is_some() {
            remove_ours(&target);
        }
        return Ok("left out: it needs the title's movie (data.rpf)".into());
    }
    let digest = inputs_digest(which, archive.as_deref(), run.pc_pictures)?;
    if ours.as_ref().is_some_and(|stamp| field(stamp, "inputs") == Some(digest.as_str())) {
        return Ok("up to date".into());
    }
    let (data, how) = match which {
        "keyboard" => build_keyboard(archive.as_deref(), traced)?,
        "PlayStation" => build_playstation(archive.as_deref())?,
        _ => build_live(archive.as_deref(), traced)?,
    };
    if data.len() != MOVIE_SIZE {
        return Err(value(format!("the {which} movie came out {} bytes, not {MOVIE_SIZE}", data.len())));
    }
    let yours = run.pc_pictures.is_some() && (which == "keyboard" || which == "live");
    let stamp = stamp_text(&[
        ("made_by", MADE_BY),
        ("sha256", &sha256::hex(&sha256::digest(&data))),
        ("inputs", &digest),
        ("built", how),
        ("pictures", if yours { "yours" } else { "built-in" }),
    ]);
    write_movie(&target, &data, &stamp)?;
    Ok(format!("built ({how})"))
}

/// Builds the keyboard, PlayStation and live movies the runtime does not yet have from elsewhere: (set, what
/// happened), in the order of `SETS`. Logs only what it built and what failed; a failure of one set does not stop
/// the others. A `ValueError` when the pictures' folder is not one.
pub fn build_movies(run: &Run, log: &mut dyn FnMut(&str)) -> Result<Vec<(&'static str, String)>> {
    let repo = repo_root();
    let dest = abspath(&run.dest.map_or_else(|| default_dest(&repo), Path::to_path_buf));
    let dirs = run.dirs.clone().unwrap_or_else(|| search_dirs(&repo));
    if let Some(pictures) = run.pc_pictures.filter(|p| !p.is_dir()) {
        return Err(value(format!("{} is not a folder of pictures", pictures.display())));
    }
    let mut traced = Traced { pictures: run.pc_pictures, glyphs: None };
    let mut done = Vec::new();
    for (which, file, variable) in SETS {
        let what = match build_one(which, file, variable, run, &dest, &dirs, &mut traced) {
            Ok(what) => what,
            Err(error) => format!("failed: {error}"),
        };
        done.push((which, what));
    }
    let built: Vec<String> =
        done.iter().filter(|d| d.1.starts_with("built")).map(|(w, what)| format!("{w} movie {what}")).collect();
    if !built.is_empty() {
        log(&format!("prompt glyphs: {} in {}", built.join("; "), dest.display()));
    }
    for (which, what) in &done {
        if let Some(why) = what.strip_prefix("failed: ") {
            log(&format!("prompt glyphs: the {which} movie was not built ({why}); {}", fallback(which)));
        }
    }
    Ok(done)
}

const DESCRIPTION: &str =
    "Builds the button prompt movies the D3D12 runtime serves, where it looks for them, on the player's PC.";

/// `python tools/prompt_glyph_movies.py` with these arguments: the exit code.
pub fn main(argv: &[String]) -> i32 {
    let parser = Parser::new("bobsvi glyphs", DESCRIPTION, vec![
        Opt::value("--game", "your package folder (the one with data.rpf); without it, standalone movies"),
        Opt::value(
            "--pc-glyphs",
            "a folder of your own pictures for the keyboard set (see tools/pc_prompt_glyphs.py) instead of the built-in key caps",
        ),
        Opt::value("--dest", "where to write them (default: d3d12/target of this repository)"),
        Opt::flag("--verbose", "also say what was left as it was, and why"),
    ]);
    let args = match parser.parse(argv) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let run = Run {
        game: args.text("--game").map(Path::new),
        dest: args.text("--dest").map(Path::new),
        pc_pictures: args.text("--pc-glyphs").map(Path::new),
        dirs: None,
        env: None,
    };
    let done = match build_movies(&run, &mut |line| out::say(line)) {
        Ok(done) => done,
        Err(error @ Error::Value(_)) => {
            out::complain(&format!("prompt glyphs: {error}"));
            return 2;
        }
        Err(error) => {
            out::complain(&format!("error: {error}"));
            return 1;
        }
    };
    if args.flag("--verbose") {
        for (which, what) in &done {
            out::say(&format!("{which}: {what}"));
        }
    }
    i32::from(done.iter().any(|d| d.1.starts_with("failed")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_read_as_python_writes_them() {
        let text = stamp_text(&[
            ("made_by", MADE_BY),
            ("sha256", "ab"),
            ("inputs", "cd"),
            ("built", "over the title's movie"),
            ("pictures", "built-in"),
        ]);
        assert_eq!(
            text,
            "{\n \"built\": \"over the title's movie\",\n \"inputs\": \"cd\",\n \"made_by\": \
             \"tools/prompt_glyph_movies.py\",\n \"pictures\": \"built-in\",\n \"sha256\": \"ab\"\n}\n"
        );
        let stamp = parse_json(&text).unwrap();
        assert_eq!(field(&stamp, "inputs"), Some("cd"));
        assert_eq!(field(&stamp, "made_by"), Some(MADE_BY));
    }

    #[test]
    fn json_as_python_reads_it() {
        let v = parse_json(" {\"a\": [1, -2.5e3, NaN, -Infinity, {\"b\": null}], \"c\": \"x\\u00e9\\ud83d\\ude00\", \"c\": \"y\"} ").unwrap();
        assert_eq!(field(&v, "c"), Some("y"));
        assert!(matches!(parse_json("[1, 2]"), Some(Json::Other)));
        for bad in ["", "{", "{\"a\" 1}", "01", "[1,]", "{\"a\": 1} x", "\"\u{1}\"", "\u{feff}{}", "{'a': 1}"] {
            assert_eq!(parse_json(bad), None, "{bad:?}");
        }
        assert_eq!(json_string("a\"\\\u{e9}\u{1F600}"), "\"a\\\"\\\\\\u00e9\\ud83d\\ude00\"");
    }

    #[test]
    fn paths_as_ntpath_normalises_them() {
        let n = |s: &str| normpath(Path::new(s)).to_string_lossy().into_owned();
        assert_eq!(n("C:/a//b/./c/../d/"), "C:\\a\\b\\d");
        assert_eq!(n("a/../../b"), "..\\b");
        assert_eq!(n("C:\\.."), "C:\\");
        assert_eq!(n(""), ".");
        assert_eq!(n("\\\\server\\share\\x\\..\\y"), "\\\\server\\share\\y");
    }

    #[test]
    fn search_dirs_go_up_from_both_builds() {
        let dirs = search_dirs(Path::new("C:\\r"));
        let texts: Vec<String> = dirs.iter().map(|d| d.to_string_lossy().into_owned()).collect();
        assert_eq!(texts, [
            "C:\\r\\d3d12\\target\\diag",
            "C:\\r\\d3d12\\target",
            "C:\\r\\d3d12",
            "C:\\r",
            "C:\\",
            "C:\\r\\d3d12\\target\\release",
        ]);
    }

    /// The skip logic, in a folder of its own: a variable set, a movie of the player's, a stamped movie of ours
    /// kept when nothing changed, and one of ours that a player's movie elsewhere puts aside.
    #[test]
    fn skips_what_is_not_ours() {
        let root = tempfile::tempdir().unwrap();
        let dest = root.path().join("dest");
        let elsewhere = root.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let none = |_: &str| None;
        let run = Run {
            game: None,
            dest: Some(&dest),
            pc_pictures: None,
            dirs: Some(vec![elsewhere.clone()]),
            env: Some(&none),
        };
        let mut lines = Vec::new();
        let done = build_movies(&run, &mut |l| lines.push(l.to_string())).unwrap();
        assert_eq!(done, [
            ("keyboard", "built (standalone)".to_string()),
            ("PlayStation", "built (standalone)".to_string()),
            ("live", "left out: it needs the title's movie (data.rpf)".to_string()),
        ]);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("prompt glyphs: keyboard movie built (standalone); PlayStation movie built"));
        let keyboard = dest.join("pc_prompt_glyphs.gfx");
        assert_eq!(std::fs::read(&keyboard).unwrap().len(), MOVIE_SIZE);
        assert!(stamp_of(&keyboard).is_some());

        // Nothing changed: nothing is built.
        let done = build_movies(&run, &mut |_| {}).unwrap();
        assert_eq!(done[0].1, "up to date");
        assert_eq!(done[1].1, "up to date");

        // A movie of the player's where the runtime looks: ours is removed, theirs left.
        let theirs = elsewhere.join("ps_prompt_glyphs.gfx");
        std::fs::write(&theirs, b"mine").unwrap();
        let done = build_movies(&run, &mut |_| {}).unwrap();
        assert_eq!(done[1].1, format!("left alone: your own movie is {}", theirs.display()));
        assert!(!dest.join("ps_prompt_glyphs.gfx").exists());
        assert_eq!(std::fs::read(&theirs).unwrap(), b"mine");

        // The variable set.
        let set = |name: &str| (name == "BOBSVI_PC_GLYPHS").then(|| OsString::from("x"));
        let run = Run { env: Some(&set), ..run };
        let done = build_movies(&run, &mut |_| {}).unwrap();
        assert_eq!(done[0].1, "left alone: BOBSVI_PC_GLYPHS is set");

        // A pictures folder that is not one.
        let missing = root.path().join("missing");
        let run = Run { pc_pictures: Some(&missing), ..run };
        assert_eq!(
            build_movies(&run, &mut |_| {}).unwrap_err(),
            Error::Value(format!("{} is not a folder of pictures", missing.display()))
        );
    }
}
