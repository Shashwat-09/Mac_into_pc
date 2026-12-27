//! Soft shadows and blur, by the processor.

/// The grey of the shadow of a rounded box, only outside of the box, as nine pieces: four corners, four edges that are drawn as long as needed, and the middle.
pub struct Shade {
    pub w: u32, pub h: u32, pub bits: Vec<u8>,
    /// Size of a corner piece. Between two of them lies one row or column that can be made longer.
    pub cx: u32, pub cy: u32,
    /// So far the picture reaches out over the box.
    pub out: i32,
}
/// All in whole or broken pixels. `w`, `h`: the box; `sigma`: half of the blur of css; `dy` down, `grow` larger on each side.
pub fn shade(w: u32, h: u32, radius: f32, sigma: f32, dy: f32, grow: f32) -> Shade {
    let reach = (sigma * 2.7).ceil().max(1.); // beyond it is less than one step of 255
    let out = (reach + grow.max(0.) + dy.abs()).ceil() as i32;
    // From here on toward the middle nothing changes any more.
    let corner = (out as f32 + (radius + grow.max(0.)).max(radius) + reach + dy.abs() + 1.).ceil() as u32;
    let (bw, bh) = (w.min(2 * (corner - out as u32) + 1), h.min(2 * (corner - out as u32) + 1));
    let (pw, ph) = (bw + 2 * out as u32, bh + 2 * out as u32);
    let o = out as f32;
    let mut a = vec![0f32; (pw * ph) as usize];
    let (sw, sh) = (bw as f32 + 2. * grow, bh as f32 + 2. * grow);
    if sw > 0. && sh > 0. {
        let r = if radius > 0. { (radius + grow).max(0.) } else { 0. };
        cover(&mut a, pw, ph, o - grow, o - grow + dy, sw, sh, r);
        soften(&mut a, pw as usize, ph as usize, sigma);
    }
    let mut hole = vec![0f32; a.len()];
    cover(&mut hole, pw, ph, o, o, bw as f32, bh as f32, radius);
    let bits = a.iter().zip(&hole).map(|(a, h)| (a * (1. - h) * 255. + 0.5) as u8).collect();
    Shade { w: pw, h: ph, bits, cx: (pw - 1) / 2, cy: (ph - 1) / 2, out }
}
/// How much of every pixel a rounded box covers.
#[allow(clippy::too_many_arguments)]
fn cover(to: &mut [f32], w: u32, h: u32, x: f32, y: f32, bw: f32, bh: f32, r: f32) {
    let r = r.min(bw / 2.).min(bh / 2.);
    let (cx, cy) = (x + bw / 2., y + bh / 2.);
    for (j, row) in to.chunks_exact_mut(w as usize).enumerate().take(h as usize) {
        for (i, v) in row.iter_mut().enumerate() {
            let (px, py) = ((i as f32 + 0.5 - cx).abs() - (bw / 2. - r), (j as f32 + 0.5 - cy).abs() - (bh / 2. - r));
            *v = if px > 0. && py > 0. && r > 0. { (r + 0.5 - (px * px + py * py).sqrt()).clamp(0., 1.) } else { (r + 0.5 - px).clamp(0., 1.) * (r + 0.5 - py).clamp(0., 1.) };
        }
    }
}
/// A Gauss curve; outside there is nothing. The large soft shadows of sheets have to be there with the first picture.
fn soften(a: &mut [f32], w: usize, h: usize, sigma: f32) { if sigma >= 4. { soften_wide(a, w, h, sigma) } else if sigma >= 0.05 { soften_true(a, w, h, sigma) } }
fn soften_true(a: &mut [f32], w: usize, h: usize, sigma: f32) {
    let n = (sigma * 3.).ceil() as usize;
    let mut k: Vec<f32> = (0..=n).map(|i| (-((i * i) as f32) / (2. * sigma * sigma)).exp()).collect();
    let sum = k[0] + 2. * k[1..].iter().sum::<f32>();
    k.iter_mut().for_each(|v| *v /= sum);
    let mut line = vec![0f32; w.max(h) + 2 * n];
    let mut one = |get: &dyn Fn(usize) -> usize, len: usize, a: &mut [f32]| {
        line.iter_mut().for_each(|v| *v = 0.);
        for i in 0..len { line[n + i] = a[get(i)]; }
        for i in 0..len {
            let c = n + i;
            let mut s = line[c] * k[0];
            for (j, kj) in k.iter().enumerate().skip(1) { s += (line[c - j] + line[c + j]) * kj; }
            a[get(i)] = s;
        }
    };
    for y in 0..h { one(&|i| y * w + i, w, a); }
    for x in 0..w { one(&|i| i * w + x, h, a); }
}

