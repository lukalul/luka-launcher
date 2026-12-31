//! The exporter's pixels: video frames, their colours, and the layers of one frame put together. A crate of its own so
//! that only this is built for speed (`[profile.release.package.pictures]`), the launcher itself for size.

mod colors;
mod draw;

pub use colors::size;
use rayon::prelude::*;
use std::sync::{Arc, OnceLock};

/// Numbers per layer and frame; `src/editor/lib/frame.ts` writes them in this order.
/// The first one is the source time in seconds.
pub const ROW: usize = 28;
pub(crate) const UV: usize = 1; // six numbers: output position (0..1) to source position (0..1)
pub(crate) const OPACITY: usize = 7;
pub(crate) const COLOR: usize = 8; // twelve numbers: three rows of a 3x4 matrix
pub(crate) const SPLIT: usize = 20;
pub(crate) const BLUR: usize = 21;
pub(crate) const PIXELATE: usize = 22;
pub(crate) const VIGNETTE: usize = 23;
pub(crate) const MASK: usize = 24;
pub(crate) const MASK_AT: usize = 25;
pub(crate) const BLEND: usize = 26;

pub struct Picture {
    pub w: usize,
    pub h: usize,
    /// premultiplied RGBA; for a video's picture worked out when something is drawn with it
    px: OnceLock<Vec<u8>>,
    /// a video's own bytes: BT.709 in limited range, one colour value for four pixels, plane after plane
    yuv: Option<Vec<u8>>,
}

impl Picture {
    pub fn new(w: usize, h: usize, px: Vec<u8>) -> Picture {
        Picture { w, h, px: OnceLock::from(px), yuv: None }
    }

    pub fn of_video(w: usize, h: usize, yuv: Vec<u8>) -> Picture {
        Picture { w, h, px: OnceLock::new(), yuv: Some(yuv) }
    }

    pub fn rgba(&self) -> &[u8] {
        self.px.get_or_init(|| colors::to_rgba(self.w, self.h, self.yuv.as_deref().unwrap_or_default()))
    }

    /// The bytes the encoder is fed with.
    pub fn encoder(&self) -> std::borrow::Cow<'_, [u8]> {
        match &self.yuv {
            Some(y) => y.into(),
            None => colors::to_yuv(self.w, self.h, self.rgba()).into(),
        }
    }
}

pub(crate) fn plain_color(r: &[f32; ROW]) -> bool {
    const SAME: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    r[COLOR..COLOR + 12].iter().zip(SAME).all(|(a, b)| (a - b).abs() < 1e-4)
}

