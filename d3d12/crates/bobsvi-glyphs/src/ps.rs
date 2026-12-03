//! tools/ps_prompt_glyphs.py: an original movie of PlayStation-style button prompt glyphs, drawn here (discs,
//! polygons, thick polylines, a tiny stroke font), and the build over the title's own movie that the keyboard and
//! live movies use too.
//!
//! The title's input-icon movie exports one-frame sprites `platform_xbsx.input_icons.Main_Button_<N>` (N = 4..39,
//! 58, 59: docs/prompt_glyphs.md). Each glyph sits in the 64 x 64 pixel box (1280 twips) the Xbox glyphs use,
//! registration at its top left; an invisible rectangle of the Xbox glyph's own bounds keeps the sprite's bounds.

use std::path::Path;

use crate::args::{Opt, Parser};
use crate::error::{self, Error, Result, value};
use crate::py;
use crate::swf::{self, Bits, Glyph, Item, Movie, Point, Rgba, CLEAR, EXPORT_PREFIX, PACKAGE, TWIP, tag};
use crate::{out, zlib};

/// The colours of the set; `MONO` is the Xbox glyphs' look.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub panel: Rgba,
    pub rim: Rgba,
    pub ink: Rgba,
    pub grey: Rgba,
    pub lit: Rgba,
    pub blue: Rgba,
    pub red: Rgba,
    pub pink: Rgba,
    pub green: Rgba,
    pub mono: bool,
}

pub const COLOUR: Palette = Palette {
    panel: [28, 30, 42, 255],
    rim: [226, 229, 238, 255],
    ink: [244, 245, 250, 255],
    grey: [92, 96, 112, 255],
    lit: [255, 255, 255, 255],
    blue: [104, 160, 255, 255],
    red: [255, 92, 104, 255],
    pink: [255, 144, 212, 255],
    green: [72, 214, 164, 255],
    mono: false,
};

/// White fill, black ink: every symbol in one black on a plain white disc or key, as the title's Xbox glyphs.
pub const MONO: Palette = Palette {
    panel: [255, 255, 255, 255],
    rim: [255, 255, 255, 255],
    ink: [0, 0, 0, 255],
    grey: [255, 255, 255, 255],
    lit: [0, 0, 0, 255],
    blue: [0, 0, 0, 255],
    red: [0, 0, 0, 255],
    pink: [0, 0, 0, 255],
    green: [0, 0, 0, 255],
    mono: true,
};

const DIM: Rgba = [103, 103, 103, 255]; // the Xbox d-pad's unpressed grey
const WHITE: Rgba = [255, 255, 255, 255];

// ---------------------------------------------------------------- the stroke font (a letter is 0.6 x 1)