/// Wide curves by eight boxes with soft ends, each a running sum: how wide the curve is costs nothing.
fn soften_wide(a: &mut [f32], w: usize, h: usize, sigma: f32) {
    const TIMES: usize = 8;
    // A box of 2r + 1 whole pixels and a share of the next one on both sides, so that all of them together spread by exactly sigma.
    let v = sigma * sigma / TIMES as f32;
    let r = (0.5 * ((12. * v + 1.).sqrt() - 1.)) as usize;
    let rf = r as f32;
    let share = (2. * rf + 1.) * (rf * (rf + 1.) - 3. * v) / (6. * (v - (rf + 1.) * (rf + 1.)));
    let one = 1. / (2. * rf + 1. + 2. * share);
    let room = r + 1;
    let (mut line, mut to) = (vec![0f32; w.max(h) + 2 * room], vec![0f32; w.max(h)]);
    let mut run = |a: &mut [f32], from: usize, step: usize, len: usize| {
        for i in 0..len { to[i] = a[from + i * step]; }
        if to[..len].iter().all(|v| *v == 0.) { return; }
        for _ in 0..TIMES {
            line[room..room + len].copy_from_slice(&to[..len]);
            line[room + len..].fill(0.);
            let mut sum: f64 = line[..2 * r + 1].iter().map(|v| *v as f64).sum(); // the box around the pixel before the first
            for i in 0..len {
                sum += (line[i + 2 * r + 1] - line[i]) as f64;
                to[i] = (sum as f32 + share * (line[i] + line[i + 2 * r + 2])) * one;
            }
        }
        for i in 0..len { a[from + i * step] = to[i]; }
    };
    for y in 0..h { run(a, y * w, 1, w); }
    for x in 0..w { run(a, x, w, h); }
}

/// Blur of a picture (or, with `n` 1, of a mask) by three boxes, nearly the same as a Gauss curve. With `edge` the picture goes on beyond its edge,
/// else there is nothing.
pub fn blur(bits: &mut [u8], w: usize, h: usize, n: usize, sigma: f32, edge: bool) {
    if sigma < 0.3 || w == 0 || h == 0 { return; }
    // Three widths whose sum has the wanted spread.
    let ideal = (12. * sigma * sigma / 3. + 1.).sqrt();
    let mut low = ideal.floor() as i32;
    if low % 2 == 0 { low -= 1; }
    let few = ((12. * sigma * sigma - (3 * low * low + 12 * low + 9) as f32) / (-4 * low - 4) as f32).round() as i32;
    let mut line = vec![0u8; w.max(h) * n];
    for i in 0..3 {
        let r = ((if i < few { low } else { low + 2 }) / 2) as usize;
        if r == 0 { continue; }
        for y in 0..h { run(bits, y * w * n, n, w, n, r, edge, &mut line); }
        for x in 0..w { run(bits, x * n, w * n, h, n, r, edge, &mut line); }
    }
}
/// One line of `len` pixels, `step` bytes from one to the next.
#[allow(clippy::too_many_arguments)]
fn run(b: &mut [u8], from: usize, step: usize, len: usize, n: usize, r: usize, edge: bool, line: &mut [u8]) {
    let wide = (2 * r + 1) as u32;
    let mul = (1u64 << 32) / wide as u64 + 1;
    for i in 0..len { line[i * n..i * n + n].copy_from_slice(&b[from + i * step..from + i * step + n]); }
    for c in 0..n {
        let at = |i: isize| -> u32 {
            if i >= 0 && i < len as isize { line[i as usize * n + c] as u32 } else if !edge { 0 } else { line[(if i < 0 { 0 } else { len - 1 }) * n + c] as u32 }
        };
        let mut sum: u32 = (-(r as isize)..=r as isize).map(at).sum();
        for i in 0..len {
            b[from + i * step + c] = (((sum + wide / 2) as u64 * mul) >> 32).min(255) as u8;
            sum = sum + at(i as isize + r as isize + 1) - at(i as isize - r as isize);
        }
    }
}

