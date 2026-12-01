// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! The painted textures: the palette and decals a tile model takes, its baked texture, its minimap picture and its shadow
//! map.

use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::Result;

use super::{TILE, WALKABLE_NZ, entrance, height, in_void, soft, tile_name, tiles_x, tiles_y};
use crate::{heightmap, models, objects, paint, shade};

mod kept;

/// The texture an entrance's hood takes: the editor paints its walls with
/// rock (the palette's rockCliff), else the palette's first texture.
pub(super) fn entrance_rock(p: &Painter) -> u8 {
    p.hm.palette.iter().position(|id| id == "rockCliff").unwrap_or(0) as u8
}

/// The loaded terrain's painted textures, for tile models, baked textures and minimaps.
pub(super) struct Painter {
    /// The terrain it paints, held so a reload during the export can't change it halfway.
    pub(super) hm: std::sync::Arc<heightmap::Heightmap>,
    /// By palette index.
    pub(super) textures: Vec<paint::Texture>,
    /// Imported things' ground patches where they stand now, by tile.
    decals: HashMap<(usize, usize), Vec<std::sync::Arc<Decal>>>,
    /// Each library texture's digest (by palette index; worked out when first needed), for the bake cache.
    digests: Vec<std::sync::OnceLock<[u8; 20]>>,
    /// The paint smoothed: where textures meet, and how (soft.rs).
    soft: soft::Soft,
    /// By palette index: what soft.rs needs of each texture.
    looks: Vec<soft::Look>,
    /// Tiles of several library textures drawn by the blend shader, not baked (the area's `ground`).
    blended: bool,
}

/// A ground patch laid where its object stands: its picture over `rect` (metres about the object's origin), turned and scaled with it.
struct Decal {
    x: f32,
    y: f32,
    cos: f32,
    sin: f32,
    scale: f32,
    rect: [f32; 4],
    image: std::sync::Arc<mg_image::Rgba>,
    /// The picture's digest ([`digest`]), for the bake cache.
    image_digest: [u8; 20],
}

impl Decal {
    /// Its colour and alpha (0..1) at area point (x, y), if it covers it.
    fn at(&self, x: f32, y: f32) -> Option<([f32; 3], f32)> {
        let (dx, dy) = ((x - self.x) / self.scale, (y - self.y) / self.scale);
        let (u, v) = (self.cos * dx + self.sin * dy, -self.sin * dx + self.cos * dy);
        let [x0, y0, x1, y1] = self.rect;
        if u < x0 || u >= x1 || v < y0 || v >= y1 {
            return None;
        }
        let img = &self.image;
        let (i, j) = ((((u - x0) / (x1 - x0)) * img.width as f32) as usize, (((v - y0) / (y1 - y0)) * img.height as f32) as usize);
        let k = (j.min(img.height as usize - 1) * img.width as usize + i.min(img.width as usize - 1)) * 4;
        let a = f32::from(img.data[k + 3]) / 255.0;
        (a > 0.0).then(|| ([f32::from(img.data[k]) / 255.0, f32::from(img.data[k + 1]) / 255.0, f32::from(img.data[k + 2]) / 255.0], a))
    }
}

