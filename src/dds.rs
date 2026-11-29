// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! BioWare DXT1 DDS with its whole mip chain, from a picture kept as [`Rgba`] (rows bottom first, as the game stores them). Its
//! own file so `scripts/real-skies.rs` can take it in as well.

use mg_image::Rgba;

/// Half the size (box filter), at least 1 x 1.
pub fn half(img: &Rgba) -> Rgba {
    let (w, h) = ((img.width / 2).max(1), (img.height / 2).max(1));
    let mut out = Rgba::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = img.pixel((x * 2 + dx).min(img.width - 1), (y * 2 + dy).min(img.height - 1));
                for k in 0..4 {
                    sum[k] += u32::from(p[k]);
                }
            }
            let i = ((y * w + x) * 4) as usize;
            for k in 0..4 {
                out.data[i + k] = ((sum[k] + 2) / 4) as u8;
            }
        }
    }
    out
}

fn pack565(c: [f32; 3]) -> u16 {
    let q = |v: f32, max: f32| (v.clamp(0.0, 255.0) * max / 255.0 + 0.5) as u16;
    (q(c[0], 31.0) << 11) | (q(c[1], 63.0) << 5) | q(c[2], 31.0)
}

fn unpack565(c: u16) -> [f32; 3] {
    let (r, g, b) = ((c >> 11) & 31, (c >> 5) & 63, c & 31);
    [(f32::from(r) * 255.0 / 31.0), (f32::from(g) * 255.0 / 63.0), (f32::from(b) * 255.0 / 31.0)]
}

/// One DXT1 block (4-colour mode): [`bounding_box`]'s, [`refine`]d.
pub(crate) fn dxt1_block(px: &[[f32; 3]; 16]) -> [u8; 8] {
    refine(px, bounding_box(px))
}

/// The block of the colour box's corners, inset a little, and its squared error.
fn bounding_box(px: &[[f32; 3]; 16]) -> ([u8; 8], f32) {
    let (mut lo, mut hi) = ([255f32; 3], [0f32; 3]);
    for p in px {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    // The box diagonal that follows the block's colours: flip channels that run against the brightest one.
    let mean: [f32; 3] = std::array::from_fn(|k| px.iter().map(|p| p[k]).sum::<f32>() / 16.0);
    let mut cov = [0f32; 3];
    let main = (0..3).max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b]))).expect("0..3 is not empty");
    for p in px {
        for k in 0..3 {
            cov[k] += (p[k] - mean[k]) * (p[main] - mean[main]);
        }
    }
    let (mut a, mut b) = (hi, lo);
    for k in 0..3 {
        if cov[k] < 0.0 {
            std::mem::swap(&mut a[k], &mut b[k]);
        }
    }
    for k in 0..3 {
        let inset = (a[k] - b[k]) / 16.0;
        a[k] -= inset;
        b[k] += inset;
    }
    with_endpoints(px, pack565(a), pack565(b))
}

/// A block's endpoints moved to fit its pixels better, after stb_dxt's refinement (Fabian Giesen, public domain): least squares
/// on the indices chosen (twice), then each 565 channel of each endpoint one step either way while that lowers the error. The
/// bounding box alone left gravel and other busy textures blocky: about 1 dB better on baked tiles, for about a tenth more of an
/// export's processor time (least squares alone: 0.9 dB, a fiftieth).
fn refine(px: &[[f32; 3]; 16], (mut best, mut err): ([u8; 8], f32)) -> [u8; 8] {
    for _ in 0..2 {
        let Some((a, b)) = least_squares(px, u32::from_le_bytes([best[4], best[5], best[6], best[7]])) else { break };
        let (block, e) = with_endpoints(px, a, b);
        if e >= err {
            break;
        }
        (best, err) = (block, e);
    }
    // (Each 565 field: its shift and its largest value.)
    const FIELDS: [(u16, u16); 3] = [(11, 31), (5, 63), (0, 31)];
    for _ in 0..4 {
        let ends = [u16::from_le_bytes([best[0], best[1]]), u16::from_le_bytes([best[2], best[3]])];
        let mut better = false;
        for which in 0..2 {
            for (shift, max) in FIELDS {
                for step in [-1i32, 1] {
                    let v = i32::from((ends[which] >> shift) & max) + step;
                    if !(0..=i32::from(max)).contains(&v) {
                        continue;
                    }
                    let mut e2 = ends;
                    e2[which] = (ends[which] & !(max << shift)) | ((v as u16) << shift);
                    let (block, e) = with_endpoints(px, e2[0], e2[1]);
                    if e < err {
                        (best, err, better) = (block, e, true);
                    }
                }
            }
        }
        if !better {
            break;
        }
    }
    best
}

