//! The lanes eight at a time (AVX2).
//!
//! A round is the same as in [`super::lanes`]: every lane that is not
//! stalled steps, then the lanes that need a byte take one in lane order, at
//! most 8 between them, then the lanes that are not stalled deliver. A lane's
//! step depends on nothing but its own state, so while every lane is inside a
//! payload and 8 input bytes remain, a round is done with vectors: the steps
//! of eight lanes at once, and the bytes handed out by masks. Any other round
//! (a header or length byte, the stream's last bytes) goes lane by lane, as
//! before. Both work on the same state, so the output is the same byte for
//! byte; on 985 streams of the title it was, at twice the speed.

#![cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]

use super::{BUCKETS, Error, LOW, ROUND_BYTES, Tables, lanes as lanes_by_one};
#[cfg(target_arch = "x86_64")]
use super::bucket_of_avx2;

/// The vector rounds look a slot's bucket up by windows of 2^WIN_BITS slots.
pub(super) const WIN_BITS: u32 = 8;

/// The lanes' state, a field at a time.
#[repr(C, align(32))]
#[derive(Default)]
struct Soa {
    x: [u32; 16],
    latch: [u32; 16],
    left: [u32; 16],
    model: [u32; 16],
    out: [u32; 16],
    phase: [u8; 16],
    width: [u8; 16],
    /// One bit a lane.
    long: u32,
    reset: u32,
    latch_ok: u32,
    out_ok: u32,
    need: u32,
    stalled: u32,
    /// Lanes in phase 3.
    payload: u32,
    /// The symbols delivered for the current position, by lane.
    row: [u8; 16],
    /// With two symbols a block, the block's first row.
    even: [u8; 16],
}

#[inline(always)]
fn set_bit(v: &mut u32, bit: u32, on: bool) {
    if on {
        *v |= bit;
    } else {
        *v &= !bit;
    }
}

/// For each 8-lane mask, the byte each lane takes of the round's input: its
/// rank among the mask's lanes, or 0x80 (none).
const RANK8: [u64; 256] = {
    let mut t = [0u64; 256];
    let mut m = 0;
    while m < 256 {
        let (mut v, mut r, mut k) = (0u64, 0u64, 0);
        while k < 8 {
            let byte = if m & (1 << k) != 0 {
                r += 1;
                r - 1
            } else {
                0x80
            };
            v |= byte << (8 * k);
            k += 1;
        }
        t[m] = v;
        m += 1;
    }
    t
};

/// A bucket for the vector rounds: the low half is the bucket's start less
/// its first symbol times its frequency (so that the symbol is
/// `(slot - low) / frequency`), the high half the frequency, bit 16 for
/// bucket 0 (its symbol is always 0; see `Model`) and, in the window
/// table, bit 17 when another bucket starts inside the window.
pub(super) fn vector_entry(start: &[u32; BUCKETS + 1], freq: &[u32; BUCKETS], b: usize) -> u64 {
    let (low, high) = if b == 0 {
        (1u32, (freq[0] - 1) | 1 << 16)
    } else {
        (start[b].wrapping_sub((1u32 << (b - 1)).wrapping_mul(freq[b])), freq[b])
    };
    u64::from(high) << 32 | u64::from(low)
}