impl Painter {
    /// None when the terrain isn't painted.
    pub(super) fn load() -> Result<Option<Painter>> {
        let Some(hm) = heightmap::current().filter(|h| h.painted()) else { return Ok(None) };
        let lib = paint::load_library(&hm.palette)?;
        let textures: Vec<paint::Texture> = hm.palette.iter().map(|id| lib[id].clone()).collect();
        // Imported things' ground patches, bucketed by the tiles they cover.
        let mut decals: HashMap<(usize, usize), Vec<std::sync::Arc<Decal>>> = HashMap::new();
        let mut images: HashMap<PathBuf, (std::sync::Arc<mg_image::Rgba>, [u8; 20])> = HashMap::new();
        for o in hm.objects.iter().filter(|o| o.model.starts_with(paint::IMPORT)) {
            let Some(name) = o.model.strip_prefix(paint::IMPORT).and_then(|r| r.split(':').next()) else { continue };
            let Ok(flat) = models::flat(models::game()?, &o.model) else { continue };
            let Some(d) = &flat.decal else { continue };
            let path = paint::import_dir(name).join(&d.file);
            let (image, image_digest) = match images.get(&path) {
                Some(i) => i.clone(),
                None => {
                    let Ok(i) = paint::read_png(&path) else { continue };
                    let d = digest(&i);
                    let i = (std::sync::Arc::new(i), d);
                    images.insert(path, i.clone());
                    i
                }
            };
            let decal = std::sync::Arc::new(Decal {
                x: o.x,
                y: o.y,
                cos: o.bearing.cos(),
                sin: o.bearing.sin(),
                scale: o.scale,
                rect: d.rect,
                image,
                image_digest,
            });
            // The tiles its turned rectangle touches.
            let [x0, y0, x1, y1] = d.rect;
            let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)]
                .map(|(u, v)| (o.x + (decal.cos * u - decal.sin * v) * o.scale, o.y + (decal.sin * u + decal.cos * v) * o.scale));
            let (lo_x, hi_x) = corners.iter().fold((f32::MAX, f32::MIN), |a, c| (a.0.min(c.0), a.1.max(c.0)));
            let (lo_y, hi_y) = corners.iter().fold((f32::MAX, f32::MIN), |a, c| (a.0.min(c.1), a.1.max(c.1)));
            let tile = |v: f32, n: usize| ((v / TILE).floor().max(0.0) as usize).min(n - 1);
            for ty in tile(lo_y, tiles_y())..=tile(hi_y, tiles_y()) {
                for tx in tile(lo_x, tiles_x())..=tile(hi_x, tiles_x()) {
                    decals.entry((tx, ty)).or_default().push(decal.clone());
                }
            }
        }
        let digests = hm.palette.iter().map(|_| std::sync::OnceLock::new()).collect();
        let looks = hm.palette.iter().zip(&textures).map(|(id, t)| look(id, t)).collect();
        let soft = soft::Soft::new(&hm);
        let blended = hm.ground() == crate::atmosphere::Ground::Blended;
        Ok(Some(Painter { hm, textures, decals, digests, soft, looks, blended }))
    }

    fn samples_per_tile(&self) -> i64 {
        (TILE / self.hm.spacing).round() as i64
    }

    /// Metres one repeat of palette entry `m`'s texture covers ([`paint::Texture::metres`]).
    pub(super) fn metres(&self, m: u8) -> f32 {
        self.textures[m as usize].metres
    }

    /// How palette entry `m`'s texture repeats ([`paint::Repeat`]).
    pub(super) fn repeat(&self, m: u8) -> paint::Repeat {
        self.textures[m as usize].repeat()
    }

    /// Whether palette entry `m` is an import's pictures.
    pub(super) fn imported(&self, m: u8) -> bool {
        self.textures[m as usize].tiles.is_some()
    }

    /// Whether tile (tx, ty) gets its own baked texture: several textures in it, or an import's picture.
    pub(super) fn baked(&self, tx: usize, ty: usize) -> bool {
        let used = self.tile_materials(tx, ty);
        // A direct single-texture ground mesh can appear as an untextured
        // square in the NWN client for the cobble palette entry. Baking it
        // uses the same sampled texture path as adjacent blended paving.
        used.len() > 1
            || used.iter().any(|&m| self.imported(m) || self.hm.palette[m as usize] == "floorCobble")
            || self.decals.contains_key(&(tx, ty))
    }

    /// Palette indices that show in tile (tx, ty), sorted: the smoothed paint's ([`soft::Soft`]) over the samples its points
    /// read, a second texture only where it weighs enough to show.
    pub(super) fn tile_materials(&self, tx: usize, ty: usize) -> Vec<u8> {
        self.square_materials(tx as i64, ty as i64)
    }

    /// [`Painter::tile_materials`] of the tile-sized square (i, j), beyond the area too (a halo's).
    pub(super) fn square_materials(&self, ti: i64, tj: i64) -> Vec<u8> {
        let k = self.samples_per_tile();
        let shows = (soft::MIN_WEIGHT * 255.0).floor() as u8;
        let mut used: Vec<u8> = Vec::new();
        for j in tj * k..=(tj + 1) * k {
            for i in ti * k..=(ti + 1) * k {
                let [a, b, q] = self.soft.sample(i, j);
                used.push(a);
                if q > shows {
                    used.push(b);
                }
            }
        }
        used.sort_unstable();
        used.dedup();
        used
    }

    /// The ground's colour at (x, y): where textures meet, the smoothed paint's edge ([`soft`]), each texture drawn from three
    /// sides by the ground's slope there ([`paint::Texture::at`]) as the game's shader draws a tile in one texture. `decals`: the
    /// ones on its tile.
    /// `spacing`: how far apart the points drawn are (m; 0 for the textures' full detail), see [`paint::Texture::at`].
    fn ground(&self, x: f32, y: f32, spacing: f32, decals: &[std::sync::Arc<Decal>]) -> [f32; 3] {
        // (Blended by the ground's own slope, not the light's smoothed normal: see triplanar::blend_normal. The bake draws
        // walkable ground; the steep faces draw their own.)
        let n = crate::triplanar::blend_normal(|x, y| self.hm.at(x, y), x, y, self.hm.spacing, false);
        let p = [x, y, self.hm.at(x, y)];
        let mut c = soft::colour(&self.soft.mix(x, y), x, y, &self.looks, |m| self.textures[m as usize].at(p, n, spacing));
        // Imported things' patches of ground over it, where they stand.
        for d in decals {
            if let Some((dc, a)) = d.at(x, y) {
                for k in 0..3 {
                    c[k] += (dc[k] - c[k]) * a;
                }
            }
        }
        c
    }

    /// The textures' average colours at (x, y), for minimaps: blended by the smoothed paint's weights.
    fn mean(&self, x: f32, y: f32) -> [f32; 3] {
        let (mix, mut c, mut total) = (self.soft.mix(x, y), [0.0; 3], 0.0);
        for &(m, w) in &mix.0[..mix.1] {
            total += w;
            for (c, mean) in c.iter_mut().zip(self.textures[m as usize].mean) {
                *c += mean * w;
            }
        }
        c.map(|v| v / total.max(f32::EPSILON))
    }

    /// The texture of the sample nearest (x, y).
    pub(super) fn nearest(&self, x: f32, y: f32) -> u8 {
        let sp = self.hm.spacing;
        self.hm.material((x / sp).round() as i64, (y / sp).round() as i64)
    }

    /// Tile (tx, ty)'s baked texture as a DDS: a past export's when nothing it is made from has changed (an area exported again
    /// mostly has the same ground), else [`Painter::bake`]'s.
    pub(super) fn baked_dds(&self, tx: usize, ty: usize, size: u32) -> Vec<u8> {
        let key = self.bake_key(tx, ty, size);
        if let Some(dds) = BAKES.get(&key) {
            return dds;
        }
        let dds = crate::dds::dds_with(&self.bake(tx, ty, size), self.hm.smaller_download());
        BAKES.put(key, &dds);
        dds
    }

    /// Whether tile (tx, ty)'s baked texture is kept from a past export (an estimate's count: [`super::progress`]).
    pub(super) fn bake_kept(&self, tx: usize, ty: usize, size: u32) -> bool {
        BAKES.has(&self.bake_key(tx, ty, size))
    }

    /// A digest of everything [`Painter::bake`] reads for tile (tx, ty): where it is, the smoothed paint under it (which reads the
    /// paint a few samples beyond, and holds the blend layer's own weights where a sample has them) and the heights around it (they give the slope its textures are drawn by), the textures that
    /// paint names and their edges, and the decals on it.
    fn bake_key(&self, tx: usize, ty: usize, size: u32) -> [u8; 20] {
        use sha1::Digest;
        let mut h = sha1::Sha1::new();
        let hm = &self.hm;
        h.update(BAKE_VERSION.to_le_bytes());
        // (Only when on, so the bakes kept from before the choice stay valid.)
        if hm.smaller_download() {
            h.update(b"smaller");
        }
        for v in [u64::from(size), tx as u64, ty as u64, hm.width as u64, hm.height as u64, hm.tiles as u64, hm.tiles_y as u64] {
            h.update(v.to_le_bytes());
        }
        h.update(hm.spacing.to_le_bytes());
        // (The smoothed samples a pixel's corners reach, and one more each way.)
        let k = self.samples_per_tile();
        let mut used = Vec::new();
        for j in ty as i64 * k - 1..=(ty as i64 + 1) * k + 1 {
            for i in tx as i64 * k - 1..=(tx as i64 + 1) * k + 1 {
                let s = self.soft.sample(i, j);
                h.update(s);
                used.extend([s[0], s[1]]);
            }
        }
        // (The heights a pixel's normal reads: its corners' samples and their neighbours.)
        for j in ty as i64 * k - 2..=(ty as i64 + 1) * k + 2 {
            for i in tx as i64 * k - 2..=(tx as i64 + 1) * k + 2 {
                h.update(hm.sample_height(i, j).to_le_bytes());
            }
        }
        used.sort_unstable();
        used.dedup();
        for m in used {
            let t = &self.textures[m as usize];
            // (An import's ground: this tile's picture and, in the margin, its neighbours'.)
            for (cx, cy) in near(tx, ty).map(|(x, y)| ((x as f32 + 0.5) * TILE, (y as f32 + 0.5) * TILE)) {
                let d = match t.picture_at(cx, cy) {
                    Some((p, _, _)) => digest(p),
                    None => *self.digests[m as usize].get_or_init(|| digest(&t.image)),
                };
                h.update([m]);
                h.update(d);
            }
            // (Its size a repeat; its id seeds its edge's noise.)
            h.update(t.metres.to_le_bytes());
            h.update(t.vary.to_le_bytes());
            h.update([self.looks[m as usize].edge as u8]);
            h.update(self.hm.palette[m as usize].as_bytes());
            h.update([0]);
        }
        for d in self.decals_near(tx, ty) {
            for v in [d.x, d.y, d.cos, d.sin, d.scale, d.rect[0], d.rect[1], d.rect[2], d.rect[3]] {
                h.update(v.to_le_bytes());
            }
            h.update(d.image_digest);
        }
        h.finalize().into()
    }

    /// The decals on tile (tx, ty) and the tiles around it, each once: what its picture's margin may show.
    fn decals_near(&self, tx: usize, ty: usize) -> Vec<std::sync::Arc<Decal>> {
        let mut out: Vec<std::sync::Arc<Decal>> = Vec::new();
        for d in near(tx, ty).filter_map(|t| self.decals.get(&t)).flatten() {
            if !out.iter().any(|o| std::sync::Arc::ptr_eq(o, d)) {
                out.push(d.clone());
            }
        }
        out
    }

    /// Tile (tx, ty)'s own texture, `size` pixels a side: its ground as painted, each pixel the mean of 2 x 2 samples, over the
    /// tile and [`BAKE_MARGIN`] past it. A small bake reads the library textures halved to its samples' spacing: 2 x 2 samples of
    /// their full detail would glitter.
    pub(super) fn bake(&self, tx: usize, ty: usize, size: u32) -> mg_image::Rgba {
        let extent = TILE / (1.0 - 2.0 * BAKE_MARGIN);
        let edge = BAKE_MARGIN * extent;
        self.bake_over(tx as f32 * TILE - edge, ty as f32 * TILE - edge, extent, size, &self.decals_near(tx, ty))
    }

    /// The ground's texture over the tile-sized square from area point (ox, oy), as [`Painter::bake`] draws a tile's, without
    /// decals: a halo tile's (beyond the area, its paint is the halo's).
    pub(super) fn bake_square(&self, ox: f32, oy: f32, size: u32) -> mg_image::Rgba {
        self.bake_over(ox, oy, TILE, size, &[])
    }

    /// The ground over the `extent`-metre square from area point (ox, oy), `size` pixels a side.
    fn bake_over(&self, ox: f32, oy: f32, extent: f32, size: u32, decals: &[std::sync::Arc<Decal>]) -> mg_image::Rgba {
        let spacing = extent / size as f32 / 2.0;
        paint::picture(size, size, |px, py| {
            let mut c = [0.0; 3];
            for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let g = self.ground(
                    ox + (px as f32 + dx) / size as f32 * extent,
                    oy + (py as f32 + dy) / size as f32 * extent,
                    spacing,
                    decals,
                );
                for k in 0..3 {
                    c[k] += g[k] / 4.0;
                }
            }
            c
        })
    }
}

