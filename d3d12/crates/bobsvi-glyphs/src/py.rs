//! Python's float arithmetic, where the movies depend on it to the last bit.
//!
//! The tools round drawn and traced coordinates to whole twips, so a result one unit in the last place away from
//! Python's can move an edge and change a movie. These are the operations whose Python form is not the plain IEEE
//! one: `math.hypot` (CPython's own compensated norm), `sum` of floats (Neumaier's compensated sum, CPython 3.12),
//! `x ** 2` (the C library's `pow`, which on Windows is not always `x * x`), `round` (halves to even),
//! `math.atan2` (CPython's handling of zeros and infinities) and `min`/`max` (the first of equal values). The
//! trigonometric functions are the C library's on both sides.

use std::f64::consts::PI;
use std::hint::black_box;

/// `round(x)` of a float: the nearest whole number, halves to the even one.
pub fn round(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// `min(a, b)`: `a` unless `b` is smaller.
pub fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// `max(a, b)`: `a` unless `b` is larger.
pub fn max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

/// `math.radians`.
pub fn radians(degrees: f64) -> f64 {
    const PER_DEGREE: f64 = PI / 180.0;
    degrees * PER_DEGREE
}

/// `"%.<prec>f" % x`: the exact value rounded to `prec` decimals, halves to even.
pub fn fixed(x: f64, prec: usize) -> String {
    format!("{x:.prec$}")
}

/// `int(x // 2)` of a float.
pub fn half_floor(x: f64) -> i64 {
    (x / 2.0).floor() as i64
}

/// `x ** 2` of a float: CPython's special cases, then the C library's `pow` (the exponent is hidden from the
/// optimizer, which would make it `x * x`).
pub fn square(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    let x = x.abs();
    if x.is_infinite() {
        return x;
    }
    if x == 0.0 {
        return 0.0;
    }
    if x == 1.0 {
        return 1.0;
    }
    x.powf(black_box(2.0))
}

/// `math.atan2`: CPython's cases for NaNs, infinities and zeros, then the C library's.
pub fn atan2(y: f64, x: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if y.is_infinite() {
        if x.is_infinite() {
            return if 1f64.copysign(x) == 1.0 { (0.25 * PI).copysign(y) } else { (0.75 * PI).copysign(y) };
        }
        return (0.5 * PI).copysign(y);
    }
    if x.is_infinite() || y == 0.0 {
        return if 1f64.copysign(x) == 1.0 { 0f64.copysign(y) } else { PI.copysign(y) };
    }
    y.atan2(x)
}

/// `sum(values)` of floats (CPython 3.12): the first added to the integer 0, the rest with Neumaier's compensation.
pub fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut it = values.into_iter();
    let Some(first) = it.next() else { return 0.0 };
    let mut total = 0.0 + first;
    let mut c = 0.0f64;
    for x in it {
        let t = total + x;
        if total.abs() >= x.abs() {
            c += (total - t) + x;
        } else {
            c += (x - t) + total;
        }
        total = t;
    }
    if c != 0.0 && c.is_finite() {
        total += c;
    }
    total
}

/// `math.hypot(x, y)` (CPython 3.12's `vector_norm`: lossless scaling, exact squares, compensated sum and one
/// correction of the square root).
pub fn hypot(x: f64, y: f64) -> f64 {
    let (x, y) = (x.abs(), y.abs());
    let found_nan = x.is_nan() || y.is_nan();
    let mut max = 0.0;
    if x > max {
        max = x;
    }
    if y > max {
        max = y;
    }
    vector_norm([x, y], max, found_nan)
}

fn vector_norm(mut vec: [f64; 2], max: f64, found_nan: bool) -> f64 {
    if max.is_infinite() {
        return max;
    }
    if found_nan {
        return f64::NAN;
    }
    if max == 0.0 {
        return max;
    }
    let max_e = frexp_exponent(max);
    if max_e < -1023 {
        for v in &mut vec {
            *v /= f64::MIN_POSITIVE;
        }
        return f64::MIN_POSITIVE * vector_norm(vec, max / f64::MIN_POSITIVE, found_nan);
    }
    let scale = two_to(-max_e);
    let (mut csum, mut frac1, mut frac2) = (1.0f64, 0.0f64, 0.0f64);
    for v in vec {
        let x = v * scale;
        let (hi, lo) = exact_product(x, x);
        let (s, e) = fast_sum(csum, hi);
        csum = s;
        frac1 += lo;
        frac2 += e;
    }
    let mut h = (csum - 1.0 + (frac1 + frac2)).sqrt();
    let (hi, lo) = exact_product(-h, h);
    let (s, e) = fast_sum(csum, hi);
    csum = s;
    frac1 += lo;
    frac2 += e;
    let x = csum - 1.0 + (frac1 + frac2);
    h += x / (2.0 * h);
    h / scale
}