/// Another size: every new pixel is the weighted sum of the old ones around it (Catmull-Rom, spread out when it becomes smaller).
pub fn resize(bits: &[u8], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u8> {
    fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
        let k = from as f32 / to as f32;
        let wide = k.max(1.);
        (0..to).map(|i| {
            let mid = (i as f32 + 0.5) * k - 0.5;
            let (a, b) = (((mid - 2. * wide).ceil().max(0.)) as usize, ((mid + 2. * wide).floor() as usize).min(from - 1));
            let mut all: Vec<f32> = (a..=b).map(|j| {
                let x = ((j as f32 - mid) / wide).abs();
                if x < 1. { 1.5 * x * x * x - 2.5 * x * x + 1. } else if x < 2. { -0.5 * x * x * x + 2.5 * x * x - 4. * x + 2. } else { 0. }
            }).collect();
            let sum: f32 = all.iter().sum();
            all.iter_mut().for_each(|v| *v /= sum);
            (a, all)
        }).collect()
    }
    if w == 0 || h == 0 || nw == 0 || nh == 0 { return vec![]; }
    let (across, down) = (weights(w, nw), weights(h, nh));
    let mut mid = vec![0f32; nw * h * 4];
    for y in 0..h {
        let row = &bits[y * w * 4..(y + 1) * w * 4];
        for (x, (from, ws)) in across.iter().enumerate() {
            let mut s = [0f32; 4];
            for (j, k) in ws.iter().enumerate() { for c in 0..4 { s[c] += row[(from + j) * 4 + c] as f32 * k; } }
            mid[(y * nw + x) * 4..][..4].copy_from_slice(&s);
        }
    }
    let mut out = vec![0u8; nw * nh * 4];
    for (y, (from, ws)) in down.iter().enumerate() {
        for x in 0..nw {
            let mut s = [0f32; 4];
            for (j, k) in ws.iter().enumerate() { let p = &mid[((from + j) * nw + x) * 4..][..4]; for c in 0..4 { s[c] += p[c] * k; } }
            let a = s[3].round().clamp(0., 255.);
            let o = &mut out[(y * nw + x) * 4..][..4];
            for c in 0..3 { o[c] = s[c].round().clamp(0., a) as u8; } // multiplied colours are never more than the alpha
            o[3] = a as u8;
        }
    }
    out
}
/// Half the size, each pixel the mean of four.
pub fn half(bits: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        let (a, b) = (y * 2, (y * 2 + 1).min(h - 1));
        for x in 0..nw {
            let (l, r) = (x * 2, (x * 2 + 1).min(w - 1));
            for c in 0..4 {
                let at = |x: usize, y: usize| bits[(y * w + x) * 4 + c] as u32;
                out[(y * nw + x) * 4 + c] = ((at(l, a) + at(r, a) + at(l, b) + at(r, b) + 2) / 4) as u8;
            }
        }
    }
    (out, nw, nh)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_shadow_is_only_outside_and_even_on_all_sides() {
        let s = shade(200, 100, 12., 9., 0., 0.);
        let at = |x: u32, y: u32| s.bits[(y * s.w + x) as usize];
        assert_eq!(at(s.w / 2, s.h / 2), 0, "nothing under the box");
        let o = s.out as u32;
        // Right beside the edge half of the light is gone.
        assert!((at(o - 1, s.h / 2) as i32 - 122).abs() < 6, "{}", at(o - 1, s.h / 2));
        assert!(at(0, s.h / 2) <= 1 && at(0, 0) == 0);
        for (x, y) in [(3, 40), (o, 5), (10, 10)] { assert_eq!(at(x, y), at(s.w - 1 - x, y)); assert_eq!(at(x, y), at(x, s.h - 1 - y)); }
        // The middle row and column can be made longer: beside them everything is the same.
        for y in 0..s.h { assert_eq!(at(s.cx, y), at(s.cx + 1, y)); }
    }
    #[test]
    fn the_quick_curve_is_the_true_one() {
        for sigma in [4., 5.25, 10.5, 22.5] {
            let (w, h) = (150, 130);
            let mut a = vec![0f32; w * h];
            cover(&mut a, w as u32, h as u32, 40., 35., 70., 60., 18.);
            let mut b = a.clone();
            soften_true(&mut a, w, h, sigma);
            soften_wide(&mut b, w, h, sigma);
            let most = a.iter().zip(&b).map(|(a, b)| (a - b).abs() * 255.).fold(0., f32::max);
            assert!(most < 3., "sigma {sigma}: {most} of 255"); // at full black; our shadows have less than half of it
        }
    }
    #[test]
    fn blur_keeps_the_light() {
        let mut b = vec![0u8; 61 * 61];
        b[30 * 61 + 30] = 255; b[30 * 61 + 31] = 255; b[31 * 61 + 30] = 255; b[31 * 61 + 31] = 255;
        blur(&mut b, 61, 61, 1, 2., false);
        let sum: u32 = b.iter().map(|v| *v as u32).sum();
        assert!((900..1150).contains(&sum), "{sum}");
        let mut flat = vec![200u8; 40 * 30 * 4];
        blur(&mut flat, 40, 30, 4, 7., true);
        assert!(flat.iter().all(|v| *v == 200), "an even picture stays as it is up to its edge");
    }
    #[test]
    fn another_size_keeps_an_even_picture() {
        let p = vec![120u8; 37 * 21 * 4];
        assert!(resize(&p, 37, 21, 90, 10).iter().all(|v| *v == 120));
        let (h, w, t) = half(&p, 37, 21);
        assert_eq!((w, t), (18, 10));
        assert!(h.iter().all(|v| *v == 120));
    }
}