/// Paints one score map holds (its four channels), and the most a tile drawn so may mix (two maps).
pub(super) const BLEND_PER_MAP: usize = 4;
pub(super) const BLEND_MOST: usize = 8;

/// The score map's range: a channel's 0 to 255 is this score range; an absent paint is its floor.
pub(crate) const SCORE_RANGE: [f32; 2] = [-0.25, 1.25];

/// Pixels a side of a tile's score map (LS_BLEND_MAP overrides): its texels lie on a grid from the tile's one edge to the other, so
/// neighbouring tiles share their border texels.
pub(super) fn blend_map_size() -> u32 {
    std::env::var("LS_BLEND_MAP").ok().and_then(|v| v.parse().ok()).filter(|v: &u32| (8..=512).contains(v)).unwrap_or(64)
}

impl Painter {
    /// Blended ground: the palette entries tile (tx, ty) mixes, when the shader can draw it (library textures only, no
    /// decal, at most [`BLEND_MOST`]).
    pub(super) fn blend_paints(&self, tx: usize, ty: usize) -> Option<Vec<u8>> {
        if !self.blended || !self.baked(tx, ty) || !self.decals_near(tx, ty).is_empty() {
            return None;
        }
        let used = self.tile_materials(tx, ty);
        (used.len() > 1 && used.len() <= BLEND_MOST && !used.iter().any(|&m| self.imported(m)))
            .then(|| self.most_first(tx as i64, ty as i64, used))
    }

    /// `used`, the texture covering most of square (i, j) first, then by cover (ties by palette index). The game reads a
    /// material's texture0 as it reads a tile of one texture, its other slots blurrier on ground seen at a slant (no anisotropic
    /// filtering, xora 2026-11-29), so the texture most of the tile shows goes in texture0 and meets its one-texture neighbours
    /// without a seam.
    fn most_first(&self, i: i64, j: i64, mut used: Vec<u8>) -> Vec<u8> {
        let k = self.samples_per_tile();
        let mut cover = [0u32; 256];
        for y in j * k..=(j + 1) * k {
            for x in i * k..=(i + 1) * k {
                cover[self.soft.sample(x, y)[0] as usize] += 1;
            }
        }
        used.sort_by_key(|&m| (std::cmp::Reverse(cover[m as usize]), m));
        used
    }

    /// How tile `paints` meet: the softest of their edges (soft.rs's per point; per tile here).
    pub(super) fn blend_edge(&self, paints: &[u8]) -> paint::Edge {
        paints.iter().map(|&m| self.looks[m as usize].edge).max().unwrap_or(paint::Edge::Crisp)
    }

    /// Palette entry `m`'s mean luminance ([`soft::Look`]).
    pub(super) fn blend_mean(&self, m: u8) -> f32 {
        self.looks[m as usize].mean
    }

    /// Blended ground: the palette entries halo square (i, j) mixes, when the shader can draw it (library textures only).
    pub(super) fn blend_square(&self, i: i64, j: i64) -> Option<Vec<u8>> {
        if !self.blended {
            return None;
        }
        let used = self.square_materials(i, j);
        (!used.is_empty() && used.len() <= BLEND_MOST && !used.iter().any(|&m| self.imported(m))).then(|| self.most_first(i, j, used))
    }

    /// Tile (tx, ty)'s score maps for `paints` (four a map, rows from the south): each channel a paint's smoothed weight at the
    /// texel ([`soft::Soft::mix`]) plus, on a broken edge, its noise ([`soft::fbm`]), over [`SCORE_RANGE`]; the floor where the
    /// paint doesn't show. The shader adds the textures' own light and dark and eases the scores as soft.rs's `colour` does.
    pub(super) fn score_maps(&self, tx: usize, ty: usize, paints: &[u8], size: u32) -> Vec<mg_image::Rgba> {
        self.score_maps_over(tx as f32 * TILE, ty as f32 * TILE, paints, size)
    }

    /// [`Painter::score_maps`] of the tile-sized square from area point (ox, oy).
    pub(super) fn score_maps_over(&self, ox: f32, oy: f32, paints: &[u8], size: u32) -> Vec<mg_image::Rgba> {
        let broken = self.blend_edge(paints) == paint::Edge::Broken;
        let step = TILE / (size - 1) as f32;
        let [lo, hi] = SCORE_RANGE;
        paints
            .chunks(BLEND_PER_MAP)
            .map(|group| {
                let mut img = mg_image::Rgba::new(size, size);
                for py in 0..size {
                    for px in 0..size {
                        let (x, y) = (ox + px as f32 * step, oy + py as f32 * step);
                        let mix = self.soft.mix(x, y);
                        let k = ((py * size + px) * 4) as usize;
                        for (c, &m) in group.iter().enumerate() {
                            let score = mix.0[..mix.1].iter().find(|e| e.0 == m).map_or(lo, |&(_, w)| {
                                let noise = if broken {
                                    soft::NOISE * soft::fbm(x / soft::NOISE_SCALE, y / soft::NOISE_SCALE, self.looks[m as usize].seed)
                                } else {
                                    0.0
                                };
                                w + noise
                            });
                            img.data[k + c] = ((score.clamp(lo, hi) - lo) / (hi - lo) * 255.0).round() as u8;
                        }
                    }
                }
                img
            })
            .collect()
    }
}

/// The score maps' size for `paints`: one paint needs no more than a few texels.
pub(super) fn maps_size(paints: &[u8]) -> u32 {
    if paints.len() == 1 { 8 } else { blend_map_size() }
}

/// Tile (tx, ty)'s `k`th score map (blended ground).
pub(super) fn score_map_name(tx: usize, ty: usize, k: usize) -> String {
    format!("{}{}", tile_name(tx, ty), ['b', 'c'][k])
}

/// A 32-bit TGA (BGRA, rows from the bottom as [`mg_image::Rgba`] keeps them): a score map, whose channels are four scores.
pub(super) fn tga32(img: &mg_image::Rgba) -> Vec<u8> {
    tga(img, 4)
}

/// Score map `k` of a tile of `paints` paints as a TGA: 24-bit (BGR) when it holds three or fewer, a quarter smaller, as the
/// shader reads no channel past the tile's paints (`lsCount`). LS_SCORE_TGA32: always 32-bit, as before.
pub(super) fn score_tga(img: &mg_image::Rgba, paints: usize, k: usize) -> Vec<u8> {
    let held = paints.saturating_sub(k * BLEND_PER_MAP).min(BLEND_PER_MAP);
    tga(img, if held == BLEND_PER_MAP || std::env::var_os("LS_SCORE_TGA32").is_some() { 4 } else { 3 })
}

