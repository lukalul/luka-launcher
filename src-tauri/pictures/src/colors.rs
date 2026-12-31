//! A video's own bytes to RGBA and back: BT.709 in limited range, one colour value for four pixels (yuv420p), row by
//! row on all processor threads. Colour values sit where H.264 puts them: on the left pixel of a pair, between two rows.

use rayon::prelude::*;

fn half(n: usize) -> usize {
    n.div_ceil(2)
}

/// Bytes of one picture.
pub fn size(w: usize, h: usize) -> usize {
    w * h + 2 * half(w) * half(h)
}

/// Runs a row function with the widest instructions this processor has; the result is the same bit for bit.
macro_rules! wide {
    ($name:ident, $body:ident, ($($a:ident: $t:ty),*)) => {
        #[inline]
        pub fn $name($($a: $t),*) {
            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx2")]
                unsafe fn with_avx2($($a: $t),*) {
                    $body($($a),*)
                }
                if is_x86_feature_detected!("avx2") {
                    return unsafe { with_avx2($($a),*) };
                }
            }
            $body($($a),*)
        }
    };
}
pub(super) use wide;

wide!(rgba_row, rgba_row_body, (out: &mut [u8], luma: &[u8], u: [&[u8]; 2], v: [&[u8]; 2], cu: &mut [f32], cv: &mut [f32]));

/// One row; u and v are the nearer and the farther colour row.
#[inline(always)]
fn rgba_row_body(out: &mut [u8], luma: &[u8], u: [&[u8]; 2], v: [&[u8]; 2], cu: &mut [f32], cv: &mut [f32]) {
    let w = luma.len();
    for (line, c) in [(&mut *cu, u), (&mut *cv, v)] {
        let n = half(w);
        let (near, far) = (&c[0][..n], &c[1][..n]);
        for i in 0..n {
            line[i * 2] = near[i] as f32 * 0.75 + far[i] as f32 * 0.25 - 128.0;
        }
        for i in 0..n {
            let next = line[((i + 1) * 2).min(n * 2 - 2)];
            line[i * 2 + 1] = (line[i * 2] + next) * 0.5;
        }
    }
    let (cu, cv) = (&cu[..w], &cv[..w]);
    for (x, o) in out.chunks_exact_mut(4).take(w).enumerate() {
        let y = (luma[x] as f32 - 16.0) * 1.164_383_6 + 0.5;
        // a cast from float to a byte keeps to 0..255 by itself
        o[0] = (y + 1.792_741_1 * cv[x]) as u8;
        o[1] = (y - 0.213_248_6 * cu[x] - 0.532_909_3 * cv[x]) as u8;
        o[2] = (y + 2.112_401_8 * cu[x]) as u8;
        o[3] = 255;
    }
}

pub fn to_rgba(w: usize, h: usize, yuv: &[u8]) -> Vec<u8> {
    let (cw, ch) = (half(w), half(h));
    let mut out = vec![0u8; w * h * 4];
    if yuv.len() < size(w, h) {
        return out;
    }
    let (luma, colour) = yuv.split_at(w * h);
    let (us, vs) = colour.split_at(cw * ch);
    out.par_chunks_mut(w * 4).enumerate().for_each_init(|| (vec![0f32; w + 2], vec![0f32; w + 2]), |(cu, cv), (y, o)| {
        let near = y / 2;
        let far = if y % 2 == 0 { near.saturating_sub(1) } else { (near + 1).min(ch - 1) };
        let line = |p: &[u8], r: usize| -> std::ops::Range<usize> { let _ = p; r * cw..(r + 1) * cw };
        rgba_row(o, &luma[y * w..(y + 1) * w], [&us[line(us, near)], &us[line(us, far)]], [&vs[line(vs, near)], &vs[line(vs, far)]], cu, cv);
    });
    out
}

wide!(yuv_rows, yuv_rows_body, (a: &[u8], b: &[u8], la: &mut [u8], lb: &mut [u8], u: &mut [u8], v: &mut [u8], sums: &mut [f32]));

