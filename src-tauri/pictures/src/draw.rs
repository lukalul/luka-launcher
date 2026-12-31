//! Draws one row of a frame: every layer's pixels, colours, blur, transition and blending, with the same formulas as
//! the page's shader (`src/editor/lib/gl.ts`). A layer's numbers are the same for the whole frame, so whatever can be
//! worked out once is, and a layer that is only moved is added up in long runs instead of pixel by pixel.

use crate::colors::wide;
use crate::{Picture, BLEND, BLUR, COLOR, MASK, MASK_AT, OPACITY, PIXELATE, ROW, SPLIT, UV, VIGNETTE};

const TAPS: usize = 24;

pub struct Layer<'a> {
    px: &'a [u8],
    pw: usize,
    ph: usize,
    r: &'a [f32; ROW],
    /// output position to source position
    m: [f32; 6],
    du: f32,
    dv: f32,
    plain: bool,
    kind: i32,
    blend: i32,
    /// width through height of the picture and of the frame
    aspect: f32,
    frame: f32,
    /// where the blur looks around a pixel; one place without blur
    taps: Vec<(f32, f32)>,
    /// one frame pixel is one picture pixel, and rows stay rows
    even: bool,
}

impl<'a> Layer<'a> {
    pub fn new(w: usize, h: usize, p: &'a Picture, r: &'a [f32; ROW]) -> Layer<'a> {
        let (wf, hf) = (w as f32, h as f32);
        let m = [r[UV], r[UV + 1], r[UV + 2], r[UV + 3], r[UV + 4], r[UV + 5]];
        let aspect = p.w as f32 / p.h as f32;
        let blur = r[BLUR];
        let taps = if blur > 0.0005 {
            (0..TAPS).map(|i| {
                let rad = blur * ((i as f32 + 0.5) / TAPS as f32).sqrt();
                let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
                (rad * cos / aspect, rad * sin)
            }).collect()
        } else {
            vec![(0.0, 0.0)]
        };
        Layer {
            px: p.rgba(), pw: p.w, ph: p.h, r, m,
            // how far one output pixel reaches in the source, for smooth edges
            du: (m[0].abs() / wf + m[1].abs() / hf).max(1e-6),
            dv: (m[3].abs() / wf + m[4].abs() / hf).max(1e-6),
            plain: crate::plain_color(r),
            kind: r[MASK] as i32,
            blend: r[BLEND] as i32,
            aspect, frame: wf / hf, taps,
            even: r[PIXELATE] <= 0.5 && m[1] == 0.0 && m[3] == 0.0 && (m[0] / wf * p.w as f32 - 1.0).abs() * wf < 0.004,
        }
    }
}

/// Working rows of one thread.
pub struct Lines {
    w: usize,
    /// the frame so far, three numbers a pixel
    line: Vec<f32>,
    /// the layer's pixels, four numbers each, and how much of each counts
    src: Vec<f32>,
    alpha: Vec<f32>,
    side: Vec<f32>,
    between: Vec<f32>,
}

impl Lines {
    pub fn new(w: usize) -> Lines {
        Lines { w, line: vec![0.0; w * 3], src: vec![0.0; w * 4], alpha: vec![0.0; w], side: vec![0.0; w * 4], between: vec![] }
    }
}