/// A TGA of `channels` 3 or 4 (BGR or BGRA, rows from the bottom).
fn tga(img: &mg_image::Rgba, channels: usize) -> Vec<u8> {
    let mut out = vec![0u8, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    out.extend((img.width as u16).to_le_bytes());
    out.extend((img.height as u16).to_le_bytes());
    out.extend(if channels == 4 { [32, 8] } else { [24, 0] });
    for p in img.data.as_chunks::<4>().0 {
        out.extend(&[p[2], p[1], p[0], p[3]][..channels]);
    }
    out
}

/// The material of a tile drawn by `ls_bl_fs` (blended ground): its paints' library textures, its score maps, its shadow map.
pub(super) fn blend_mtr(p: &Painter, tx: usize, ty: usize, paints: &[u8], maps: &[String], texture7: Option<&str>) -> String {
    blend_mtr_over(p, [tx as f32 * TILE, ty as f32 * TILE], paints, maps, texture7, None)
}

/// [`blend_mtr`] of the tile-sized square from area point `origin`; `fade`: the area's size, for the edge scenery's fade
/// (`ls_blf_fs`).
pub(super) fn blend_mtr_over(
    p: &Painter,
    origin: [f32; 2],
    paints: &[u8],
    maps: &[String],
    texture7: Option<&str>,
    fade: Option<[f32; 2]>,
) -> String {
    let fs = match (paints.len() > BLEND_PER_MAP, fade.is_some()) {
        (false, false) => "ls_bl_fs",
        (true, false) => "ls_bl8_fs",
        (false, true) => "ls_blf_fs",
        (true, true) => "ls_blf8_fs",
    };
    let mut s = format!(
        "// NWN Landscaper (blended ground): its textures blended by its score maps, lit as usual, the baked shadow map \
         shading the area's sun or moon\ncustomshadervs ls_lm_vs\ncustomshaderfs {fs}\n"
    );
    for (k, &m) in paints.iter().enumerate() {
        s += &format!("texture{} {}\n", crate::shared::BLEND_UNITS[k], paint::resref(&p.hm.palette[m as usize]));
    }
    if let Some(t) = texture7 {
        s += &format!("texture7 {t}\n");
    }
    for (k, m) in maps.iter().enumerate() {
        s += &format!("texture{} {m}\n", 8 + k);
    }
    let edge = p.blend_edge(paints);
    let tau = if edge == paint::Edge::Broken { soft::TAU_BROKEN } else { soft::TAU_CRISP };
    let lum = if edge == paint::Edge::Broken { soft::LUM } else { 0.0 };
    for (name, v) in [
        ("lsTileX", origin[0]),
        ("lsTileY", origin[1]),
        ("lsMapN", maps_size(paints) as f32),
        ("lsCount", paints.len() as f32),
        ("lsSoft", if edge == paint::Edge::Soft { 1.0 } else { 0.0 }),
        ("lsTau", tau),
        ("lsLum", lum),
    ] {
        s += &format!("parameter float {name} {v:.4}\n");
    }
    if let Some([w, h]) = fade {
        s += &format!("parameter float lsAreaW {w:.1}\nparameter float lsAreaH {h:.1}\n");
    }
    for (k, &m) in paints.iter().enumerate() {
        let r = p.repeat(m);
        s += &format!(
            "parameter float lsM{k} {:.3}\nparameter float lsV{k} {:.3}\nparameter float lsL{k} {:.4}\n",
            r.metres,
            r.vary,
            p.blend_mean(m)
        );
    }
    s
}

/// Changed whenever a baked texture comes out differently from the same paint (the bake, its blending or the DDS encoder): the
/// bake cache's entries from before no longer count.
/// (2: drawn from three sides by the slope. 3: small bakes read the textures halved. 4: blended by the ground's own slope.
/// 5: soft paint. 6: the margin. 7: varied repeats.)
const BAKE_VERSION: u32 = 7;

/// How far a tile's baked picture reaches past the tile on each side, as a part of the picture's side (16 pixels of 512, a
/// third of a metre). Seen from afar the game reads the picture's smaller copies, whose pixels are a foot or more across: within
/// a picture it blends neighbouring pixels, but at the picture's edge it can only repeat the last one, so neighbouring tiles met
/// in a hard line along every border. With the ground beyond the border in the margin, the blend runs on across it.
pub(super) const BAKE_MARGIN: f32 = 1.0 / 32.0;

/// Where on its baked picture a point of tile ground lies, from where it lies on the tile's square (0 to 1 each way).
pub(super) fn picture_uv(square: [f32; 2]) -> [f32; 2] {
    square.map(|c| BAKE_MARGIN + c * (1.0 - 2.0 * BAKE_MARGIN))
}

/// Tile (tx, ty) and the tiles around it (any beyond the area too: nothing is painted there).
fn near(tx: usize, ty: usize) -> impl Iterator<Item = (usize, usize)> {
    (tx.saturating_sub(1)..=tx + 1).flat_map(move |x| (ty.saturating_sub(1)..=ty + 1).map(move |y| (x, y)))
}

/// What soft.rs needs of palette entry `id`'s texture.
fn look(id: &str, t: &paint::Texture) -> soft::Look {
    let mean = soft::luminance(t.mean);
    // (An import's pictures: their range isn't worked out, so take the most it could be.)
    let range = if t.tiles.is_some() {
        1.0
    } else {
        t.image
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| (soft::luminance([p[0], p[1], p[2]].map(|v| f32::from(v) / 255.0)) - mean).abs())
            .fold(0.0, f32::max)
    };
    soft::Look { edge: t.edge, seed: soft::seed(id), mean, range }
}

/// A picture's digest: its size and pixels.
fn digest(img: &mg_image::Rgba) -> [u8; 20] {
    use sha1::Digest;
    let mut h = sha1::Sha1::new();
    h.update(img.width.to_le_bytes());
    h.update(img.height.to_le_bytes());
    h.update(&img.data);
    h.finalize().into()
}

/// The baked textures of past exports, by [`Painter::bake_key`]: 256 MB in memory (a 32 by 32 area's at 512 px and some of
/// another's), and on disk a few areas' worth (lsforest's 256 tiles take 44 MB).
static BAKES: kept::Store = kept::Store::new("bakes", 256 << 20, if cfg!(target_family = "wasm") { 96 << 20 } else { 1 << 30 });

/// Pixels a side of a tile's baked texture: the loaded area's ground picture size (crate::export_settings; LS_BAKE overrides).
pub(super) fn bake_size() -> u32 {
    heightmap::current().map_or_else(|| crate::export_settings::Settings::of(None, None).picture, |hm| hm.export_settings().picture)
}

/// Pixels a side of a tile's minimap picture (as Moonglow renders them).
pub(super) const MINIMAP: u32 = 32;

/// Tile (tx, ty) from above for the minimap: its textures' average colours (green and grey unpainted), shaded by the slope under light
/// from the north-west.
pub(super) fn minimap(tx: usize, ty: usize, painter: Option<&Painter>) -> mg_image::Rgba {
    let (ox, oy) = (tx as f32 * TILE, ty as f32 * TILE);
    let light = {
        let l = [-1.0f32, 1.0, 1.4];
        let len = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        [l[0] / len, l[1] / len, l[2] / len]
    };
    paint::picture(MINIMAP, MINIMAP, |px, py| {
        let (x, y) = (ox + (px as f32 + 0.5) / MINIMAP as f32 * TILE, oy + (py as f32 + 0.5) / MINIMAP as f32 * TILE);
        let e = 0.3;
        let dx = (height(x + e, y) - height(x - e, y)) / (2.0 * e);
        let dy = (height(x, y + e) - height(x, y - e)) / (2.0 * e);
        let len = (dx * dx + dy * dy + 1.0).sqrt();
        let n = [-dx / len, -dy / len, 1.0 / len];
        let base = match painter {
            Some(p) => p.mean(x, y),
            None if n[2] >= WALKABLE_NZ => [0.33, 0.45, 0.2],
            None => [0.5, 0.48, 0.45],
        };
        if in_void(x, y) || heightmap::current().is_some_and(|h| h.in_chasm(x, y)) {
            return [0.0, 0.0, 0.0];
        }
        let lit = (n[0] * light[0] + n[1] * light[1] + n[2] * light[2]).max(0.0);
        let shade = 0.45 + 0.75 * lit;
        let ground = [base[0] * shade, base[1] * shade, base[2] * shade];
        // Water: blue over the ground, deeper the bluer.
        match heightmap::current().and_then(|h| h.water_at(x, y).map(|l| l - h.at(x, y))) {
            Some(depth) => {
                let t = (0.45 + depth / 4.0).min(0.85);
                let blue = [0.16, 0.32, 0.45];
                [ground[0] + (blue[0] - ground[0]) * t, ground[1] + (blue[1] - ground[1]) * t, ground[2] + (blue[2] - ground[2]) * t]
            }
            None => ground,
        }
    })
}

