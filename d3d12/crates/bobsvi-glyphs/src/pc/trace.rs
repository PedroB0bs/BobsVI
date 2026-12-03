//! A picture as painted pieces (tools/pc_prompt_glyphs.py): every pixel split into how much of it is covered at
//! all, by white and by grey; the half-covered line of each followed between the pixel centres (marching squares);
//! each closed line one painted piece, with the holes through the whole picture cut out of the pieces over them.

use crate::error::{Error, Result};
use crate::py;
use crate::swf::{self, Point};

/// The flat colour of a pixel, or `Edge` on an anti-aliased edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Edge,
    /// Transparent.
    T,
    /// Black.
    K,
    /// White.
    W,
    /// Grey.
    G,
    /// Exactly the grey, not yet known to be inside a grey area.
    Maybe,
}

impl Kind {
    /// The letter Python sorts it by.
    pub fn letter(self) -> u8 {
        match self {
            Kind::Edge => 0,
            Kind::T => b'T',
            Kind::K => b'K',
            Kind::W => b'W',
            Kind::G => b'G',
            Kind::Maybe => b'g',
        }
    }
}

pub const GREY: i64 = 103;

/// Rows of values per pixel.
pub type Field = Vec<Vec<f64>>;

/// Per pixel, as rows: how much of it is covered at all, by white and by grey (0..1), and its flat colour.
///
/// A pixel of exactly the grey is grey only inside a grey area: a black-to-white edge passes through the same
/// value, as a line one pixel wide, so grey must survive a 3 x 3 opening.
pub fn coverage(w: usize, h: usize, rgba: &[u8]) -> Result<(Field, Field, Field, Vec<Vec<Kind>>)> {
    if rgba.len() < w * h * 4 {
        return Err(crate::error::short());
    }
    let lum: Vec<Vec<i64>> = (0..h)
        .map(|y| {
            (0..w)
                .map(|x| {
                    let i = (y * w + x) * 4;
                    (i64::from(rgba[i]) + i64::from(rgba[i + 1]) + i64::from(rgba[i + 2])) / 3
                })
                .collect()
        })
        .collect();
    let alpha: Vec<Vec<i64>> = (0..h).map(|y| (0..w).map(|x| i64::from(rgba[(y * w + x) * 4 + 3])).collect()).collect();
    let mut kind = vec![vec![Kind::Edge; w]; h];
    let mut maybe = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let (v, a) = (lum[y][x], alpha[y][x]);
            if a == 0 {
                kind[y][x] = Kind::T;
            } else if a == 255 {
                if v <= 1 {
                    kind[y][x] = Kind::K;
                } else if v >= 254 {
                    kind[y][x] = Kind::W;
                } else if (v - GREY).abs() <= 1 {
                    kind[y][x] = Kind::Maybe;
                    maybe.push((x, y));
                }
            }
        }
    }
    let around: Vec<(i64, i64)> = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))).collect();
    let mut core = vec![vec![false; w]; h];
    for &(x, y) in &maybe {
        if 0 < x
            && x + 1 < w
            && 0 < y
            && y + 1 < h
            && around.iter().all(|&(dx, dy)| kind[(y as i64 + dy) as usize][(x as i64 + dx) as usize] == Kind::Maybe)
        {
            core[y][x] = true;
        }
    }
    let in_core = |x: i64, y: i64| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && core[y as usize][x as usize];
    for &(x, y) in &maybe {
        if !around.iter().any(|&(dx, dy)| in_core(x as i64 + dx, y as i64 + dy)) {
            kind[y][x] = Kind::Edge;
        }
    }
    for &(x, y) in &maybe {
        if kind[y][x] == Kind::Maybe {
            kind[y][x] = Kind::G;
        }
    }
    let cover: Field = alpha.iter().map(|row| row.iter().map(|&a| a as f64 / 255.0).collect()).collect();
    let mut white: Field = kind.iter().map(|row| row.iter().map(|&k| if k == Kind::W { 1.0 } else { 0.0 }).collect()).collect();
    let mut grey: Field = kind.iter().map(|row| row.iter().map(|&k| if k == Kind::G { 1.0 } else { 0.0 }).collect()).collect();
    let span = (255 - GREY) as f64;
    for y in 0..h {
        for x in 0..w {
            if kind[y][x] != Kind::Edge {
                continue;
            }
            // The nearest pixel of each flat colour within two (by squared distance, 99 when none).
            let mut near: Vec<(Kind, i64)> = Vec::with_capacity(3);
            for yy in y.saturating_sub(2)..(y + 3).min(h) {
                for xx in x.saturating_sub(2)..(x + 3).min(w) {
                    let k = kind[yy][xx];
                    if k != Kind::Edge && k != Kind::T {
                        let d = (xx as i64 - x as i64).pow(2) + (yy as i64 - y as i64).pow(2);
                        match near.iter_mut().find(|e| e.0 == k) {
                            Some(e) => {
                                if d < e.1 {
                                    e.1 = d;
                                }
                            }
                            None => {
                                if d < 99 {
                                    near.push((k, d));
                                }
                            }
                        }
                    }
                }
            }
            near.sort_by_key(|&(k, d)| (d, k.letter()));
            let pair: Vec<Kind> = near.iter().take(2).map(|e| e.0).collect();
            let has = |k: Kind| pair.contains(&k);
            let (v, a) = (lum[y][x], alpha[y][x] as f64 / 255.0);
            if pair.len() == 2 && has(Kind::W) && has(Kind::G) {
                let part = py::min(py::max((v - GREY) as f64 / span, 0.0), 1.0);
                white[y][x] = part * a;
                grey[y][x] = (1.0 - part) * a;
            } else if has(Kind::G) {
                grey[y][x] = py::min(v as f64 / GREY as f64, 1.0) * a;
            } else {
                white[y][x] = v as f64 / 255.0 * a;
            }
        }
    }
    Ok((cover, white, grey, kind))
}

