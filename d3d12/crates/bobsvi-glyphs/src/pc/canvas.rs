//! Drawing shapes with exact-area anti-aliasing (tools/pc_prompt_glyphs.py's `Canvas`): the built-in pictures are
//! painted with it, and a built movie is drawn back with it to be compared with its pictures.

use std::collections::BTreeMap;

use crate::error::{self, Result, value};
use crate::ps;
use crate::py;
use crate::swf::{Contour, Point, Rgba, Seg, TWIP};

use super::MARGIN;

/// Signed-area rows: per row, per column, what the edges add (a running sum along a row is each pixel's coverage).
type Rows = Vec<BTreeMap<i64, f64>>;

fn add(row: &mut BTreeMap<i64, f64>, x: i64, f: impl FnOnce(f64) -> f64) {
    let old = row.get(&x).copied().unwrap_or(0.0);
    row.insert(x, f(old));
}

/// Adds one edge to the signed-area rows.
fn edge(rows: &mut Rows, h: usize, x0: f64, y0: f64, x1: f64, y1: f64) {
    if y0 == y1 {
        return;
    }
    let (mut x0, mut y0, mut x1, mut y1, mut sign) = (x0, y0, x1, y1, 1.0);
    if y0 > y1 {
        (x0, y0, x1, y1, sign) = (x1, y1, x0, y0, -1.0);
    }
    let slope = (x1 - x0) / (y1 - y0);
    let mut x = if y0 < 0.0 { x0 - y0 * slope } else { x0 };
    let top = (y0.floor() as i64).max(0);
    let bottom = (y1.ceil() as i64).min(h as i64);
    for y in top..bottom {
        let row = &mut rows[y as usize];
        let yf = y as f64;
        let dy = (if y1 < yf + 1.0 { y1 } else { yf + 1.0 }) - (if y0 > yf { y0 } else { yf });
        let xn = x + slope * dy;
        let d = dy * sign;
        let (xa, xb) = if x < xn { (x, xn) } else { (xn, x) };
        let fa = xa.floor();
        let (ia, ib) = (fa as i64, xb.ceil() as i64);
        if ib <= ia + 1 {
            let xm = 0.5 * (x + xn) - fa;
            add(row, ia, |v| v + d - d * xm);
            add(row, ia + 1, |v| v + d * xm);
        } else {
            let s = 1.0 / (xb - xa);
            let f0 = xa - fa;
            let a0 = 0.5 * s * (1.0 - f0) * (1.0 - f0);
            let f1 = xb - ib as f64 + 1.0;
            let am = 0.5 * s * f1 * f1;
            add(row, ia, |v| v + d * a0);
            if ib == ia + 2 {
                add(row, ia + 1, |v| v + d * (1.0 - a0 - am));
            } else {
                let a1 = s * (1.5 - f0);
                add(row, ia + 1, |v| v + d * (a1 - a0));
                for xi in ia + 2..ib - 1 {
                    add(row, xi, |v| v + d * s);
                }
                add(row, ib - 1, |v| v + d * (1.0 - a1 - (ib - ia - 3) as f64 * s - am));
            }
            add(row, ib, |v| v + d * am);
        }
        x = xn;
    }
}