fn arc(cx: f64, cy: f64, r: f64, a0: i32, a1: i32, steps: i32) -> Vec<Point> {
    (0..=steps)
        .map(|i| {
            let a = py::radians(f64::from(a0) + f64::from((a1 - a0) * i) / f64::from(steps));
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

fn font(ch: char) -> Vec<Vec<Point>> {
    match ch {
        'L' => vec![vec![(0.0, 0.0), (0.0, 1.0), (0.58, 1.0)]],
        'R' => {
            let mut bowl = vec![(-0.02, 0.04)];
            bowl.extend(arc(0.3, 0.27, 0.23, 270, 450, 10));
            bowl.push((-0.02, 0.5));
            vec![vec![(0.0, 0.0), (0.0, 1.0)], bowl, vec![(0.3, 0.5), (0.6, 1.0)]]
        }
        '1' => vec![vec![(0.02, 0.2), (0.3, 0.0), (0.3, 1.0)]],
        '2' => {
            let mut line = arc(0.3, 0.28, 0.26, 195, 395, 10);
            line.extend([(0.0, 1.0), (0.6, 1.0)]);
            vec![line]
        }
        '3' => vec![arc(0.27, 0.26, 0.24, 205, 450, 10), arc(0.27, 0.74, 0.26, 270, 525, 10)],
        'T' => vec![vec![(0.0, 0.0), (0.6, 0.0)], vec![(0.3, 0.0), (0.3, 1.0)]],
        'B' => vec![vec![(0.0, 0.0), (0.0, 1.0)]],
        _ => Vec::new(),
    }
}

/// Centred text of height `h` pixels.
fn text(g: &mut Glyph, s: &str, cx: f64, cy: f64, h: f64, color: Rgba) {
    let w = 0.6 * h;
    let gap = 0.16 * h;
    let count = s.chars().count() as f64;
    let total = count * w + (count - 1.0) * gap;
    let mut x = cx - total / 2.0;
    let y = cy - h / 2.0;
    let thick = 0.17 * h;
    for ch in s.chars() {
        for line in font(ch) {
            let pts: Vec<Point> = line.iter().map(|&(px, py_)| (x + px * w / 0.6, y + py_ * h)).collect();
            g.stroke(&pts, thick, color);
        }
        x += w + gap;
    }
}

// ---------------------------------------------------------------- glyph drawings

fn disc_base(g: &mut Glyph, p: &Palette) {
    g.disc(32.0, 32.0, 32.0, p.rim);
    g.disc(32.0, 32.0, 29.5, p.panel);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Up,
    Down,
    Left,
    Right,
}

fn tri(g: &mut Glyph, cx: f64, cy: f64, w: f64, h: f64, direction: Way, color: Rgba) {
    let (hw, hh) = (w / 2.0, h / 2.0);
    let pts = match direction {
        Way::Up => [(cx, cy - hh), (cx + hw, cy + hh), (cx - hw, cy + hh)],
        Way::Down => [(cx, cy + hh), (cx - hw, cy - hh), (cx + hw, cy - hh)],
        Way::Left => [(cx - hh, cy), (cx + hh, cy - hw), (cx + hh, cy + hw)],
        Way::Right => [(cx + hh, cy), (cx - hh, cy + hw), (cx - hh, cy - hw)],
    };
    g.poly(&pts, color);
}

/// Which arms of the d-pad a slot lights.
fn dpad_arms(lit: &str) -> &'static [Way] {
    match lit {
        "up" => &[Way::Up],
        "down" => &[Way::Down],
        "left" => &[Way::Left],
        "right" => &[Way::Right],
        "all" => &[Way::Up, Way::Down, Way::Left, Way::Right],
        "updown" => &[Way::Up, Way::Down],
        "leftright" => &[Way::Left, Way::Right],
        _ => &[],
    }
}

/// The DualSense d-pad: four separate arrow keys pointing at the middle, the pressed ones white, the rest grey (all
/// white when none or all are meant).
fn draw_dpad_ps(g: &mut Glyph, lit: &str) {
    let arms = dpad_arms(lit);
    let up: [Point; 5] = [(22.5, 1.5), (41.5, 1.5), (41.5, 18.0), (32.0, 26.5), (22.5, 18.0)];
    for d in [Way::Up, Way::Down, Way::Left, Way::Right] {
        let color = if arms.is_empty() || arms.contains(&d) { WHITE } else { DIM };
        let pts: Vec<Point> = up
            .iter()
            .map(|&(x, y)| match d {
                Way::Up => (x, y),
                Way::Down => (64.0 - x, 64.0 - y),
                Way::Left => (y, 64.0 - x),
                Way::Right => (64.0 - y, x),
            })
            .collect();
        g.poly(&pts, color);
    }
}

fn draw_dpad(g: &mut Glyph, lit: &str, p: &Palette) {
    if p.mono {
        return draw_dpad_ps(g, lit);
    }
    let arm = 24.0;
    let (lo, hi) = (32.0 - arm / 2.0, 32.0 + arm / 2.0);
    let cross = |inset: f64| {
        [
            (lo + inset, inset),
            (hi - inset, inset),
            (hi - inset, lo + inset),
            (64.0 - inset, lo + inset),
            (64.0 - inset, hi - inset),
            (hi - inset, hi - inset),
            (hi - inset, 64.0 - inset),
            (lo + inset, 64.0 - inset),
            (lo + inset, hi - inset),
            (inset, hi - inset),
            (inset, lo + inset),
            (lo + inset, lo + inset),
        ]
    };
    g.poly(&cross(0.0), p.rim);
    g.poly(&cross(3.0), if lit == "all" { p.lit } else { p.grey });
    let (a, b) = (lo + 3.0, hi - 3.0);
    if lit == "up" || lit == "updown" {
        g.rect(a, 3.0, b, a + 0.01 + 3.0 + 17.0, p.lit);
    }
    if lit == "down" || lit == "updown" {
        g.rect(a, b - 17.0, b, 61.0, p.lit);
    }
    if lit == "left" || lit == "leftright" {
        g.rect(3.0, a, a + 20.0, b, p.lit);
    }
    if lit == "right" || lit == "leftright" {
        g.rect(b - 20.0, a, 61.0, b, p.lit);
    }
}

fn draw_stick(g: &mut Glyph, side: &str, mode: &str, p: &Palette) {
    disc_base(g, p);
    let mut h = 26.0;
    let mut cy = 32.0;
    if mode == "up" || mode == "updown" {
        cy += if mode == "up" { 3.5 } else { 0.0 };
        h = if mode == "updown" { 22.0 } else { 24.0 };
    }
    if mode == "down" {
        cy -= 3.5;
        h = 24.0;
    }
    if mode == "left" || mode == "right" || mode == "leftright" {
        h = 26.0;
    }
    let cx = 32.0
        + match mode {
            "left" => 4.5,
            "right" => -4.5,
            _ => 0.0,
        };
    text(g, side, cx, cy, h, p.ink);
    if mode == "up" || mode == "updown" {
        tri(g, 32.0, if mode == "up" { 11.0 } else { 10.0 }, 13.0, 8.0, Way::Up, p.ink);
    }
    if mode == "down" || mode == "updown" {
        tri(g, 32.0, if mode == "down" { 53.0 } else { 54.0 }, 13.0, 8.0, Way::Down, p.ink);
    }
    if mode == "left" || mode == "leftright" {
        tri(g, 11.0, 32.0, 13.0, 8.0, Way::Left, p.ink);
    }
    if mode == "right" || mode == "leftright" {
        tri(g, 53.0, 32.0, 13.0, 8.0, Way::Right, p.ink);
    }
}

fn draw_rotate(g: &mut Glyph, side: &str, flip: bool, p: &Palette) {
    disc_base(g, p);
    text(g, side, 32.0, 32.0, 24.0, p.ink);
    // An open ring with an arrowhead at its end.
    let sweep: Vec<Point> = (0..25)
        .map(|i| {
            let a = if flip { -90.0 - f64::from(235 * i) / 24.0 } else { -90.0 + f64::from(235 * i) / 24.0 };
            (32.0 + 24.5 * py::radians(a).cos(), 32.0 + 24.5 * py::radians(a).sin())
        })
        .collect();
    g.stroke(&sweep, 3.2, p.ink);
    let (ex, ey) = sweep[sweep.len() - 1];
    let (px, py_) = sweep[sweep.len() - 3];
    let d = py::hypot(ex - px, ey - py_);
    let (ux, uy) = ((ex - px) / d, (ey - py_) / d);
    let (nx, ny) = (-uy, ux);
    let tip = (ex + ux * 6.0, ey + uy * 6.0);
    g.poly(&[tip, (ex + nx * 5.5, ey + ny * 5.5), (ex - nx * 5.5, ey - ny * 5.5)], p.ink);
}

/// A stick cap with an arrow pressing down onto it and the L3/R3 label.
fn draw_press(g: &mut Glyph, side: &str, p: &Palette) {
    g.poly(&[(32.0, 14.0), (21.0, 2.0), (43.0, 2.0)], p.rim);
    g.poly(&[(32.0, 11.6), (24.5, 3.9), (39.5, 3.9)], p.panel);
    g.rrect(0.2, 17.0, 63.9, 29.0, [6.0; 4], p.rim);
    g.rrect(2.2, 19.0, 61.9, 27.0, [4.0; 4], p.panel);
    g.rrect(10.0, 29.0, 54.0, 63.0, [0.0, 0.0, 10.0, 10.0], p.rim);
    g.rrect(12.0, 29.0, 52.0, 61.0, [0.0, 0.0, 8.0, 8.0], p.panel);
    text(g, &format!("{side}3"), 32.0, 46.0, 16.0, p.ink);
}

fn draw_face(g: &mut Glyph, which: &str, p: &Palette) {
    disc_base(g, p);
    match which {
        "cross" => {
            g.stroke(&[(20.5, 20.5), (43.5, 43.5)], 5.2, p.blue);
            g.stroke(&[(43.5, 20.5), (20.5, 43.5)], 5.2, p.blue);
        }
        "circle" => {
            g.disc(32.0, 32.0, 14.5, p.red);
            g.disc(32.0, 32.0, 10.0, p.panel);
        }
        "square" => {
            g.rect(19.0, 19.0, 45.0, 45.0, p.pink);
            g.rect(23.4, 23.4, 40.6, 40.6, p.panel);
        }
        _ => {
            let pts = [(32.0, 14.5), (47.5, 41.5), (16.5, 41.5)];
            g.poly(&pts, p.green);
            let cx = py::sum(pts.iter().map(|q| q.0)) / 3.0;
            let cy = py::sum(pts.iter().map(|q| q.1)) / 3.0;
            let k = 0.55;
            let inner: Vec<Point> = pts.iter().map(|&(x, y)| (cx + (x - cx) * k, cy + (y - cy) * k)).collect();
            g.poly(&inner, p.panel);
        }
    }
}

fn draw_shoulder(g: &mut Glyph, label: &str, p: &Palette) {
    g.rrect(0.2, 12.6, 63.9, 51.4, [16.0, 20.0, 8.0, 8.0], p.rim);
    g.rrect(2.6, 15.0, 61.5, 49.0, [14.0, 18.0, 6.0, 6.0], p.panel);
    text(g, label, 32.0, 32.0, 19.0, p.ink);
}

fn draw_trigger(g: &mut Glyph, label: &str, left: bool, p: &Palette) {
    let radii = if left { [26.0, 8.0, 10.0, 10.0] } else { [8.0, 26.0, 10.0, 10.0] };
    let (x0, x1) = (1.6, 62.7);
    g.rrect(x0, 0.0, x1, 64.0, radii, p.rim);
    g.rrect(x0 + 2.4, 2.4, x1 - 2.4, 61.6, radii.map(|r| py::max(r - 2.4, 0.0)), p.panel);
    text(g, label, 32.0, 33.0, 21.0, p.ink);
}

fn draw_options(g: &mut Glyph, p: &Palette) {
    disc_base(g, p);
    for y in [22.5, 30.5, 38.5] {
        g.rrect(17.0, y - 1.7, 47.0, y + 1.7, [1.7; 4], p.ink);
    }
}

fn draw_touchpad(g: &mut Glyph, p: &Palette) {
    disc_base(g, p);
    g.rrect(14.0, 19.0, 50.0, 45.0, [6.0, 6.0, 9.0, 9.0], p.ink);
    g.rrect(16.6, 21.6, 47.4, 42.4, [4.0, 4.0, 7.0, 7.0], p.panel);
    g.rect(31.0, 22.0, 33.0, 42.0, p.ink);
}

/// The pieces of glyph `n`'s sprite, bottom to top, its shapes added to `movie`.
pub fn build_sprite(movie: &mut Movie, n: u32, p: &Palette) -> Result<Vec<Item>> {
    let mut g = Glyph::new(movie);
    let (x0, y0, x1, y1) = swf::bounds(n);
    if !p.mono {
        // Mono: no see-through box behind the glyph (a highlight's colour change showed it as a black halo).
        let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| (x as f64, y as f64));
        let item = g.m.shape(&[swf::poly_contour(&swf::clockwise(&corners))], CLEAR);
        g.items.push(item);
    }
    match n {
        4 => draw_dpad(&mut g, "up", p),
        5 => draw_dpad(&mut g, "down", p),
        6 => draw_dpad(&mut g, "left", p),
        7 => draw_dpad(&mut g, "right", p),
        8 => draw_dpad(&mut g, "idle", p),
        9 => draw_dpad(&mut g, "all", p),
        10 => draw_dpad(&mut g, "updown", p),
        11 => draw_dpad(&mut g, "leftright", p),
        12..=15 | 17..=19 => {
            let mode = ["up", "down", "left", "right", "", "plain", "updown", "leftright"][(n - 12) as usize];
            draw_stick(&mut g, "L", mode, p);
        }
        21..=24 | 26..=28 => {
            let mode = ["up", "down", "left", "right", "", "plain", "updown", "leftright"][(n - 21) as usize];
            draw_stick(&mut g, "R", mode, p);
        }
        20 | 58 => draw_rotate(&mut g, "L", n == 58, p),
        29 | 59 => draw_rotate(&mut g, "R", n == 59, p),
        16 | 25 => draw_press(&mut g, if n == 16 { "L" } else { "R" }, p),
        30 => draw_face(&mut g, "cross", p),
        31 => draw_face(&mut g, "circle", p),
        32 => draw_face(&mut g, "square", p),
        33 => draw_face(&mut g, "triangle", p),
        34 | 36 => draw_shoulder(&mut g, if n == 34 { "L1" } else { "R1" }, p),
        35 | 37 => draw_trigger(&mut g, if n == 35 { "L2" } else { "R2" }, n == 35, p),
        38 => draw_options(&mut g, p),
        39 => draw_touchpad(&mut g, p),
        _ => return Err(value(n.to_string())),
    }
    Ok(g.items)
}

// ---------------------------------------------------------------- ActionScript 3 block

/// A variable-length unsigned number, shortest form.
pub fn u30(mut v: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(5);
    loop {
        let byte = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            out.push(byte | 0x80);
        } else {
            out.push(byte);
            return out;
        }
    }
}

