//! Fitting edges to a traced line (tools/pc_prompt_glyphs.py): straight edges and quadratic curves that stay within
//! a tolerance of it, none across a bend, and the corners the anti-aliasing rounded put back where the edges on
//! their two sides cross.

use crate::py;
use crate::swf::{Contour, Point, Seg};

/// A line: (a point on it, its direction).
pub type Line = (Point, Point);

/// An edge of a fitted line: `L` straight, `Q` curved (with its control point), `S` the short straight edge next to a
/// bend; from point `i` to point `j` of the line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub kind: u8,
    pub i: usize,
    pub j: usize,
    pub control: Option<Point>,
}

/// How far from the tip of a corner of that turn (radians) the traced line passes, at most (pixels): the
/// anti-aliasing leaves the tip pixel less than half covered, the more so the sharper the corner.
pub fn tip(turn: f64) -> f64 {
    0.5 / py::max((py::min(turn, 3.0) / 2.0).cos(), 0.1) + 0.15
}

/// How far along the line from a corner of that turn the anti-aliasing bends it (pixels).
pub fn bent(turn: f64) -> f64 {
    py::min(py::max(1.2 + 0.9 * (py::min(turn, 3.0) / 2.0).tan(), 1.5), 6.0)
}

/// Indices of the points where a closed line turns by more than 32 degrees between the chords to the points 2.5
/// pixels behind and ahead of it along the line, the strongest of each cluster: its corners, and the middles of its
/// tight curves. No edge is fitted across one.
pub fn bends(pts: &[Point]) -> Vec<usize> {
    let (reach, sharp) = (2.5, py::radians(32.0));
    let n = pts.len();
    let steps: Vec<f64> =
        (0..n).map(|i| py::hypot(pts[(i + 1) % n].0 - pts[i].0, pts[(i + 1) % n].1 - pts[i].1)).collect();
    let total = py::sum(steps.iter().copied());
    if total < 4.0 * reach {
        return Vec::new();
    }
    let along = |i: usize, forward: bool| -> Point {
        let (mut left, mut j) = (reach, i);
        loop {
            let k = if forward { (j + 1) % n } else { (j + n - 1) % n };
            let step = if forward { steps[j] } else { steps[k] };
            if step >= left {
                let t = left / step;
                return (pts[j].0 + (pts[k].0 - pts[j].0) * t, pts[j].1 + (pts[k].1 - pts[j].1) * t);
            }
            left -= step;
            j = k;
        }
    };
    let mut found: Vec<(f64, usize)> = Vec::new();
    for i in 0..n {
        let ((bx, by), (fx, fy), (x, y)) = (along(i, false), along(i, true), pts[i]);
        let (ax, ay, cx, cy) = (x - bx, y - by, fx - x, fy - y);
        let turn = py::atan2(ax * cy - ay * cx, ax * cx + ay * cy).abs();
        if turn >= sharp {
            found.push((turn, i));
        }
    }
    let mut place = vec![0.0];
    for &s in &steps[..n - 1] {
        let last = place[place.len() - 1];
        place.push(last + s);
    }
    found.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let mut kept: Vec<usize> = Vec::new();
    for &(_, i) in &found {
        let apart = |j: usize| {
            let d = (place[i] - place[j]).abs();
            py::min(d, total - d) > 1.2 * reach
        };
        if kept.iter().all(|&j| apart(j)) {
            kept.push(i);
        }
    }
    kept.sort_unstable();
    kept
}

pub fn line_fits(pts: &[Point], i: usize, j: usize, tol: f64) -> bool {
    let ((x0, y0), (x1, y1)) = (pts[i], pts[j]);
    let (dx, dy) = (x1 - x0, y1 - y0);
    let d2 = dx * dx + dy * dy;
    if d2 < 1e-12 {
        return (i + 1..j).all(|k| py::hypot(pts[k].0 - x0, pts[k].1 - y0) <= tol);
    }
    let limit = tol * tol * d2;
    for k in i + 1..j {
        let (px, py_) = (pts[k].0 - x0, pts[k].1 - y0);
        let t = px * dx + py_ * dy;
        if t < 0.0 || t > d2 {
            return false;
        }
        let cross = px * dy - py_ * dx;
        if cross * cross > limit {
            return false;
        }
    }
    true
}