// ---------------------------------------------------------------- level lines

// A piece of line from one side of a cell to another.
const TL: [u8; 2] = *b"TL";
const TR: [u8; 2] = *b"TR";
const RT: [u8; 2] = *b"RT";
const RL: [u8; 2] = *b"RL";
const RB: [u8; 2] = *b"RB";
const BR: [u8; 2] = *b"BR";
const BT: [u8; 2] = *b"BT";
const BL: [u8; 2] = *b"BL";
const LB: [u8; 2] = *b"LB";
const LR: [u8; 2] = *b"LR";
const LT: [u8; 2] = *b"LT";
const TB: [u8; 2] = *b"TB";

/// For each case of a cell's four corners (bit 1 top left, 2 top right, 4 bottom right, 8 bottom left: set when
/// covered): the pieces of line through it, each from one side of the cell (Top, Right, Bottom, Left) to another,
/// with the covered corners on the right of the direction of travel (y grows downwards).
fn pieces(case: u8) -> &'static [[u8; 2]] {
    match case {
        1 => &[TL],
        2 => &[RT],
        4 => &[BR],
        8 => &[LB],
        3 => &[RL],
        6 => &[BT],
        12 => &[LR],
        9 => &[TB],
        7 => &[BL],
        11 => &[RB],
        13 => &[TR],
        14 => &[LT],
        _ => &[],
    }
}

/// The saddles: (centre covered, centre not).
fn saddle(case: u8, centre_covered: bool) -> &'static [[u8; 2]] {
    match (case, centre_covered) {
        (5, true) => &[TR, BL],
        (5, false) => &[TL, BR],
        (10, true) => &[LT, RB],
        _ => &[RT, LB],
    }
}

/// Python's insertion-ordered dict of the cells' line pieces: a key keeps its place when set again.
struct Links {
    next: Vec<Option<usize>>,
    order: Vec<usize>,
    first: usize,
    left: usize,
}

impl Links {
    fn set(&mut self, from: usize, to: usize) {
        if self.next[from].is_none() {
            self.order.push(from);
            self.left += 1;
        }
        self.next[from] = Some(to);
    }

    fn pop(&mut self, from: usize) -> Option<usize> {
        let to = self.next.get_mut(from)?.take()?;
        self.left -= 1;
        Some(to)
    }

    /// The first key still there.
    fn first(&mut self) -> Option<usize> {
        while self.first < self.order.len() {
            let key = self.order[self.first];
            if self.next[key].is_some() {
                return Some(key);
            }
            self.first += 1;
        }
        None
    }
}