/// An ABC file declaring `Main` and one empty MovieClip subclass per name, all in `PACKAGE`.
pub fn build_abc(names: &[String]) -> Vec<u8> {
    let mut classes = vec!["Main".to_string()];
    classes.extend(names.iter().cloned());
    let mut strings = vec![PACKAGE.to_string(), "flash.display".into(), "MovieClip".into()];
    strings.extend(classes.iter().cloned());
    // The index of each string (`{s: i + 1}` keeps the last one; the strings are distinct).
    let sidx = |s: &str| strings.iter().rposition(|t| t == s).map_or(0, |i| i as u64 + 1);
    let mut out = Vec::new();
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(&46u16.to_le_bytes()); // minor, major version
    out.extend([u30(1), u30(1), u30(1)].concat()); // no ints, uints, doubles
    out.extend(u30(strings.len() as u64 + 1));
    for s in &strings {
        out.extend(u30(s.len() as u64));
        out.extend_from_slice(s.as_bytes());
    }
    out.extend(u30(3)); // namespaces: 1 = package PACKAGE, 2 = package flash.display
    out.push(0x16);
    out.extend(u30(sidx(PACKAGE)));
    out.push(0x16);
    out.extend(u30(sidx("flash.display")));
    out.extend(u30(1)); // no ns sets
    let mut mnames = vec!["MovieClip".to_string()];
    mnames.extend(classes.iter().cloned()); // multiname i + 1
    out.extend(u30(mnames.len() as u64 + 1));
    for (i, m) in mnames.iter().enumerate() {
        let ns = if i == 0 { 2 } else { 1 };
        out.push(0x07);
        out.extend(u30(ns));
        out.extend(u30(sidx(m)));
    }
    let mc = 1u64;
    let cls_mn = |i: u64| i + 2;
    let count = classes.len() as u64;
    // methods: per class iinit (2i) and cinit (2i + 1), then the script init
    out.extend(u30(2 * count + 1));
    for _ in 0..2 * count + 1 {
        out.extend([u30(0), u30(0), u30(0), vec![0]].concat());
    }
    out.extend(u30(0)); // no metadata
    out.extend(u30(count));
    for i in 0..count {
        out.extend([u30(cls_mn(i)), u30(mc), vec![0], u30(0), u30(2 * i), u30(0)].concat());
    }
    for i in 0..count {
        out.extend([u30(2 * i + 1), u30(0)].concat());
    }
    out.extend(u30(1)); // one script
    out.extend(u30(2 * count));
    out.extend(u30(count));
    for i in 0..count {
        out.extend([u30(cls_mn(i)), vec![0x04], u30(0), u30(i)].concat());
    }
    let mut bodies = Vec::new();
    for i in 0..count {
        let iinit = [0xD0, 0x30, 0xD0, 0x49, 0x00, 0x47];
        bodies.extend([u30(2 * i), u30(1), u30(1), u30(2), u30(3), u30(iinit.len() as u64)].concat());
        bodies.extend_from_slice(&iinit);
        bodies.extend([u30(0), u30(0)].concat());
        let cinit = [0xD0, 0x30, 0x47];
        bodies.extend([u30(2 * i + 1), u30(1), u30(1), u30(1), u30(2), u30(cinit.len() as u64)].concat());
        bodies.extend_from_slice(&cinit);
        bodies.extend([u30(0), u30(0)].concat());
    }
    let mut code = vec![0xD0, 0x30];
    for i in 0..count {
        code.extend([vec![0x65, 0x00, 0x60], u30(mc), vec![0x30, 0x60], u30(mc)].concat());
        code.extend([vec![0x58], u30(i), vec![0x1D, 0x68], u30(cls_mn(i))].concat());
    }
    code.push(0x47);
    bodies.extend([u30(2 * count), u30(3), u30(1), u30(0), u30(2), u30(code.len() as u64)].concat());
    bodies.extend(code);
    bodies.extend([u30(0), u30(0)].concat());
    out.extend(u30(2 * count + 1));
    out.extend(bodies);
    out
}

