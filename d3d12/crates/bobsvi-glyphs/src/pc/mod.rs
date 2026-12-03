//! tools/pc_prompt_glyphs.py: the keyboard-and-mouse button prompt movie, from the built-in key caps or from
//! pictures the player names.
//!
//! A set of flat-coloured pictures, one PNG per N, is traced into the vector shapes of a movie like the title's
//! `platform_xbsx.input_icons` one (see docs/prompt_glyphs.md); the runtime serves it in place of the title's own
//! while the keyboard and mouse are in use. Without `--glyphs` the pictures are the built-in set (`builtin`).

pub mod builtin;
pub mod canvas;
pub mod fit;
pub mod png;
pub mod trace;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use crate::args::{Opt, Parser};
use crate::error::{Error, Result, value};
use crate::ps::{self, Tag};
use crate::py;
use crate::out;
use crate::swf::{self, Contour, Item, Movie, Point, Rgba, Seg, TWIP};

use self::canvas::{Canvas, difference, draw, read_movie, read_shape, sheet};
use self::png::{Picture, read_png, write_png};
use self::trace::{Kind, pieces_of};

/// Canvas pixels of a glyph.
pub const CANVAS: usize = 64;
/// Canvas pixels of empty border in a picture.
pub const MARGIN: usize = 1;
/// The grey of unlit parts.
pub const GREY: u8 = 103;
/// Canvas pixels a fitted edge may stray from the traced line.
pub const TOLERANCE: f64 = 0.03;
/// The title's movie, inflated.
pub const MOVIE_SIZE: usize = 28148;

/// The colour a piece is painted in.
pub fn rgba_of(colour: Kind) -> Rgba {
    match colour {
        Kind::K => [0, 0, 0, 255],
        Kind::W => [255, 255, 255, 255],
        Kind::G => [GREY, GREY, GREY, 255],
        _ => swf::CLEAR,
    }
}

// ---------------------------------------------------------------- one definition per distinct line

type Grid = HashMap<(i64, i64), Vec<usize>>;

struct Line {
    pts: Vec<Point>,
    w: f64,
    h: f64,
    area: f64,
    grid: Grid,
    /// The fitted edges once fitted (None inside when the line has no area left).
    fit: Option<Option<Contour>>,
    /// Whole-twip corners of its copies placed so far.
    at: Vec<(i64, i64)>,
}

/// The distinct closed lines of a set of pictures. Two lines are one when they have the same size and area and
/// every point of one is within `same` pixels of the other after their top left corners are put together.
struct Outlines {
    tol: f64,
    same: f64,
    items: Vec<Line>,
    by_size: HashMap<(i64, i64), Vec<usize>>,
}

/// Whether `p` is within `limit` of the closed line `pts` (looked up through its 2-pixel grid).
fn near(grid: &Grid, pts: &[Point], p: Point, limit: f64) -> bool {
    let (gx, gy) = (py::half_floor(p.0), py::half_floor(p.1));
    let n = pts.len();
    for yy in gy - 1..=gy + 1 {
        for xx in gx - 1..=gx + 1 {
            let Some(list) = grid.get(&(xx, yy)) else { continue };
            for &k in list {
                let ((x0, y0), (x1, y1)) = (pts[k], pts[(k + 1) % n]);
                let (dx, dy) = (x1 - x0, y1 - y0);
                let d2 = dx * dx + dy * dy;
                let t = if d2 < 1e-12 {
                    0.0
                } else {
                    py::min(py::max(((p.0 - x0) * dx + (p.1 - y0) * dy) / d2, 0.0), 1.0)
                };
                if py::hypot(p.0 - x0 - dx * t, p.1 - y0 - dy * t) <= limit {
                    return true;
                }
            }
        }
    }
    false
}

impl Outlines {
    fn new(tol: f64) -> Self {
        Outlines { tol, same: 0.3, items: Vec::new(), by_size: HashMap::new() }
    }