/// The block of endpoints `c0` and `c1` (in 4-colour mode: the larger first), each pixel the nearest of their palette, and its
/// squared error.
fn with_endpoints(px: &[[f32; 3]; 16], c0: u16, c1: u16) -> ([u8; 8], f32) {
    let (c0, c1) = (c0.max(c1), c0.min(c1));
    let mut out = [0u8; 8];
    out[0..2].copy_from_slice(&c0.to_le_bytes());
    out[2..4].copy_from_slice(&c1.to_le_bytes());
    let (p0, p1) = (unpack565(c0), unpack565(c1));
    let pal: [[f32; 3]; 4] =
        [p0, p1, std::array::from_fn(|k| (2.0 * p0[k] + p1[k]) / 3.0), std::array::from_fn(|k| (p0[k] + 2.0 * p1[k]) / 3.0)];
    let d = |c: &[f32; 3], p: &[f32; 3]| (0..3).map(|k| (c[k] - p[k]).powi(2)).sum::<f32>();
    if c0 == c1 {
        // (Every index 0.)
        return (out, px.iter().map(|p| d(&p0, p)).sum());
    }
    let (mut bits, mut err) = (0u32, 0f32);
    for (i, p) in px.iter().enumerate() {
        let best = (0..4).min_by(|&x, &y| d(&pal[x], p).total_cmp(&d(&pal[y], p))).expect("0..4 is not empty");
        bits |= (best as u32) << (i * 2);
        err += d(&pal[best], p);
    }
    out[4..8].copy_from_slice(&bits.to_le_bytes());
    (out, err)
}

/// The endpoints (c0, c1) that fit the pixels best with these indices (least squares), quantized; None when every index
/// weighs the endpoints alike.
fn least_squares(px: &[[f32; 3]; 16], bits: u32) -> Option<(u16, u16)> {
    // (Index 0 is all c0, 1 all c1, 2 two thirds c0, 3 one third.)
    const W: [f32; 4] = [1.0, 0.0, 2.0 / 3.0, 1.0 / 3.0];
    let (mut aa, mut bb, mut ab, mut ax, mut bx) = (0f32, 0f32, 0f32, [0f32; 3], [0f32; 3]);
    for (i, p) in px.iter().enumerate() {
        let (w, v) = (W[((bits >> (i * 2)) & 3) as usize], 1.0 - W[((bits >> (i * 2)) & 3) as usize]);
        (aa, bb, ab) = (aa + w * w, bb + v * v, ab + w * v);
        for k in 0..3 {
            ax[k] += w * p[k];
            bx[k] += v * p[k];
        }
    }
    let det = aa * bb - ab * ab;
    (det.abs() > 1e-6).then(|| {
        (
            pack565(std::array::from_fn(|k| (ax[k] * bb - bx[k] * ab) / det)),
            pack565(std::array::from_fn(|k| (bx[k] * aa - ax[k] * ab) / det)),
        )
    })
}

fn dxt1(img: &Rgba) -> Vec<u8> {
    let (w, h) = (img.width, img.height);
    let mut out = Vec::with_capacity(((w as usize).div_ceil(4)) * ((h as usize).div_ceil(4)) * 8);
    for by in (0..h).step_by(4) {
        for bx in (0..w).step_by(4) {
            let px: [[f32; 3]; 16] = std::array::from_fn(|i| {
                let p = img.pixel((bx + i as u32 % 4).min(w - 1), (by + i as u32 / 4).min(h - 1));
                [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])]
            });
            out.extend(dxt1_block(&px));
        }
    }
    out
}

/// A BioWare DDS (3 channels, DXT1) with its whole mip chain.
pub fn dds(img: &Rgba) -> Vec<u8> {
    let top = dxt1(img);
    let mut out = Vec::new();
    out.extend(img.width.to_le_bytes());
    out.extend(img.height.to_le_bytes());
    out.extend(3u32.to_le_bytes());
    out.extend((top.len() as u32).to_le_bytes());
    out.extend(1f32.to_le_bytes());
    out.extend(&top);
    let mut level = img.clone();
    while level.width > 1 || level.height > 1 {
        level = half(&level);
        out.extend(dxt1(&level));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Blocks of busy ground (two colours, noise, some speckle), as on a baked gravel tile.
    fn busy_blocks() -> Vec<[[f32; 3]; 16]> {
        let mut seed = 0x1234_5678u32;
        let mut rnd = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        (0..500)
            .map(|_| {
                let (a, b) = ([rnd() * 255.0, rnd() * 255.0, rnd() * 255.0], [rnd() * 255.0, rnd() * 255.0, rnd() * 255.0]);
                std::array::from_fn(|_| {
                    let t = rnd();
                    std::array::from_fn(|k| (a[k] + (b[k] - a[k]) * t + (rnd() - 0.5) * 40.0).clamp(0.0, 255.0))
                })
            })
            .collect()
    }

    #[test]
    fn refining_never_loses_and_gains_on_busy_ground() {
        let (mut boxed, mut refined) = (0.0, 0.0);
        for px in busy_blocks() {
            let (b, e) = bounding_box(&px);
            let r = dxt1_block(&px);
            let (_, er) = with_endpoints(&px, u16::from_le_bytes([r[0], r[1]]), u16::from_le_bytes([r[2], r[3]]));
            assert!(er <= e, "refined {er} worse than the box's {e} ({b:?} -> {r:?})");
            (boxed, refined) = (boxed + e, refined + er);
        }
        assert!(refined < boxed * 0.9, "refined {refined} vs the box's {boxed}");
    }
}