// ---------------------------------------------------------------- the movie

/// Frame size, rate and frame count of the movie (a 1-frame, 30 fps, 150 x 150 px stage).
pub fn header_frame() -> Vec<u8> {
    let mut out = swf::rect_bytes(0, 150 * TWIP, 0, 150 * TWIP);
    out.extend_from_slice(&(30u16 << 8).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out
}

/// DefineSprite `sid` of one frame placing the glyph's shapes.
pub fn sprite_tag(sid: u16, items: &[Item]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&sid.to_le_bytes());
    body.extend_from_slice(&1u16.to_le_bytes());
    for (depth, &(cid, tx, ty)) in items.iter().enumerate() {
        let mut b = Bits::new();
        b.ub(0, 2); // no scale, no rotate
        let nb = swf::sbits(&[tx, ty]);
        b.ub(i64::from(nb), 5);
        b.sb(tx, nb);
        b.sb(ty, nb);
        let mut place = vec![0x06];
        place.extend_from_slice(&(depth as u16 + 1).to_le_bytes());
        place.extend_from_slice(&cid.to_le_bytes());
        place.extend(b.bytes());
        body.extend(tag(26, &place));
    }
    body.extend(tag(1, b""));
    body.extend(tag(0, b""));
    tag(39, &body)
}

