//! The built-in keyboard-and-mouse pictures of tools/pc_prompt_glyphs.py: key caps, arrow keys and a mouse drawn
//! here in code (no picture, font or Pillow), each inside the outline of the Xbox glyph it stands in for, with the
//! keys of the runtime's on-foot keyboard table.

use std::collections::BTreeMap;

use crate::py;
use crate::swf::{self, Contour, Point, Seg};

use super::canvas::Canvas;
use super::png::Picture;
use super::{CANVAS, MARGIN, rgba_of};
use super::trace::Kind;

/// What a slot shows: the keys of the on-foot table of the runtime's keyboard
/// (d3d12/crates/leonida-hle/src/modules/gameinput/kbm.rs, SHARED and FOOT_ONLY) for the pad input the Xbox glyph
/// stands for (docs/prompt_glyphs.md, "N to button"); the mouse is the right stick (`MouseLook`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// One key cap.
    Key(&'static str),
    /// A wider cap, for a long name.
    Wide(&'static str),
    /// Two caps, one above the other (`v`) or side by side.
    Pair(&'static str, &'static str, bool),
    /// Four caps, an inverted T.
    Cluster(&'static str, [&'static str; 3]),
    /// "move", "updown", "leftright", or "left"/"right": that button lit.
    Mouse(&'static str),
}

const UP: &str = "^";
const DOWN: &str = "v";
const LEFT: &str = "<";
const RIGHT: &str = ">";

pub fn builtin_show(n: u32) -> Option<Show> {
    use Show::*;
    let wasd = Cluster("W", ["A", "S", "D"]);
    Some(match n {
        4 => Key(UP),
        5 => Key(DOWN),
        6 => Key(LEFT),
        7 => Key(RIGHT),
        8 | 9 => Cluster(UP, [LEFT, DOWN, RIGHT]),
        10 => Pair(UP, DOWN, true),
        11 => Pair(LEFT, RIGHT, false),
        12 => Key("W"),
        13 => Key("S"),
        14 => Key("A"),
        15 => Key("D"),
        16 => Wide("SHIFT"),
        17 | 20 | 58 => wasd,
        18 => Pair("W", "S", true),
        19 => Pair("A", "D", false),
        21..=24 | 26 | 29 | 59 => Mouse("move"),
        25 => Key("C"),
        27 => Mouse("updown"),
        28 => Mouse("leftright"),
        30 => Wide("SPACE"),
        31 => Wide("CTRL"),
        32 => Key("R"),
        33 => Key("F"),
        34 => Wide("TAB"),
        35 => Mouse("right"),
        36 => Key("Q"),
        37 => Mouse("left"),
        38 => Key("ESC"),
        39 => Key("M"),
        _ => return None,
    })
}

/// Degrees clockwise from up of an arrow on a cap.
fn arrow_angle(text: &str) -> Option<f64> {
    match text {
        UP => Some(0.0),
        RIGHT => Some(90.0),
        DOWN => Some(180.0),
        LEFT => Some(270.0),
        _ => None,
    }
}

fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64, a0: i32, a1: i32, steps: i32) -> Vec<Point> {
    (0..=steps)
        .map(|i| {
            let a = py::radians(f64::from(a0) + f64::from((a1 - a0) * i) / f64::from(steps));
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

fn join(parts: &[&[Point]]) -> Vec<Point> {
    parts.concat()
}

/// A letter of the stroke font: its width (the height is 1) and its strokes, polylines through the middle of the
/// line, y downwards. A stroke that turns a corner is one polyline (a mitred join); separate strokes meet end to
/// middle, never end to end.
fn letter(ch: char) -> Option<(f64, Vec<Vec<Point>>)> {
    Some(match ch {
        'A' => (0.62, vec![vec![(0.0, 1.0), (0.31, 0.0), (0.62, 1.0)], vec![(0.1, 0.67), (0.52, 0.67)]]),
        'B' => (0.58, vec![
            join(&[
                &ellipse(0.33, 0.75, 0.25, 0.25, -90, 90, 16),
                &[(0.0, 1.0), (0.0, 0.0)],
                &ellipse(0.31, 0.25, 0.23, 0.25, -90, 90, 16),
            ]),
            vec![(0.0, 0.5), (0.33, 0.5)],
        ]),
        'C' => (0.58, vec![ellipse(0.31, 0.5, 0.31, 0.5, -42, -318, 24)]),
        'D' => (0.6, vec![join(&[
            &[(0.0, 0.0), (0.22, 0.0)],
            &ellipse(0.22, 0.5, 0.38, 0.5, -90, 90, 16),
            &[(0.0, 1.0), (0.0, -0.08)],
        ])]),
        'E' => (0.54, vec![vec![(0.54, 0.0), (0.0, 0.0), (0.0, 1.0), (0.54, 1.0)], vec![(0.0, 0.5), (0.46, 0.5)]]),
        'F' => (0.52, vec![vec![(0.52, 0.0), (0.0, 0.0), (0.0, 1.0)], vec![(0.0, 0.48), (0.44, 0.48)]]),
        'H' => (0.6, vec![
            vec![(0.0, 0.0), (0.0, 1.0)],
            vec![(0.6, 0.0), (0.6, 1.0)],
            vec![(0.0, 0.5), (0.6, 0.5)],
        ]),
        'I' => (0.34, vec![
            vec![(0.17, 0.0), (0.17, 1.0)],
            vec![(0.0, 0.0), (0.34, 0.0)],
            vec![(0.0, 1.0), (0.34, 1.0)],
        ]),
        'L' => (0.52, vec![vec![(0.0, 0.0), (0.0, 1.0), (0.52, 1.0)]]),
        'M' => (0.74, vec![vec![(0.0, 1.0), (0.0, 0.0), (0.37, 0.66), (0.74, 0.0), (0.74, 1.0)]]),
        'P' => (0.56, vec![join(&[
            &[(0.0, 1.0), (0.0, 0.0), (0.3, 0.0)],
            &ellipse(0.3, 0.27, 0.26, 0.27, -90, 90, 16),
            &[(0.0, 0.54)],
        ])]),
        'Q' => (0.66, vec![ellipse(0.33, 0.5, 0.33, 0.5, 0, 360, 32), vec![(0.4, 0.66), (0.68, 1.02)]]),
        'R' => (0.58, vec![
            join(&[
                &[(0.0, 1.0), (0.0, 0.0), (0.3, 0.0)],
                &ellipse(0.3, 0.26, 0.26, 0.26, -90, 90, 16),
                &[(0.0, 0.52)],
            ]),
            vec![(0.26, 0.52), (0.58, 1.0)],
        ]),
        'S' => {
            let top = ellipse(0.28, 0.255, 0.27, 0.245, -25, -270, 16);
            (0.56, vec![join(&[&top[..top.len() - 1], &ellipse(0.28, 0.745, 0.28, 0.255, -90, 155, 16)])])
        }
        'T' => (0.6, vec![vec![(0.0, 0.0), (0.6, 0.0)], vec![(0.3, 0.0), (0.3, 1.0)]]),
        'W' => (0.84, vec![vec![(0.0, 0.0), (0.2, 1.0), (0.42, 0.3), (0.64, 1.0), (0.84, 0.0)]]),
        _ => return None,
    })
}

/// A picture of the built-in set: drawn in canvas pixels (the 64 x 64 box), painted at `scale` with the `MARGIN`
/// around it by the exact-area `Canvas`, in the three colours the tracer reads.
pub struct Drawing {
    scale: usize,
    pub canvas: Canvas,
}

impl Drawing {
    pub fn new(scale: usize) -> Self {
        let size = (CANVAS + 2 * MARGIN) * scale;
        Drawing { scale, canvas: Canvas::new(size, size) }
    }

    fn px(&self, p: Point) -> Point {
        let (m, s) = (MARGIN as f64, self.scale as f64);
        ((p.0 + m) * s, (p.1 + m) * s)
    }

    pub fn contour(&mut self, start: Point, segs: &[Seg], colour: Kind) {
        let contour = (self.px(start), segs.iter().map(|s| s.map(|p| self.px(p))).collect());
        self.canvas.fill(&[contour], rgba_of(colour));
    }

    pub fn poly(&mut self, points: &[Point], colour: Kind) {
        let (start, segs) = swf::poly_contour(points);
        self.contour(start, &segs, colour);
    }

    pub fn stroke(&mut self, points: &[Point], width: f64, colour: Kind) {
        let mut kept = vec![points[0]];
        for &p in &points[1..] {
            let last = kept[kept.len() - 1];
            if py::hypot(p.0 - last.0, p.1 - last.1) > 1e-6 {
                kept.push(p);
            }
        }
        self.poly(&swf::stroke(&kept, width, false), colour);
    }

    pub fn rrect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, radii: [f64; 4], colour: Kind) {
        let (start, segs) = rounded(x0, y0, x1, y1, radii);
        self.contour(start, &segs, colour);
    }
}

/// A rounded rectangle as a contour, each quarter round two quadratic curves; radii (top left, top right, bottom
/// right, bottom left).
pub fn rounded(x0: f64, y0: f64, x1: f64, y1: f64, radii: [f64; 4]) -> Contour {
    let [tl, tr, br, bl] = radii;
    let mut segs = Vec::new();
    let far = 1.0 / (std::f64::consts::PI / 8.0).cos(); // a control point of an eighth of a circle is this far out
    let corner = |segs: &mut Vec<Seg>, cx: f64, cy: f64, r: f64, a0: i32| {
        if r <= 0.0 {
            segs.push(Seg::L((cx, cy)));
            return;
        }
        for half in 0..2 {
            let m = py::radians(f64::from(a0 + 45 * half) + 22.5);
            let b = py::radians(f64::from(a0 + 45 * (half + 1)));
            segs.push(Seg::Q((cx + r * far * m.cos(), cy + r * far * m.sin()), (cx + r * b.cos(), cy + r * b.sin())));
        }
    };
    let start = (x0 + tl, y0);
    segs.push(Seg::L((x1 - tr, y0)));
    corner(&mut segs, x1 - tr, y0 + tr, tr, -90);
    segs.push(Seg::L((x1, y1 - br)));
    corner(&mut segs, x1 - br, y1 - br, br, 0);
    segs.push(Seg::L((x0 + bl, y1)));
    corner(&mut segs, x0 + bl, y1 - bl, bl, 90);
    segs.push(Seg::L((x0, y0 + tl)));
    corner(&mut segs, x0 + tl, y0 + tl, tl, 180);
    if segs[segs.len() - 1].end() != start {
        segs.push(Seg::L(start));
    }
    (start, segs)
}

/// The points of a contour, its curves cut into `steps` straight pieces.
pub fn flatten_contour(start: Point, segs: &[Seg], steps: i32) -> Vec<Point> {
    let (mut pts, mut here) = (vec![start], start);
    for s in segs {
        match *s {
            Seg::L(p) => pts.push(p),
            Seg::Q((cx, cy), (ex, ey)) => {
                for k in 1..=steps {
                    let u = f64::from(k) / f64::from(steps);
                    pts.push((
                        py::square(1.0 - u) * here.0 + 2.0 * u * (1.0 - u) * cx + u * u * ex,
                        py::square(1.0 - u) * here.1 + 2.0 * u * (1.0 - u) * cy + u * u * ey,
                    ));
                }
            }
        }
        here = s.end();
    }
    if pts[pts.len() - 1] == pts[0] {
        pts.pop();
    }
    pts
}

/// The part of a polygon on the side of a line that `keep` = (a, b, c) accepts: a x + b y <= c.
pub fn clip(points: &[Point], keep: (f64, f64, f64)) -> Vec<Point> {
    let (a, b, c) = keep;
    let mut out = Vec::new();
    for (i, &p) in points.iter().enumerate() {
        let q = points[(i + 1) % points.len()];
        let (dp, dq) = (a * p.0 + b * p.1 - c, a * q.0 + b * q.1 - c);
        if dp <= 0.0 {
            out.push(p);
        }
        if (dp < 0.0) != (dq < 0.0) && dp != dq {
            let t = dp / (dp - dq);
            out.push((p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t));
        }
    }
    out
}

/// How wide `text` is at height `h` in the built-in font (letters, or one arrow).
pub fn label_width(text: &str, h: f64) -> f64 {
    if arrow_angle(text).is_some() {
        return 0.8 * h;
    }
    let count = text.chars().count() as f64;
    py::sum(text.chars().map(|ch| letter(ch).map_or(0.0, |l| l.0))) * h + 0.16 * h * (count - 1.0)
}

/// An arrow `h` long pointing `way`, centred on (cx, cy), as a polygon (clockwise on screen).
fn arrow_points(way: &str, cx: f64, cy: f64, h: f64, shaft: f64) -> Vec<Point> {
    let a = py::radians(arrow_angle(way).unwrap_or(0.0));
    let (s, head, neck) = (shaft * h, 0.8 * h, -h / 2.0 + 0.48 * h);
    let pts = [
        (0.0, -h / 2.0),
        (head / 2.0, neck),
        (s / 2.0, neck),
        (s / 2.0, h / 2.0),
        (-s / 2.0, h / 2.0),
        (-s / 2.0, neck),
        (-head / 2.0, neck),
    ];
    pts.iter().map(|&(x, y)| (cx + x * a.cos() - y * a.sin(), cy + x * a.sin() + y * a.cos())).collect()
}

/// `text` centred on (cx, cy), `h` canvas pixels tall: letters of the stroke font, or one arrow.
fn draw_label(d: &mut Drawing, text: &str, cx: f64, cy: f64, h: f64, colour: Kind) {
    if arrow_angle(text).is_some() {
        d.poly(&arrow_points(text, cx, cy, h, 0.2), colour);
        return;
    }
    let thick = py::max(0.15 * h, 1.4);
    let mut x = cx - label_width(text, h) / 2.0;
    let top = cy - h / 2.0;
    for ch in text.chars() {
        let Some((width, strokes)) = letter(ch) else { continue };
        // The line's outer edges, not its middle, reach the letter's box.
        let (sx, sy) = (if width != 0.0 { (width * h - thick) / width } else { 0.0 }, h - thick);
        for line in strokes {
            let pts: Vec<Point> =
                line.iter().map(|&(px, py_)| (x + thick / 2.0 + px * sx, top + thick / 2.0 + py_ * sy)).collect();
            d.stroke(&pts, thick, colour);
        }
        x += width * h + 0.16 * h;
    }
}

/// A key cap: a black rim (heavier at the bottom, its edge), a white face, the label on it in black.
fn draw_cap(d: &mut Drawing, x0: f64, y0: f64, x1: f64, y1: f64, text: &str, h: Option<f64>) {
    let small = py::min(x1 - x0, y1 - y0);
    let radius = py::min(py::max(0.19 * small, 3.0), 9.0);
    let rim = py::min(py::max(0.06 * small, 1.6), 2.8);
    let lip = 1.6 * rim;
    d.rrect(x0, y0, x1, y1, [radius; 4], Kind::K);
    d.rrect(x0 + rim, y0 + rim, x1 - rim, y1 - lip, [py::max(radius - rim, 1.0); 4], Kind::W);
    let (fx0, fy0, fx1, fy1) = (x0 + rim, y0 + rim, x1 - rim, y1 - lip);
    let h = match h {
        Some(h) => h,
        None => {
            let h = if arrow_angle(text).is_some() { 0.5 * (fy1 - fy0) } else { 0.52 * (fy1 - fy0) };
            py::min(h, 0.78 * (fx1 - fx0 - 2.0 * rim) / py::max(label_width(text, 1.0), 1e-6))
        }
    };
    draw_label(d, text, (fx0 + fx1) / 2.0, (fy0 + fy1) / 2.0, h, Kind::K);
}

/// A mouse seen from above: a black outline, a white body, the two buttons split off at the top; `what` names the
/// button that is lit (grey), if any.
fn draw_mouse(d: &mut Drawing, what: Option<&str>, x0: f64, y0: f64, x1: f64, y1: f64) {
    let w = x1 - x0;
    let rim = py::max(0.085 * w, 1.8);
    let outer = [w / 2.0, w / 2.0, 0.42 * w, 0.42 * w];
    d.rrect(x0, y0, x1, y1, outer, Kind::K);
    let body = rounded(x0 + rim, y0 + rim, x1 - rim, y1 - rim, outer.map(|r| r - rim));
    d.contour(body.0, &body.1, Kind::W);
    let (split, mid, line) = (y0 + 0.44 * (y1 - y0), (x0 + x1) / 2.0, py::max(0.6 * rim, 1.4));
    if let Some(side) = what.filter(|w| *w == "left" || *w == "right") {
        let shape = flatten_contour(body.0, &body.1, 12);
        let shape = clip(&shape, (0.0, 1.0, split));
        let shape = clip(&shape, if side == "left" { (1.0, 0.0, mid) } else { (-1.0, 0.0, -mid) });
        d.poly(&shape, Kind::G);
    }
    d.stroke(&[(x0 + rim / 2.0, split), (x1 - rim / 2.0, split)], line, Kind::K);
    d.stroke(&[(mid, y0 + rim / 2.0), (mid, split)], line, Kind::K);
}

/// Arrows pointing out from (cx, cy), their tips `reach` from it: up and down, left and right, or all four. White
/// with a black edge, like the caps, so they show on a dark scene and a light one.
fn draw_moves(d: &mut Drawing, what: &str, cx: f64, cy: f64, reach: f64, size: f64) {
    let edge = 1.3;
    let ways: &[&str] = match what {
        "updown" => &[UP, DOWN],
        "leftright" => &[LEFT, RIGHT],
        _ => &[UP, DOWN, LEFT, RIGHT],
    };
    for &way in ways {
        let a = py::radians(arrow_angle(way).unwrap_or(0.0));
        let along = reach - size / 2.0;
        let pts = arrow_points(way, cx + along * a.sin(), cy - along * a.cos(), size, 0.32);
        d.poly(&swf::stroke(&pts, 2.0 * edge, true), Kind::K);
        d.poly(&pts, Kind::K);
        d.poly(&pts, Kind::W);
    }
}

/// The built-in picture of slot `n`, as a picture of the player's is read.
pub fn builtin_picture(n: u32, scale: usize) -> Option<Picture> {
    let mut d = Drawing::new(scale);
    match builtin_show(n)? {
        Show::Key(text) => {
            if n == 36 {
                // The bumper's place: a band 39 pixels tall.
                draw_cap(&mut d, 13.0, 14.0, 51.0, 50.0, text, None);
            } else {
                let h = if text.chars().count() > 1 { Some(16.0) } else { None };
                draw_cap(&mut d, 8.0, 8.0, 56.0, 56.0, text, h);
            }
        }
        Show::Wide(text) => {
            let (x0, y0, x1, y1) = match n {
                34 => (5.0, 15.0, 59.0, 49.0),
                16 => (2.0, 16.0, 62.0, 48.0),
                _ => (3.0, 17.0, 61.0, 47.0),
            };
            let h = py::min(0.5 * (y1 - y0), 0.8 * (x1 - x0 - 8.0) / label_width(text, 1.0));
            draw_cap(&mut d, x0, y0, x1, y1, text, Some(h));
        }
        Show::Pair(a, b, upright) => {
            let (k, gap) = (25.0, 2.0);
            if upright {
                draw_cap(&mut d, 32.0 - k / 2.0, 32.0 - k - gap / 2.0, 32.0 + k / 2.0, 32.0 - gap / 2.0, a, None);
                draw_cap(&mut d, 32.0 - k / 2.0, 32.0 + gap / 2.0, 32.0 + k / 2.0, 32.0 + k + gap / 2.0, b, None);
            } else {
                draw_cap(&mut d, 32.0 - k - gap / 2.0, 32.0 - k / 2.0, 32.0 - gap / 2.0, 32.0 + k / 2.0, a, None);
                draw_cap(&mut d, 32.0 + gap / 2.0, 32.0 - k / 2.0, 32.0 + k + gap / 2.0, 32.0 + k / 2.0, b, None);
            }
        }
        Show::Cluster(top, row) => {
            let (k, gap) = (17.0, 1.5);
            let y_top = 32.0 - (2.0 * k + gap) / 2.0;
            draw_cap(&mut d, 32.0 - k / 2.0, y_top, 32.0 + k / 2.0, y_top + k, top, None);
            for (i, text) in row.iter().enumerate() {
                let x = 32.0 - k / 2.0 + (i as f64 - 1.0) * (k + gap);
                draw_cap(&mut d, x, y_top + k + gap, x + k, y_top + 2.0 * k + gap, text, None);
            }
        }
        Show::Mouse(which) => {
            if which == "left" || which == "right" {
                draw_mouse(&mut d, Some(which), 16.0, 5.0, 48.0, 59.0);
            } else {
                draw_mouse(&mut d, None, 21.5, 16.5, 42.5, 47.5);
                draw_moves(&mut d, which, 32.0, 32.0, 29.2, 11.5);
            }
        }
    }
    let c = d.canvas;
    Some((c.w, c.h, c.rgba()))
}

/// The built-in set, {n: picture}: original key caps and a mouse drawn here, one picture per slot. Slots that show
/// the same thing share the same picture.
pub fn builtin(scale: usize) -> BTreeMap<u32, Picture> {
    let mut made: Vec<((Show, Option<u32>), Picture)> = Vec::new();
    let mut out = BTreeMap::new();
    for n in swf::glyph_numbers() {
        let Some(show) = builtin_show(n) else { continue };
        let key = (show, [16, 34, 36].contains(&n).then_some(n));
        let picture = match made.iter().find(|m| m.0 == key) {
            Some(m) => m.1.clone(),
            None => {
                let Some(picture) = builtin_picture(n, scale) else { continue };
                made.push((key, picture.clone()));
                picture
            }
        };
        out.insert(n, picture);
    }
    out
}

/// The canvas pixels the Xbox glyph of each slot covers, measured on the user's own movie (2026-11-29, drawn at 4x,
/// only these numbers kept); the disc is pi * 32 * 32.
pub fn xbox_area(n: u32) -> i64 {
    match n {
        4 | 8 => 2341,
        5 => 2339,
        6 | 7 | 11 => 2343,
        9 => 2342,
        10 => 2345,
        16 | 25 => 2534,
        34 | 36 => 2161,
        35 => 3534,
        37 => 3496,
        _ => 3216,
    }
}

/// How a picture of slot `n` sits against the Xbox glyph there: (whether every pixel drawn is inside its outline,
/// the canvas pixels it covers, the Xbox glyph's). The outline is a disc of diameter 64 centred on the canvas, or
/// the slot's own bounds where it has them.
pub fn footprint(n: u32, w: usize, h: usize, rgba: &[u8]) -> (bool, f64, i64) {
    let scale = (w / (CANVAS + 2 * MARGIN)) as f64;
    let b = swf::bounds(n);
    let tw = swf::TWIP as f64;
    let (x0, y0, x1, y1) = (b.0 as f64 / tw, b.1 as f64 / tw, b.2 as f64 / tw, b.3 as f64 / tw);
    let (mut inside_all, mut covered) = (true, 0i64);
    let m = MARGIN as f64;
    for y in 0..h {
        let cy = (y as f64 + 0.5) / scale - m;
        for x in 0..w {
            let a = rgba[(y * w + x) * 4 + 3];
            if a == 0 {
                continue;
            }
            covered += i64::from(a);
            let cx = (x as f64 + 0.5) / scale - m;
            let ok = if swf::has_bounds(n) {
                x0 - 0.5 / scale <= cx && cx <= x1 + 0.5 / scale && y0 - 0.5 / scale <= cy && cy <= y1 + 0.5 / scale
            } else {
                py::hypot(cx - 32.0, cy - 32.0) <= 32.0 + 0.5 / scale
            };
            inside_all = inside_all && ok;
        }
    }
    (inside_all, covered as f64 / 255.0 / scale / scale, xbox_area(n))
}