/// The closed lines along which `field` (rows of values at the pixel centres, 0 beyond the picture) is 0.5, as
/// lists of (x, y) in picture pixels. The covered side is on the right: the outside of a covered area runs
/// clockwise on screen (a positive `area`), the edge of a hole in it counter-clockwise.
pub fn iso_lines(field: &Field, w: usize, h: usize) -> Result<Vec<Vec<Point>>> {
    let wide = w + 2;
    let value = |x: i64, y: i64| {
        if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h { field[y as usize][x as usize] } else { 0.0 }
    };
    let on = |x: i64, y: i64| value(x, y) >= 0.5 && x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h;
    let mut links = Links { next: vec![None; (h + 3) * wide * 2 + 8], order: Vec::new(), first: 0, left: 0 };
    for cy in -1..h as i64 {
        for cx in -1..w as i64 {
            let case = u8::from(on(cx, cy))
                | u8::from(on(cx + 1, cy)) << 1
                | u8::from(on(cx + 1, cy + 1)) << 2
                | u8::from(on(cx, cy + 1)) << 3;
            if case == 0 || case == 15 {
                continue;
            }
            let list = if case == 5 || case == 10 {
                let centre = value(cx, cy) + value(cx + 1, cy) + value(cx, cy + 1) + value(cx + 1, cy + 1);
                saddle(case, centre >= 2.0)
            } else {
                pieces(case)
            };
            let here = (((cy + 1) as usize) * wide + (cx + 1) as usize) * 2;
            let side = |s: u8| match s {
                b'T' => here,
                b'L' => here + 1,
                b'B' => here + 2 * wide,
                _ => here + 3,
            };
            for [a, b] in list {
                links.set(side(*a), side(*b));
            }
        }
    }

    // Where the edge crosses the line from a pixel centre of coverage `a` to the next one of coverage `b`, 0..1.
    // The two coverages add up to how much of the two pixels the edge leaves covered, so a straight edge across
    // them is placed exactly (interpolating to 0.5 would be up to 0.09 pixels out).
    let between = |a: f64, b: f64| {
        let t = if a < b { 1.5 - a - b } else { a + b - 0.5 };
        py::min(py::max(t, 0.0), 1.0)
    };
    let point = |i: usize| -> Point {
        let (cell, upright) = (i / 2, i % 2);
        let (y, x) = ((cell / wide) as i64 - 1, (cell % wide) as i64 - 1);
        if upright == 1 {
            (x as f64 + 0.5, y as f64 + 0.5 + between(value(x, y), value(x, y + 1)))
        } else {
            (x as f64 + 0.5 + between(value(x, y), value(x + 1, y)), y as f64 + 0.5)
        }
    };

    let mut loops = Vec::new();
    while links.left > 0 {
        let Some(start) = links.first() else { break };
        let mut cur = start;
        let mut pts: Vec<Point> = Vec::new();
        loop {
            let p = point(cur);
            match pts.last() {
                Some(last) if (p.0 - last.0).abs() + (p.1 - last.1).abs() <= 1e-6 => {}
                _ => pts.push(p),
            }
            cur = links.pop(cur).ok_or_else(|| Error::Other(format!("KeyError: {cur}")))?;
            if cur == start {
                break;
            }
        }
        if pts.len() > 1 {
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            if (a.0 - b.0).abs() + (a.1 - b.1).abs() <= 1e-6 {
                pts.pop();
            }
        }
        if pts.len() >= 3 {
            loops.push(pts);
        }
    }
    Ok(loops)
}

/// (min x, min y, max x, max y), the first of equal values kept.
pub fn bounds(pts: &[Point]) -> (f64, f64, f64, f64) {
    let (mut x0, mut y0, mut x1, mut y1) = (pts[0].0, pts[0].1, pts[0].0, pts[0].1);
    for p in &pts[1..] {
        x0 = py::min(x0, p.0);
        y0 = py::min(y0, p.1);
        x1 = py::max(x1, p.0);
        y1 = py::max(y1, p.1);
    }
    (x0, y0, x1, y1)
}

/// Whether the point is inside the closed line (even-odd).
pub fn inside(p: Point, pts: &[Point]) -> bool {
    let (x, y) = p;
    let mut hit = false;
    let (mut x0, mut y0) = pts[pts.len() - 1];
    for &(x1, y1) in pts {
        if (y0 > y) != (y1 > y) && x < x0 + (y - y0) * (x1 - x0) / (y1 - y0) {
            hit = !hit;
        }
        (x0, y0) = (x1, y1);
    }
    hit
}

/// A painted piece of a picture: `pts` runs clockwise round what is filled, `cuts` are the transparent holes in
/// it, `depth` counts the pieces around it (paint in that order).
#[derive(Clone, Debug)]
pub struct Piece {
    pub colour: Kind,
    pub depth: usize,
    pub pts: Vec<Point>,
    pub cuts: Vec<Vec<Point>>,
}