/// A Metadata tag (77, empty text) of exactly `size` bytes, which every player skips.
pub fn padding_tag(size: usize) -> Result<Vec<u8>> {
    if size < 2 {
        return Err(value(format!("cannot pad by {size} byte(s)")));
    }
    let mut out = Vec::with_capacity(size);
    if size <= 64 {
        out.extend_from_slice(&((77u16 << 6) | (size - 2) as u16).to_le_bytes());
        out.resize(size, 0);
    } else {
        out.extend_from_slice(&((77u16 << 6) | 63).to_le_bytes());
        out.extend_from_slice(&((size - 6) as u32).to_le_bytes());
        out.resize(size, 0);
    }
    Ok(out)
}

/// `data` (a whole movie ending with the End tag) grown to `size` bytes by a padding tag before its End tag, and its
/// length field set.
pub fn pad_movie(data: &[u8], size: usize) -> Result<Vec<u8>> {
    if data.len() > size {
        return Err(value(format!("the movie is {} bytes, over {size}", data.len())));
    }
    let mut out = data.to_vec();
    if data.len() < size {
        let cut = data.len().saturating_sub(2);
        out = data[..cut].to_vec();
        out.extend(padding_tag(size - data.len())?);
        out.extend_from_slice(&data[cut..]);
    }
    if out.len() < 8 {
        return Err(error::short());
    }
    let len = (out.len() as u32).to_le_bytes();
    out[4..8].copy_from_slice(&len);
    Ok(out)
}

/// `pad_movie` to a size from the command line, which may be negative (and then too small).
pub fn pad_movie_to(data: &[u8], size: i64) -> Result<Vec<u8>> {
    match usize::try_from(size) {
        Ok(size) => pad_movie(data, size),
        Err(_) => Err(value(format!("the movie is {} bytes, over {size}", data.len()))),
    }
}

/// A top-level tag: (code, body).
pub type Tag<'a> = (u16, &'a [u8]);

/// The top-level tags of a movie, End included, and the offset the first one starts at.
pub fn read_tags(data: &[u8]) -> Result<(Vec<Tag<'_>>, usize)> {
    let n = usize::from(error::byte_at(data, 8)? >> 3);
    let mut o = 8 + (5 + 4 * n).div_ceil(8) + 4; // frame rectangle, rate and frame count
    let (start, mut out) = (o, Vec::new());
    while o < data.len() {
        let head = error::u16_at(data, o)?;
        let (code, mut length) = (head >> 6, usize::from(head & 63));
        o += 2;
        if length == 63 {
            length = error::u32_at(data, o)? as usize;
            o += 4;
        }
        out.push((code, error::slice(data, o, o.saturating_add(length))));
        o = o.saturating_add(length);
        if code == 0 {
            break;
        }
    }
    Ok((out, start))
}