/// How dark baked shadows are, 0 (none) to 1: the editor's setting (0.6
/// unset), LS_SHADOW overriding; none for the built-in test terrains.
pub(super) fn shadow_strength() -> f32 {
    if let Some(v) = std::env::var("LS_SHADOW").ok().and_then(|v| v.parse().ok()) {
        return v;
    }
    // (An import keeping original tiles: none unless the area sets its own, as the original tiles have none; a rebuilt tile
    // with them is a dark square among them in the game.)
    let default = if crate::keep::plan().is_some_and(|p| p.count() > 0) { 0.0 } else { 0.6 };
    heightmap::current().map_or(0.0, |h| h.shadow.unwrap_or(default)).clamp(0.0, 1.0)
}

/// A tile's baked shadow map.
pub(super) fn shadow_name(tx: usize, ty: usize) -> String {
    format!("{}l", tile_name(tx, ty))
}

/// Pixels a side of a tile's shadow map (16 cm each).
pub(super) const SHADOW_MAP: u32 = 64;
/// Pixels a side of the shadow map of a tile baked objects shade (8 cm each): fronds and trunks need them.
pub(super) const SHADOW_MAP_FINE: u32 = 128;

/// The baked objects that may shade square (i, j) (a tile, or a halo tile beyond the area: [`square_shadow_map`]): their shadows
/// towards the ground from as high as they stand over the area's lowest ground, the sky they hide around them, in the scene's order.
fn shading(scene: &objects::Scene, i: i64, j: i64) -> Vec<&objects::Placed> {
    let lowest = scene.lowest;
    let (x0, y0, x1, y1) = (i as f32 * TILE, j as f32 * TILE, (i + 1) as f32 * TILE, (j + 1) as f32 * TILE);
    // (The sun is towards (4000, 4500, 7000): a point h over the ground shades it 4/7 h west and 4.5/7 h south of itself.)
    let reach = shade::OBJECT_REACH;
    scene
        .objects
        .iter()
        .filter(|o| o.baked)
        .filter(|o| {
            let h = (o.max[2] - lowest).max(0.0) + 1.0;
            o.min[0] - h * 4.0 / 7.0 - reach < x1 && o.max[0] + reach > x0 && o.min[1] - h * 4.5 / 7.0 - reach < y1 && o.max[1] + reach > y0
        })
        .collect()
}

/// Whether baked objects shade square (i, j), so its shadow map is cast by their triangles too.
pub(super) fn objects_shade(i: i64, j: i64) -> bool {
    objects::scene().is_some_and(|s| s.occluders().is_some() && !shading(&s, i, j).is_empty())
}

/// Pixels a side of tile (tx, ty)'s shadow map.
pub(super) fn shadow_size(tx: usize, ty: usize) -> u32 {
    if objects_shade(tx as i64, ty as i64) { SHADOW_MAP_FINE } else { SHADOW_MAP }
}

/// Tile (tx, ty)'s shadow map (see shade.rs): rows bottom first, over the tile's square as its second texture coordinates run. The
/// last export's when the ground it is cast from hasn't changed.
pub(super) fn shadow_map(tx: usize, ty: usize, strength: f32) -> mg_image::Rgba {
    square_shadow_map(tx as i64, ty as i64, shadow_size(tx, ty), strength)
}

/// The shadow map of square (i, j), `size` pixels a side: tile (i, j) counted from the area's south-west corner, negative or past
/// its size for a halo tile (overhang.rs), whose ground meets the area's with the same shade.
pub(super) fn square_shadow_map(i: i64, j: i64, size: u32, strength: f32) -> mg_image::Rgba {
    let Some(key) = shadow_key(i, j, strength) else { return draw_shadow_map(i, j, size, strength) };
    if let Some(data) = SHADOWS.get(&key).filter(|d| d.len() == (size * size * 4) as usize) {
        return mg_image::Rgba { width: size, height: size, data };
    }
    let map = draw_shadow_map(i, j, size, strength);
    SHADOWS.put(key, &map.data);
    map
}

/// Whether tile (tx, ty)'s shadow map is kept from a past export (an estimate's count: [`super::progress`]).
pub(super) fn shadow_kept(tx: usize, ty: usize, strength: f32) -> bool {
    shadow_key(tx as i64, ty as i64, strength).is_some_and(|k| SHADOWS.has(&k))
}

/// The shadow maps of past exports, by [`shadow_key`] (64 KB a tile at the finer size).
static SHADOWS: kept::Store = kept::Store::new("shadows", 32 << 20, if cfg!(target_family = "wasm") { 16 << 20 } else { 128 << 20 });

/// A digest of everything square (i, j)'s shadow map is cast from: the ground's heights as far as [`shade::shade_lit`] looks (13 m
/// around, 80 m towards the sun), the baked objects that shade it (where they stand, their models' triangles and how their
/// textures stop light), the entrances and the strength. None when it can't be kept: no painted terrain, or a debugging picture.
fn shadow_key(tx: i64, ty: i64, strength: f32) -> Option<[u8; 20]> {
    use sha1::Digest;
    if std::env::var_os("LS_SHADOW_DEBUG").is_some() {
        return None;
    }
    let hm = heightmap::current()?;
    let mut h = sha1::Sha1::new();
    h.update(SHADOW_VERSION.to_le_bytes());
    // (A tile's index as it always was; a halo tile's below 0 wraps, so none is another's.)
    for v in [tx as u64, ty as u64, hm.width as u64, hm.height as u64, u64::from(hm.underground)] {
        h.update(v.to_le_bytes());
    }
    h.update(strength.to_le_bytes());
    h.update(hm.spacing.to_le_bytes());
    // (The sun is towards +x +y: at most 80 m that way, cos and sin of its bearing under 0.75.)
    let (x0, y0) = (tx as f32 * TILE - 14.0, ty as f32 * TILE - 14.0);
    let (x1, y1) = ((tx + 1) as f32 * TILE + 14.0 + 61.0, (ty + 1) as f32 * TILE + 14.0 + 61.0);
    // (With a halo, its ground beyond the area shades the area too.)
    let sp = hm.spacing;
    let (lo, hi_x, hi_y) = (-(hm.reach() / sp).round() as i64, hm.width as i64 - 1, hm.height as i64 - 1);
    let (hi_x, hi_y) = (hi_x - lo, hi_y - lo);
    let (i0, i1) = (((x0 / sp).floor() as i64 - 1).max(lo), ((x1 / sp).ceil() as i64 + 1).min(hi_x));
    let (j0, j1) = (((y0 / sp).floor() as i64 - 1).max(lo), ((y1 / sp).ceil() as i64 + 1).min(hi_y));
    for j in j0..=j1 {
        for i in i0..=i1 {
            h.update(hm.sample_height(i, j).to_le_bytes());
        }
    }
    if let Some(scene) = objects::scene() {
        let occluders = scene.occluders();
        for o in shading(&scene, tx, ty) {
            h.update(o.what.as_bytes());
            h.update([0]);
            h.update(o.model);
            for (texture, ..) in &o.groups {
                h.update(occluders.and_then(|c| c.stops_digest(texture)).unwrap_or_default());
            }
        }
    }
    h.update(format!("{:?}", hm.entrances).as_bytes());
    Some(h.finalize().into())
}

/// Changed whenever a shadow map comes out differently from the same ground (shade.rs, [`draw_shadow_map`]): the cache's entries
/// from before no longer count.
const SHADOW_VERSION: u32 = 3;

/// Values on a grid of `cell` m squares over a tile and `apron` squares beyond it, at their centres; rows from the south.
struct Grid {
    corner: (f32, f32),
    cell: f32,
    n: usize,
    apron: usize,
    v: Vec<[f32; 2]>,
}