/// The control point of the quadratic curve from `start` to `end` that stays within `tol` of the points `between`
/// them (in order), or None.
pub fn curve_through(start: Point, end: Point, between: &[Point], tol: f64) -> Option<Point> {
    let ((x0, y0), (x2, y2)) = (start, end);
    let mut run = Vec::with_capacity(between.len() + 2);
    run.push(start);
    run.extend_from_slice(between);
    run.push(end);
    let mut at = vec![0.0];
    for w in run.windows(2) {
        let last = at[at.len() - 1];
        at.push(last + py::hypot(w[1].0 - w[0].0, w[1].1 - w[0].1));
    }
    let total = at[at.len() - 1];
    if total < 1e-9 || run.len() < 3 {
        return None;
    }
    for v in &mut at {
        *v /= total;
    }
    let chord = py::hypot(x2 - x0, y2 - y0);
    let limit = tol * tol;
    let last = run.len() - 1;
    for _ in 0..3 {
        let (mut nx, mut ny, mut den) = (0.0, 0.0, 0.0);
        for k in 1..last {
            let ((x, y), u) = (run[k], at[k]);
            let (b, a0, a2) = (2.0 * u * (1.0 - u), (1.0 - u) * (1.0 - u), u * u);
            nx += b * (x - a0 * x0 - a2 * x2);
            ny += b * (y - a0 * y0 - a2 * y2);
            den += b * b;
        }
        if den < 1e-9 {
            return None;
        }
        let (cx, cy) = (nx / den, ny / den);
        if py::hypot(cx - (x0 + x2) / 2.0, cy - (y0 + y2) / 2.0) > 2.0 * chord + 4.0 * tol {
            return None;
        }
        let mut worst = 0.0;
        for k in 1..last {
            let ((x, y), u) = (run[k], at[k]);
            let (b, a0, a2) = (2.0 * u * (1.0 - u), (1.0 - u) * (1.0 - u), u * u);
            let (ex, ey) = (a0 * x0 + b * cx + a2 * x2 - x, a0 * y0 + b * cy + a2 * y2 - y);
            worst = py::max(worst, ex * ex + ey * ey);
            // One Newton step towards the nearest point of the curve, for the next round.
            let (d1x, d1y) =
                (2.0 * ((1.0 - u) * (cx - x0) + u * (x2 - cx)), 2.0 * ((1.0 - u) * (cy - y0) + u * (y2 - cy)));
            let (d2x, d2y) = (2.0 * (x2 - 2.0 * cx + x0), 2.0 * (y2 - 2.0 * cy + y0));
            let slope = d1x * d1x + d1y * d1y + ex * d2x + ey * d2y;
            if slope > 1e-9 {
                at[k] = py::min(py::max(u - (ex * d1x + ey * d1y) / slope, 0.0), 1.0);
            }
        }
        if worst <= limit {
            return Some((cx, cy));
        }
    }
    None
}

/// Indices strictly between i and j, at most `most` of them, evenly spread.
pub fn sample(i: usize, j: usize, most: usize) -> Vec<usize> {
    let count = j as i64 - i as i64 - 1;
    if count <= most as i64 {
        return (i + 1..j).collect();
    }
    (1..=most).map(|k| i + (j - i) * k / (most + 1)).collect()
}

/// `curve_through` for pts[i]..pts[j], checked on at most 23 of the points between them.
fn curve_fit(pts: &[Point], i: usize, j: usize, tol: f64) -> Option<Point> {
    let between: Vec<Point> = sample(i, j, 23).into_iter().map(|k| pts[k]).collect();
    curve_through(pts[i], pts[j], &between, tol)
}

/// The furthest j in i + 1..end that `ok` accepts, looked for by doubling the step and then halving the gap
/// (i + 1 counts as accepted).
fn furthest(i: usize, end: usize, mut ok: impl FnMut(usize) -> bool) -> usize {
    let (mut good, mut step, mut bad) = (i + 1, 2, None);
    while good < end {
        let j = (i + step).min(end);
        if ok(j) {
            good = j;
            step *= 2;
        } else {
            bad = Some(j);
            break;
        }
    }
    let Some(mut bad) = bad else { return good };
    while bad - good > 1 {
        let mid = (good + bad) / 2;
        if ok(mid) {
            good = mid;
        } else {
            bad = mid;
        }
    }
    good
}

/// A curve record is about 1.6 times a straight one: a curve is taken when it reaches that much further.
const CURVE_PAYS: f64 = 1.6;

