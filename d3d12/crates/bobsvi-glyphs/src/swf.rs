//! The SWF/GFX writer of tools/ps_prompt_glyphs.py: bit-packed records, tags, the outline geometry, the shape
//! characters (DefineShape3) and the `Movie` that keeps one character per distinct shape.

use std::collections::HashMap;

use crate::py;

pub const TWIP: i64 = 20;
pub const BOX: i64 = 64 * TWIP;

pub const EXPORT_PREFIX: &str = "platform_xbsx.input_icons.";
pub const PACKAGE: &str = "platform_xbsx.input_icons";

pub type Rgba = [u8; 4];
pub const CLEAR: Rgba = [0, 0, 0, 0];

/// A point (x, y), y downwards.
pub type Point = (f64, f64);

/// An edge of a contour, to its end point: straight, or a quadratic curve through a control point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    L(Point),
    Q(Point, Point),
}

impl Seg {
    pub fn end(&self) -> Point {
        match *self {
            Seg::L(p) | Seg::Q(_, p) => p,
        }
    }

    /// The points it names, the control point first.
    pub fn points(&self) -> Vec<Point> {
        match *self {
            Seg::L(p) => vec![p],
            Seg::Q(c, p) => vec![c, p],
        }
    }

    /// The same edge with its points moved.
    pub fn map(&self, mut f: impl FnMut(Point) -> Point) -> Seg {
        match *self {
            Seg::L(p) => Seg::L(f(p)),
            Seg::Q(c, p) => {
                let c = f(c);
                Seg::Q(c, f(p))
            }
        }
    }

    pub fn is_line(&self) -> bool {
        matches!(self, Seg::L(_))
    }
}

/// A closed contour: a start point and its edges.
pub type Contour = (Point, Vec<Seg>);

/// A placement in a sprite: (character id, x, y) in twips.
pub type Item = (u16, i64, i64);

/// N -> the button it stands for. The mapping from N to the Xbox button is in docs/prompt_glyphs.md.
pub const GLYPHS: [(u32, &str); 38] = [
    (4, "dpad up"),
    (5, "dpad down"),
    (6, "dpad left"),
    (7, "dpad right"),
    (8, "dpad idle"),
    (9, "dpad all"),
    (10, "dpad up/down"),
    (11, "dpad left/right"),
    (12, "L up"),
    (13, "L down"),
    (14, "L left"),
    (15, "L right"),
    (16, "L press"),
    (17, "L plain"),
    (18, "L up/down"),
    (19, "L left/right"),
    (20, "L rotate a"),
    (21, "R up"),
    (22, "R down"),
    (23, "R left"),
    (24, "R right"),
    (25, "R press"),
    (26, "R plain"),
    (27, "R up/down"),
    (28, "R left/right"),
    (29, "R rotate a"),
    (30, "cross"),
    (31, "circle"),
    (32, "square"),
    (33, "triangle"),
    (34, "L1"),
    (35, "L2"),
    (36, "R1"),
    (37, "R2"),
    (38, "options"),
    (39, "touchpad"),
    (58, "L rotate b"),
    (59, "R rotate b"),
];

/// The glyph numbers, in order.
pub fn glyph_numbers() -> impl Iterator<Item = u32> {
    GLYPHS.iter().map(|g| g.0)
}

pub fn is_glyph(n: i64) -> bool {
    GLYPHS.iter().any(|g| i64::from(g.0) == n)
}

/// Bounds (x0, y0, x1, y1) in twips of the Xbox glyphs that are not the plain 64 x 64 box.
const BOUNDS: [(u32, (i64, i64, i64, i64)); 6] = [
    (16, (4, 21, 1281, 1265)),
    (25, (4, 21, 1281, 1265)),
    (34, (3, 252, 1282, 1027)),
    (36, (-2, 252, 1277, 1027)),
    (35, (31, 0, 1254, 1280)),
    (37, (31, 0, 1250, 1280)),
];

/// The Xbox glyph's bounds of slot `n` (`BOUNDS.get(n, (0, 0, BOX, BOX))`).
pub fn bounds(n: u32) -> (i64, i64, i64, i64) {
    BOUNDS.iter().find(|b| b.0 == n).map_or((0, 0, BOX, BOX), |b| b.1)
}

/// Whether slot `n` has bounds of its own (`n in BOUNDS`).
pub fn has_bounds(n: u32) -> bool {
    BOUNDS.iter().any(|b| b.0 == n)
}

// ---------------------------------------------------------------- bit writer

/// Bits written most significant first, the last byte padded with zeros.
#[derive(Default)]
pub struct Bits {
    out: Vec<u8>,
    acc: u32,
    n: u32,
}