    /// (index of the line's definition, (x, y) of this copy's top left corner).
    fn find(&mut self, pts: &[Point]) -> (usize, Point) {
        let (x0, y0, x1, y1) = trace::bounds(pts);
        let rel: Vec<Point> = pts.iter().map(|&(x, y)| (x - x0, y - y0)).collect();
        let (w, h, a) = (x1 - x0, y1 - y0, swf::area(&rel));
        let key = (py::round(w), py::round(h));
        for kx in key.0 - 1..=key.0 + 1 {
            for ky in key.1 - 1..=key.1 + 1 {
                let Some(list) = self.by_size.get(&(kx, ky)) else { continue };
                for &i in list {
                    let it = &self.items[i];
                    if (it.w - w).abs() <= self.same
                        && (it.h - h).abs() <= self.same
                        && (it.area - a).abs() <= 0.01 * a.abs() + 1.0
                        && rel.iter().all(|&p| near(&it.grid, &it.pts, p, self.same))
                    {
                        return (i, (x0, y0));
                    }
                }
            }
        }
        let mut grid = Grid::new();
        for (k, &(x, y)) in rel.iter().enumerate() {
            grid.entry((py::half_floor(x), py::half_floor(y))).or_default().push(k);
        }
        self.items.push(Line { pts: rel, w, h, area: a, grid, fit: None, at: Vec::new() });
        self.by_size.entry(key).or_default().push(self.items.len() - 1);
        (self.items.len() - 1, (x0, y0))
    }

    /// The line's edges (None when it has no area left), fitted once.
    fn fit(&mut self, i: usize) -> Option<Contour> {
        let tol = self.tol;
        let it = &mut self.items[i];
        it.fit.get_or_insert_with(|| fit::fit_outline(&it.pts, tol)).clone()
    }

    /// Whole twips of a copy's corner; a copy within a twip of an earlier one of the same line sits on it.
    fn place(&mut self, scale: usize, index: usize, x: f64, y: f64) -> (i64, i64) {
        let unit = TWIP as f64 / scale as f64;
        let m = (MARGIN * scale) as f64;
        let (tx, ty) = (py::round((x - m) * unit), py::round((y - m) * unit));
        let seen = &mut self.items[index].at;
        for &(sx, sy) in seen.iter() {
            if (sx - tx).abs() <= 1 && (sy - ty).abs() <= 1 {
                return (sx, sy);
            }
        }
        seen.push((tx, ty));
        (tx, ty)
    }
}

// ---------------------------------------------------------------- the set

/// A piece's line and its cuts: (line, ((cut line, dx, dy), ...)), the cuts sorted.
type Key = (usize, Vec<(usize, i64, i64)>);

#[derive(Clone, Debug)]
struct Placed {
    colour: Kind,
    depth: usize,
    key: Key,
    at: (i64, i64),
}

/// {n: [(colour, [contour, ...]), ...]}, bottom to top, in whole twips.
pub type Plan = BTreeMap<u32, Vec<(Kind, Vec<Contour>)>>;

/// Pictures traced into shared shapes. `add` each picture, then `plan` gives, per N, what its sprite places.
pub struct GlyphSet {
    tolerance: f64,
    lib: Option<Outlines>,
    pub scale: Option<usize>,
    items: BTreeMap<u32, Vec<Placed>>,
    /// A picture's bytes -> its items: several N often share one picture.
    same: HashMap<Vec<u8>, Vec<Placed>>,
    plan: Option<Plan>,
}