/// Puts the layers of one frame on top of each other on black.
pub fn compose(w: usize, h: usize, layers: &[(Arc<Picture>, [f32; ROW])]) -> Arc<Picture> {
    // only one picture that already is the frame: nothing to compute
    if let [(p, r)] = layers {
        let straight = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0].iter().zip(&r[UV..UV + 6]).all(|(a, b)| (a - b).abs() < 1e-5);
        if p.w == w && p.h == h && straight && r[OPACITY] > 0.9995 && plain_color(r) && r[SPLIT..].iter().all(|v| v.abs() < 1e-5) && (p.yuv.is_some() || p.rgba()[3] == 255) {
            return p.clone();
        }
    }
    let layers: Vec<draw::Layer> = layers.iter().filter(|(_, r)| r[OPACITY] > 0.0005).map(|(p, r)| draw::Layer::new(w, h, p, r)).collect();
    let mut px = vec![0u8; w * h * 4];
    px.par_chunks_mut(w * 4).enumerate().for_each_init(|| draw::Lines::new(w), |lines, (y, out)| draw::row(lines, h, y, &layers, out));
    Arc::new(Picture::new(w, h, px))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn row() -> [f32; ROW] {
        let mut r = [0.0; ROW];
        (r[1], r[5], r[OPACITY], r[8], r[13], r[18]) = (1.0, 1.0, 1.0, 1.0, 1.0, 1.0);
        r
    }

    fn flat(w: usize, h: usize, c: [u8; 4]) -> Arc<Picture> {
        Arc::new(Picture::new(w, h, c.repeat(w * h)))
    }

    #[test]
    fn a_plain_layer_is_the_frame_itself() {
        let p = flat(8, 4, [10, 20, 30, 255]);
        assert!(Arc::ptr_eq(&compose(8, 4, &[(p.clone(), row())]), &p));
        // the long way gives the same picture
        let mut r = row();
        r[OPACITY] = 0.999;
        let q = compose(8, 4, &[(p.clone(), r)]);
        assert!(q.rgba().iter().zip(p.rgba()).all(|(a, b)| a.abs_diff(*b) <= 1));
    }

    #[test]
    fn a_crossfade_is_half_of_both() {
        let mut r = row();
        r[OPACITY] = 0.5;
        let q = compose(4, 4, &[(flat(4, 4, [200, 0, 0, 255]), row()), (flat(4, 4, [0, 100, 0, 255]), r)]);
        assert_eq!(&q.rgba()[..3], &[100, 50, 0]);
    }

    #[test]
    fn a_wipe_covers_from_the_left() {
        let mut r = row();
        (r[MASK], r[MASK_AT]) = (1.0, 0.5);
        let q = compose(100, 2, &[(flat(4, 4, [255, 255, 255, 255]), r)]);
        assert_eq!((q.rgba()[10 * 4], q.rgba()[90 * 4]), (255, 0));
    }

    /// The shader's formulas one pixel after another, as a reference for the quick way.
    fn slowly(w: usize, h: usize, layers: &[(Arc<Picture>, [f32; ROW])]) -> Arc<Picture> {
        let mut px = vec![0u8; w * h * 4];
        px.par_chunks_mut(w * 4).enumerate().for_each(|(y, out)| {
            let mut line = vec![0f32; w * 3];
            for (p, r) in layers {
                draw_row(&mut line, w, h, y, p, r);
            }
            for (o, c) in out.chunks_exact_mut(4).zip(line.chunks_exact(3)) {
                o[0] = (c[0] * 255.0 + 0.5) as u8;
                o[1] = (c[1] * 255.0 + 0.5) as u8;
                o[2] = (c[2] * 255.0 + 0.5) as u8;
                o[3] = 255;
            }
        });
        Arc::new(Picture::new(w, h, px))
    }

    const TAPS: usize = 24;

    #[inline(always)]
    fn sample(p: &Picture, u: f32, v: f32) -> [f32; 4] {
        let x = (u * p.w as f32 - 0.5).clamp(0.0, p.w as f32 - 1.0);
        let y = (v * p.h as f32 - 0.5).clamp(0.0, p.h as f32 - 1.0);
        let (x0, y0) = (x as usize, y as usize);
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let (x1, y1) = ((x0 + 1).min(p.w - 1), (y0 + 1).min(p.h - 1));
        let at = |x: usize, y: usize| -> &[u8] { let i = (y * p.w + x) * 4; &p.rgba()[i..i + 4] };
        let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
        let (wa, wb, wc, wd) = ((1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy);
        let mut o = [0.0; 4];
        for k in 0..4 {
            o[k] = (a[k] as f32 * wa + b[k] as f32 * wb + c[k] as f32 * wc + d[k] as f32 * wd) * (1.0 / 255.0);
        }
        o
    }

    fn smooth(a: f32, b: f32, x: f32) -> f32 {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// How much of a layer the transition shows at this place of the frame (same formulas as the page's shader).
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

    fn draw_row(line: &mut [f32], w: usize, h: usize, y: usize, p: &Picture, r: &[f32; ROW]) {
        let opacity = r[OPACITY];
        if opacity <= 0.0005 {
            return;
        }
        let (wf, hf) = (w as f32, h as f32);
        let py = (y as f32 + 0.5) / hf;
        let [a, b, c, d, e, f] = [r[UV], r[UV + 1], r[UV + 2], r[UV + 3], r[UV + 4], r[UV + 5]];
        // how far one output pixel reaches in the source, for smooth edges
        let du = (a.abs() / wf + b.abs() / hf).max(1e-6);
        let dv = (d.abs() / wf + e.abs() / hf).max(1e-6);
        let m: &[f32] = &r[COLOR..COLOR + 12];
        let plain = plain_color(r);
        let (split, blur, cells, vignette, kind, at, blend) = (r[SPLIT], r[BLUR], r[PIXELATE], r[VIGNETTE], r[MASK] as i32, r[MASK_AT], r[BLEND] as i32);
        let aspect = p.w as f32 / p.h as f32;
        for x in 0..w {
            let px = (x as f32 + 0.5) / wf;
            let (mut u, mut v) = (a * px + b * py + c, d * px + e * py + f);
            let cover = ((u.min(1.0 - u) / du + 0.5).clamp(0.0, 1.0)) * ((v.min(1.0 - v) / dv + 0.5).clamp(0.0, 1.0));
            if cover <= 0.0 {
                continue;
            }
            let mut alpha = opacity * cover;
            if kind != 0 {
                alpha *= mask(kind, at, px, py, wf / hf);
                if alpha <= 0.0 {
                    continue;
                }
            }
            let (u0, v0) = (u, v);
            if cells > 0.5 {
                let rows = cells / aspect;
                u = ((u * cells).floor() + 0.5) / cells;
                v = ((v * rows).floor() + 0.5) / rows;
            }
            let mut s = if blur > 0.0005 {
                let mut sum = [0.0f32; 4];
                for i in 0..TAPS {
                    let rad = blur * ((i as f32 + 0.5) / TAPS as f32).sqrt();
                    let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
                    let q = sample(p, u + rad * cos / aspect, v + rad * sin);
                    for k in 0..4 {
                        sum[k] += q[k];
                    }
                }
                sum.map(|x| x / TAPS as f32)
            } else {
                sample(p, u, v)
            };
            if split.abs() > 0.00005 {
                s[0] = sample(p, u + split, v)[0];
                s[2] = sample(p, u - split, v)[2];
            }
            let mut col = if plain { [s[0], s[1], s[2]] } else {
                let q = |o: usize| (m[o] * s[0] + m[o + 1] * s[1] + m[o + 2] * s[2] + m[o + 3] * s[3]).clamp(0.0, s[3]);
                [q(0), q(4), q(8)]
            };
            if vignette > 0.0005 {
                let (dx, dy) = (u0 - 0.5, v0 - 0.5);
                let k = 1.0 - vignette * smooth(0.35, 1.0, (dx * dx + dy * dy).sqrt() / 0.707_106_8);
                col = col.map(|x| x * k);
            }
            let sa = s[3] * alpha;
            let o = &mut line[x * 3..x * 3 + 3];
            for k in 0..3 {
                let c = col[k] * alpha;
                o[k] = match blend {
                    1 => (o[k] + c).min(1.0),
                    2 => 1.0 - (1.0 - o[k]) * (1.0 - c),
                    3 => o[k] * (c + 1.0 - sa),
                    _ => c + o[k] * (1.0 - sa),
                };
            }
        }
    }

    fn compare(w: usize, h: usize, told: bool) {
        let noise = |w: usize, h: usize| Arc::new(Picture::new(w, h, (0..w * h).flat_map(|i| { let n = (i as u32).wrapping_mul(2654435761) >> 8; let (x, y) = (i % w, i / w); [(x / 7 + y / 3) as u8, (n & 63) as u8 + 90, (y / 2) as u8, 255] }).collect()));
        let (p, small) = (noise(w, h), noise(w * 2 / 3, h * 2 / 3));
        let set = |f: &dyn Fn(&mut [f32; ROW])| { let mut r = row(); r[OPACITY] = 0.999; f(&mut r); r };
        let color = |r: &mut [f32; ROW]| { (r[COLOR], r[COLOR + 1], r[COLOR + 5], r[COLOR + 7]) = (1.3, -0.2, 0.9, 0.05); };
        let cases: Vec<(&str, Vec<(Arc<Picture>, [f32; ROW])>)> = vec![
            ("fade", vec![(p.clone(), row()), (p.clone(), set(&|r| r[OPACITY] = 0.4))]),
            ("color", vec![(p.clone(), set(&color))]),
            ("blur", vec![(p.clone(), set(&|r| r[BLUR] = 0.012))]),
            ("blur color vignette split", vec![(p.clone(), set(&|r| { color(r); r[BLUR] = 0.03; r[VIGNETTE] = 0.7; r[SPLIT] = 0.01; }))]),
            ("scaled blur", vec![(small.clone(), set(&|r| r[BLUR] = 0.012))]),
            ("scaled", vec![(small.clone(), set(&|_| {}))]),
            ("turned", vec![(p.clone(), set(&|r| { (r[UV], r[UV + 1], r[UV + 2]) = (0.9, 0.3, -0.1); (r[UV + 3], r[UV + 4], r[UV + 5]) = (-0.4, 0.95, 0.1); }))]),
            ("moved", vec![(small.clone(), row()), (p.clone(), set(&|r| { r[UV + 2] = 0.1234; r[UV + 5] = -0.0567; }))]),
            ("pixels", vec![(p.clone(), set(&|r| r[PIXELATE] = 60.0))]),
            ("wipe", vec![(p.clone(), row()), (small.clone(), set(&|r| { r[MASK] = 5.0; r[MASK_AT] = 0.5; }))]),
            ("blends", vec![(p.clone(), row()), (p.clone(), set(&|r| { r[BLEND] = 1.0; r[OPACITY] = 0.3; })), (p.clone(), set(&|r| { r[BLEND] = 2.0; r[OPACITY] = 0.3; })), (p.clone(), set(&|r| { r[BLEND] = 3.0; r[OPACITY] = 0.3; }))]),
        ];
        for (name, layers) in cases {
            let a = Instant::now();
            let want = slowly(w, h, &layers);
            let b = Instant::now();
            let got = compose(w, h, &layers);
            let c = Instant::now();
            let worst = want.rgba().iter().zip(got.rgba()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            if told {
                println!("{name:28} reference {:7.1} ms   compose {:6.1} ms   worst difference {worst}", (b - a).as_secs_f64() * 1e3, (c - b).as_secs_f64() * 1e3);
            }
            assert!(worst <= 2, "{name}: {worst}");
        }
    }

    #[test]
    fn the_quick_way_draws_the_same() {
        compare(480, 270, false);
    }

    /// `cargo test --release -p pictures -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn times_in_1080p() {
        compare(1920, 1080, true);
    }
}