/// A picture drawn with exact-area anti-aliasing: `lum` (premultiplied) and `alpha` rows, 0..255.
#[derive(Clone, Debug)]
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub lum: Vec<Vec<f64>>,
    pub alpha: Vec<Vec<f64>>,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Self {
        Canvas { w, h, lum: vec![vec![0.0; w]; h], alpha: vec![vec![0.0; w]; h] }
    }

    /// Paints closed contours (in pixels) in one colour over what is there.
    pub fn fill(&mut self, contours: &[Contour], colour: Rgba) {
        if colour[3] == 0 {
            return;
        }
        let value = (i32::from(colour[0]) + i32::from(colour[1]) + i32::from(colour[2])) as f64 / 3.0;
        let w = self.w as i64;
        let mut rows: Rows = vec![BTreeMap::new(); self.h];
        for (start, segs) in contours {
            let (mut x, mut y) = *start;
            for s in segs {
                match *s {
                    Seg::L((ex, ey)) => edge(&mut rows, self.h, x, y, ex, ey),
                    Seg::Q((cx, cy), (ex, ey)) => {
                        let bend = py::hypot(x - 2.0 * cx + ex, y - 2.0 * cy + ey) / 4.0;
                        let steps = ((bend / 0.01).sqrt().ceil() as i64).clamp(1, 64);
                        let (mut px, mut py_) = (x, y);
                        for k in 1..=steps {
                            let u = k as f64 / steps as f64;
                            let qx = (1.0 - u) * (1.0 - u) * x + 2.0 * u * (1.0 - u) * cx + u * u * ex;
                            let qy = (1.0 - u) * (1.0 - u) * y + 2.0 * u * (1.0 - u) * cy + u * u * ey;
                            edge(&mut rows, self.h, px, py_, qx, qy);
                            (px, py_) = (qx, qy);
                        }
                    }
                }
                (x, y) = s.end();
            }
        }
        for (y, row) in rows.iter().enumerate() {
            if row.is_empty() {
                continue;
            }
            let (lum, alpha) = (&mut self.lum[y], &mut self.alpha[y]);
            let (mut run, mut before) = (0.0f64, None::<i64>);
            for (&x, &add) in row {
                if let Some(before) = before.filter(|&b| x - b > 1) {
                    let c = py::min(run.abs(), 1.0);
                    let (a, b) = ((before + 1).max(0), x.min(w));
                    if c > 0.999 && b > a {
                        for i in a..b {
                            lum[i as usize] = value;
                            alpha[i as usize] = 255.0;
                        }
                    } else if c > 0.001 {
                        for i in a..b {
                            let i = i as usize;
                            lum[i] += (value - lum[i]) * c;
                            alpha[i] += (255.0 - alpha[i]) * c;
                        }
                    }
                }
                run += add;
                if 0 <= x && x < w {
                    let c = py::min(run.abs(), 1.0);
                    if c > 0.001 {
                        let i = x as usize;
                        lum[i] += (value - lum[i]) * c;
                        alpha[i] += (255.0 - alpha[i]) * c;
                    }
                }
                before = Some(x);
            }
        }
    }

    /// Straight-alpha RGBA bytes.
    pub fn rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.w * self.h * 4);
        for (lum, alpha) in self.lum.iter().zip(&self.alpha) {
            for (&v, &a) in lum.iter().zip(alpha) {
                let g = if a > 0.5 { py::round(v * 255.0 / a).clamp(0, 255) as u8 } else { 0 };
                out.extend_from_slice(&[g, g, g, py::round(a).clamp(0, 255) as u8]);
            }
        }
        out
    }
}

/// A shape placed in a sprite: its colour and contours.
pub type Entry = (Rgba, Vec<Contour>);

/// Shapes (in twips, bottom to top) drawn at `scale` pixels a canvas pixel on a picture of `size` pixels, the canvas
/// `MARGIN` in from its top left.
pub fn draw(entries: &[Entry], size: usize, scale: usize) -> Canvas {
    let mut canvas = Canvas::new(size, size);
    let k = scale as f64 / TWIP as f64;
    let margin = (MARGIN * scale) as f64;
    let mv = |p: Point| (p.0 * k + margin, p.1 * k + margin);
    for (colour, contours) in entries {
        let moved: Vec<Contour> =
            contours.iter().map(|(start, segs)| (mv(*start), segs.iter().map(|s| s.map(mv)).collect())).collect();
        canvas.fill(&moved, *colour);
    }
    canvas
}

/// How a drawn canvas differs from a picture, on premultiplied values: (the summed difference in pixels (1.0 is one
/// pixel fully wrong), the pixels more than half wrong, the largest difference 0..1, the picture's opaque pixels).
pub fn difference(canvas: &Canvas, rgba: &[u8]) -> (f64, usize, f64, f64) {
    let (w, mut total, mut bad, mut worst, mut opaque) = (canvas.w, 0.0, 0, 0.0, 0.0);
    for y in 0..canvas.h {
        let (lum, alpha) = (&canvas.lum[y], &canvas.alpha[y]);
        let mut o = y * w * 4;
        for x in 0..w {
            let a = i64::from(rgba[o + 3]);
            let v = ((i64::from(rgba[o]) + i64::from(rgba[o + 1]) + i64::from(rgba[o + 2])) * a) as f64 / 765.0;
            let d = py::max((lum[x] - v).abs(), (alpha[x] - a as f64).abs());
            if d > 0.5 {
                total += d;
                if d > 127.5 {
                    bad += 1;
                }
                if d > worst {
                    worst = d;
                }
            }
            opaque += a as f64;
            o += 4;
        }
    }
    (total / 255.0, bad, worst / 255.0, opaque / 255.0)
}

// ---------------------------------------------------------------- reading a built movie back

struct BitReader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], start: usize) -> Self {
        BitReader { data, at: start * 8 }
    }

    fn ub(&mut self, n: u32) -> Result<i64> {
        let mut v = 0i64;
        for _ in 0..n {
            let byte = error::byte_at(self.data, self.at >> 3)?;
            v = (v << 1) | i64::from((byte >> (7 - (self.at & 7))) & 1);
            self.at += 1;
        }
        Ok(v)
    }

    fn sb(&mut self, n: u32) -> Result<i64> {
        let v = self.ub(n)?;
        Ok(if n > 0 && (v >> (n - 1)) != 0 { v - (1i64 << n) } else { v })
    }

    fn byte(&self) -> usize {
        (self.at + 7) >> 3
    }
}