/// The contours of one piece in whole twips: its line clockwise, its cuts the other way round.
fn contours_of(lib: &mut Outlines, scale: usize, key: &Key, at: (i64, i64)) -> Vec<Contour> {
    let unit = TWIP as f64 / scale as f64;
    let mut out = Vec::new();
    let mut parts = vec![(key.0, 0, 0, false)];
    parts.extend(key.1.iter().map(|c| (c.0, c.1, c.2, true)));
    for (index, dx, dy, flip) in parts {
        let Some((start, segs)) = lib.fit(index) else { continue };
        let (ox, oy) = (at.0 + dx, at.1 + dy);
        let mv = |p: Point| ((ox + py::round(p.0 * unit)) as f64, (oy + py::round(p.1 * unit)) as f64);
        let start = mv(start);
        // An edge the rounding made empty is dropped.
        let (mut kept, mut here) = (Vec::new(), start);
        for s in segs.iter().map(|s| s.map(mv)) {
            if s.end() != here || matches!(s, Seg::Q(c, _) if c != here) {
                here = s.end();
                kept.push(s);
            }
        }
        if kept.len() < 2 {
            continue;
        }
        if flip {
            let mut points = vec![start];
            points.extend(kept.iter().map(Seg::end));
            let back: Vec<Seg> = (0..kept.len())
                .rev()
                .map(|k| match kept[k] {
                    Seg::L(_) => Seg::L(points[k]),
                    Seg::Q(c, _) => Seg::Q(c, points[k]),
                })
                .collect();
            out.push((points[points.len() - 1], back));
        } else {
            out.push((start, kept));
        }
    }
    out
}

impl GlyphSet {
    pub fn new(tolerance: f64) -> Self {
        GlyphSet {
            tolerance,
            lib: None,
            scale: None,
            items: BTreeMap::new(),
            same: HashMap::new(),
            plan: None,
        }
    }

    pub fn add(&mut self, n: u32, w: usize, h: usize, rgba: &[u8]) -> Result<()> {
        let side = CANVAS + 2 * MARGIN;
        if w != h || !w.is_multiple_of(side) {
            return Err(value(format!("glyph {n}: {w} x {h} is not a square of {side} canvas pixels at a whole scale")));
        }
        let scale = w / side;
        if let Some(other) = self.scale.filter(|&s| s != scale) {
            return Err(value(format!("glyph {n}: drawn at {scale}x, the others at {other}x")));
        }
        let lib = self.lib.get_or_insert_with(|| Outlines::new(self.tolerance * scale as f64));
        self.scale = Some(scale);
        self.plan = None;
        if let Some(items) = self.same.get(rgba) {
            self.items.insert(n, items.clone());
            return Ok(());
        }
        let mut items = Vec::new();
        for piece in pieces_of(w, h, rgba)? {
            let (index, (x, y)) = lib.find(&piece.pts);
            let at = lib.place(scale, index, x, y);
            let mut cuts = Vec::new();
            for pts in &piece.cuts {
                let back: Vec<Point> = pts.iter().rev().copied().collect();
                let (ci, (cx, cy)) = lib.find(&back);
                let cat = lib.place(scale, ci, cx, cy);
                cuts.push((ci, cat.0 - at.0, cat.1 - at.1));
            }
            cuts.sort();
            items.push(Placed { colour: piece.colour, depth: piece.depth, key: (index, cuts), at });
        }
        self.same.insert(rgba.to_vec(), items.clone());
        self.items.insert(n, items);
        Ok(())
    }

    /// {n: [(colour, [contour, ...]), ...]}, bottom to top, in whole twips. Pieces of one colour and depth that
    /// appear together wherever any of them appears, the same way apart, are one entry (one shape).
    pub fn plan(&mut self) -> &Plan {
        if self.plan.is_none() {
            let plan = self.make_plan();
            self.plan = Some(plan);
        }
        self.plan.get_or_insert_with(Plan::new)
    }