/// The painted pieces of a picture.
pub fn pieces_of(w: usize, h: usize, rgba: &[u8]) -> Result<Vec<Piece>> {
    let (cover, white, grey, kind) = coverage(w, h, rgba)?;
    struct Outer {
        colour: Kind,
        pts: Vec<Point>,
        area: f64,
        cuts: Vec<Vec<Point>>,
    }
    let mut outer: Vec<Outer> = Vec::new();
    let mut holes: Vec<Vec<Point>> = Vec::new();
    for (field, colour) in [(&cover, Kind::K), (&white, Kind::W), (&grey, Kind::G)] {
        for pts in iso_lines(field, w, h)? {
            let a = swf::area(&pts);
            if a.abs() < 2.0 {
                continue;
            }
            if a > 0.0 {
                outer.push(Outer { colour, pts, area: a, cuts: Vec::new() });
                continue;
            }
            if colour == Kind::K {
                // A hole through everything.
                holes.push(pts);
                continue;
            }
            // What is in the hole, read 1.5 pixels inside it (on the left of the direction of travel).
            let n = pts.len();
            let mut seen: Vec<(Kind, usize)> = Vec::new();
            for k in (0..n).step_by(3) {
                let (ax, ay) = pts[(k + n - 1) % n];
                let (bx, by) = pts[(k + 1) % n];
                let d = py::hypot(bx - ax, by - ay);
                if d < 1e-9 {
                    continue;
                }
                let x = (pts[k].0 + (by - ay) / d * 1.5) as i64;
                let y = (pts[k].1 - (bx - ax) / d * 1.5) as i64;
                if 0 <= x && (x as usize) < w && 0 <= y && (y as usize) < h {
                    let kd = kind[y as usize][x as usize];
                    if kd != Kind::Edge {
                        match seen.iter_mut().find(|e| e.0 == kd) {
                            Some(e) => e.1 += 1,
                            None => seen.push((kd, 1)),
                        }
                    }
                }
            }
            let most = seen.iter().max_by_key(|e| (e.1, e.0.letter())).map(|e| e.0);
            if seen.is_empty() || most == Some(Kind::K) {
                let reversed: Vec<Point> = pts.iter().rev().copied().collect();
                outer.push(Outer { colour: Kind::K, pts: reversed, area: -a, cuts: Vec::new() });
            }
            // Otherwise the other light colour fills it (its own piece paints that), or it is a hole through
            // everything, which the opaque area's own line has too.
        }
    }
    let boxes: Vec<(f64, f64, f64, f64)> = outer.iter().map(|p| bounds(&p.pts)).collect();
    let holds = |outer: &[Outer], i: usize, point: Point| {
        let (x0, y0, x1, y1) = boxes[i];
        x0 <= point.0 && point.0 <= x1 && y0 <= point.1 && point.1 <= y1 && inside(point, &outer[i].pts)
    };
    for pts in holes {
        // Cut out of every piece painted over it.
        for i in 0..outer.len() {
            if holds(&outer, i, pts[0]) {
                outer[i].cuts.push(pts.clone());
            }
        }
    }
    let mut depths = Vec::with_capacity(outer.len());
    for i in 0..outer.len() {
        let pts = &outer[i].pts;
        let n = pts.len();
        let mut probe = None;
        for k in (0..n).step_by((n / 16).max(1)) {
            let ((ax, ay), (bx, by)) = (pts[k], pts[(k + 1) % n]);
            let d = py::hypot(bx - ax, by - ay);
            if d < 1e-9 {
                continue;
            }
            let p = ((ax + bx) / 2.0 - (by - ay) / d * 0.6, (ay + by) / 2.0 + (bx - ax) / d * 0.6);
            probe = Some(p);
            if inside(p, pts) {
                break;
            }
        }
        let mut depth = 0;
        for j in 0..outer.len() {
            if j != i && outer[j].area > outer[i].area {
                let Some(probe) = probe else {
                    return Err(Error::Type("'NoneType' object is not subscriptable".into()));
                };
                if holds(&outer, j, probe) {
                    depth += 1;
                }
            }
        }
        depths.push(depth);
    }
    Ok(outer
        .into_iter()
        .zip(depths)
        .map(|(p, depth)| Piece { colour: p.colour, depth, pts: p.pts, cuts: p.cuts })
        .collect())
}