impl Bits {
    pub fn new() -> Self {
        Self::default()
    }

    /// The low `nbits` bits of `value` (of its two's complement, for a negative one).
    pub fn ub(&mut self, value: i64, nbits: u32) {
        for i in (0..nbits).rev() {
            self.acc = (self.acc << 1) | ((value >> i.min(63)) & 1) as u32;
            self.n += 1;
            if self.n == 8 {
                self.out.push(self.acc as u8);
                self.acc = 0;
                self.n = 0;
            }
        }
    }

    /// A signed value in `nbits` bits.
    pub fn sb(&mut self, value: i64, nbits: u32) {
        self.ub(value, nbits);
    }

    pub fn bytes(mut self) -> Vec<u8> {
        if self.n != 0 {
            self.out.push((self.acc << (8 - self.n)) as u8);
        }
        self.out
    }
}

/// Bits needed to store all values as signed numbers (at least 1).
pub fn sbits(values: &[i64]) -> u32 {
    let mut need = 1;
    for &v in values {
        let magnitude = if v >= 0 { v } else { !v };
        need = need.max(64 - magnitude.leading_zeros() + 1);
    }
    need
}

/// A RECT record.
pub fn rect_bytes(x0: i64, x1: i64, y0: i64, y1: i64) -> Vec<u8> {
    let n = sbits(&[x0, x1, y0, y1]);
    let mut b = Bits::new();
    b.ub(i64::from(n), 5);
    for v in [x0, x1, y0, y1] {
        b.sb(v, n);
    }
    b.bytes()
}

// ---------------------------------------------------------------- tags

/// A tag: the short header below 63 bytes of body, the long one from there.
pub fn tag(code: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 6);
    if body.len() < 63 {
        out.extend_from_slice(&((code << 6) | body.len() as u16).to_le_bytes());
    } else {
        out.extend_from_slice(&((code << 6) | 63).to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    }
    out.extend_from_slice(body);
    out
}

/// A zero-terminated string.
pub fn cstr(s: &str) -> Vec<u8> {
    let mut out = s.as_bytes().to_vec();
    out.push(0);
    out
}

// ---------------------------------------------------------------- geometry

/// A circle as 8 quadratic arcs (control points at the tangent intersections).
pub fn circle_contour(cx: f64, cy: f64, r: f64) -> Contour {
    let pts = |a: f64, rad: f64| (cx + rad * a.cos(), cy + rad * a.sin());
    let start = pts(0.0, r);
    let ctrl = r / (std::f64::consts::PI / 8.0).cos();
    let mut segs = Vec::with_capacity(8);
    for k in 0..8 {
        let a0 = f64::from(k) * std::f64::consts::PI / 4.0;
        segs.push(Seg::Q(
            pts(a0 + std::f64::consts::PI / 8.0, ctrl),
            pts(a0 + std::f64::consts::PI / 4.0, r),
        ));
    }
    (start, segs)
}

/// A polygon as a contour of straight edges, closed.
pub fn poly_contour(points: &[Point]) -> Contour {
    let mut segs: Vec<Seg> = points[1..].iter().map(|&p| Seg::L(p)).collect();
    segs.push(Seg::L(points[0]));
    (points[0], segs)
}

/// The signed area of a polygon (positive when it runs clockwise on screen).
pub fn area(points: &[Point]) -> f64 {
    let n = points.len();
    py::sum((0..n).map(|i| {
        let (a, b) = (points[i], points[(i + 1) % n]);
        a.0 * b.1 - b.0 * a.1
    })) / 2.0
}

/// Screen-clockwise (y down) order: the interior is to the right of each edge, as fill style 1 wants.
pub fn clockwise(points: &[Point]) -> Vec<Point> {
    if area(points) > 0.0 { points.to_vec() } else { points.iter().rev().copied().collect() }
}