/// (colour, contours) of a DefineShape3 tag body as the writer makes them: one solid fill, no line style; straight
/// (general, level, upright) and curved edges.
pub fn read_shape(body: &[u8]) -> Result<Entry> {
    let mut r = BitReader::new(body, 2);
    let n = r.ub(5)? as usize;
    r.at += 4 * n;
    let o = r.byte();
    if error::byte_at(body, o)? != 1 || error::byte_at(body, o + 1)? != 0 || error::byte_at(body, o + 6)? != 0 {
        return Err(value("a shape with more than one solid fill, or with line styles"));
    }
    let colour = [body[o + 2], body[o + 3], body[o + 4], body[o + 5]];
    let mut r = BitReader::new(body, o + 7);
    let (fill_bits, line_bits) = (r.ub(4)? as usize, r.ub(4)? as usize);
    let (mut contours, mut x, mut y): (Vec<Contour>, i64, i64) = (Vec::new(), 0, 0);
    let last = |contours: &mut Vec<Contour>| -> Result<usize> {
        contours.len().checked_sub(1).ok_or_else(error::short)
    };
    loop {
        if r.ub(1)? == 0 {
            let flags = r.ub(5)?;
            if flags == 0 {
                return Ok((colour, contours));
            }
            if flags & 16 != 0 {
                return Err(value("a shape that changes its styles"));
            }
            if flags & 1 != 0 {
                let n = r.ub(5)? as u32;
                (x, y) = (r.sb(n)?, r.sb(n)?);
                contours.push(((x as f64, y as f64), Vec::new()));
            }
            r.at += if flags & 2 != 0 { fill_bits } else { 0 }
                + if flags & 4 != 0 { fill_bits } else { 0 }
                + if flags & 8 != 0 { line_bits } else { 0 };
        } else if r.ub(1)? == 1 {
            let n = r.ub(4)? as u32 + 2;
            let (dx, dy) = if r.ub(1)? == 1 {
                (r.sb(n)?, r.sb(n)?)
            } else if r.ub(1)? == 1 {
                (0, r.sb(n)?)
            } else {
                (r.sb(n)?, 0)
            };
            (x, y) = (x + dx, y + dy);
            let k = last(&mut contours)?;
            contours[k].1.push(Seg::L((x as f64, y as f64)));
        } else {
            let n = r.ub(4)? as u32 + 2;
            let (cx, cy) = (x + r.sb(n)?, y + r.sb(n)?);
            (x, y) = (cx + r.sb(n)?, cy + r.sb(n)?);
            let k = last(&mut contours)?;
            contours[k].1.push(Seg::Q((cx as f64, cy as f64), (x as f64, y as f64)));
        }
    }
}