/// The product and its rounding error.
fn exact_product(x: f64, y: f64) -> (f64, f64) {
    let z = x * y;
    (z, x.mul_add(y, -z))
}

/// The sum of `a` and a no larger `b`, and its rounding error.
fn fast_sum(a: f64, b: f64) -> (f64, f64) {
    let x = a + b;
    (x, (a - x) + b)
}

/// The exponent `frexp` gives a finite, non-zero `x` (its value is in [0.5, 1) times 2 to that).
fn frexp_exponent(x: f64) -> i32 {
    let biased = ((x.to_bits() >> 52) & 0x7FF) as i32;
    if biased == 0 {
        return frexp_exponent(x * two_to(54)) - 54;
    }
    biased - 1022
}

/// 2 to a whole power in the range of a double.
fn two_to(k: i32) -> f64 {
    if k >= -1022 {
        f64::from_bits(((k + 1023) as u64) << 52)
    } else {
        f64::from_bits(1u64 << (k + 1074))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_halves_to_even() {
        assert_eq!([round(0.5), round(1.5), round(2.5), round(-0.5), round(-1.5), round(2.4999)], [0, 2, 2, 0, -2, 2]);
    }

    #[test]
    fn fixed_rounds_exact_halves_to_even() {
        let got: Vec<String> =
            [(0.5, 0), (1.5, 0), (2.5, 0), (0.25, 1), (0.35, 1), (0.125, 2), (0.375, 2), (-0.0, 1), (12.5, 0)]
                .iter()
                .map(|&(x, p)| fixed(x, p))
                .collect();
        assert_eq!(got, ["0", "2", "2", "0.2", "0.3", "0.12", "0.38", "-0.0", "12"]);
    }

    #[test]
    fn min_and_max_keep_the_first_of_equals() {
        assert!(max(-0.0, 0.0).is_sign_negative());
        assert!(min(0.0, -0.0).is_sign_positive());
        assert_eq!(max(1.0, 2.0), 2.0);
    }

    #[test]
    fn sum_is_compensated() {
        assert_eq!(sum([1e100, 1.0, -1e100]), 1.0);
        assert_eq!(sum([0.1; 10]), 1.0);
        assert!(sum([-0.0]).is_sign_positive());
        assert_eq!(sum(std::iter::empty()), 0.0);
    }

    #[test]
    fn hypot_of_simple_triangles() {
        assert_eq!(hypot(3.0, 4.0), 5.0);
        assert_eq!(hypot(-5.0, 12.0), 13.0);
        assert_eq!(hypot(0.0, 0.0), 0.0);
        assert_eq!(hypot(1e-320, 0.0), 1e-320);
    }

    #[test]
    fn atan2_zeros() {
        assert_eq!(atan2(0.0, -1.0), PI);
        assert!(atan2(-0.0, 1.0).is_sign_negative());
    }

    /// Against Python's own results, when `BOBSVI_GLYPHS_FLOAT_VECTORS` names a file of them (written by a script
    /// of lines `name inputs... output`, each value the hex of its big-endian bits; `sum` takes a comma list).
    #[test]
    fn matches_python_vectors() {
        let Some(path) = std::env::var_os("BOBSVI_GLYPHS_FLOAT_VECTORS") else { return };
        let text = std::fs::read_to_string(path).expect("vectors");
        let f = |s: &str| f64::from_bits(u64::from_str_radix(s, 16).expect("hex"));
        let mut wrong = std::collections::BTreeMap::<&str, (usize, usize)>::new();
        for line in text.lines() {
            let parts: Vec<&str> = line.split(' ').collect();
            let (name, expected) = (parts[0], f(parts[parts.len() - 1]));
            let got = match name {
                "hypot" => hypot(f(parts[1]), f(parts[2])),
                "pow2" => square(f(parts[1])),
                "cos" => f(parts[1]).cos(),
                "sin" => f(parts[1]).sin(),
                "tan" => f(parts[1]).tan(),
                "atan2" => atan2(f(parts[1]), f(parts[2])),
                "radians" => radians(f(parts[1])),
                "sum" => sum(parts[1].split(',').filter(|s| *s != "-").map(f)),
                _ => panic!("{name}"),
            };
            let entry = wrong.entry(name).or_default();
            entry.0 += 1;
            if got.to_bits() != expected.to_bits() {
                entry.1 += 1;
            }
        }
        let bad: Vec<_> = wrong.iter().filter(|(_, (_, w))| *w > 0).collect();
        assert!(bad.is_empty(), "{wrong:?}");
    }
}