/// pts[a..b] as edges, each as long as it can be.
pub fn fit_run(pts: &[Point], a: usize, b: usize, tol: f64) -> Vec<Edge> {
    let (mut out, mut i) = (Vec::new(), a);
    while i < b {
        let straight = furthest(i, b, |j| line_fits(pts, i, j, tol));
        if straight < b {
            let mut controls: Vec<(usize, Option<Point>)> = Vec::new();
            let bent = furthest(i, b, |j| {
                let c = curve_fit(pts, i, j, tol);
                controls.push((j, c));
                c.is_some()
            });
            let control = controls.iter().rev().find(|c| c.0 == bent).and_then(|c| c.1);
            if let Some(control) = control
                && (bent - i) as f64 >= CURVE_PAYS * (straight - i) as f64
            {
                out.push(Edge { kind: b'Q', i, j: bent, control: Some(control) });
                i = bent;
                continue;
            }
        }
        out.push(Edge { kind: b'L', i, j: straight, control: None });
        i = straight;
    }
    out
}

/// The least-squares line through pts[i..j], pointing from i to j. A long run is taken without its last pixel at
/// each end (where a corner's rounding starts), and a line within 0.15 pixels of level or upright over its length
/// is made exactly so.
pub fn line_through(pts: &[Point], i: usize, j: usize) -> Line {
    let mut run = &pts[i..=j];
    let length = py::sum(run.windows(2).map(|w| py::hypot(w[1].0 - w[0].0, w[1].1 - w[0].1)));
    if length >= 6.0 {
        let (mut a, mut b, mut gone) = (0usize, run.len() - 1, 0.0);
        while gone < 1.0 {
            gone += py::hypot(run[a + 1].0 - run[a].0, run[a + 1].1 - run[a].1);
            a += 1;
        }
        gone = 0.0;
        while gone < 1.0 {
            gone += py::hypot(run[b].0 - run[b - 1].0, run[b].1 - run[b - 1].1);
            b -= 1;
        }
        if b as i64 - a as i64 >= 2 {
            run = &run[a..=b];
        }
    }
    let count = run.len() as f64;
    let (mx, my) = (py::sum(run.iter().map(|p| p.0)) / count, py::sum(run.iter().map(|p| p.1)) / count);
    let sxx = py::sum(run.iter().map(|p| py::square(p.0 - mx)));
    let syy = py::sum(run.iter().map(|p| py::square(p.1 - my)));
    let sxy = py::sum(run.iter().map(|p| (p.0 - mx) * (p.1 - my)));
    let angle = 0.5 * py::atan2(2.0 * sxy, sxx - syy);
    let (mut dx, mut dy) = (angle.cos(), angle.sin());
    if dy.abs() * length < 0.15 {
        (dx, dy) = (1.0, 0.0);
    } else if dx.abs() * length < 0.15 {
        (dx, dy) = (0.0, 1.0);
    }
    if dx * (pts[j].0 - pts[i].0) + dy * (pts[j].1 - pts[i].1) < 0.0 {
        (dx, dy) = (-dx, -dy);
    }
    ((mx, my), (dx, dy))
}

/// Where two lines cross, or None when they are within 3 degrees of parallel.
pub fn crossing(a: Line, b: Line) -> Option<Point> {
    let ((ax, ay), (adx, ady)) = a;
    let ((bx, by), (bdx, bdy)) = b;
    let cross = adx * bdy - ady * bdx;
    if cross.abs() <= 0.05 * py::hypot(adx, ady) * py::hypot(bdx, bdy) {
        return None;
    }
    let t = ((bx - ax) * bdy - (by - ay) * bdx) / cross;
    Some((ax + adx * t, ay + ady * t))
}

/// The point of a line nearest to `p`.
pub fn onto(line: Line, p: Point) -> Point {
    let ((ax, ay), (dx, dy)) = line;
    let t = ((p.0 - ax) * dx + (p.1 - ay) * dy) / (dx * dx + dy * dy);
    (ax + dx * t, ay + dy * t)
}