/// Two rows of pixels to two rows of brightness and one of each colour.
#[inline(always)]
fn yuv_rows_body(a: &[u8], b: &[u8], la: &mut [u8], lb: &mut [u8], u: &mut [u8], v: &mut [u8], sums: &mut [f32]) {
    let w = la.len();
    for (row, luma) in [(a, la), (b, lb)] {
        for (p, l) in row.chunks_exact(4).zip(luma.iter_mut()) {
            *l = (16.5 + 0.182_585_9 * p[0] as f32 + 0.614_230_6 * p[1] as f32 + 0.062_007_1 * p[2] as f32) as u8;
        }
    }
    // both rows added up, then three neighbours with the pair's left pixel in the middle
    let (r, rest) = sums.split_at_mut(w);
    let (g, bl) = rest.split_at_mut(w);
    for (x, (p, q)) in a.chunks_exact(4).zip(b.chunks_exact(4)).take(w).enumerate() {
        r[x] = p[0] as f32 + q[0] as f32;
        g[x] = p[1] as f32 + q[1] as f32;
        bl[x] = p[2] as f32 + q[2] as f32;
    }
    let mid = |c: &[f32], x: usize| (c[x.saturating_sub(1)] + 2.0 * c[x] + c[(x + 1).min(w - 1)]) * 0.125;
    for i in 0..u.len().min(v.len()) {
        let x = i * 2;
        let (r, g, b) = (mid(r, x), mid(g, x), mid(bl, x));
        u[i] = (128.5 - 0.100_643_7 * r - 0.338_572 * g + 0.439_215_7 * b) as u8;
        v[i] = (128.5 + 0.439_215_7 * r - 0.398_942_2 * g - 0.040_273_5 * b) as u8;
    }
}

pub fn to_yuv(w: usize, h: usize, rgba: &[u8]) -> Vec<u8> {
    let (cw, ch) = (half(w), half(h));
    let mut out = vec![0u8; size(w, h)];
    let (luma, colour) = out.split_at_mut(w * h);
    let (us, vs) = colour.split_at_mut(cw * ch);
    luma.par_chunks_mut(w * 2).zip(us.par_chunks_mut(cw).zip(vs.par_chunks_mut(cw))).enumerate().for_each_init(|| (vec![0f32; w * 3], vec![0u8; w]), |(sums, spare), (i, (l, (u, v)))| {
        let row = |y: usize| &rgba[y * w * 4..(y + 1) * w * 4];
        let (a, b) = (row(i * 2), row((i * 2 + 1).min(h - 1)));
        let (la, lb) = l.split_at_mut(w);
        // the last row of an odd height stands for both
        yuv_rows(a, b, la, if lb.len() == w { lb } else { &mut spare[..] }, u, v, sums);
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_colors() {
        // white, black, and a red in limited range
        let yuv = |y: u8, u: u8, v: u8| [vec![y; 16], vec![u; 4], vec![v; 4]].concat();
        assert_eq!(&to_rgba(4, 4, &yuv(235, 128, 128))[..4], &[255, 255, 255, 255]);
        assert_eq!(&to_rgba(4, 4, &yuv(16, 128, 128))[..4], &[0, 0, 0, 255]);
        let red = to_yuv(4, 4, &[255, 0, 0, 255].repeat(16));
        assert_eq!((red[0], red[16], red[20]), (63, 102, 240));
    }

    #[test]
    fn there_and_back() {
        for (w, h) in [(64, 48), (31, 17)] {
            // smooth colours survive the smaller colour planes
            let px: Vec<u8> = (0..w * h).flat_map(|i| { let (x, y) = (i % w, i / w); [40 + x as u8 * 2, 60 + y as u8 * 3, 120 + (x + y) as u8, 255] }).collect();
            let back = to_rgba(w, h, &to_yuv(w, h, &px));
            let worst = px.iter().zip(&back).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(worst <= 5, "{w}x{h}: {worst}");
        }
    }
}