/// `body.index(b"\0", from)`.
pub(crate) fn nul_after(body: &[u8], from: usize) -> Result<usize> {
    body.get(from..)
        .and_then(|rest| rest.iter().position(|&b| b == 0))
        .map(|i| from + i)
        .ok_or_else(|| value("subsection not found"))
}

/// Python's `int()` of a decimal string.
pub(crate) fn python_int(text: &str) -> Result<i64> {
    let t = text.trim();
    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
    let clean: String = digits.chars().filter(|&c| c != '_').collect();
    let ok = !digits.is_empty()
        && !digits.starts_with('_')
        && !digits.ends_with('_')
        && !digits.contains("__")
        && clean.bytes().all(|b| b.is_ascii_digit());
    let parsed = if ok { format!("{}{clean}", if t.starts_with('-') { "-" } else { "" }).parse::<i64>().ok() } else { None };
    parsed.ok_or_else(|| value(format!("invalid literal for int() with base 10: '{text}'")))
}

/// (character id, N) of the `Main_Button_<N>` exports in a movie's ExportAssets tags, in order (a character named
/// again keeps its place and takes the later number).
pub fn exports_of(tags: &[Tag]) -> Result<Vec<(u16, i64)>> {
    let prefix = format!("{EXPORT_PREFIX}Main_Button_");
    let mut found: Vec<(u16, i64)> = Vec::new();
    for &(code, body) in tags {
        if code != 56 {
            continue;
        }
        let mut o = 2;
        for _ in 0..error::u16_at(body, 0)? {
            let cid = error::u16_at(body, o)?;
            let end = nul_after(body, o + 2)?;
            let name: String = body[o + 2..end].iter().map(|&b| if b < 128 { b as char } else { '\u{FFFD}' }).collect();
            o = end + 1;
            if let Some(rest) = name.strip_prefix(&prefix) {
                let n = python_int(rest)?;
                match found.iter_mut().find(|e| e.0 == cid) {
                    Some(entry) => entry.1 = n,
                    None => found.push((cid, n)),
                }
            }
        }
    }
    Ok(found)
}

/// Python's repr of a list of numbers.
pub(crate) fn list_repr(values: &[i64]) -> String {
    format!("[{}]", values.iter().map(i64::to_string).collect::<Vec<_>>().join(", "))
}

/// The highest character id a movie defines, plus one: where ours start.
pub(crate) fn next_free_id(tags: &[Tag]) -> Result<u32> {
    let mut best: Option<u16> = None;
    for &(code, body) in tags {
        if [2, 22, 32, 39, 83].contains(&code) {
            let id = error::u16_at(body, 0)?;
            best = Some(best.map_or(id, |b| b.max(id)));
        }
    }
    best.map(|b| u32::from(b) + 1).ok_or_else(|| value("max() arg is an empty sequence"))
}

/// A sprite builder: the pieces of glyph `n`, their shapes added to the movie.
pub type SpriteFn<'a> = dyn FnMut(&mut Movie, u32) -> Result<Vec<Item>> + 'a;

/// The title's own movie `base` with each exported sprite's drawing swapped for ours: same character ids, so its
/// ExportAssets, SymbolClass and DoABC tags (the ActionScript) stay exactly as they are; its shapes are dropped and
/// ours take their place before the first sprite. Padded to the length of `base`. Another set of drawings
/// (tools/pc_prompt_glyphs.py) passes its own sprite builder and `Movie`.
pub fn build_over_with(base: &[u8], build_sprite: &mut SpriteFn, mut movie: Movie) -> Result<Vec<u8>> {
    if !(base.starts_with(b"GFX") || base.starts_with(b"FWS")) {
        return Err(value("not an uncompressed movie"));
    }
    let (tags, start) = read_tags(base)?;
    let ids = exports_of(&tags)?;
    let mut unknown: Vec<i64> = ids.iter().map(|e| e.1).filter(|&n| !swf::is_glyph(n)).collect();
    unknown.sort_unstable();
    if !unknown.is_empty() || ids.is_empty() {
        let what = if unknown.is_empty() { "none found".to_string() } else { list_repr(&unknown) };
        return Err(value(format!("the movie's exports are not the ones this tool draws: {what}")));
    }
    movie.next_id = next_free_id(&tags)?;
    let mut sprites: Vec<(u16, Vec<u8>)> = Vec::new();
    for &(cid, n) in &ids {
        let items = build_sprite(&mut movie, n as u32)?;
        sprites.push((cid, sprite_tag(cid, &items)));
    }
    if let Some(why) = &movie.overflow {
        return Err(Error::Other(why.clone()));
    }
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut placed = false;
    for &(code, body) in &tags {
        if (code == 32 || code == 39) && !placed {
            out.extend(movie.shapes.iter().map(|(_, shape)| tag(32, shape)));
            placed = true;
        }
        if code == 32 {
            continue;
        }
        if code == 39 {
            let cid = error::u16_at(body, 0)?;
            match sprites.iter().find(|s| s.0 == cid) {
                Some(s) => out.push(s.1.clone()),
                None => return Err(value(format!("a sprite ({cid}) that is not one of the exports"))),
            }
            continue;
        }
        out.push(tag(code, body));
    }
    let mut data = base[..4].to_vec();
    data.extend_from_slice(&[0; 4]);
    data.extend_from_slice(&base[8..start.min(base.len())]);
    data.extend(out.concat());
    pad_movie(&data, base.len())
}