/// A rounded rectangle as a polygon; radii = (top-left, top-right, bottom-right, bottom-left).
pub fn rounded_rect(x0: f64, y0: f64, x1: f64, y1: f64, radii: [f64; 4]) -> Vec<Point> {
    let [tl, tr, br, bl] = radii;
    let mut pts = Vec::with_capacity(28);
    let mut arc = |cx: f64, cy: f64, r: f64, a0: f64| {
        if r <= 0.0 {
            pts.push((cx, cy));
            return;
        }
        for i in 0..7 {
            let a = py::radians(a0 + f64::from(90 * i) / 6.0);
            pts.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    };
    arc(x0 + tl, y0 + tl, tl, 180.0);
    arc(x1 - tr, y0 + tr, tr, 270.0);
    arc(x1 - br, y1 - br, br, 0.0);
    arc(x0 + bl, y1 - bl, bl, 90.0);
    pts
}

/// A polyline as one outline polygon (mitre joins, flat ends).
pub fn stroke(points: &[Point], width: f64, closed: bool) -> Vec<Point> {
    let miter = 2.2;
    let n = points.len();
    let h = width / 2.0;
    let segs = if closed { n } else { n - 1 };
    let mut normals = Vec::with_capacity(segs);
    for i in 0..segs {
        let ((x0, y0), (x1, y1)) = (points[i], points[(i + 1) % n]);
        let d = py::hypot(x1 - x0, y1 - y0);
        normals.push(((y1 - y0) / d, -(x1 - x0) / d));
    }
    let (mut left, mut right) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        let (a, b) = if !closed && i == 0 {
            (normals[0], normals[0])
        } else if !closed && i == n - 1 {
            (normals[segs - 1], normals[segs - 1])
        } else {
            (normals[(i + segs - 1) % segs], normals[i % segs])
        };
        let (mut mx, mut my) = (a.0 + b.0, a.1 + b.1);
        let mut ml = py::hypot(mx, my);
        if ml < 1e-6 {
            (mx, my, ml) = (a.0, a.1, 1.0);
        }
        (mx, my) = (mx / ml, my / ml);
        let cosine = py::max(mx * a.0 + my * a.1, 1.0 / miter);
        let k = h / cosine;
        left.push((points[i].0 + mx * k, points[i].1 + my * k));
        right.push((points[i].0 - mx * k, points[i].1 - my * k));
    }
    left.extend(right.into_iter().rev());
    left
}

// ---------------------------------------------------------------- shape characters

/// An edge in whole twips.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WholeSeg {
    L((i64, i64)),
    Q((i64, i64), (i64, i64)),
}

/// A contour in whole twips.
pub type WholeContour = ((i64, i64), Vec<WholeSeg>);

/// The DefineShape3 body after the id (bounds, one solid fill, the contours). `compact` writes a level or upright
/// edge as the short record SWF has for it and leaves out an edge of no length.
pub fn contour_bytes(contours: &[WholeContour], color: Rgba, compact: bool) -> Vec<u8> {
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    for (start, segs) in contours {
        xs.push(start.0);
        ys.push(start.1);
        for s in segs {
            match *s {
                WholeSeg::L(p) => {
                    xs.push(p.0);
                    ys.push(p.1);
                }
                WholeSeg::Q(c, p) => {
                    xs.extend([c.0, p.0]);
                    ys.extend([c.1, p.1]);
                }
            }
        }
    }
    let min = |v: &[i64]| v.iter().copied().min().unwrap_or(0);
    let max = |v: &[i64]| v.iter().copied().max().unwrap_or(0);
    let mut out = rect_bytes(min(&xs), max(&xs), min(&ys), max(&ys));
    out.extend_from_slice(&[1, 0]);
    out.extend_from_slice(&color);
    out.push(0); // one solid fill, no line styles
    let mut b = Bits::new();
    b.ub(1, 4); // fill index bits
    b.ub(0, 4); // line index bits
    for (start, segs) in contours {
        let n = sbits(&[start.0, start.1]);
        b.ub(0, 1);
        b.ub(0b00101, 5); // fill style 1 selected, move to
        b.ub(i64::from(n), 5);
        b.sb(start.0, n);
        b.sb(start.1, n);
        b.ub(1, 1); // fill style 1
        let (mut x, mut y) = *start;
        for s in segs {
            match *s {
                WholeSeg::L((nx, ny)) => {
                    let (dx, dy) = (nx - x, ny - y);
                    if compact && (dx == 0 || dy == 0) {
                        if dx != 0 || dy != 0 {
                            let d = if dx != 0 { dx } else { dy };
                            let n = sbits(&[d]).max(2);
                            b.ub(1, 1);
                            b.ub(1, 1);
                            b.ub(i64::from(n - 2), 4);
                            b.ub(0, 1); // not a general line
                            b.ub(if dx == 0 { 1 } else { 0 }, 1); // upright, or level
                            b.sb(d, n);
                        }
                        (x, y) = (nx, ny);
                        continue;
                    }
                    let n = sbits(&[dx, dy]).max(2);
                    b.ub(1, 1);
                    b.ub(1, 1);
                    b.ub(i64::from(n - 2), 4);
                    b.ub(1, 1); // general line
                    b.sb(dx, n);
                    b.sb(dy, n);
                    (x, y) = (nx, ny);
                }
                WholeSeg::Q((cx, cy), (nx, ny)) => {
                    let d = [cx - x, cy - y, nx - cx, ny - cy];
                    let n = sbits(&d).max(2);
                    b.ub(1, 1);
                    b.ub(0, 1);
                    b.ub(i64::from(n - 2), 4);
                    for v in d {
                        b.sb(v, n);
                    }
                    (x, y) = (nx, ny);
                }
            }
        }
    }
    b.ub(0, 1);
    b.ub(0, 5); // end of shape
    out.extend(b.bytes());
    out
}