/// One lane's step, as [`super::Lane::step`].
#[inline(always)]
fn soa_step(s: &mut Soa, j: usize, t: &Tables, bucket_fn: &mut impl FnMut(&Tables, u8, u32) -> usize) {
    let bit = 1u32 << j;
    if s.phase[j] != 3 {
        if s.latch_ok & bit == 0 {
            return;
        }
        let b = s.latch[j] as u8;
        s.latch_ok &= !bit;
        s.need |= bit;
        match s.phase[j] {
            0 => {
                let group = s.width[j] - (b >> 6);
                s.model[j] = u32::from(group * 16 + (b & 15));
                set_bit(&mut s.reset, bit, b & 0x10 != 0);
                set_bit(&mut s.long, bit, b & 0x20 != 0);
                s.left[j] = 0;
                s.phase[j] = 1;
            }
            1 if s.long & bit != 0 => {
                s.left[j] = b.into();
                s.phase[j] = 2;
            }
            1 => {
                s.left[j] = u32::from(b) + 1;
                s.phase[j] = 3;
                s.payload |= bit;
            }
            _ => {
                s.left[j] = (u32::from(b) << 8 | s.left[j]) + 257;
                s.phase[j] = 3;
                s.payload |= bit;
            }
        }
        return;
    }
    let mut x = s.x[j];
    if x < LOW && s.latch_ok & bit != 0 {
        s.latch_ok &= !bit;
        s.left[j] = s.left[j].wrapping_sub(1);
        x = x << 8 | s.latch[j];
    }
    set_bit(&mut s.need, bit, s.left[j] != 0 && s.latch_ok & bit == 0);
    if x > LOW {
        let slot = x & 0xffff;
        let model = s.model[j] as u8;
        let b = bucket_fn(t, model, slot);
        let md = &t.models[usize::from(model)];
        let offset = slot.wrapping_sub(md.adj_start[b]);
        let q = ((u64::from(offset) * md.adj_recip[b]) >> 32) as u32;
        let f = md.adj_freq[b];
        let sym = md.base_sym[b] + q;
        let rem = offset.wrapping_sub(q.wrapping_mul(f));
        s.x[j] = (x >> 16).wrapping_mul(f).wrapping_add(rem);
        s.out[j] = sym & 0xff;
        s.out_ok |= bit;
    } else if s.left[j] != 0 {
        s.x[j] = x;
    } else {
        s.phase[j] = 0;
        s.payload &= !bit;
        set_bit(&mut s.need, bit, s.latch_ok & bit == 0);
        if s.reset & bit != 0 {
            s.x[j] = 0;
        }
    }
}

/// A round lane by lane, as the loop in [`super::lanes`].
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn soa_round(
    s: &mut Soa,
    n: usize,
    t: &Tables,
    src: &[u8],
    inp: &mut usize,
    done: &mut u32,
    bucket_fn: &mut impl FnMut(&Tables, u8, u32) -> usize,
) -> (usize, bool) {
    let (mut taken, mut moved) = (0usize, false);
    for j in 0..n {
        let bit = 1u32 << j;
        let before = taken;
        if s.stalled & bit == 0 {
            soa_step(s, j, t, bucket_fn);
        }
        let waiting = s.out_ok & bit != 0 && *done & bit != 0;
        if s.need & bit != 0
            && !waiting
            && taken < ROUND_BYTES
            && let Some(&b) = src.get(*inp)
        {
            *inp += 1;
            s.latch[j] = u32::from(b);
            s.latch_ok |= bit;
            taken += 1;
        }
        let stalled = (s.need & bit != 0 && before >= ROUND_BYTES) || waiting;
        set_bit(&mut s.stalled, bit, stalled);
        if !stalled && s.out_ok & bit != 0 {
            s.out_ok &= !bit;
            s.row[j] = s.out[j] as u8;
            *done |= bit;
            moved = true;
        }
    }
    (taken, moved)
}

