//! Frosted glass for things Skyshot draws over a frozen screen: a small, strongly blurred copy of
//! the picture. KDE can only blur what is behind a window, and over the frozen screen that is our
//! own picture, so we blur it ourselves.
use crate::capture::Picture;

/// The picture shrunk by `factor` (averaging) and then box-blurred three times – soft like
/// A background blur. Small, so it's quick (a 4K screen takes a few milliseconds).
pub fn frosted(picture: &Picture, factor: u32, radius: usize) -> Picture {
    let small = shrink(picture, factor.max(1));
    let (w, h) = (small.width as usize, small.height as usize);
    let mut rgba = small.rgba;
    if w > 0 && h > 0 {
        let mut tmp = vec![0u8; rgba.len()];
        for _ in 0..3 {
            box_blur(&rgba, &mut tmp, w, h, radius, true);
            box_blur(&tmp, &mut rgba, w, h, radius, false);
        }
    }
    Picture { width: small.width, height: small.height, rgba }
}

fn shrink(p: &Picture, f: u32) -> Picture {
    let (w, h) = ((p.width / f).max(1), (p.height / f).max(1));
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for yy in (y * f)..((y + 1) * f).min(p.height) {
                let row = (yy * p.width) as usize * 4;
                for xx in (x * f)..((x + 1) * f).min(p.width) {
                    let i = row + xx as usize * 4;
                    for c in 0..4 {
                        sum[c] += p.rgba[i + c] as u32;
                    }
                    n += 1;
                }
            }
            for c in sum {
                out.push((c / n.max(1)) as u8);
            }
        }
    }
    Picture { width: w, height: h, rgba: out }
}

/// One pass of a box blur, along rows (`horizontal`) or columns. Edges repeat the last pixel.
fn box_blur(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let (len, lines) = if horizontal { (w, h) } else { (h, w) };
    let at = |line: usize, k: usize| if horizontal { (line * w + k) * 4 } else { (k * w + line) * 4 };
    let span = (2 * r + 1) as u32;
    for line in 0..lines {
        let mut sum = [0u32; 4];
        for k in 0..=2 * r {
            let i = at(line, k.saturating_sub(r).min(len - 1));
            for c in 0..4 {
                sum[c] += src[i + c] as u32;
            }
        }
        for k in 0..len {
            let o = at(line, k);
            for c in 0..4 {
                dst[o + c] = (sum[c] / span) as u8;
            }
            let add = at(line, (k + r + 1).min(len - 1));
            let sub = at(line, k.saturating_sub(r));
            for c in 0..4 {
                sum[c] = sum[c] + src[add + c] as u32 - src[sub + c] as u32;
            }
        }
    }
}