wide!(row, row_body, (l: &mut Lines, h: usize, y: usize, layers: &[Layer<'_>], out: &mut [u8]));

#[inline(always)]
fn row_body(l: &mut Lines, h: usize, y: usize, layers: &[Layer<'_>], out: &mut [u8]) {
    l.line.fill(0.0);
    for layer in layers {
        draw(l, h, y, layer);
    }
    for (o, c) in out.chunks_exact_mut(4).zip(l.line.chunks_exact(3)) {
        o[0] = (c[0] * 255.0 + 0.5) as u8;
        o[1] = (c[1] * 255.0 + 0.5) as u8;
        o[2] = (c[2] * 255.0 + 0.5) as u8;
        o[3] = 255;
    }
}

#[inline(always)]
fn clamp01(x: f32) -> f32 {
    x.max(0.0).min(1.0)
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much of a layer the transition shows at this place of the frame.
fn mask(kind: i32, p: f32, x: f32, y: f32, aspect: f32) -> f32 {
    const SOFT: f32 = 0.02;
    let edge = |d: f32| smooth(-SOFT, SOFT, d);
    let q = p * (1.0 + 2.0 * SOFT) - SOFT;
    match kind {
        1 => edge(q - x),
        2 => edge(q - (1.0 - x)),
        3 => edge(q - y),
        4 => edge(q - (1.0 - y)),
        5 => {
            let (dx, dy) = ((x - 0.5) * aspect, y - 0.5);
            let far = (aspect * aspect * 0.25 + 0.25f32).sqrt();
            edge(q - (dx * dx + dy * dy).sqrt() / far)
        }
        6 => edge(q - (x + y) * 0.5),
        7 => {
            let s = (x * 12.0).fract();
            edge(q - s)
        }
        _ => 1.0,
    }
}

/// The picture at source position (u, v), between its four nearest pixels, added to `o`.
#[inline(always)]
fn add_sample(o: &mut [f32], l: &Layer, u: f32, v: f32, weight: f32) {
    let x = (u * l.pw as f32 - 0.5).max(0.0).min(l.pw as f32 - 1.0);
    let y = (v * l.ph as f32 - 0.5).max(0.0).min(l.ph as f32 - 1.0);
    let (x0, y0) = (x as usize, y as usize);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let (x1, y1) = ((x0 + 1).min(l.pw - 1), (y0 + 1).min(l.ph - 1));
    let at = |x: usize, y: usize| -> &[u8; 4] { let i = (y * l.pw + x) * 4; l.px[i..i + 4].try_into().unwrap() };
    let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
    let k = weight * (1.0 / 255.0);
    let (wa, wb, wc, wd) = ((1.0 - fx) * (1.0 - fy) * k, fx * (1.0 - fy) * k, (1.0 - fx) * fy * k, fx * fy * k);
    // four channels at once; every 64-bit x86 processor has these instructions
    #[cfg(target_arch = "x86_64")]
    unsafe {
        use std::arch::x86_64::*;
        let o: &mut [f32; 4] = (&mut o[..4]).try_into().unwrap();
        let take = |p: &[u8; 4], w: f32| {
            let zero = _mm_setzero_si128();
            let wide = _mm_unpacklo_epi16(_mm_unpacklo_epi8(_mm_cvtsi32_si128(i32::from_le_bytes(*p)), zero), zero);
            _mm_mul_ps(_mm_cvtepi32_ps(wide), _mm_set1_ps(w))
        };
        let sum = _mm_add_ps(_mm_add_ps(_mm_add_ps(take(a, wa), take(b, wb)), take(c, wc)), take(d, wd));
        _mm_storeu_ps(o.as_mut_ptr(), _mm_add_ps(_mm_loadu_ps(o.as_ptr()), sum));
    }
    #[cfg(not(target_arch = "x86_64"))]
    for i in 0..4 {
        o[i] += a[i] as f32 * wa + b[i] as f32 * wb + c[i] as f32 * wc + d[i] as f32 * wd;
    }
}

/// Adds the picture, shifted by (du, dv), to a row of samples for the pixels from..to.
#[inline(always)]
fn add_row(out: &mut [f32], between: &mut Vec<f32>, l: &Layer, w: usize, py: f32, shift: (f32, f32), from: usize, to: usize, weight: f32) {
    let [a, b, c, d, e, f] = l.m;
    let place = |x: usize| {
        let px = (x as f32 + 0.5) / w as f32;
        (a * px + b * py + c + shift.0, d * px + e * py + f + shift.1)
    };
    if !l.even && b == 0.0 && d == 0.0 {
        // one row of the frame lies between the same two rows of the picture: those are mixed first
        let spot = |x: usize| (place(x).0 * l.pw as f32 - 0.5).max(0.0).min(l.pw as f32 - 1.0);
        let y = (place(0).1 * l.ph as f32 - 0.5).max(0.0).min(l.ph as f32 - 1.0);
        let y0 = y as usize;
        let (fy, y1) = (y - y0 as f32, (y0 + 1).min(l.ph - 1));
        let (p, q) = (spot(from), spot(to - 1));
        let (lo, hi) = (p.min(q) as usize, (p.max(q) as usize + 2).min(l.pw));
        between.resize(l.pw * 4 + 4, 0.0);
        let k = weight * (1.0 / 255.0);
        let (up, down) = ((1.0 - fy) * k, fy * k);
        let (top, low) = (&l.px[(y0 * l.pw + lo) * 4..(y0 * l.pw + hi) * 4], &l.px[(y1 * l.pw + lo) * 4..(y1 * l.pw + hi) * 4]);
        for ((o, a), b) in between[lo * 4..hi * 4].iter_mut().zip(top).zip(low) {
            *o = *a as f32 * up + *b as f32 * down;
        }
        // past the last column the last one goes on
        let last: [f32; 4] = between[hi * 4 - 4..hi * 4].try_into().unwrap();
        between[hi * 4..hi * 4 + 4].copy_from_slice(&last);
        for (x, o) in (from..to).zip(out[from * 4..to * 4].chunks_exact_mut(4)) {
            let u = spot(x);
            let x0 = u as usize;
            let f = u - x0 as f32;
            let n: &[f32; 8] = between[x0 * 4..x0 * 4 + 8].try_into().unwrap();
            for i in 0..4 {
                o[i] += n[i] * (1.0 - f) + n[i + 4] * f;
            }
        }
        return;
    }
    if !l.even {
        for x in from..to {
            let (u, v) = place(x);
            add_sample(&mut out[x * 4..x * 4 + 4], l, u, v, weight);
        }
        return;
    }
    // the pixels lie between the same four neighbours everywhere, so the four shares are the same for the whole row
    let (u0, v) = place(0);
    let left = u0 * l.pw as f32 - 0.5;
    let whole = left.floor();
    let (fx, off) = (left - whole, whole as i64);
    let inside = |x: i64| x >= 0 && x + 1 < l.pw as i64;
    let first = (from as i64).max(-off).min(to as i64) as usize;
    let last = (to as i64).min(l.pw as i64 - 1 - off).max(first as i64) as usize;
    for x in (from..first).chain(last..to) {
        let (u, v) = place(x);
        add_sample(&mut out[x * 4..x * 4 + 4], l, u, v, weight);
    }
    if first >= last {
        return;
    }
    debug_assert!(inside(first as i64 + off) && inside(last as i64 - 1 + off));
    let y = (v * l.ph as f32 - 0.5).max(0.0).min(l.ph as f32 - 1.0);
    let y0 = y as usize;
    let (fy, y1) = (y - y0 as f32, (y0 + 1).min(l.ph - 1));
    let k = weight * (1.0 / 255.0);
    let (wa, wb, wc, wd) = ((1.0 - fx) * (1.0 - fy) * k, fx * (1.0 - fy) * k, (1.0 - fx) * fy * k, fx * fy * k);
    let n = (last - first) * 4;
    let start = |y: usize| ((y * l.pw) as i64 + first as i64 + off) as usize * 4;
    let (top, low) = (&l.px[start(y0)..start(y0) + n + 4], &l.px[start(y1)..start(y1) + n + 4]);
    let (pa, pb, pc, pd) = (&top[..n], &top[4..n + 4], &low[..n], &low[4..n + 4]);
    let o = &mut out[first * 4..last * 4];
    for i in 0..n {
        o[i] += pa[i] as f32 * wa + pb[i] as f32 * wb + pc[i] as f32 * wc + pd[i] as f32 * wd;
    }
}

#[inline(always)]
fn draw(l: &mut Lines, h: usize, y: usize, p: &Layer) {
    let w = l.w;
    let r = p.r;
    let py = (y as f32 + 0.5) / h as f32;
    let [a, b, c, d, e, f] = p.m;
    // how much of the layer counts at each pixel: its edges, its opacity, the transition
    let alpha = &mut l.alpha[..w];
    for (x, o) in alpha.iter_mut().enumerate() {
        let px = (x as f32 + 0.5) / w as f32;
        let (u, v) = (a * px + b * py + c, d * px + e * py + f);
        *o = r[OPACITY] * clamp01(u.min(1.0 - u) / p.du + 0.5) * clamp01(v.min(1.0 - v) / p.dv + 0.5);
    }
    if p.kind != 0 {
        for (x, o) in alpha.iter_mut().enumerate() {
            if *o > 0.0 {
                *o *= mask(p.kind, r[MASK_AT], (x as f32 + 0.5) / w as f32, py, p.frame);
            }
        }
    }
    let Some(from) = alpha.iter().position(|a| *a > 0.0) else { return };
    let to = w - alpha.iter().rev().position(|a| *a > 0.0).unwrap_or(0);

    let split = r[SPLIT];
    let cells = r[PIXELATE];
    let share = 1.0 / p.taps.len() as f32;
    let src = &mut l.src[..w * 4];
    src[from * 4..to * 4].fill(0.0);
    if cells > 0.5 {
        let rows = cells / p.aspect;
        for x in from..to {
            let px = (x as f32 + 0.5) / w as f32;
            let u = (((a * px + b * py + c) * cells).floor() + 0.5) / cells;
            let v = (((d * px + e * py + f) * rows).floor() + 0.5) / rows;
            let o = &mut src[x * 4..x * 4 + 4];
            for t in &p.taps {
                add_sample(o, p, u + t.0, v + t.1, share);
            }
            if split.abs() > 0.00005 {
                let mut s = [0.0; 8];
                let (red, blue) = s.split_at_mut(4);
                add_sample(red, p, u + split, v, 1.0);
                add_sample(blue, p, u - split, v, 1.0);
                (o[0], o[2]) = (red[0], blue[2]);
            }
        }
    } else {
        for t in &p.taps {
            add_row(src, &mut l.between, p, w, py, *t, from, to, share);
        }
        if split.abs() > 0.00005 {
            let side = &mut l.side[..w * 4];
            for (channel, by) in [(0, split), (2, -split)] {
                side[from * 4..to * 4].fill(0.0);
                add_row(side, &mut l.between, p, w, py, (by, 0.0), from, to, 1.0);
                for (o, s) in src[from * 4..to * 4].chunks_exact_mut(4).zip(side[from * 4..to * 4].chunks_exact(4)) {
                    o[channel] = s[channel];
                }
            }
        }
    }

    if !p.plain {
        let m: &[f32; 12] = r[COLOR..COLOR + 12].try_into().unwrap();
        for s in src[from * 4..to * 4].chunks_exact_mut(4) {
            let q = |o: usize| (m[o] * s[0] + m[o + 1] * s[1] + m[o + 2] * s[2] + m[o + 3] * s[3]).max(0.0).min(s[3]);
            let c = [q(0), q(4), q(8)];
            s[..3].copy_from_slice(&c);
        }
    }
    let vignette = r[VIGNETTE];
    if vignette > 0.0005 {
        for x in from..to {
            let px = (x as f32 + 0.5) / w as f32;
            let (dx, dy) = (a * px + b * py + c - 0.5, d * px + e * py + f - 0.5);
            let t = clamp01(((dx * dx + dy * dy).sqrt() / 0.707_106_8 - 0.35) / 0.65);
            let k = 1.0 - vignette * (t * t * (3.0 - 2.0 * t));
            for s in &mut src[x * 4..x * 4 + 3] {
                *s *= k;
            }
        }
    }

    let line = l.line[from * 3..to * 3].chunks_exact_mut(3).zip(src[from * 4..to * 4].chunks_exact(4)).zip(&alpha[from..to]);
    match p.blend {
        1 => for ((o, s), a) in line { for k in 0..3 { o[k] = (o[k] + s[k] * a).min(1.0); } },
        2 => for ((o, s), a) in line { for k in 0..3 { o[k] = 1.0 - (1.0 - o[k]) * (1.0 - s[k] * a); } },
        3 => for ((o, s), a) in line { for k in 0..3 { o[k] *= s[k] * a + 1.0 - s[3] * a; } },
        _ => for ((o, s), a) in line { for k in 0..3 { o[k] = s[k] * a + o[k] * (1.0 - s[3] * a); } },
    }
}