impl Grid {
    /// `cells` squares a side over the tile from `corner`, `f(i, j, x, y)` at each (i, j from -apron).
    fn new(corner: (f32, f32), cells: usize, apron: usize, f: impl Fn(i64, i64, f32, f32) -> [f32; 2]) -> Grid {
        let (n, cell) = (cells + 2 * apron, TILE / cells as f32);
        let v = (0..n * n)
            .map(|k| {
                let (i, j) = ((k % n) as i64 - apron as i64, (k / n) as i64 - apron as i64);
                f(i, j, corner.0 + (i as f32 + 0.5) * cell, corner.1 + (j as f32 + 0.5) * cell)
            })
            .collect();
        Grid { corner, cell, n, apron, v }
    }

    /// Each value the mean of the 3 x 3 about it: one square less of apron.
    fn blurred(&self) -> Grid {
        let n = self.n - 2;
        let mut v = vec![[0.0; 2]; n * n];
        for j in 0..n {
            for i in 0..n {
                for (dj, di) in (0..3).flat_map(|dj| (0..3).map(move |di| (dj, di))) {
                    let w = self.v[(j + dj) * self.n + i + di];
                    v[j * n + i] = [v[j * n + i][0] + w[0] / 9.0, v[j * n + i][1] + w[1] / 9.0];
                }
            }
        }
        Grid { n, apron: self.apron - 1, v, ..*self }
    }

    /// The values at (x, y), bilinear.
    fn at(&self, x: f32, y: f32) -> [f32; 2] {
        let last = (self.n - 1) as f32;
        let fx = ((x - self.corner.0) / self.cell - 0.5 + self.apron as f32).clamp(0.0, last);
        let fy = ((y - self.corner.1) / self.cell - 0.5 + self.apron as f32).clamp(0.0, last);
        let (i, j) = ((fx.floor() as usize).min(self.n - 2), (fy.floor() as usize).min(self.n - 2));
        let (tx, ty) = (fx - i as f32, fy - j as f32);
        let p = |i: usize, j: usize| self.v[j * self.n + i];
        let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i, j + 1), p(i + 1, j + 1));
        [0, 1].map(|k| (a[k] * (1.0 - tx) + b[k] * tx) * (1.0 - ty) + (c[k] * (1.0 - tx) + d[k] * tx) * ty)
    }
}

/// Which points of a grid over a tile (as the sky's, 32 a tile, and `APRON` beyond it) have their ground shut in by solid objects
/// ([`Occluders::shut_in`](crate::occluders::Occluders::shut_in)): no one sees it, so it takes no rays.
struct Shut {
    corner: (f32, f32),
    n: usize,
    v: Vec<bool>,
}

impl Shut {
    /// Points beyond the tile (a point off the grid counts as seen).
    const APRON: usize = 4;

    fn new(o: &crate::occluders::Occluders, corner: (f32, f32), ground: &dyn Fn(f32, f32) -> f32) -> Shut {
        let (n, cell) = (SKY_GRID + 2 * Self::APRON, TILE / SKY_GRID as f32);
        let v = (0..n * n)
            .map(|k| {
                let (i, j) = ((k % n) as f32 - Self::APRON as f32, (k / n) as f32 - Self::APRON as f32);
                let (x, y) = (corner.0 + (i + 0.5) * cell, corner.1 + (j + 0.5) * cell);
                o.shut_in([x, y, ground(x, y)], ground)
            })
            .collect();
        Shut { corner, n, v }
    }

    /// Whether every point within `r` of the one nearest (x, y) is shut in (a point off the grid is not).
    fn all(&self, x: f32, y: f32, r: i64) -> bool {
        let cell = TILE / SKY_GRID as f32;
        let at = |v: f32, c: f32| ((v - c) / cell).floor() as i64 + Self::APRON as i64;
        let (i, j) = (at(x, self.corner.0), at(y, self.corner.1));
        let n = self.n as i64;
        (j - r..=j + r).all(|b| (i - r..=i + r).all(|a| (0..n).contains(&a) && (0..n).contains(&b) && self.v[(b * n + a) as usize]))
    }
}

/// `values` (a `size` x `size` map, rows from the south) with each `None` given the mean of its neighbours that have one, again
/// until all have, or 1 when none had any: the ground no one sees, so its texels blend into what is seen around them.
fn fill_unseen(values: Vec<Option<f32>>, size: usize) -> Vec<f32> {
    let mut v = values;
    loop {
        let mut next = v.clone();
        let mut changed = false;
        for j in 0..size {
            for i in 0..size {
                if v[j * size + i].is_some() {
                    continue;
                }
                let around: Vec<f32> = [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)]
                    .iter()
                    .filter_map(|&(di, dj)| {
                        let (a, b) = (i as i64 + di, j as i64 + dj);
                        ((0..size as i64).contains(&a) && (0..size as i64).contains(&b))
                            .then(|| v[b as usize * size + a as usize])
                            .flatten()
                    })
                    .collect();
                if !around.is_empty() {
                    next[j * size + i] = Some(around.iter().sum::<f32>() / around.len() as f32);
                    changed = true;
                }
            }
        }
        v = next;
        if !changed {
            return v.into_iter().map(|x| x.unwrap_or(1.0)).collect();
        }
    }
}

/// Points a tile side the sky the objects hide is sampled at (32 cm apart): it changes slowly.
const SKY_GRID: usize = 32;

/// A seed for point (i, j) of a grid of `n` a tile, from square (tx, ty): the same from whichever square asks.
fn seed(tx: i64, ty: i64, n: usize, i: i64, j: i64) -> u32 {
    let (gi, gj) = ((tx * n as i64 + i) as u32, (ty * n as i64 + j) as u32);
    gi.wrapping_mul(0x9E37_79B1) ^ gj.wrapping_mul(0x85EB_CA77).rotate_left(13) ^ (n as u32).wrapping_mul(0xC2B2_AE35)
}

/// Square (tx, ty)'s shadow map, `size` pixels a side, drawn.
fn draw_shadow_map(tx: i64, ty: i64, size: u32, strength: f32) -> mg_image::Rgba {
    let (ox, oy) = (tx as f32 * TILE, ty as f32 * TILE);
    // Read once a map, not once a pixel: each pixel samples the ground a few hundred times. LS_SHADOW_DEBUG: a 1 m checkerboard
    // instead, to see whether the client runs the shadow shader at all. LS_SHADOW_DEBUG=corner: an L in each tile's south-west corner
    // (dark along the south edge, lighter along the west), to see how the client orients the map.
    let debug = std::env::var("LS_SHADOW_DEBUG").ok();
    let terrain = heightmap::current();
    let ground = |x: f32, y: f32| terrain.as_ref().map_or_else(|| height(x, y), |t| t.at(x, y));
    let sun = !terrain.as_ref().is_some_and(|h| h.underground);
    // Baked objects shade it by their own triangles, when any are near enough: on a finer map, the terrain's shading (smooth) from
    // the coarse map's points, the sky the objects hide from a blurred coarser grid, their shadows texel by texel. Ground they shut
    // in (under an imported cliff's top) takes no rays: what is read near ground that is seen is worked out (a margin of points
    // for each grid's reach), and its texels take their seen neighbours' values.
    let scene = objects::scene();
    let occluders =
        if debug.is_none() { scene.as_ref().filter(|s| !shading(s, tx, ty).is_empty()).and_then(|s| s.occluders()) } else { None };
    let values = cast(tx, ty, size, strength, sun, occluders, &ground);
    let texel = TILE / size as f32;
    paint::picture(size, size, |px, py| {
        let (x, y) = (ox + (px as f32 + 0.5) * texel, oy + (py as f32 + 0.5) * texel);
        match debug.as_deref() {
            // =half: the south half of each tile dark (unmistakable on screen).
            Some("half") => {
                let v = if (py as f32) < size as f32 / 2.0 { 0.35 } else { 1.0 };
                return [v, v, v];
            }
            Some("corner") => {
                let (lx, ly) = (px as f32 / size as f32, py as f32 / size as f32);
                let v = if ly < 0.2 {
                    0.3
                } else if lx < 0.2 {
                    0.65
                } else {
                    1.0
                };
                return [v, v, v];
            }
            Some(_) => {
                let v = if (x.floor() as i64 + y.floor() as i64) % 2 == 0 { 0.45 } else { 1.0 };
                return [v, v, v];
            }
            None => {}
        }
        let v = values[(py * size + px) as usize] * entrance::darkness(x, y);
        [v, v, v]
    })
}