/// `build_over` with this tool's drawings.
pub fn build_over(base: &[u8], palette: &Palette) -> Result<Vec<u8>> {
    build_over_with(base, &mut |m, n| build_sprite(m, n, palette), Movie::new(false))
}

/// Where the title's glyph movie is in its archive, and how long it is inflated.
pub const ARCHIVE_OFFSET: u64 = 0x117D_7000;
pub const MOVIE_SIZE: usize = 28148;

/// The inflated movie in the title's archive (a zlib stream at `offset`), read-only.
pub fn read_archive_movie_at(path: &Path, offset: u64, size: usize) -> Result<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).map_err(|e| Error::os(path, &e))?;
    f.seek(SeekFrom::Start(offset)).map_err(|e| Error::os(path, &e))?;
    let mut raw = Vec::with_capacity(1 << 20);
    f.take(1 << 20).read_to_end(&mut raw).map_err(|e| Error::os(path, &e))?;
    let data = zlib::inflate_some(&raw, size + 1)?;
    if data.len() != size || !data.starts_with(b"GFX") {
        return Err(value(format!("{} has no {size} byte GFX movie at {offset:#x}", path.display())));
    }
    Ok(data)
}

/// The title's movie from its `data.rpf`; a missing archive (`None`) is Python's `open(None)`.
pub fn read_archive_movie(path: Option<&Path>) -> Result<Vec<u8>> {
    match path {
        Some(path) => read_archive_movie_at(path, ARCHIVE_OFFSET, MOVIE_SIZE),
        None => Err(Error::Type("expected str, bytes or os.PathLike object, not NoneType".into())),
    }
}

/// The standalone movie: the drawings of `build_sprite` and our own ActionScript block.
pub fn build_with(build_sprite: &mut SpriteFn, mut movie: Movie) -> Result<Vec<u8>> {
    let mut sprites = Vec::new();
    for n in swf::glyph_numbers() {
        sprites.push((n, build_sprite(&mut movie, n)?));
    }
    let next_id = movie.next_id;
    let mut exporter = vec![1, 4, 0, 0, 0, 0, 0x0E, 0, 0, 0x0B];
    exporter.extend_from_slice(b"input_icons\0\0");
    let mut tags = vec![
        tag(1000, &exporter),               // exporter info
        tag(69, &[9, 0, 0, 0]),             // FileAttributes: ActionScript 3, uses network
        tag(9, &[0, 0, 0]),
        tag(43, &swf::cstr("platform_xbsx_input_icons_Main")),
    ];
    for (_, shape) in &movie.shapes {
        tags.push(tag(32, shape));
    }
    let mut exports = Vec::new();
    for (i, (n, items)) in sprites.iter().enumerate() {
        let sid = next_id + i as u32;
        if sid > 0xFFFF {
            return Err(Error::Other("'H' format requires 0 <= number <= 65535".into()));
        }
        tags.push(sprite_tag(sid as u16, items));
        exports.push((sid as u16, format!("{EXPORT_PREFIX}Main_Button_{n}")));
    }
    if let Some(why) = &movie.overflow {
        return Err(Error::Other(why.clone()));
    }
    let names = |list: &[(u16, String)]| {
        let mut body = (list.len() as u16).to_le_bytes().to_vec();
        for (s, nm) in list {
            body.extend_from_slice(&s.to_le_bytes());
            body.extend(swf::cstr(nm));
        }
        body
    };
    tags.push(tag(56, &names(&exports)));
    let classes: Vec<String> = sprites.iter().map(|(n, _)| format!("Main_Button_{n}")).collect();
    let mut doabc = 1u32.to_le_bytes().to_vec();
    doabc.extend(swf::cstr("frame1"));
    doabc.extend(build_abc(&classes));
    tags.push(tag(82, &doabc));
    let mut sym = exports.clone();
    sym.push((0, format!("{PACKAGE}.Main")));
    tags.push(tag(76, &names(&sym)));
    tags.push(tag(1, b""));
    tags.push(tag(0, b""));
    let mut body = header_frame();
    body.extend(tags.concat());
    // "GFX" is the uncompressed Scaleform container (SWF's "FWS"); 42 is the version byte the Xbox movie has.
    let mut data = b"GFX".to_vec();
    data.push(42);
    data.extend_from_slice(&(8 + body.len() as u32).to_le_bytes());
    data.extend(body);
    Ok(data)
}

/// The standalone movie of this tool's drawings.
pub fn build(palette: &Palette) -> Result<Vec<u8>> {
    build_with(&mut |m, n| build_sprite(m, n, palette), Movie::new(false))
}

fn selftest(palette: &Palette) -> Result<()> {
    let data = build(palette)?;
    let length = error::u32_at(&data, 4)? as usize;
    if !(data.starts_with(b"GFX*") && length == data.len()) {
        return Err(Error::Other("AssertionError".into()));
    }
    let packed = zlib::compress(&data, 9)?;
    if zlib::inflate_all(&packed)? != data {
        return Err(Error::Other("AssertionError".into()));
    }
    out::say(&format!("ok: {} bytes, {} zlib bytes", data.len(), packed.len()));
    Ok(())
}