/// A closed traced line as a contour of the SWF writer, in the units of `pts`; None when nothing with an area is
/// left.
///
/// The line is first cut into edges that stay within `tol` of it, none across a bend (`bends`). That leaves every
/// corner as the anti-aliasing made it, rounded: a few very short edges between two long ones. Where the long
/// edges on either side, continued, cross within `tip` of the traced line, the corner was a sharp one, and the
/// short edges give way to that crossing. A corner the drawing itself rounds, and a tight curve, are further from
/// the crossing and stay as fitted.
pub fn fit_outline(pts: &[Point], tol: f64) -> Option<Contour> {
    let n = pts.len();
    let bend_list = bends(pts);
    let first_bend = bend_list.first().copied();
    let first = match first_bend {
        Some(first) => first,
        None => {
            // A line with no bend has no natural place to start, and starting in the middle of an edge would cut
            // that edge in two: start where the first edge fitted from anywhere ends.
            let mut closed = pts.to_vec();
            closed.push(pts[0]);
            fit_run(&closed, 0, n, tol)[0].j % n
        }
    };
    let mut ring: Vec<Point> = pts[first..].iter().chain(&pts[..first]).copied().collect();
    ring.push(pts[first]);
    let mut place = vec![0.0];
    for w in ring.windows(2) {
        let last = place[place.len() - 1];
        place.push(last + py::hypot(w[1].0 - w[0].0, w[1].1 - w[0].1));
    }
    let stops: Vec<usize> = if bend_list.is_empty() {
        vec![n]
    } else {
        bend_list.iter().map(|&i| i - first).chain([n]).collect()
    };
    let mut edges: Vec<Edge> = Vec::new();
    let spans: Vec<(usize, usize)> =
        if first_bend.is_some() { stops.windows(2).map(|w| (w[0], w[1])).collect() } else { vec![(0, n)] };
    for (a, b) in spans {
        // From bend to bend; the pixel next to a bend, which its rounding reaches, is a short edge of its own.
        let (mut lo, mut hi) = (a, b);
        while lo < b && place[lo] - place[a] < 1.0 {
            lo += 1;
        }
        while hi > a && place[b] - place[hi] < 1.0 {
            hi -= 1;
        }
        if first_bend.is_some() && hi > lo && place[hi] - place[lo] >= 2.0 {
            edges.push(Edge { kind: b'S', i: a, j: lo, control: None });
            edges.extend(fit_run(&ring, lo, hi, tol));
            edges.push(Edge { kind: b'S', i: hi, j: b, control: None });
        } else {
            edges.extend(fit_run(&ring, a, b, tol));
        }
    }
    if edges.len() < 2 {
        return None;
    }
    let count = edges.len();
    let size: Vec<f64> = edges.iter().map(|e| place[e.j] - place[e.i]).collect();
    let lines: Vec<Option<Line>> =
        edges.iter().map(|e| if e.kind == b'L' { Some(line_through(&ring, e.i, e.j)) } else { None }).collect();

    // The line edge k sets out along, or arrives along: (point, direction of travel); None when the edge is too
    // short to say.
    let leaves = |k: usize| -> Option<Line> {
        let e = &edges[k];
        match e.kind {
            b'L' => lines[k].filter(|_| size[k] >= 2.0),
            b'S' => None,
            _ => {
                let c = e.control?;
                let d = (c.0 - ring[e.i].0, c.1 - ring[e.i].1);
                (size[k] >= 3.0 && py::hypot(d.0, d.1) > 1e-6).then_some((ring[e.i], d))
            }
        }
    };
    let arrives = |k: usize| -> Option<Line> {
        let e = &edges[k];
        match e.kind {
            b'L' => lines[k].filter(|_| size[k] >= 2.0),
            b'S' => None,
            _ => {
                let c = e.control?;
                let d = (ring[e.j].0 - c.0, ring[e.j].1 - c.1);
                (size[k] >= 3.0 && py::hypot(d.0, d.1) > 1e-6).then_some((ring[e.j], d))
            }
        }
    };

    // The sharp corner between edges a and b with the edges `skipped` between them, or None.
    let corner = |a: usize, b: usize, skipped: &[usize]| -> Option<Point> {
        let (ta, tb) = (arrives(a)?, leaves(b)?);
        let ((adx, ady), (bdx, bdy)) = (ta.1, tb.1);
        let turn = py::atan2(adx * bdy - ady * bdx, adx * bdx + ady * bdy).abs();
        if turn < py::radians(20.0) {
            return None;
        }
        // What is left out is one bend, with the stubs the fitting left in its rounding: never two corners.
        let i = edges[a].j;
        let j = edges[b].i + if edges[b].i < edges[a].j { n } else { 0 };
        let between =
            stops[..stops.len() - 1].iter().filter(|&&m| (i <= m && m <= j) || (i <= m + n && m + n <= j)).count();
        if between != usize::from(!skipped.is_empty())
            || skipped.iter().any(|&k| edges[k].kind != b'S' && size[k] > bent(turn))
        {
            return None;
        }
        let v = crossing(ta, tb)?;
        let mut nearest = f64::INFINITY;
        for m in i..=j {
            let d = py::hypot(v.0 - ring[m % n].0, v.1 - ring[m % n].1);
            if m == i || d < nearest {
                nearest = d;
            }
        }
        if nearest > tip(turn) {
            return None;
        }
        // The crossing lies on from where a ends and before where b starts, not back along either.
        let (end, start) = (ring[edges[a].j], ring[edges[b].i]);
        let (la, lb) = (py::hypot(adx, ady), py::hypot(bdx, bdy));
        if ((v.0 - end.0) * adx + (v.1 - end.1) * ady) / la < -0.75
            || ((start.0 - v.0) * bdx + (start.1 - v.1) * bdy) / lb < -0.75
        {
            return None;
        }
        Some(v)
    };

    // Round the loop from its longest edge; `kept` are the edges that stay, `joints[t]` where kept[t] ends.
    let mut longest = 0;
    for k in 1..count {
        if size[k] > size[longest] {
            longest = k;
        }
    }
    let order: Vec<usize> = (0..count).map(|k| (longest + k) % count).collect();
    let (mut kept, mut joints, mut at) = (vec![order[0]], Vec::<Point>::new(), 0usize);
    while at < count {
        let cur = order[at];
        let mut found = None;
        for skip in [5usize, 4, 3, 2, 1, 0] {
            if at + skip + 1 > count || (at + skip + 1 == count && kept.len() == 1 && skip + 1 == count) {
                continue;
            }
            let nxt = order[(at + skip + 1) % count];
            let v = if nxt != cur { corner(cur, nxt, &order[at + 1..at + skip + 1]) } else { None };
            if let Some(v) = v {
                found = Some((skip, v));
                break;
            }
        }
        let (skip, v) = match found {
            Some(hit) => hit,
            None => {
                let nxt = order[(at + 1) % count];
                let raw = ring[edges[cur].j];
                let both = match (lines[cur], lines[nxt]) {
                    (Some(a), Some(b)) => crossing(a, b),
                    _ => None,
                };
                let mut v = match both {
                    Some(v) => v,
                    None => match lines[cur].or(lines[nxt]) {
                        Some(line) => onto(line, raw),
                        None => raw,
                    },
                };
                if py::hypot(v.0 - raw.0, v.1 - raw.1) > 2.0 * tol {
                    v = raw;
                }
                (0, v)
            }
        };
        joints.push(v);
        at += skip + 1;
        if at < count {
            kept.push(order[at]);
        }
    }
    let mut segs = Vec::new();
    for (t, &k) in kept.iter().enumerate() {
        let begin = joints[(t + joints.len() - 1) % joints.len()];
        let end = joints[t];
        let e = edges[k];
        let Some(control) = e.control.filter(|_| e.kind == b'Q') else {
            segs.push(Seg::L(end));
            continue;
        };
        if begin == ring[e.i] && end == ring[e.j] {
            segs.push(Seg::Q(control, end));
            continue;
        }
        // The curve was fitted between two traced points; an end moved (to a corner, or onto a line).
        let mut between = Vec::new();
        if begin != ring[e.i] {
            between.push(ring[e.i]);
        }
        between.extend(sample(e.i, e.j, 21).into_iter().map(|m| ring[m]));
        if end != ring[e.j] {
            between.push(ring[e.j]);
        }
        match curve_through(begin, end, &between, 1.5 * tol) {
            Some(moved) => segs.push(Seg::Q(moved, end)),
            None => {
                if begin != ring[e.i] {
                    segs.push(Seg::L(ring[e.i]));
                }
                segs.push(Seg::Q(control, ring[e.j]));
                if end != ring[e.j] {
                    segs.push(Seg::L(end));
                }
            }
        }
    }
    if segs.len() < 2 || (segs.len() == 2 && segs.iter().all(Seg::is_line)) {
        return None;
    }
    Some((joints[joints.len() - 1], segs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_spread_evenly() {
        assert_eq!(sample(0, 4, 23), vec![1, 2, 3]);
        assert_eq!(sample(10, 9, 23), Vec::<usize>::new());
        assert_eq!(sample(0, 100, 3), vec![25, 50, 75]);
    }

    #[test]
    fn a_square_keeps_its_corners() {
        // A 10 x 10 square traced as points half a pixel apart, its corners rounded by a quarter pixel.
        let mut pts = Vec::new();
        for k in 0..20 {
            pts.push((k as f64 * 0.5, 0.0));
        }
        for k in 0..20 {
            pts.push((10.0, k as f64 * 0.5));
        }
        for k in 0..20 {
            pts.push((10.0 - k as f64 * 0.5, 10.0));
        }
        for k in 0..20 {
            pts.push((0.0, 10.0 - k as f64 * 0.5));
        }
        let (start, segs) = fit_outline(&pts, 0.12).unwrap();
        assert!(segs.iter().all(Seg::is_line));
        let mut corners: Vec<(i64, i64)> = segs.iter().map(|s| s.end()).map(|p| (p.0.round() as i64, p.1.round() as i64)).collect();
        corners.sort_unstable();
        assert_eq!(corners, vec![(0, 0), (0, 10), (10, 0), (10, 10)]);
        assert_eq!(segs[segs.len() - 1].end(), start);
    }
}