/// Square (tx, ty)'s shade, `size` texels a side (rows from the south), from the `ground` and the `occluders` near it: the shadow
/// map's values before an entrance darkens them.
fn cast(
    tx: i64,
    ty: i64,
    size: u32,
    strength: f32,
    sun: bool,
    occluders: Option<&crate::occluders::Occluders>,
    ground: &dyn Fn(f32, f32) -> f32,
) -> Vec<f32> {
    let (ox, oy) = (tx as f32 * TILE, ty as f32 * TILE);
    let texel = TILE / size as f32;
    let fine = occluders.map(|o| {
        let shut = Shut::new(o, (ox, oy), ground);
        let coarse =
            Grid::new(
                (ox, oy),
                SHADOW_MAP as usize,
                1,
                |_, _, x, y| {
                    if shut.all(x, y, 2) { [0.0; 2] } else { shade::terrain(x, y, sun, ground) }
                },
            );
        let sky = Grid::new((ox, oy), SKY_GRID, 2, |i, j, x, y| {
            if shut.all(x, y, 3) {
                return [1.0, 0.0];
            }
            [shade::sky_through(o, x, y, TILE / SKY_GRID as f32, seed(tx, ty, SKY_GRID, i, j), ground), 0.0]
        })
        .blurred();
        // Each texel's value, None where no one sees it.
        let values: Vec<Option<f32>> = (0..size * size)
            .map(|k| {
                let (px, py) = (k % size, k / size);
                let (x, y) = (ox + (px as f32 + 0.5) * texel, oy + (py as f32 + 0.5) * texel);
                if shut.all(x, y, 1) {
                    return None;
                }
                // (Underground there is no sun: objects only hide the sky, as the terrain does.)
                let lit =
                    if sun { shade::sun_through(o, x, y, texel, seed(tx, ty, size as usize, px.into(), py.into()), ground) } else { 1.0 };
                Some(shade::combine(strength, coarse.at(x, y), shade::Through { sun: lit, sky: sky.at(x, y)[0] }))
            })
            .collect();
        fill_unseen(values, size as usize)
    });
    fine.unwrap_or_else(|| {
        (0..size * size)
            .map(|k| {
                let (x, y) = (ox + ((k % size) as f32 + 0.5) * texel, oy + ((k / size) as f32 + 0.5) * texel);
                shade::shade_lit(x, y, strength, sun, ground)
            })
            .collect()
    })
}

/// The material of a tile's mesh: our shaders and its texture, with `texture7` (the tile's baked shadow map, or a chasm wall's fade)
/// over it when given. `triplanar`: a library texture repeating so ([`paint::Repeat`]), drawn from three sides by the ground's
/// slope ([`crate::triplanar`], shader `ls_tp_fs`, its `lsMetres` and `lsVary`); else at the mesh's own texture coordinates
/// (`ls_lm_fs`, a picture over the tile's square).
pub(super) fn tile_mtr(bitmap: &str, texture7: Option<&str>, triplanar: Option<paint::Repeat>) -> String {
    let (fs, what) = if triplanar.is_some() { ("ls_tp_fs", "drawn from three sides by the slope, ") } else { ("ls_lm_fs", "") };
    let mut s = format!(
        "// NWN Landscaper: {what}lit as usual, the baked shadow map shading the area's sun or moon\ncustomshadervs ls_lm_vs\ncustomshaderfs {fs}\n\
         texture0 {bitmap}\n"
    );
    if let Some(t) = texture7 {
        s += &format!("texture7 {t}\n");
    }
    if let Some(r) = triplanar {
        s += &format!("parameter float lsMetres {:.2}\nparameter float lsVary {:.2}\n", r.metres, r.vary);
    }
    s
}