type ShapeKey = (Vec<WholeContour>, Rgba);

/// The shape characters of a movie, one per distinct drawing (relative to its own top left) and colour, in the
/// order they were first asked for.
pub struct Movie {
    keys: HashMap<ShapeKey, usize>,
    /// (character id, DefineShape3 body), in order.
    pub shapes: Vec<(u16, Vec<u8>)>,
    pub next_id: u32,
    /// See `contour_bytes`.
    pub compact: bool,
    /// Set when an id did not fit in 16 bits (Python's `struct.error`).
    pub overflow: Option<String>,
}

impl Movie {
    pub fn new(compact: bool) -> Self {
        Movie { keys: HashMap::new(), shapes: Vec::new(), next_id: 1, compact, overflow: None }
    }

    /// (character id, tx, ty): the shape is stored relative to its own top left.
    pub fn shape(&mut self, contours: &[Contour], color: Rgba) -> Item {
        let whole = |p: Point| (py::round(p.0), py::round(p.1));
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for (start, _) in contours {
            let p = whole(*start);
            xs.push(p.0);
            ys.push(p.1);
        }
        for (_, segs) in contours {
            for s in segs {
                for p in s.points() {
                    let p = whole(p);
                    xs.push(p.0);
                    ys.push(p.1);
                }
            }
        }
        let ox = xs.iter().copied().min().unwrap_or(0);
        let oy = ys.iter().copied().min().unwrap_or(0);
        let rel = |p: Point| {
            let (x, y) = whole(p);
            (x - ox, y - oy)
        };
        let norm: Vec<WholeContour> = contours
            .iter()
            .map(|(start, segs)| {
                let segs = segs
                    .iter()
                    .map(|s| match *s {
                        Seg::L(p) => WholeSeg::L(rel(p)),
                        Seg::Q(c, p) => WholeSeg::Q(rel(c), rel(p)),
                    })
                    .collect();
                (rel(*start), segs)
            })
            .collect();
        let key = (norm, color);
        if let Some(&index) = self.keys.get(&key) {
            return (self.shapes[index].0, ox, oy);
        }
        let id = self.next_id;
        if id > 0xFFFF && self.overflow.is_none() {
            self.overflow = Some("'H' format requires 0 <= number <= 65535".into());
        }
        let mut body = (id as u16).to_le_bytes().to_vec();
        body.extend(contour_bytes(&key.0, color, self.compact));
        self.shapes.push((id as u16, body));
        self.keys.insert(key, self.shapes.len() - 1);
        self.next_id += 1;
        (id as u16, ox, oy)
    }
}

/// The pieces placed in one sprite, bottom to top, drawn in canvas pixels.
pub struct Glyph<'a> {
    pub m: &'a mut Movie,
    pub items: Vec<Item>,
}

impl<'a> Glyph<'a> {
    pub fn new(movie: &'a mut Movie) -> Self {
        Glyph { m: movie, items: Vec::new() }
    }

    pub fn poly(&mut self, points: &[Point], color: Rgba) {
        let tw = TWIP as f64;
        let pts: Vec<Point> = clockwise(points).into_iter().map(|(x, y)| (x * tw, y * tw)).collect();
        let item = self.m.shape(&[poly_contour(&pts)], color);
        self.items.push(item);
    }

    pub fn disc(&mut self, cx: f64, cy: f64, r: f64, color: Rgba) {
        let tw = TWIP as f64;
        let item = self.m.shape(&[circle_contour(cx * tw, cy * tw, r * tw)], color);
        self.items.push(item);
    }

    pub fn stroke(&mut self, points: &[Point], width: f64, color: Rgba) {
        self.poly(&stroke(points, width, false), color);
    }