/// The lanes with vectors where the processor has AVX2 and BMI2; the same
/// output as [`super::lanes`].
pub(super) fn lanes(t: &Tables, widths: &[u8], per: usize, blocks: usize, src: &[u8], records: &mut [u8]) -> Result<(), Error> {
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("bmi2") {
        // SAFETY: AVX2 and BMI2 support verified above.
        return unsafe { lanes_vector_avx2(t, widths, per, blocks, src, records) };
    }
    let mut next = src.iter().copied();
    lanes_by_one(t, widths, per, blocks, |_| next.next(), records)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,bmi2")]
unsafe fn lanes_vector_avx2(
    t: &Tables,
    widths: &[u8],
    per: usize,
    blocks: usize,
    src: &[u8],
    records: &mut [u8],
) -> Result<(), Error> {
    use std::arch::x86_64::*;
    let n = widths.len();
    debug_assert!((1..=16).contains(&n));
    let full = (1u32 << n) - 1;
    let mut s = Soa::default();
    s.width[..n].copy_from_slice(widths);
    s.need = full;
    let stride = n * per;
    let total = blocks * per;
    let (mut pos, mut done, mut idle, mut inp) = (0, 0u32, 0, 0usize);
    let mut bucket = |t: &Tables, m: u8, slot: u32| {
        // SAFETY: inside `target_feature(enable = "avx2")`.
        unsafe { bucket_of_avx2(t, m, slot) }
    };
    while pos < total {
        // Every lane in a payload.
        let fast = s.payload == full && src.len() - inp >= ROUND_BYTES;
        let (taken, mut moved) = if fast {
            // SAFETY: AVX2 and BMI2 (this function's features); `inp + 8 <= src.len()`.
            unsafe { round_vector(&mut s, n, full, t, src, &mut inp, &mut done) }
        } else {
            soa_round(&mut s, n, t, src, &mut inp, &mut done, &mut bucket)
        };
        if done == full {
            // The position's row into the block's record: lane j's symbols
            // at `j * per` on.
            let base = pos / per * stride;
            if per == 1 {
                if base + 16 <= records.len() {
                    // SAFETY: 16 bytes inside `records` (past this record's
                    // end, the next one, written later); `row` is 16 bytes.
                    unsafe {
                        _mm_storeu_si128(records.as_mut_ptr().add(base) as *mut __m128i, _mm_loadu_si128(s.row.as_ptr() as *const __m128i));
                    }
                } else {
                    records[base..base + n].copy_from_slice(&s.row[..n]);
                }
            } else if per == 2 && pos.is_multiple_of(2) {
                s.even = s.row;
            } else if per == 2 && base + 32 <= records.len() {
                // SAFETY: 32 bytes inside `records`, as above.
                unsafe {
                    let e = _mm_loadu_si128(s.even.as_ptr() as *const __m128i);
                    let o = _mm_loadu_si128(s.row.as_ptr() as *const __m128i);
                    let p = records.as_mut_ptr().add(base) as *mut __m128i;
                    _mm_storeu_si128(p, _mm_unpacklo_epi8(e, o));
                    _mm_storeu_si128(p.add(1), _mm_unpackhi_epi8(e, o));
                }
            } else {
                let k = pos % per;
                if per == 2 {
                    for j in 0..n {
                        records[base + j * 2] = s.even[j];
                    }
                }
                for j in 0..n {
                    records[base + j * per + k] = s.row[j];
                }
            }
            pos += 1;
            done = 0;
            moved = true;
        }
        // Nothing read and nothing delivered for a few rounds: no lane can go on.
        idle = if taken > 0 || moved { 0 } else { idle + 1 };
        if idle > 3 {
            return Err(Error("the stream ends early or is corrupt"));
        }
    }
    Ok(())
}

/// A vector round: every lane is in a payload, and 8 input bytes remain at
/// `inp`.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,bmi2")]
#[allow(clippy::too_many_arguments)]
unsafe fn round_vector(
    s: &mut Soa,
    n: usize,
    full: u32,
    t: &Tables,
    src: &[u8],
    inp: &mut usize,
    done: &mut u32,
) -> (usize, bool) {
    use std::arch::x86_64::*;
    let lanebits = _mm256_setr_epi32(1, 2, 4, 8, 16, 32, 64, 128);
    macro_rules! bits {
        ($m:expr, $o:expr) => {{
            let v = _mm256_set1_epi32((($m >> $o) & 0xff) as i32);
            _mm256_cmpeq_epi32(_mm256_and_si256(v, lanebits), lanebits)
        }};
    }
    macro_rules! mask {
        ($v:expr) => {
            _mm256_movemask_ps(_mm256_castsi256_ps($v)) as u32
        };
    }
    let active = !s.stalled & full;
    let groups = n.div_ceil(8);
    let sign = _mm256_set1_epi32(i32::MIN);
    let low = _mm256_set1_epi32((LOW ^ 0x8000_0000) as i32);
    let low16 = _mm256_set1_epi32(0xffff);
    let first = _mm256_set1_epi32(1 << 16);
    let win = t.win.as_ptr() as *const i64;
    let (mut decoded, mut latched, mut needs, mut ended) = (0u32, 0u32, 0u32, 0u32);
    let mut outs = [_mm256_setzero_si256(); 2];
    for g in 0..groups {
        let o = g * 8;
        let on = bits!(active, o);
        let lok = bits!(s.latch_ok, o);
        let reset = bits!(s.reset, o);
        // SAFETY: each array has 16 u32 and `o <= 8`.
        let (x, lat, left, model, out) = unsafe {
            (
                _mm256_loadu_si256(s.x.as_ptr().add(o) as *const __m256i),
                _mm256_loadu_si256(s.latch.as_ptr().add(o) as *const __m256i),
                _mm256_loadu_si256(s.left.as_ptr().add(o) as *const __m256i),
                _mm256_loadu_si256(s.model.as_ptr().add(o) as *const __m256i),
                _mm256_loadu_si256(s.out.as_ptr().add(o) as *const __m256i),
            )
        };
        // Below 2^24 with a byte latched: take it.
        let below = _mm256_cmpeq_epi32(_mm256_srli_epi32::<24>(x), _mm256_setzero_si256());
        let read = _mm256_and_si256(_mm256_and_si256(below, lok), on);
        let x1 = _mm256_blendv_epi8(x, _mm256_or_si256(_mm256_slli_epi32::<8>(x), lat), read);
        let left = _mm256_add_epi32(left, read);
        let lok = _mm256_andnot_si256(read, lok);
        // Above 2^24: decode.
        let dec = _mm256_and_si256(_mm256_cmpgt_epi32(_mm256_xor_si256(x1, sign), low), on);
        let slot = _mm256_and_si256(x1, low16);
        let idx = _mm256_add_epi32(_mm256_slli_epi32::<{ 16 - WIN_BITS as i32 }>(model), _mm256_srli_epi32::<{ WIN_BITS as i32 }>(slot));
        // SAFETY: `idx` is below 128 * 256, the window table's length.
        let (e0, e1) = unsafe {
            (
                _mm256_i32gather_epi64::<8>(win, _mm256_castsi256_si128(idx)),
                _mm256_i32gather_epi64::<8>(win, _mm256_extracti128_si256::<1>(idx)),
            )
        };
        let (e0, e1) = (_mm256_castsi256_ps(e0), _mm256_castsi256_ps(e1));
        let mut lows = _mm256_permute4x64_epi64::<0xd8>(_mm256_castps_si256(_mm256_shuffle_ps::<0x88>(e0, e1)));
        let mut highs = _mm256_permute4x64_epi64::<0xd8>(_mm256_castps_si256(_mm256_shuffle_ps::<0xdd>(e0, e1)));
        let dec_bits = mask!(dec);
        let crossing = mask!(_mm256_slli_epi32::<14>(highs)) & dec_bits;
        if crossing != 0 {
            // Another bucket starts inside the window: look the bucket up.
            let (mut l, mut h, mut sl) = ([0u32; 8], [0u32; 8], [0u32; 8]);
            // SAFETY: 8 u32 each.
            unsafe {
                _mm256_storeu_si256(l.as_mut_ptr() as *mut __m256i, lows);
                _mm256_storeu_si256(h.as_mut_ptr() as *mut __m256i, highs);
                _mm256_storeu_si256(sl.as_mut_ptr() as *mut __m256i, slot);
            }
            let mut c = crossing;
            while c != 0 {
                let k = c.trailing_zeros() as usize;
                c &= c - 1;
                let m = s.model[o + k] as u8;
                // SAFETY: inside `target_feature(enable = "avx2")`.
                let b = unsafe { bucket_of_avx2(t, m, sl[k]) };
                let e = t.entry[usize::from(m)][b];
                l[k] = e as u32;
                h[k] = (e >> 32) as u32;
            }
            // SAFETY: 8 u32 each.
            unsafe {
                lows = _mm256_loadu_si256(l.as_ptr() as *const __m256i);
                highs = _mm256_loadu_si256(h.as_ptr() as *const __m256i);
            }
        }
        let f = _mm256_and_si256(highs, low16);
        let zero_bucket = _mm256_cmpeq_epi32(_mm256_and_si256(highs, first), first);
        let a = _mm256_sub_epi32(slot, lows);
        // Exact: `a` and `f` are below 2^24.
        let q = _mm256_cvttps_epi32(_mm256_div_ps(_mm256_cvtepi32_ps(a), _mm256_cvtepi32_ps(f)));
        let sym = _mm256_andnot_si256(zero_bucket, q);
        let next = _mm256_add_epi32(_mm256_mullo_epi32(_mm256_sub_epi32(_mm256_srli_epi32::<16>(x1), sym), f), a);
        // Nothing to decode and no byte left: the fragment ends, and a byte
        // read in this step does not reach the carried state.
        let empty = _mm256_cmpeq_epi32(left, _mm256_setzero_si256());
        let end = _mm256_andnot_si256(dec, _mm256_and_si256(on, empty));
        let x2 = _mm256_blendv_epi8(_mm256_blendv_epi8(x1, next, dec), _mm256_andnot_si256(reset, x), end);
        let need = _mm256_andnot_si256(lok, _mm256_or_si256(_mm256_xor_si256(empty, _mm256_set1_epi32(-1)), end));
        let out = _mm256_blendv_epi8(out, sym, dec);
        // SAFETY: as the loads.
        unsafe {
            _mm256_storeu_si256(s.x.as_mut_ptr().add(o) as *mut __m256i, x2);
            _mm256_storeu_si256(s.left.as_mut_ptr().add(o) as *mut __m256i, left);
            _mm256_storeu_si256(s.out.as_mut_ptr().add(o) as *mut __m256i, out);
        }
        outs[g] = out;
        decoded |= dec_bits << o;
        latched |= mask!(lok) << o;
        needs |= mask!(need) << o;
        ended |= mask!(end) << o;
    }
    s.latch_ok = latched & full;
    s.need = (s.need & !active) | (needs & active);
    if ended != 0 {
        s.payload &= !ended;
        let mut e = ended;
        while e != 0 {
            s.phase[e.trailing_zeros() as usize] = 0;
            e &= e - 1;
        }
    }
    s.out_ok |= decoded;
    // The bytes: the lanes that want one, in lane order, at most 8.
    let waiting = s.out_ok & *done;
    let want = s.need & !waiting & full;
    let given = _pdep_u32(0xff, want);
    let taken = given.count_ones() as usize;
    // SAFETY: `*inp + 8 <= src.len()` (the caller's condition).
    let input = unsafe { _mm_loadl_epi64(src.as_ptr().add(*inp) as *const __m128i) };
    for g in 0..groups {
        let o = g * 8;
        let m = (given >> o) & 0xff;
        let ahead = u64::from((given & ((1u32 << o) - 1)).count_ones());
        let ranks = RANK8[m as usize] + ahead * 0x0101_0101_0101_0101;
        let bytes = _mm256_cvtepu8_epi32(_mm_shuffle_epi8(input, _mm_cvtsi64_si128(ranks as i64)));
        // SAFETY: 16 u32, `o <= 8`.
        unsafe {
            let p = s.latch.as_mut_ptr().add(o) as *mut __m256i;
            _mm256_storeu_si256(p, _mm256_blendv_epi8(_mm256_loadu_si256(p), bytes, bits!(given, o)));
        }
    }
    *inp += taken;
    s.latch_ok |= given;
    let stalled = waiting | (want & !given);
    s.stalled = stalled;
    let deliver = s.out_ok & !stalled & full;
    // The lanes' symbols as 16 bytes, into the row where delivered.
    let words = _mm256_packus_epi32(outs[0], outs[1]);
    let bytes = _mm256_packus_epi16(words, words);
    let packed = _mm256_castsi256_si128(_mm256_permutevar8x32_epi32(bytes, _mm256_setr_epi32(0, 4, 1, 5, 0, 0, 0, 0)));
    let spread = _mm_shuffle_epi8(_mm_set1_epi16(deliver as u16 as i16), _mm_setr_epi8(0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1));
    let sel = _mm_setr_epi8(1, 2, 4, 8, 16, 32, 64, -128, 1, 2, 4, 8, 16, 32, 64, -128);
    let chosen = _mm_cmpeq_epi8(_mm_and_si128(spread, sel), sel);
    // SAFETY: `row` is 16 bytes.
    unsafe {
        let p = s.row.as_mut_ptr() as *mut __m128i;
        _mm_storeu_si128(p, _mm_blendv_epi8(_mm_loadu_si128(p), packed, chosen));
    }
    s.out_ok &= !deliver;
    *done |= deliver;
    (taken, deliver != 0)
}