/// {N: what each exported sprite places, bottom to top, in twips from the sprite's origin} of a movie this tool (or
/// ps_prompt_glyphs) built.
pub fn read_movie(data: &[u8]) -> Result<BTreeMap<i64, Vec<Entry>>> {
    let (tags, _) = ps::read_tags(data)?;
    let mut shapes: BTreeMap<u16, Entry> = BTreeMap::new();
    for &(code, body) in &tags {
        if code == 32 {
            shapes.insert(error::u16_at(body, 0)?, read_shape(body)?);
        }
    }
    let names = ps::exports_of(&tags)?;
    let mut out = BTreeMap::new();
    for &(code, body) in &tags {
        if code != 39 {
            continue;
        }
        let mut placed: Vec<(u16, Entry)> = Vec::new();
        let mut o = 4;
        while o < body.len() {
            let head = error::u16_at(body, o)?;
            let (kind, mut length) = (head >> 6, usize::from(head & 63));
            o += 2;
            if length == 63 {
                length = error::u32_at(body, o)? as usize;
                o += 4;
            }
            if kind == 26 {
                if error::byte_at(body, o)? != 0x06 {
                    return Err(value("a placement that is not a shape at a position"));
                }
                let (depth, shape) = (error::u16_at(body, o + 1)?, error::u16_at(body, o + 3)?);
                let mut r = BitReader::new(body, o + 5);
                if r.ub(1)? != 0 || r.ub(1)? != 0 {
                    return Err(value("a scaled or rotated placement"));
                }
                let n = r.ub(5)? as u32;
                let (tx, ty) = (r.sb(n)? as f64, r.sb(n)? as f64);
                let (colour, contours) =
                    shapes.get(&shape).ok_or_else(|| crate::error::Error::Other(format!("KeyError: {shape}")))?;
                let mv = |p: Point| (p.0 + tx, p.1 + ty);
                let moved = contours.iter().map(|(s, segs)| (mv(*s), segs.iter().map(|q| q.map(mv)).collect())).collect();
                placed.push((depth, (*colour, moved)));
            }
            o += length;
        }
        let sprite = error::u16_at(body, 0)?;
        if let Some(&(_, n)) = names.iter().find(|e| e.0 == sprite) {
            placed.sort_by_key(|p| p.0);
            out.insert(n, placed.into_iter().map(|p| p.1).collect());
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- the contact sheet

const DIGITS: [&str; 10] = [
    "111101101101111",
    "010110010010111",
    "111001111100111",
    "111001111001111",
    "101101111001001",
    "111100111001111",
    "111100111101111",
    "111001010010010",
    "111101111101111",
    "111101111001111",
];

/// (width, height, RGBA bytes) of the drawn glyphs over a checkerboard, each with its N under it.
pub fn sheet(drawn: &BTreeMap<u32, Canvas>, size: usize) -> (usize, usize, Vec<u8>) {
    let (columns, gap, label) = (8usize, 12usize, 26usize);
    let rows = drawn.len().div_ceil(columns);
    let (w, h) = (columns * (size + gap) + gap, rows * (size + gap + label) + gap);
    let mut out: Vec<u8> = [34, 36, 46, 255].repeat(w * h);
    for (i, (n, canvas)) in drawn.iter().enumerate() {
        let (left, top) = (gap + (i % columns) * (size + gap), gap + (i / columns) * (size + gap + label));
        for y in 0..size {
            let (lum, alpha) = (&canvas.lum[y], &canvas.alpha[y]);
            let mut o = ((top + y) * w + left) * 4;
            for x in 0..size {
                let back = if ((x / 12 + y / 12) & 1) != 0 { 62.0 } else { 50.0 };
                let v = ((lum[x] + back * (1.0 - alpha[x] / 255.0) + 0.5) as i64).clamp(0, 255) as u8;
                out[o..o + 3].copy_from_slice(&[v, v, v]);
                o += 4;
            }
        }
        let text = n.to_string();
        let x0 = (left as i64 + (size as i64 - text.len() as i64 * 12).div_euclid(2)) as usize;
        for (k, ch) in text.bytes().enumerate() {
            for (j, bit) in DIGITS[usize::from(ch - b'0')].bytes().enumerate() {
                if bit == b'1' {
                    for yy in 0..3 {
                        let o = ((top + size + 6 + (j / 3) * 3 + yy) * w + x0 + k * 12 + (j % 3) * 3) * 4;
                        out[o..o + 12].copy_from_slice(&[214, 216, 226, 255].repeat(3));
                    }
                }
            }
        }
    }
    (w, h, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::swf::poly_contour;

    #[test]
    fn a_square_covers_its_pixels_exactly() {
        let mut c = Canvas::new(4, 4);
        c.fill(&[poly_contour(&[(1.0, 1.0), (3.0, 1.0), (3.0, 3.0), (1.0, 3.0)])], [255, 255, 255, 255]);
        let rgba = c.rgba();
        let alpha: Vec<u8> = rgba.chunks(4).map(|p| p[3]).collect();
        assert_eq!(alpha, vec![0, 0, 0, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 0, 0, 0]);
        // Half a pixel: half covered.
        let mut c = Canvas::new(2, 1);
        c.fill(&[poly_contour(&[(0.0, 0.0), (1.5, 0.0), (1.5, 1.0), (0.0, 1.0)])], [0, 0, 0, 255]);
        assert_eq!(c.alpha[0], vec![255.0, 127.5]);
    }

    #[test]
    fn shapes_read_back() {
        let square = [((0, 0), vec![
            crate::swf::WholeSeg::L((20, 0)),
            crate::swf::WholeSeg::Q((40, 10), (20, 20)),
            crate::swf::WholeSeg::L((0, 20)),
            crate::swf::WholeSeg::L((0, 0)),
        ])];
        for compact in [false, true] {
            let mut body = vec![1, 0];
            body.extend(crate::swf::contour_bytes(&square, [1, 2, 3, 4], compact));
            let (colour, contours) = read_shape(&body).unwrap();
            assert_eq!(colour, [1, 2, 3, 4]);
            assert_eq!(contours, vec![((0.0, 0.0), vec![
                Seg::L((20.0, 0.0)),
                Seg::Q((40.0, 10.0), (20.0, 20.0)),
                Seg::L((0.0, 20.0)),
                Seg::L((0.0, 0.0)),
            ])]);
        }
    }
}