    fn make_plan(&mut self) -> Plan {
        let GlyphSet { items, lib, scale, .. } = self;
        let mut seen: HashMap<(Kind, &Key), BTreeSet<(u32, usize, i64, i64)>> = HashMap::new();
        for (&n, list) in items.iter() {
            for it in list {
                seen.entry((it.colour, &it.key)).or_default().insert((n, it.depth, it.at.0, it.at.1));
            }
        }
        let mut plan = Plan::new();
        for (&n, list) in items.iter() {
            let mut buckets: BTreeMap<(usize, u8), Vec<&Placed>> = BTreeMap::new();
            for it in list {
                buckets.entry((it.depth, it.colour.letter())).or_default().push(it);
            }
            let mut entries = Vec::new();
            for mut bucket in buckets.into_values() {
                bucket.sort_by(|a, b| (a.at.1, a.at.0, &a.key).cmp(&(b.at.1, b.at.0, &b.key)));
                let colour = bucket[0].colour;
                let mut groups: Vec<Vec<&Placed>> = Vec::new();
                for item in bucket {
                    let mine = &seen[&(colour, &item.key)];
                    let together = groups.iter_mut().find(|group| {
                        let first = group[0];
                        let (dx, dy) = (item.at.0 - first.at.0, item.at.1 - first.at.1);
                        let theirs = &seen[&(colour, &first.key)];
                        theirs.len() == mine.len()
                            && theirs.iter().all(|&(g, d, x, y)| mine.contains(&(g, d, x + dx, y + dy)))
                    });
                    match together {
                        Some(group) => group.push(item),
                        None => groups.push(vec![item]),
                    }
                }
                for group in groups {
                    let (Some(lib), Some(scale)) = (lib.as_mut(), *scale) else { continue };
                    let contours: Vec<Contour> =
                        group.iter().flat_map(|it| contours_of(lib, scale, &it.key, it.at)).collect();
                    if !contours.is_empty() {
                        entries.push((colour, contours));
                    }
                }
            }
            plan.insert(n, entries);
        }
        plan
    }

    /// The pieces of glyph `n`'s sprite for the SWF writer, (shape id, x, y) to place.
    pub fn sprite(&mut self, movie: &mut Movie, n: u32) -> Result<Vec<Item>> {
        let entries = self.plan().get(&n).ok_or_else(|| Error::Other(format!("KeyError: {n}")))?;
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        for (_, contours) in entries {
            for (start, segs) in contours {
                for p in std::iter::once(*start).chain(segs.iter().flat_map(Seg::points)) {
                    xs.push(p.0);
                    ys.push(p.1);
                }
            }
        }
        let (x0, y0, x1, y1) = swf::bounds(n);
        let low = |v: &[f64]| v.iter().copied().fold(f64::INFINITY, f64::min);
        let high = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mut items = Vec::new();
        // An invisible rectangle keeps the sprite at least as large as the Xbox glyph it stands in for.
        if xs.is_empty()
            || low(&xs) > (x0 + 2) as f64
            || low(&ys) > (y0 + 2) as f64
            || high(&xs) < (x1 - 2) as f64
            || high(&ys) < (y1 - 2) as f64
        {
            let (x0, y0, x1, y1) = (x0 as f64, y0 as f64, x1 as f64, y1 as f64);
            items.push(movie.shape(&[swf::poly_contour(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)])], swf::CLEAR));
        }
        for (colour, contours) in entries {
            items.push(movie.shape(contours, rgba_of(*colour)));
        }
        Ok(items)
    }
}

// ---------------------------------------------------------------- pictures, movie, report

/// The digits of a picture's file name (`NAME`: `Main_Button_(\d+)\.png$`, any case).
fn name_digits(name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    let stem = lower.strip_suffix(".png")?;
    let digits = stem.len() - stem.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 || !stem[..stem.len() - digits].ends_with("main_button_") {
        return None;
    }
    Some(stem[stem.len() - digits..].to_string())
}

/// Whether a file name is a picture's (`NAME.search`), whatever its N.
pub fn is_picture_name(name: &str) -> bool {
    name_digits(name).is_some()
}

/// The N of a picture's file name, if it is one of the set.
fn number_of(name: &str) -> Option<u32> {
    let digits = name_digits(name)?;
    let number = digits.trim_start_matches('0');
    let n: u32 = if number.is_empty() { 0 } else if number.len() > 9 { return None } else { number.parse().ok()? };
    swf::is_glyph(i64::from(n)).then_some(n)
}