const DESCRIPTION: &str = "Builds an original Scaleform GFX movie of PlayStation-style button prompt glyphs.";

/// `python tools/ps_prompt_glyphs.py` with these arguments: the exit code.
pub fn main(argv: &[String]) -> i32 {
    let parser = Parser::new("ps_prompt_glyphs.py", DESCRIPTION, vec![
        Opt::value("--out", "write the uncompressed movie (GFX header + tags) here"),
        Opt::value("--zlib", "write the movie as one zlib stream here"),
        Opt::int("--pad-to", "with --zlib: zero-pad the stream to this many bytes"),
        Opt::int("--pad-inflated", "pad the movie to this many bytes (28148: the title's)"),
        Opt::value("--from-archive", "build over the title's own movie in this data.rpf (see above)"),
        Opt::value("--base", "build over this inflated movie file instead of the archive"),
        Opt::flag("--selftest", ""),
        Opt::flag("--mono", "the Xbox glyphs' look: white discs and keys, black symbols and letters"),
    ]);
    let args = match parser.parse(argv) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let palette = if args.flag("--mono") { MONO } else { COLOUR };
    let result = (|| -> Result<i32> {
        if args.flag("--selftest") {
            selftest(&palette)?;
        }
        let data = if let Some(base) = args.text("--base") {
            build_over(&out::read(Path::new(base))?, &palette)?
        } else if let Some(archive) = args.text("--from-archive") {
            build_over(&read_archive_movie(Some(Path::new(archive)))?, &palette)?
        } else {
            let data = build(&palette)?;
            match args.int("--pad-inflated") {
                Some(pad) if pad != 0 => pad_movie_to(&data, pad)?,
                _ => data,
            }
        };
        if let Some(path) = args.text("--out") {
            out::write(Path::new(path), &data)?;
        }
        if let Some(path) = args.text("--zlib") {
            let mut packed = zlib::compress(&data, 9)?;
            if let Some(pad) = args.int("--pad-to").filter(|&p| p != 0) {
                if packed.len() as i64 > pad {
                    out::complain(&format!("the zlib stream ({} bytes) does not fit in {pad}", packed.len()));
                    return Ok(1);
                }
                packed.resize(pad as usize, 0);
            }
            out::write(Path::new(path), &packed)?;
        }
        if args.text("--out").is_none() && args.text("--zlib").is_none() && !args.flag("--selftest") {
            parser.print_help();
        }
        Ok(0)
    })();
    out::finish(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn u30_shortest_form() {
        assert_eq!(u30(0), vec![0]);
        assert_eq!(u30(127), vec![0x7F]);
        assert_eq!(u30(128), vec![0x80, 0x01]);
        assert_eq!(u30(300), vec![0xAC, 0x02]);
        assert_eq!(u30(0x3FFF_FFFF), vec![0xFF, 0xFF, 0xFF, 0xFF, 0x03]);
    }

    #[test]
    fn abc_of_one_class() {
        let abc = build_abc(&["A".to_string()]);
        // Version 16.46, empty int/uint/double pools, 7 strings.
        assert_eq!(&abc[..8], &[0x10, 0x00, 0x2E, 0x00, 0x01, 0x01, 0x01, 0x06]);
        let expected = "10002e000101010619706c6174666f726d5f786273782e696e7075745f69636f6e730d666c6173682e646973706c6179\
            094d6f766965436c6970044d61696e014103160116020104070203070104070105050000000000000000000000000000000000\
            000000000202010000000003010000020001000300010402020400000304000105000101020306d030d04900470000010101\
            010203d030470000020101020306d030d04900470000030101010203d03047000004030100021bd0306500600130600158001d\
            68026500600130600158011d6803470000";
        assert_eq!(crate::sha256::hex(&abc), expected);
    }

    #[test]
    fn padding() {
        assert_eq!(padding_tag(2).unwrap(), vec![0x40, 0x13]);
        assert_eq!(padding_tag(64).unwrap().len(), 64);
        assert_eq!(&padding_tag(64).unwrap()[..2], &[0x7E, 0x13]);
        assert_eq!(&padding_tag(65).unwrap()[..6], &[0x7F, 0x13, 59, 0, 0, 0]);
        assert!(padding_tag(1).is_err());
        let movie = [b'G', b'F', b'X', 42, 0, 0, 0, 0, 0, 0];
        let padded = pad_movie(&movie, 20).unwrap();
        assert_eq!(padded, vec![b'G', b'F', b'X', 42, 20, 0, 0, 0, 0x48, 0x13, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn standalone_movie_is_well_formed() {
        let data = build(&COLOUR).unwrap();
        assert!(data.starts_with(b"GFX*"));
        assert_eq!(u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize, data.len());
        let (tags, _) = read_tags(&data).unwrap();
        let exports = exports_of(&tags).unwrap();
        assert_eq!(exports.len(), 38);
        assert_eq!(tags.last().unwrap().0, 0);
        assert!(build(&MONO).is_ok());
    }
}