    pub fn rrect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, radii: [f64; 4], color: Rgba) {
        self.poly(&rounded_rect(x0, y0, x1, y1, radii), color);
    }

    pub fn rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, color: Rgba) {
        self.poly(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_pack_most_significant_first() {
        let mut b = Bits::new();
        b.ub(0b101, 3);
        b.sb(-1, 2);
        b.ub(1, 1);
        assert_eq!(b.bytes(), vec![0b1011_1100]);
        let mut b = Bits::new();
        b.sb(-3, 4); // 1101
        b.ub(0xAB, 8);
        assert_eq!(b.bytes(), vec![0b1101_1010, 0b1011_0000]);
    }

    #[test]
    fn signed_bits() {
        assert_eq!(sbits(&[0]), 1);
        assert_eq!(sbits(&[-1]), 1);
        assert_eq!(sbits(&[1]), 2);
        assert_eq!(sbits(&[-2]), 2);
        assert_eq!(sbits(&[3000, -1]), 13);
        assert_eq!(sbits(&[1280, 0, -2]), 12);
    }

    #[test]
    fn rect_records() {
        // 150 x 150 px: 3000 twips, 13 bits each: 01101 0000000000000 0101110111000 0000000000000 0101110111000.
        assert_eq!(rect_bytes(0, 3000, 0, 3000), vec![0x68, 0x00, 0x17, 0x70, 0x00, 0x05, 0xDC, 0x00]);
        // All zero: one bit each.
        assert_eq!(rect_bytes(0, 0, 0, 0), vec![0b0000_1000, 0]);
        // -1 .. 1 in two bits: 00010 11 01 11 01.
        assert_eq!(rect_bytes(-1, 1, -1, 1), vec![0b0001_0110, 0b1110_1000]);
    }

    #[test]
    fn tag_headers() {
        assert_eq!(tag(1, b""), vec![0x40, 0x00]);
        assert_eq!(tag(9, &[1, 2, 3]), vec![0x43, 0x02, 1, 2, 3]);
        let body = vec![7u8; 63];
        let t = tag(32, &body);
        assert_eq!(&t[..6], &[0x3F, 0x08, 63, 0, 0, 0]);
        assert_eq!(t.len(), 69);
        assert_eq!(tag(1000, &[0; 62])[..2], [0x3E, 0xFA]);
    }

    #[test]
    fn a_square_shape() {
        let square = [((0, 0), vec![
            WholeSeg::L((20, 0)),
            WholeSeg::L((20, 20)),
            WholeSeg::L((0, 20)),
            WholeSeg::L((0, 0)),
        ])];
        let long = contour_bytes(&square, [255, 0, 0, 255], false);
        let short = contour_bytes(&square, [255, 0, 0, 255], true);
        // The bounds (6 bits a value: 00110 000000 010100 000000 010100), one solid red fill and no line style,
        // then 1 fill index bit and 0 line index bits.
        let head = [0x30, 0x0A, 0x00, 0xA0, 0x01, 0x00, 0xFF, 0x00, 0x00, 0xFF, 0x00, 0x10];
        assert_eq!(&long[..12], &head);
        assert_eq!(&short[..12], &head);
        // 0 00101 00001 0 0 1: move to (0, 0) with fill style 1; then 1 1 0100 1 (a general edge of 6 bits)
        // 010100 000000, and so on; 0 00000 ends it.
        assert_eq!(&long[12..], &[0x14, 0x27, 0x4A, 0x80, 0x69, 0x01, 0x4D, 0x36, 0x01, 0xA4, 0x0B, 0x00]);
        // The same as level and upright edges (1 1 0100 0 0/1, then one value).
        assert_eq!(&short[12..], &[0x14, 0x27, 0x41, 0x4D, 0x15, 0x34, 0x2C, 0xD1, 0xB0, 0x00]);
    }

    #[test]
    fn shapes_are_shared() {
        let mut m = Movie::new(false);
        let a = m.shape(&[poly_contour(&[(10.0, 10.0), (30.0, 10.0), (30.0, 30.0)])], [1, 2, 3, 4]);
        let b = m.shape(&[poly_contour(&[(50.0, 60.0), (70.0, 60.0), (70.0, 80.0)])], [1, 2, 3, 4]);
        let c = m.shape(&[poly_contour(&[(50.0, 60.0), (70.0, 60.0), (70.0, 80.0)])], [1, 2, 3, 5]);
        assert_eq!((a, b, c), ((1, 10, 10), (1, 50, 60), (2, 50, 60)));
        assert_eq!(m.shapes.len(), 2);
    }

    #[test]
    fn clockwise_order() {
        let ccw = [(0.0, 0.0), (0.0, 1.0), (1.0, 1.0)];
        assert_eq!(clockwise(&ccw), vec![(1.0, 1.0), (0.0, 1.0), (0.0, 0.0)]);
        assert!(area(&clockwise(&ccw)) > 0.0);
    }
}