/// The resref of model `model`'s `k`th material: the model's plus `m` and one character (0-9, then a-z), as a tile's name (14
/// characters at most) leaves room for one only. Past 36 it is too long, and the hak's writer says so.
pub(super) fn mtr_name(model: &str, k: usize) -> String {
    let c = char::from_digit(k as u32, 36).map_or_else(|| k.to_string(), String::from);
    format!("{model}m{c}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn materials_are_named_one_character_past_the_model() {
        assert_eq!(mtr_name("abcdefghi_0102", 0), "abcdefghi_0102m0");
        assert_eq!(mtr_name("abcdefghi_0102", 10), "abcdefghi_0102ma");
        assert_eq!(mtr_name("abcdefghi_0102", 35), "abcdefghi_0102mz");
    }

    #[test]
    fn a_library_texture_s_material_draws_it_triplanar_and_a_picture_s_does_not() {
        let tp = tile_mtr("ls_grass", Some("a_0102s"), Some(paint::Repeat { metres: 4.0, vary: 1.5 }));
        assert!(tp.contains("customshaderfs ls_tp_fs\n") && tp.contains("texture0 ls_grass\n") && tp.contains("texture7 a_0102s\n"));
        assert!(tp.contains("parameter float lsMetres 4.00\nparameter float lsVary 1.50\n"), "the shader's repeat: {tp}");
        let lm = tile_mtr("a_0102t", None, None);
        assert!(lm.contains("customshaderfs ls_lm_fs\n") && !lm.contains("texture7") && !lm.contains("lsMetres"), "{lm}");
    }

    /// A painter of a 2 x 1 tile area, 2.5 m between samples, its west tile grass and its east tile dirt, both textures 8 x 8
    /// pictures; `change` first changes the area or the textures.
    fn painter(change: impl FnOnce(&mut heightmap::Heightmap, &mut Vec<paint::Texture>)) -> Painter {
        let (w, h) = (9, 5);
        let mut hm = heightmap::Heightmap {
            tiles: 2,
            spacing: 2.5,
            width: w,
            height: h,
            data: (0..w * h).map(|k| (k % 7) as f32 * 0.3).collect(),
            materials: (0..w * h).map(|k| u8::from(k % w > 4)).collect(),
            palette: vec!["grass".into(), "dirt".into()],
            ..heightmap::plain()
        };
        let texture = |c: [f32; 3]| {
            let image = paint::picture(8, 8, |x, y| if (x + y) % 2 == 0 { c } else { [0.5; 3] });
            paint::Texture {
                image,
                smaller: std::sync::Arc::new(Vec::new()),
                mean: c,
                surface: 0,
                edge: paint::Edge::Broken,
                tiles: None,
                metres: 4.0,
                vary: 0.0,
            }
        };
        let mut textures = vec![texture([0.2, 0.6, 0.2]), texture([0.5, 0.4, 0.3])];
        change(&mut hm, &mut textures);
        let looks = hm.palette.iter().zip(&textures).map(|(id, t)| look(id, t)).collect();
        let digests = hm.palette.iter().map(|_| std::sync::OnceLock::new()).collect();
        let soft = soft::Soft::new(&hm);
        let blended = hm.ground() == crate::atmosphere::Ground::Blended;
        Painter { hm: std::sync::Arc::new(hm), textures, decals: HashMap::new(), digests, soft, looks, blended }
    }

    #[test]
    fn an_area_blends_its_mixed_tiles_only_when_it_says_so() {
        if std::env::var_os("LS_BLEND_GROUND").is_some() {
            return; // (the switch overrides the area's choice)
        }
        let baked = painter(|hm, _| hm.export = Some(serde_json::json!({ "ground": "baked" })));
        assert!(baked.baked(1, 0) && baked.blend_paints(1, 0).is_none() && baked.blend_square(2, 0).is_none());
        let p = painter(|hm, _| hm.export = Some(serde_json::json!({ "ground": "blended" })));
        let paints = p.blend_paints(1, 0).expect("a mixed tile is blended");
        assert_eq!(paints, [1, 0], "dirt covers most of the tile: in texture0, which the game reads as a tile of one texture");
        assert!(!p.baked(0, 0) && p.blend_paints(0, 0).is_none(), "a tile of one texture is drawn as before");
        assert_eq!(p.blend_square(2, 0).as_deref(), Some(&[1u8][..]), "the edge scenery's squares too, one texture or more");
        // Its material: the blend shader, both library textures, its score map, the paints' repeat and brightness.
        let mtr = blend_mtr(&p, 1, 0, &paints, &[score_map_name(1, 0, 0)], Some("shadow"));
        for line in ["customshaderfs ls_bl_fs", "texture0 ls_dirt", "texture1 ls_grass", "texture7 shadow", "texture8 ", "lsCount 2.0000"] {
            assert!(mtr.contains(line), "no `{line}` in\n{mtr}");
        }
        // Its score map, in the paints' order: grass's channel (the second) high on its west edge, dirt's the floor (absent).
        let map = &p.score_maps(1, 0, &paints, 8)[0];
        assert!(map.data[1] > 150 && map.data[0] < 60, "{:?}", &map.data[..4]);
        // Two paints: a 24-bit TGA that reads back the same two channels.
        if std::env::var_os("LS_SCORE_TGA32").is_none() {
            let tga = score_tga(map, paints.len(), 0);
            assert_eq!((tga.len(), tga[16]), (18 + 8 * 8 * 3, 24));
            let back = mg_image::read(mg_core::ResType::TGA, &tga).unwrap().to_rgba();
            assert!(back.data.as_chunks::<4>().0.iter().zip(map.data.as_chunks::<4>().0).all(|(a, b)| a[..2] == b[..2]));
        }
        // An import's picture can't be blended: baked as before.
        let imported = painter(|hm, t| {
            hm.atmosphere = Some(serde_json::json!({ "ground": "blended" }));
            t[1].tiles = Some(std::sync::Arc::new(paint::TilePictures {
                width: 1,
                pictures: vec![paint::picture(4, 4, |_, _| [0.5; 3])],
                cliffs: vec![None],
            }));
        });
        assert!(imported.baked(1, 0) && imported.blend_paints(1, 0).is_none());
    }

    #[test]
    fn a_bake_is_kept_by_everything_it_is_made_from() {
        let key = |p: &Painter| p.bake_key(0, 0, 512);
        let base = key(&painter(|_, _| {}));
        assert_eq!(base, key(&painter(|_, _| {})), "the same ground: a hit");
        // (Samples 0 to 4 across are the west tile's; its key reads two beyond, so sample 8 is too far to change it.)
        assert_eq!(base, key(&painter(|hm, _| hm.data[8] += 1.0)), "a height too far east to show");
        assert_ne!(base, key(&painter(|hm, _| hm.data[9 + 2] += 0.1)), "a height in the tile");
        assert_ne!(base, key(&painter(|hm, _| hm.data[9 + 6] += 0.1)), "a height its slopes read, past its edge");
        assert_ne!(base, key(&painter(|hm, _| hm.materials[9 + 2] = 1)), "paint in the tile");
        assert_ne!(base, key(&painter(|_, t| t[0].image.data[0] ^= 1)), "a pixel of its texture");
        assert_ne!(base, key(&painter(|_, t| t[0].metres = 8.0)), "how far its texture repeats");
        assert_ne!(base, key(&painter(|_, t| t[0].vary = 1.5)), "its texture's repeat varied");
        assert_ne!(base, key(&painter(|_, t| t[0].edge = paint::Edge::Crisp)), "its texture's edge");
        assert_ne!(base, key(&painter(|_, t| t[0].edge = paint::Edge::Soft)), "its texture's soft edge");
        // Soft paint's blend layer: a weight in the tile, and that weight changed, each miss.
        let weighed = |q: u8| {
            move |hm: &mut heightmap::Heightmap, _: &mut Vec<paint::Texture>| {
                hm.blend = vec![[0, 0]; hm.width * hm.height];
                hm.blend[9 + 2] = [1, q];
            }
        };
        let with_weight = key(&painter(weighed(60)));
        assert_ne!(base, with_weight, "a weight in the tile");
        assert_eq!(with_weight, key(&painter(weighed(60))), "the same weights: a hit");
        assert_ne!(with_weight, key(&painter(weighed(61))), "a weight changed");
        assert_ne!(base, key(&painter(|hm, _| hm.palette[0] = "moss".into())), "its texture's id, which seeds the edge's noise");
        assert_ne!(base, painter(|_, _| {}).bake_key(0, 0, 256), "LS_BAKE");
        assert_ne!(base, painter(|_, _| {}).bake_key(1, 0, 512), "another tile");
    }

    /// A wall 20 m long, 1 m thick and `h` m tall over flat ground, its south face at `y`.
    fn wall(y: f32, h: f32) -> crate::occluders::Occluders {
        let (lo, hi) = ([-5.0, y, 0.0], [15.0, y + 1.0, h]);
        let c = |i: usize| {
            [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }]
        };
        let quads = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]];
        let positions: Vec<[f32; 3]> = quads.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]].map(c)).collect();
        let n = positions.len();
        let placed = objects::Placed {
            uvs: vec![[0.0; 2]; n],
            normals: vec![[0.0, 0.0, 1.0]; n],
            groups: vec![("ls_test_wall".into(), 0, n / 3, 0)],
            positions,
            glow: Vec::new(),
            footprint: Vec::new(),
            min: lo,
            max: hi,
            baked: true,
            placeable: false,
            halo: true,
            what: "wall".into(),
            model: [0; 20],
        };
        crate::occluders::Occluders::build(&[placed]).expect("a wall has triangles")
    }

    /// The mean of a map's row `py` over its middle columns.
    fn row(values: &[f32], size: u32, py: u32) -> f32 {
        let (a, b) = (size / 4, size * 3 / 4);
        (a..b).map(|px| values[(py * size + px) as usize]).sum::<f32>() / (b - a) as f32
    }

    #[test]
    fn an_object_past_the_edge_shades_the_halo_as_it_shades_the_area() {
        // A 1 x 2 tile area, its north edge at y 20, a 10 m wall 2 m past it: its shadow falls south across the edge.
        let (flat, occ, size) = (|_: f32, _: f32| 0.0, wall(22.0, 10.0), SHADOW_MAP);
        let inside = cast(0, 1, size, 0.6, true, Some(&occ), &flat);
        let beyond = cast(0, 2, size, 0.6, true, Some(&occ), &flat);
        let (a, b) = (row(&inside, size, size - 1), row(&beyond, size, 0));
        println!("just inside the edge {a:.3}, just beyond it {b:.3}");
        assert!(a < 0.8, "the wall shades the area's edge: {a}");
        assert!((a - b).abs() < 0.02, "the shade steps at the edge: {a} inside, {b} beyond");
    }

    #[test]
    fn terrain_shade_is_encoded_alike_on_both_sides_of_the_edge() {
        // An 8 m bank 8 m north of the edge, its shadow over it: the halo's map holds shade_lit's value as the area's does, not
        // raised (the old halo stored it to the power 1/2.2).
        let bank = |_: f32, y: f32| 8.0 / (1.0 + (-(y - 28.0) * 2.0).exp());
        let size = SHADOW_MAP;
        let (inside, beyond) = (cast(0, 1, size, 0.6, true, None, &bank), cast(0, 2, size, 0.6, true, None, &bank));
        let (a, b) = (row(&inside, size, size - 1), row(&beyond, size, 0));
        let half = 0.5 * TILE / size as f32;
        let (lit_a, lit_b) = (shade::shade_lit(5.0, 20.0 - half, 0.6, true, &bank), shade::shade_lit(5.0, 20.0 + half, 0.6, true, &bank));
        println!("terrain only: just inside {a:.3}, just beyond {b:.3}, the old halo's {:.3}", lit_b.powf(1.0 / 2.2));
        assert!(a < 0.95, "the bank shades the edge: {a}");
        assert!((a - b).abs() < 0.02, "{a} inside, {b} beyond");
        assert!((a - lit_a).abs() < 1e-4 && (b - lit_b).abs() < 1e-4, "both are shade_lit's as it is: {a} {lit_a}, {b} {lit_b}");
    }
}
