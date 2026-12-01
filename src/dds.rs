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
            for (k, value) in sum.iter().copied().enumerate() {
                out.data[i + k] = ((value + 2) / 4) as u8;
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

/// The 16 pixels of each 4 x 4 block of `img`, in the file's order (the last row and column repeated past an odd size).
fn blocks(img: &Rgba) -> Vec<[[f32; 3]; 16]> {
    let (w, h) = (img.width, img.height);
    let mut out = Vec::with_capacity(((w as usize).div_ceil(4)) * ((h as usize).div_ceil(4)));
    for by in (0..h).step_by(4) {
        for bx in (0..w).step_by(4) {
            out.push(std::array::from_fn(|i| {
                let p = img.pixel((bx + i as u32 % 4).min(w - 1), (by + i as u32 / 4).min(h - 1));
                [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])]
            }));
        }
    }
    out
}

fn dxt1(img: &Rgba, smaller: bool) -> Vec<u8> {
    let px = blocks(img);
    let mut enc: Vec<[u8; 8]> = px.iter().map(dxt1_block).collect();
    if smaller {
        rdo(&mut enc, &px);
    }
    enc.concat()
}

/// A BioWare DDS (3 channels, DXT1) with its whole mip chain.
pub fn dds(img: &Rgba) -> Vec<u8> {
    dds_with(img, false)
}

/// [`dds`], and with `smaller` its blocks chosen to compress better ([`rdo`]): a smaller download, the same file size, a little
/// softer. Not for pictures stretched over the ground (shadow maps), where its 4 x 4 steps show.
pub fn dds_with(img: &Rgba, smaller: bool) -> Vec<u8> {
    let top = dxt1(img, smaller);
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
        out.extend(dxt1(&level, smaller));
    }
    out
}

/// A block's squared error against its pixels, decoded as the game does (4-colour mode when c0 > c1, else 3-colour).
fn block_error(px: &[[f32; 3]; 16], b: &[u8; 8]) -> f32 {
    let (c0, c1) = (u16::from_le_bytes([b[0], b[1]]), u16::from_le_bytes([b[2], b[3]]));
    let bits = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
    let (p0, p1) = (unpack565(c0), unpack565(c1));
    let pal: [[f32; 3]; 4] = if c0 > c1 {
        [p0, p1, std::array::from_fn(|k| (2.0 * p0[k] + p1[k]) / 3.0), std::array::from_fn(|k| (p0[k] + 2.0 * p1[k]) / 3.0)]
    } else {
        [p0, p1, std::array::from_fn(|k| (p0[k] + p1[k]) / 2.0), [0.0; 3]]
    };
    px.iter().enumerate().map(|(i, p)| (0..3).map(|k| (pal[((bits >> (i * 2)) & 3) as usize][k] - p[k]).powi(2)).sum::<f32>()).sum()
}

/// How much [`rdo`] trades quality for size: the error one bit saved is worth. 100 saved about a tenth of the showcase grassland's
/// download for about half the refined endpoints' gain in quality (200 a seventh, for all of it and more).
const RDO_LAMBDA: f32 = 100.0;

/// The blocks back [`rdo`] looks for one to repeat (zstd and deflate both reach far further).
const RDO_WINDOW: usize = 32;