/// {n: picture} of the pictures in a folder; every N of the set must be there.
pub fn read_folder(folder: &Path) -> Result<BTreeMap<u32, Picture>> {
    let entries = std::fs::read_dir(folder).map_err(|e| Error::win(folder, &e))?;
    let mut names = Vec::new();
    for entry in entries {
        names.push(entry.map_err(|e| Error::win(folder, &e))?.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    let mut found = BTreeMap::new();
    for name in names {
        if let Some(n) = number_of(&name) {
            found.insert(n, read_png(&out::read(&folder.join(&name))?)?);
        }
    }
    let missing: Vec<String> =
        swf::glyph_numbers().filter(|n| !found.contains_key(n)).map(|n| n.to_string()).collect();
    if !missing.is_empty() {
        return Err(value(format!("{} has no picture for N = {}", folder.display(), missing.join(", "))));
    }
    Ok(found)
}

/// The pictures ({n: picture}) as a `GlyphSet`.
pub fn trace(pictures: &BTreeMap<u32, Picture>, tolerance: f64) -> Result<GlyphSet> {
    let mut glyphs = GlyphSet::new(tolerance);
    for (&n, (w, h, rgba)) in pictures {
        glyphs.add(n, *w, *h, rgba)?;
    }
    Ok(glyphs)
}

/// The title's movie `base` with the traced set's drawings (see `ps::build_over_with`). A `ValueError` when the
/// set does not fit the length of `base`.
pub fn build_over(base: &[u8], glyphs: &mut GlyphSet) -> Result<Vec<u8>> {
    ps::build_over_with(base, &mut |m, n| glyphs.sprite(m, n), Movie::new(true))
}

/// The standalone movie of the traced set, padded to `pad` bytes when it is given and not 0.
pub fn build(glyphs: &mut GlyphSet, pad: Option<i64>) -> Result<Vec<u8>> {
    let data = ps::build_with(&mut |m, n| glyphs.sprite(m, n), Movie::new(true))?;
    match pad {
        Some(pad) if pad != 0 => ps::pad_movie_to(&data, pad),
        _ => Ok(data),
    }
}

fn used_of(tags: &[Tag], codes: &[u16]) -> usize {
    tags.iter().filter(|t| codes.contains(&t.0)).map(|t| if t.1.len() < 63 { 2 } else { 6 } + t.1.len()).sum()
}

/// Bytes of a movie's shape and sprite tags, headers included.
pub fn used(data: &[u8]) -> Result<usize> {
    Ok(used_of(&ps::read_tags(data)?.0, &[32, 39]))
}

/// Bytes a movie built over `base` has for its shapes and sprites: those of `base`, and any padding in it.
pub fn budget(base: &[u8]) -> Result<usize> {
    Ok(used_of(&ps::read_tags(base)?.0, &[32, 39, 77]))
}

/// Draws every sprite of the built movie `data` back at the pictures' scale and prints how each differs from its
/// picture. Returns the drawn canvases.
pub fn report(data: &[u8], pictures: &BTreeMap<u32, Picture>) -> Result<BTreeMap<u32, Canvas>> {
    let placed = read_movie(data)?;
    let (mut drawn, mut rows) = (BTreeMap::new(), Vec::new());
    let mut text = String::from("   N  shapes  edges  differs (px)  of opaque  px > 50%   worst\n");
    for (&n, (w, _, rgba)) in pictures {
        let entries = placed.get(&i64::from(n)).ok_or_else(|| Error::Other(format!("KeyError: {n}")))?;
        let canvas = draw(entries, *w, w / (CANVAS + 2 * MARGIN));
        let (total, bad, worst, opaque) = difference(&canvas, rgba);
        drawn.insert(n, canvas);
        let shapes: Vec<_> = entries.iter().filter(|e| e.0[3] != 0).collect();
        let edges: usize = shapes.iter().flat_map(|e| &e.1).map(|c| c.1.len()).sum();
        let row = (n, shapes.len(), edges, total, 100.0 * total / py::max(opaque, 1.0), bad, 100.0 * worst);
        text += &format!(
            "{:4} {:7} {:6} {:>13} {:>9}% {:9} {:>6}%\n",
            row.0,
            row.1,
            row.2,
            py::fixed(row.3, 1),
            py::fixed(row.4, 2),
            row.5,
            py::fixed(row.6, 0)
        );
        out::write_text(&std::mem::take(&mut text));
        rows.push(row);
    }
    let edges: usize = rows.iter().map(|r| r.2).sum();
    let total = py::sum(rows.iter().map(|r| r.3));
    let bad: usize = rows.iter().map(|r| r.5).sum();
    let worst = rows.iter().map(|r| r.6).reduce(py::max).ok_or_else(|| value("max() arg is an empty sequence"))?;
    text += &format!(
        " all {:>7} {:6} {:>13} {:>9} {:10} {:>6}%\n",
        "",
        edges,
        py::fixed(total, 1),
        "",
        bad,
        py::fixed(worst, 0)
    );
    let mut order: Vec<_> = rows.iter().collect();
    order.sort_by(|a, b| (-a.4).total_cmp(&-b.4));
    let furthest: Vec<String> =
        order.iter().take(5).map(|r| format!("N {} ({}%)", r.0, py::fixed(r.4, 2))).collect();
    text += &format!("furthest from their pictures: {}\n", furthest.join(", "));
    out::write_text(&text);
    Ok(drawn)
}

// ---------------------------------------------------------------- self-test

/// Pictures made here, no artwork: a key with a triangle on it (lit and unlit, at two places), a black ring (a
/// disc with a hole through it) with a white dot on it, a grey disc with a rounded bar. {name: picture}.
pub fn synthetic(scale: usize) -> BTreeMap<&'static str, Picture> {
    let size = (CANVAS + 2 * MARGIN) * scale;
    let (m, s) = (MARGIN as f64, scale as f64);
    let poly = |points: &[Point]| {
        let pts: Vec<Point> = points.iter().map(|&(x, y)| ((x + m) * s, (y + m) * s)).collect();
        swf::poly_contour(&pts)
    };
    let disc = |cx: f64, cy: f64, r: f64| -> Contour {
        let arcs = 24;
        let (step, far) = (2.0 * std::f64::consts::PI / f64::from(arcs), r / (std::f64::consts::PI / 24.0).cos());
        let at = |rad: f64, a: f64| ((cx + rad * a.cos() + m) * s, (cy + rad * a.sin() + m) * s);
        let segs = (0..arcs)
            .map(|k| Seg::Q(at(far, (f64::from(k) + 0.5) * step), at(r, f64::from(k + 1) * step)))
            .collect();
        (at(r, 0.0), segs)
    };
    let key = |x: f64, y: f64, face: Kind| {
        let mut c = Canvas::new(size, size);
        c.fill(
            &[poly(&[
                (x + 3.0, y),
                (x + 29.0, y),
                (x + 32.0, y + 3.0),
                (x + 32.0, y + 29.0),
                (x + 29.0, y + 32.0),
                (x + 3.0, y + 32.0),
                (x, y + 29.0),
                (x, y + 3.0),
            ])],
            rgba_of(Kind::K),
        );
        c.fill(
            &[poly(&[
                (x + 4.0, y + 3.0),
                (x + 28.0, y + 3.0),
                (x + 29.0, y + 4.0),
                (x + 29.0, y + 28.0),
                (x + 28.0, y + 29.0),
                (x + 4.0, y + 29.0),
                (x + 3.0, y + 28.0),
                (x + 3.0, y + 4.0),
            ])],
            rgba_of(face),
        );
        c.fill(&[poly(&[(x + 16.0, y + 9.0), (x + 24.0, y + 22.0), (x + 8.0, y + 22.0)])], rgba_of(Kind::K));
        c
    };
    let mut ring = Canvas::new(size, size);
    ring.fill(&[disc(32.0, 32.0, 30.0)], rgba_of(Kind::K));
    ring.fill(&[disc(51.0, 32.0, 6.0)], rgba_of(Kind::W));
    let mut hole = Canvas::new(size, size);
    hole.fill(&[disc(32.0, 32.0, 9.0)], rgba_of(Kind::W));
    // The middle of the ring is cut out.
    for y in 0..size {
        for x in 0..size {
            let keep = 1.0 - hole.alpha[y][x] / 255.0;
            ring.lum[y][x] *= keep;
            ring.alpha[y][x] *= keep;
        }
    }
    let mut bar = Canvas::new(size, size);
    bar.fill(&[disc(32.0, 32.0, 31.0)], rgba_of(Kind::K));
    bar.fill(&[disc(32.0, 32.0, 28.0)], rgba_of(Kind::G));
    bar.fill(&[poly(&swf::rounded_rect(14.0, 26.0, 50.0, 38.0, [6.0; 4]))], rgba_of(Kind::K));
    let drawn = [
        ("key", key(4.0, 6.0, Kind::W)),
        ("key unlit", key(4.0, 6.0, Kind::G)),
        ("key moved", key(28.0, 24.0, Kind::W)),
        ("ring", ring),
        ("bar", bar),
    ];
    drawn.into_iter().map(|(name, c)| (name, (size, size, c.rgba()))).collect()
}

fn check(ok: bool, what: impl FnOnce() -> String) -> Result<()> {
    if ok { Ok(()) } else { Err(Error::Other(format!("AssertionError: {}", what()))) }
}

fn selftest() -> Result<()> {
    let made = synthetic(4);
    let names: Vec<&&str> = made.keys().collect();
    let pictures: BTreeMap<u32, Picture> =
        swf::glyph_numbers().enumerate().map(|(i, n)| (n, made[names[i % names.len()]].clone())).collect();
    for (w, h, rgba) in made.values() {
        let back = read_png(&write_png(*w, *h, rgba)?)?;
        check(back == (*w, *h, rgba.clone()), || "a PNG read back differs".into())?;
    }
    let mut glyphs = trace(&pictures, TOLERANCE)?;
    let data = build(&mut glyphs, Some(MOVIE_SIZE as i64))?;
    let length = crate::error::u32_at(&data, 4)? as usize;
    check(data.starts_with(b"GFX*") && length == data.len() && length == MOVIE_SIZE, || "the header".into())?;
    let (tags, _) = ps::read_tags(&data)?;
    let sprites = tags.iter().filter(|t| t.0 == 39).count();
    check(tags.last().map(|t| t.0) == Some(0) && sprites == swf::GLYPHS.len(), || "the tags".into())?;
    let mut exported: Vec<i64> = ps::exports_of(&tags)?.iter().map(|e| e.1).collect();
    exported.sort_unstable();
    check(exported.iter().copied().eq(swf::glyph_numbers().map(i64::from)), || "the exports".into())?;
    let mut shapes = 0;
    for &(code, body) in &tags {
        if code == 32 && read_shape(body)?.0[3] != 0 {
            shapes += 1;
        }
    }
    // Five drawings that share their lines: nine shapes for 114 painted pieces.
    check(shapes == 9, || shapes.to_string())?;
    let placed = read_movie(&data)?;
    let scale = glyphs.scale.unwrap_or(1);
    for (&n, (w, _, rgba)) in &pictures {
        let entries = placed.get(&i64::from(n)).ok_or_else(|| Error::Other(format!("KeyError: {n}")))?;
        let (total, bad, worst, opaque) = difference(&draw(entries, *w, scale), rgba);
        check(total < 0.004 * opaque && bad == 0, || format!("({n}, {total}, {bad}, {worst}, {opaque})"))?;
    }
    out::say(&format!(
        "ok: {shapes} shapes for {} sprites, {} bytes of shapes and sprites, padded to {}",
        swf::GLYPHS.len(),
        used(&data)?,
        data.len()
    ));
    Ok(())
}

// ---------------------------------------------------------------- the command line

const DESCRIPTION: &str =
    "Builds the keyboard-and-mouse button prompt movie: from the built-in key caps, or from pictures the player names.";

/// `python tools/pc_prompt_glyphs.py` with these arguments: the exit code.
pub fn main(argv: &[String]) -> i32 {
    let parser = Parser::new("pc_prompt_glyphs.py", DESCRIPTION, vec![
        Opt::value("--glyphs", "the folder of pictures (one *Main_Button_<N>.png per N); without it, the built-in set"),
        Opt::flag("--builtin", "the built-in key caps and mouse (the default when --glyphs is not given)"),
        Opt::value("--pictures", "write the pictures traced (the built-in set's, or yours) to this folder"),
        Opt::value("--out", "write the uncompressed movie (GFX header + tags) here"),
        Opt::value("--from-archive", "build over the title's own movie in this data.rpf (see above)"),
        Opt::value("--base", "build over this inflated movie file instead of the archive"),
        Opt::int("--pad-inflated", "standalone movie: pad it to this many bytes (28148: the title's)"),
        Opt::float(
            "--tolerance",
            TOLERANCE,
            "canvas pixels an edge may stray from the traced line (default 0.03)",
        ),
        Opt::value("--sheet", "write a contact sheet of the movie's sprites, drawn back, to this PNG"),
        Opt::flag("--quiet", "do not draw the movie back and compare it with the pictures"),
        Opt::flag("--selftest", ""),
    ]);
    let args = match parser.parse(argv) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let result = (|| -> Result<i32> {
        if args.flag("--selftest") {
            selftest()?;
        }
        let folder = args.text("--glyphs");
        if folder.is_some() && args.flag("--builtin") {
            return Ok(parser.error("--glyphs and --builtin both choose the pictures: give one"));
        }
        let wanted = ["--out", "--sheet", "--pictures"].iter().any(|o| args.text(o).is_some());
        if !(wanted || folder.is_some() || args.flag("--builtin")) {
            if !args.flag("--selftest") {
                parser.print_help();
            }
            return Ok(0);
        }
        let pictures = match folder {
            Some(folder) => read_folder(Path::new(folder))?,
            None => builtin::builtin(4),
        };
        if let Some(dir) = args.text("--pictures") {
            let dir = Path::new(dir);
            std::fs::create_dir_all(dir).map_err(|e| Error::win(dir, &e))?;
            for (n, (w, h, rgba)) in &pictures {
                let path = dir.join(format!("platform_pc.input_icons.Main_Button_{n}.png"));
                out::write(&path, &write_png(*w, *h, rgba)?)?;
            }
        }
        let mut glyphs = trace(&pictures, args.float("--tolerance").unwrap_or(TOLERANCE))?;
        let data = if args.text("--from-archive").is_some() || args.text("--base").is_some() {
            let base = match args.text("--base") {
                Some(base) => out::read(Path::new(base))?,
                None => ps::read_archive_movie(args.text("--from-archive").map(Path::new))?,
            };
            let data = match build_over(&base, &mut glyphs) {
                Ok(data) => data,
                Err(Error::Value(why)) => {
                    out::complain(&format!("the set does not fit the title's movie: {why} (raise --tolerance)"));
                    return Ok(1);
                }
                Err(other) => return Err(other),
            };
            let (room, took) = (budget(&base)?, used(&data)?);
            out::say(&format!(
                "{} bytes; shapes and sprites take {took} of the {room} the title's movie leaves them ({} to spare)",
                data.len(),
                room as i64 - took as i64
            ));
            data
        } else {
            let data = build(&mut glyphs, args.int("--pad-inflated"))?;
            out::say(&format!("standalone movie: {} bytes, {} of shapes and sprites", data.len(), used(&data)?));
            data
        };
        if let Some(path) = args.text("--out") {
            out::write(Path::new(path), &data)?;
        }
        if !args.flag("--quiet") || args.text("--sheet").is_some() {
            let drawn = report(&data, &pictures)?;
            if let Some(path) = args.text("--sheet") {
                let size = pictures.values().next().map_or(0, |p| p.0);
                let (w, h, rgba) = sheet(&drawn, size);
                out::write(Path::new(path), &write_png(w, h, &rgba)?)?;
            }
        }
        Ok(0)
    })();
    out::finish(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_names() {
        assert_eq!(number_of("platform_pc.input_icons.Main_Button_4.png"), Some(4));
        assert_eq!(number_of("x_main_button_059.PNG"), Some(59));
        assert_eq!(number_of("Main_Button_40.png"), None);
        assert_eq!(number_of("Main_Button_.png"), None);
        assert_eq!(number_of("Main_Button_4.png.bak"), None);
        assert_eq!(number_of("Main_Button_Main_Button_12.png"), Some(12));
    }

    #[test]
    fn selftest_passes() {
        selftest().unwrap();
    }
}