/// Rate-distortion optimisation, after Rich Geldreich's (bc7enc_rdo's ERT): each block, in order, may take the bytes of one of
/// the [`RDO_WINDOW`] blocks before it, or its endpoints or its indices (the rest fitted again), when the error that adds is
/// worth the bits a compressor saves on the repeat ([`RDO_LAMBDA`]). Error counts up to 10 x more on smooth blocks, where it
/// shows most.
fn rdo(enc: &mut [[u8; 8]], px: &[[[f32; 3]; 16]]) {
    // (Bits, about: a literal byte 8, a match 16 for its offset and length, a match of the block before it 8.)
    const LIT: f32 = 8.0;
    const MATCH: f32 = 16.0;
    for i in 0..enc.len() {
        let p = &px[i];
        let mean: [f32; 3] = std::array::from_fn(|k| p.iter().map(|q| q[k]).sum::<f32>() / 16.0);
        let var = p.iter().map(|q| (0..3).map(|k| (q[k] - mean[k]).powi(2)).sum::<f32>()).sum::<f32>() / 48.0;
        let scale = 1.0 + 9.0 * (1.0 - var.sqrt() / 18.0).max(0.0);
        let mut best = enc[i];
        let mut best_cost = scale * block_error(p, &best) + RDO_LAMBDA * 8.0 * LIT;
        let mut consider = |cand: [u8; 8], bits: f32| {
            let cost = scale * block_error(p, &cand) + RDO_LAMBDA * bits;
            if cost < best_cost {
                (best, best_cost) = (cand, cost);
            }
        };
        for k in (i.saturating_sub(RDO_WINDOW)..i).rev() {
            let prev = enc[k];
            consider(prev, if k + 1 == i { LIT } else { MATCH });
            let (c0, c1) = (u16::from_le_bytes([prev[0], prev[1]]), u16::from_le_bytes([prev[2], prev[3]]));
            if c0 > c1 {
                consider(with_endpoints(p, c0, c1).0, MATCH + 4.0 * LIT);
            }
            let bits = u32::from_le_bytes([prev[4], prev[5], prev[6], prev[7]]);
            if let Some((a, b)) = least_squares(p, bits).filter(|(a, b)| a > b) {
                let mut cand = prev;
                cand[0..2].copy_from_slice(&a.to_le_bytes());
                cand[2..4].copy_from_slice(&b.to_le_bytes());
                consider(cand, MATCH + 4.0 * LIT);
            }
        }
        enc[i] = best;
    }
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

    /// A ground-like picture: two colours drifting across it, grain, and a few hard edges.
    fn ground(w: u32, h: u32) -> Rgba {
        let mut seed = 0x9e37_79b9u32;
        let mut rnd = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        let mut img = Rgba::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let t = (x as f32 / w as f32 * 3.0 + y as f32 / h as f32).sin() * 0.5 + 0.5;
                let stone = (x / 24 + y / 24) % 5 == 0;
                let base = if stone { [150.0, 140.0, 130.0] } else { [70.0 + 60.0 * t, 90.0 + 40.0 * t, 40.0 + 20.0 * t] };
                let grain = (rnd() - 0.5) * 30.0;
                let i = ((y * w + x) * 4) as usize;
                for (k, value) in base.iter().copied().enumerate() {
                    img.data[i + k] = (value + grain).clamp(0.0, 255.0) as u8;
                }
                img.data[i + 3] = 255;
            }
        }
        img
    }

    /// The top level's PSNR in dB (decoded as the game does).
    fn psnr(img: &Rgba, file: &[u8]) -> f64 {
        let sse: f64 =
            blocks(img).iter().enumerate().map(|(k, p)| f64::from(block_error(p, file[20 + k * 8..28 + k * 8].try_into().unwrap()))).sum();
        10.0 * (255.0f64.powi(2) * f64::from(img.width * img.height) * 3.0 / sse.max(1e-9)).log10()
    }

    #[test]
    fn off_writes_the_same_bytes_as_before() {
        use sha1::Digest;
        let img = ground(128, 96);
        assert_eq!(dds(&img), dds_with(&img, false));
        let hex: String = sha1::Sha1::digest(dds(&img)).iter().map(|b| format!("{b:02x}")).collect();
        // (The encoder before the smaller-download choice, #171's.)
        assert_eq!(hex, "9ce00da3f95052761e0caec3eb086667fee98fad");
    }

    #[test]
    fn smaller_compresses_better_and_keeps_most_of_the_quality() {
        let img = ground(256, 256);
        let (plain, small) = (dds(&img), dds_with(&img, true));
        assert_eq!(plain.len(), small.len(), "the same file size");
        let z = |d: &[u8]| mg_erf::compressedbuf::compress_at(d, *b"NSYC", 3).unwrap().len() as f64;
        let (zp, zs) = (z(&plain), z(&small));
        let (qp, qs) = (psnr(&img, &plain), psnr(&img, &small));
        // (On this picture: 17 % smaller compressed, 0.8 dB lower.)
        assert!(zs < zp * 0.9, "compressed {zs} vs {zp}");
        assert!(qs >= 37.0 && qs >= qp - 1.0, "PSNR {qs:.2} dB vs {qp:.2} dB");
    }
}
