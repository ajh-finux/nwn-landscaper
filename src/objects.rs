// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Placeables baked into the terrain: the editor's objects, their models' triangles copied into the tiles (clipped at tile edges, each
//! tile its share, textures referenced by name), their walkmesh footprints made ground nothing can walk on (so the path-node planner
//! and the simulator see them), and their triangles casting shadows (occluders.rs). A baked object with a walkable top gives the
//! walkmesh its surfaces instead ([`Scene::top_at`]): where its top covers the ground, the top is walked on.

use std::sync::{Arc, RwLock};

use anyhow::Result;

use crate::heightmap::Object;
use crate::models::{self, Flat};

/// An object placed: its model's flattened triangles and footprint, in area metres.
pub struct Placed {
    /// Three positions a triangle.
    pub positions: Vec<[f32; 3]>,
    /// Each position's texture coordinates.
    pub uvs: Vec<[f32; 2]>,
    /// Each position's normal, turned as it stands; empty when its model gives none ([`Flat::normals`]).
    pub normals: Vec<[f32; 3]>,
    /// (texture, first triangle, count, transparency hint).
    pub groups: Vec<(String, usize, usize, u32)>,
    /// Each group's self-illumination colour; empty: none glows.
    pub glow: Vec<[f32; 3]>,
    /// The triangles it covers on the ground (x, y): where it blocks walking or casts its patch.
    pub footprint: Vec<[[f32; 2]; 3]>,
    /// Its bounding box's low corner (area metres).
    pub min: [f32; 3],
    /// Its bounding box's high corner (area metres).
    pub max: [f32; 3],
    /// Baked: its shadows and shade are the export's (occluders.rs, object_shade.rs) and its triangles go into the tiles, unless
    /// it is [`Placed::placeable`] (else an object: footprint only).
    pub baked: bool,
    /// Written as a placeable, the game drawing its model: set so in the editor (not baked), or a tree under Trees as
    /// placeables ([`is_tree`]), which keeps its baked shadows.
    pub placeable: bool,
    /// Standing on the halo, beyond the area's edge (the neighbour's): drawn in the edge scenery and casting shadows, never in a
    /// tile or blocking.
    pub halo: bool,
    /// Its model and placement, for the shadow cache.
    pub what: String,
    /// A digest of its model's triangles, texture coordinates and textures ([`model_digest`]), for the shadow cache: the same
    /// name may be another model after a hak changes.
    pub model: [u8; 20],
}

/// A digest of what of model `f` casts a shadow: its triangles, their texture coordinates, and each group's texture and
/// transparency.
pub fn model_digest(f: &Flat) -> [u8; 20] {
    use sha1::Digest;
    let mut h = sha1::Sha1::new();
    for p in f.positions.iter().flatten() {
        h.update(p.to_le_bytes());
    }
    for u in f.uvs.iter().flatten() {
        h.update(u.to_le_bytes());
    }
    for ((texture, first, count), hint) in f.groups.iter().zip(&f.transparency) {
        h.update(texture.as_bytes());
        h.update([0]);
        for v in [*first as u64, *count as u64, u64::from(*hint)] {
            h.update(v.to_le_bytes());
        }
    }
    h.finalize().into()
}

fn place(o: &Object, f: &Flat, model: [u8; 20]) -> Placed {
    let (s, c) = o.bearing.sin_cos();
    let at = |p: [f32; 3]| {
        let (x, y, z) = (p[0] * o.scale, p[1] * o.scale, p[2] * o.scale);
        [o.x + c * x - s * y, o.y + s * x + c * y, o.z + z]
    };
    let positions: Vec<[f32; 3]> = f.positions.iter().map(|p| at(*p)).collect();
    // (Scaled alike every way, so only turned.)
    let normals = if f.normals.len() == f.positions.len() {
        f.normals.iter().map(|n| [c * n[0] - s * n[1], s * n[0] + c * n[1], n[2]]).collect()
    } else {
        Vec::new()
    };
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for p in &positions {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    let footprint = f
        .footprint
        .iter()
        .map(|t| {
            t.map(|p| {
                let q = at([p[0], p[1], 0.0]);
                [q[0], q[1]]
            })
        })
        .collect();
    let groups = f.groups.iter().zip(&f.transparency).map(|((t, a, n), h)| (t.clone(), *a, *n, *h)).collect();
    let what = format!("{}:{}:{}:{}:{}:{}", o.model, o.x, o.y, o.z, o.bearing, o.scale);
    Placed {
        positions,
        uvs: f.uvs.clone(),
        normals,
        groups,
        glow: f.glow.clone(),
        footprint,
        min,
        max,
        baked: o.baked,
        placeable: !o.baked,
        halo: false,
        what,
        model,
    }
}

/// The current terrain's objects placed, and an index of their footprints.
pub struct Scene {
    /// Every object, placed.
    pub objects: Vec<Placed>,
    /// Footprint triangles by 2 m cell.
    cells: std::collections::HashMap<(i32, i32), Vec<[[f32; 2]; 3]>>,
    /// The baked ones' triangles, for shadows.
    occluders: Option<crate::occluders::Occluders>,
    /// The area's lowest ground (m): how far below an object its shadow can fall.
    pub lowest: f32,
    /// The models that couldn't be read (sorted, each once): their objects stand with no triangles and block nothing.
    pub missing: Vec<String>,
    /// Walkable tops' triangles (area metres) by 2 m cell, each with its surfacemat.2da row.
    tops: std::collections::HashMap<(i32, i32), Vec<([[f32; 3]; 3], u32)>>,
    /// Walkable tops' footprints by 2 m cell: they block only where no top covers them.
    under: std::collections::HashMap<(i32, i32), Vec<[[f32; 2]; 3]>>,
    serial: u64,
}

const CELL: f32 = 2.0;
static SCENE: RwLock<Option<Arc<Scene>>> = RwLock::new(None);

/// The objects of the loaded terrain (built once per load).
pub fn scene() -> Option<Arc<Scene>> {
    let hm = crate::heightmap::current()?;
    if hm.objects.is_empty() {
        return None;
    }
    if let Some(s) = SCENE.read().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().filter(|s| s.serial == hm.serial) {
        return Some(s.clone());
    }
    let mut built = build(&hm.objects, hm.serial, area_of(&hm), hm.halo.is_some(), hm.export_settings().tree_placeables);
    built.lowest = hm.data.iter().copied().fold(f32::MAX, f32::min);
    let built = Arc::new(built);
    *SCENE.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(built.clone());
    Some(built)
}

/// The loaded objects' models that can't be read (sorted, each once): an area from another install or the web demo may use
/// models this one lacks, which then block nothing and are left out of the tiles.
pub fn missing() -> Vec<String> {
    scene().map_or_else(Vec::new, |s| s.missing.clone())
}

/// The area's size in metres, east and north.
fn area_of(hm: &crate::heightmap::Heightmap) -> [f32; 2] {
    [hm.tiles as f32 * crate::generator::TILE, hm.tiles_y as f32 * crate::generator::TILE]
}

/// The cells of size `cell` from `lo` to `hi` metres, no further than a cell beyond the area's `size` either way: nothing
/// outside it asks whether a footprint blocks it or what stands over it, so a large footprint costs no more than the area does.
fn cells_between(lo: f32, hi: f32, cell: f32, size: f32) -> std::ops::RangeInclusive<i32> {
    ((lo.max(-cell) / cell).floor() as i32)..=((hi.min(size + cell) / cell).floor() as i32)
}

/// `halo`: the area has one, so an object standing beyond its edge is the halo's ([`Placed::halo`]). `trees`: Trees as placeables.
/// An object whose model can't be read stays in the list as one with no triangles (the generator matches objects to the area's by
/// index), and its model is named in [`Scene::missing`].
fn build(list: &[Object], serial: u64, area: [f32; 2], halo: bool, trees: bool) -> Scene {
    let game = models::game();
    build_with(list, serial, area, halo, trees, &|model| {
        game.as_ref().map_err(|e| anyhow::anyhow!("{e:#}")).and_then(|g| models::flat(g, model))
    })
}

/// [`build`] with models from `load`.
fn build_with(
    list: &[Object],
    serial: u64,
    [aw, ah]: [f32; 2],
    halo: bool,
    trees: bool,
    load: &dyn Fn(&str) -> Result<Arc<Flat>>,
) -> Scene {
    let mut objects = Vec::new();
    let mut missing = std::collections::BTreeSet::new();
    let mut cells: std::collections::HashMap<(i32, i32), Vec<[[f32; 2]; 3]>> = Default::default();
    let mut under: std::collections::HashMap<(i32, i32), Vec<[[f32; 2]; 3]>> = Default::default();
    let mut tops: std::collections::HashMap<(i32, i32), Vec<([[f32; 3]; 3], u32)>> = Default::default();
    // (Each model's digest once: a forest places a few models thousands of times. The model is held, so its address isn't
    // another's later.)
    let mut digests: std::collections::HashMap<*const Flat, ([u8; 20], Arc<Flat>)> = Default::default();
    for o in list {
        let flat = match load(&o.model) {
            Ok(f) => f,
            Err(e) => {
                if missing.insert(o.model.clone()) {
                    eprintln!("{}: model not readable, so it blocks nothing and isn't baked ({e:#})", o.model);
                }
                Arc::new(Flat::default())
            }
        };
        let model = digests.entry(Arc::as_ptr(&flat)).or_insert_with(|| (model_digest(&flat), flat.clone())).0;
        let mut p = place(o, &flat, model);
        if p.positions.is_empty() {
            (p.min, p.max) = ([o.x, o.y, o.z], [o.x, o.y, o.z]);
        }
        p.halo = halo && !((0.0..=aw).contains(&o.x) && (0.0..=ah).contains(&o.y));
        // (A placeable can't stand past the edge, and needs a placeables.2da row and a tag.)
        p.placeable |= trees && o.baked && !p.halo && o.top.is_none() && o.appearance.is_some() && o.id.is_some() && is_tree(&p);
        // A walkable top: only baked objects (a placeable's own walkmesh blocks), never the halo's.
        let top = o.top.filter(|_| o.baked && !p.halo);
        // Decoration (not solid) doesn't block walking, nor does the halo's.
        for t in p.footprint.iter().filter(|_| o.solid && !p.halo) {
            let (x0, x1) = (t.iter().map(|q| q[0]).fold(f32::MAX, f32::min), t.iter().map(|q| q[0]).fold(f32::MIN, f32::max));
            let (y0, y1) = (t.iter().map(|q| q[1]).fold(f32::MAX, f32::min), t.iter().map(|q| q[1]).fold(f32::MIN, f32::max));
            let index = if top.is_some() { &mut under } else { &mut cells };
            for cy in cells_between(y0, y1, CELL, ah) {
                for cx in cells_between(x0, x1, CELL, aw) {
                    index.entry((cx, cy)).or_default().push(*t);
                }
            }
        }
        if let Some(surface) = top {
            // (Upright faces have no height to give.)
            for t in p.positions.as_chunks::<3>().0.iter().copied().filter(|t| area_2d(t).abs() > 1e-6) {
                let (x0, x1) = (t.iter().map(|q| q[0]).fold(f32::MAX, f32::min), t.iter().map(|q| q[0]).fold(f32::MIN, f32::max));
                let (y0, y1) = (t.iter().map(|q| q[1]).fold(f32::MAX, f32::min), t.iter().map(|q| q[1]).fold(f32::MIN, f32::max));
                for cy in cells_between(y0, y1, CELL, ah) {
                    for cx in cells_between(x0, x1, CELL, aw) {
                        tops.entry((cx, cy)).or_default().push((t, surface));
                    }
                }
            }
        }
        objects.push(p);
    }
    let occluders = crate::occluders::Occluders::build(&objects);
    Scene { objects, cells, occluders, lowest: 0.0, missing: missing.into_iter().collect(), tops, under, serial }
}

/// The bake fades what stands higher than this (m) over a model's base (generator/tile.rs `FADE_HEIGHT`): a tree's crown.
pub const TREE_HEIGHT: f32 = 4.0;

/// Whether placed object `p` is a tree for Trees as placeables: taller than [`TREE_HEIGHT`], so its crown is what the bake would
/// copy into every tile under it. Bushes, ferns, weeds and rocks are lower, and stay baked and merged per texture.
pub fn is_tree(p: &Placed) -> bool {
    p.max[2] - p.min[2] > TREE_HEIGHT
}

/// Twice triangle `t`'s area seen from above (signed).
fn area_2d(t: &[[f32; 3]; 3]) -> f32 {
    (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1])
}

/// The height of triangle `t` straight above or below (x, y), if it covers that point seen from above.
fn height_on(t: &[[f32; 3]; 3], x: f32, y: f32) -> Option<f32> {
    let d = area_2d(t);
    let w1 = ((x - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (y - t[0][1])) / d;
    let w2 = ((t[1][0] - t[0][0]) * (y - t[0][1]) - (x - t[0][0]) * (t[1][1] - t[0][1])) / d;
    let w0 = 1.0 - w1 - w2;
    const E: f32 = -1e-5;
    (w0 >= E && w1 >= E && w2 >= E).then(|| w0 * t[0][2] + w1 * t[1][2] + w2 * t[2][2])
}

fn inside(t: &[[f32; 2]; 3], x: f32, y: f32) -> bool {
    let d = |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
    let (d0, d1, d2) = (d(t[0], t[1]), d(t[1], t[2]), d(t[2], t[0]));
    (d0 >= 0.0 && d1 >= 0.0 && d2 >= 0.0) || (d0 <= 0.0 && d1 <= 0.0 && d2 <= 0.0)
}

impl Scene {
    /// Whether an object's footprint covers (x, y): a walkable top's only where its top doesn't.
    pub fn blocks(&self, x: f32, y: f32) -> bool {
        let cell = ((x / CELL).floor() as i32, (y / CELL).floor() as i32);
        self.cells.get(&cell).is_some_and(|ts| ts.iter().any(|t| inside(t, x, y)))
            || (self.under.get(&cell).is_some_and(|ts| ts.iter().any(|t| inside(t, x, y))) && self.top_at(x, y).is_none())
    }

    /// Whether any walkable top's triangle may lie within `r` metres (under 2) of (x, y).
    pub fn near_top(&self, x: f32, y: f32, r: f32) -> bool {
        let cells = |v: f32| [((v - r) / CELL).floor() as i32, ((v + r) / CELL).floor() as i32];
        let ([x0, x1], [y0, y1]) = (cells(x), cells(y));
        [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].iter().any(|c| self.tops.contains_key(c))
    }

    /// The highest walkable top over (x, y) and its surface (surfacemat.2da row). The highest surface whichever way its faces
    /// wind (models don't agree on it): the walkmesh is one surface a point, so a top over the ground is walked on, not under.
    pub fn top_at(&self, x: f32, y: f32) -> Option<(f32, u32)> {
        let ts = self.tops.get(&((x / CELL).floor() as i32, (y / CELL).floor() as i32))?;
        ts.iter().filter_map(|(t, s)| height_on(t, x, y).map(|z| (z, *s))).max_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// The baked objects' triangles, for shadows (None: none baked).
    pub fn occluders(&self) -> Option<&crate::occluders::Occluders> {
        self.occluders.as_ref()
    }
}

/// The tag of an object-mode placeable: how a re-export finds the ones it placed.
pub fn tag(id: u32) -> String {
    format!("{}_p{id}", crate::generator::tag_prefix())
}

/// Placed trees' shade (generator/object_shade.rs), by their index in the scene: the `Material` struct each placeable carries.
pub type TreeShades = std::collections::BTreeMap<usize, mg_gff::Struct>;

/// The object-mode placeables, as the toolset places a blueprint: the blueprint with their appearance, not static, at their place and
/// bearing, tagged by `tag`, scaled by a visual transform as Aurora writes one. Then the trees Trees as placeables takes out of the
/// tiles ([`Placed::placeable`]), the same way but static, unless `shades` shades them.
pub fn instances(game: &mg_rules::GameData, shades: Option<&TreeShades>) -> Result<Vec<mg_gff::Struct>> {
    use anyhow::Context;
    use mg_gff::Value;
    let Some(hm) = crate::heightmap::current() else { return Ok(Vec::new()) };
    let placing = mg_module::instances::Placing { game, item: &|_| None };
    let scene = scene();
    // (The scene's objects are the heightmap's, by index.)
    let tree = |i: usize| scene.as_ref().is_some_and(|s| s.objects.get(i).is_some_and(|p| p.baked && p.placeable));
    // (Across the whole area: its diagonal.)
    let reach = (hm.width as f32).hypot(hm.height as f32) * hm.spacing + 10.0;
    let mut out = Vec::new();
    for (i, o) in hm.objects.iter().enumerate().filter(|&(i, o)| !o.baked || tree(i)) {
        let (Some(row), Some(id)) = (o.appearance, o.id) else { continue };
        let (resref, blueprint) = models::blueprint(game, row)?;
        let at = mg_module::instances::Placement { position: [o.x, o.y, o.z], rotation: o.bearing };
        let mut s = mg_module::instances::instance(&placing, mg_core::ResType::UTP, &blueprint, at, &[])
            .with_context(|| format!("placing {resref}"))?;
        s.set("Tag", Value::String(tag(id).into_bytes()));
        // A tree static: the game draws it as far as the tiles and hides it between the camera and the player as it does a baked
        // crown; not static, the server sends it only within 45 m, so it pops in. A shaded tree is not static (the game reads a
        // placeable's material parameters only for one the server sends), seen across the area instead.
        let shade = shades.and_then(|m| m.get(&i));
        s.set("Static", Value::Byte(u8::from(tree(i) && shade.is_none())));
        if let Some(material) = shade {
            let mut misc = mg_gff::Struct::new(0);
            misc.set("VisibleDistance", Value::Float(reach));
            s.set("MiscVisuals", Value::Struct(misc));
            s.set("Material", Value::Struct(material.clone()));
        }
        if (o.scale - 1.0).abs() > 1e-3 {
            let axis = |v: f32| {
                let mut a = mg_gff::Struct::new(0);
                a.set("TimerType", Value::Int(0));
                a.set("ValueTo", Value::Float(v));
                a.set("LerpType", Value::Int(0));
                Value::Struct(a)
            };
            let mut entry = mg_gff::Struct::new(6);
            entry.set("Scope", Value::Int(0));
            entry.set("AnimationSpeed", axis(1.0));
            for (prefix, v) in [("Scale", o.scale), ("Rotate", 0.0), ("Translate", 0.0)] {
                for a in ["X", "Y", "Z"] {
                    entry.set(&format!("{prefix}{a}"), axis(v));
                }
            }
            s.set("VisTransformList", Value::List(vec![entry]));
        }
        out.push(s);
    }
    Ok(out)
}

/// A triangle's corner: its position, texture coordinates and normal.
type Corner = ([f32; 3], [f32; 2], [f32; 3]);

/// A triangle, its corners' texture coordinates and their normals (zero for a model with none: then they stay zero).
pub type Piece = ([[f32; 3]; 3], [[f32; 2]; 3], [[f32; 3]; 3]);

/// Where edge a-b crosses the plane `p[axis] = at`, on the plane exactly. The edge is taken from its lower end whichever way it is
/// walked, so the two pieces on either side of a cut get the same point, bit for bit.
fn crossing(a: &Corner, b: &Corner, axis: usize, at: f32) -> Corner {
    let (a, b) = if a.0 <= b.0 { (a, b) } else { (b, a) };
    let t = (at - a.0[axis]) / (b.0[axis] - a.0[axis]);
    let mut p = [0.0; 3];
    for (k, value) in p.iter_mut().enumerate() {
        *value = a.0[k] + (b.0[k] - a.0[k]) * t;
    }
    p[axis] = at;
    // (The normal as the texture coordinates, then made unit again: the cut's corners shade as the surface between its ends.)
    let mut n = [0.0; 3];
    for (k, value) in n.iter_mut().enumerate() {
        *value = a.2[k] + (b.2[k] - a.2[k]) * t;
    }
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len > 0.0 {
        n = n.map(|v| v / len);
    }
    (p, [a.1[0] + (b.1[0] - a.1[0]) * t, a.1[1] + (b.1[1] - a.1[1]) * t], n)
}

/// The part of polygon `poly` where `(p[axis] - at) * sign >= 0`.
fn keep(poly: &[Corner], axis: usize, at: f32, sign: f32) -> Vec<Corner> {
    let f = |v: &Corner| (v.0[axis] - at) * sign;
    let mut out = Vec::new();
    for k in 0..poly.len() {
        let (a, b) = (&poly[k], &poly[(k + 1) % poly.len()]);
        let (fa, fb) = (f(a), f(b));
        if fa >= 0.0 {
            out.push(*a);
        }
        // (A corner on the plane is kept as it is, not crossed again.)
        if (fa > 0.0 && fb < 0.0) || (fa < 0.0 && fb > 0.0) {
            out.push(crossing(a, b, axis, at));
        }
    }
    out
}

/// A convex polygon as triangles (a fan from its first corner).
fn fan(poly: &[Corner]) -> Vec<Piece> {
    (1..poly.len().saturating_sub(1))
        .map(|k| ([poly[0].0, poly[k].0, poly[k + 1].0], [poly[0].1, poly[k].1, poly[k + 1].1], [poly[0].2, poly[k].2, poly[k + 1].2]))
        .collect()
}

/// Clips a triangle (positions, UVs and normals) to the square [x0, x1] x [y0, y1]; the pieces as triangles.
pub fn clip((tri, uv, nrm): Piece, x0: f32, x1: f32, y0: f32, y1: f32) -> Vec<Piece> {
    let mut poly: Vec<Corner> = (0..3).map(|k| (tri[k], uv[k], nrm[k])).collect();
    for (axis, at, sign) in [(0, x0, 1.0), (0, x1, -1.0), (1, y0, 1.0), (1, y1, -1.0)] {
        if poly.is_empty() {
            break;
        }
        poly = keep(&poly, axis, at, sign);
    }
    fan(&poly)
}

/// Splits a triangle at height `z`: the pieces below and those above. A triangle on one side is that side's whole; the pieces of
/// one that crosses share their cut edge's points exactly, so nothing opens between them.
pub fn split_at_height((tri, uv, nrm): Piece, z: f32) -> (Vec<Piece>, Vec<Piece>) {
    if tri.iter().all(|p| p[2] <= z) {
        return (vec![(tri, uv, nrm)], Vec::new());
    }
    if tri.iter().all(|p| p[2] >= z) {
        return (Vec::new(), vec![(tri, uv, nrm)]);
    }
    let poly: Vec<Corner> = (0..3).map(|k| (tri[k], uv[k], nrm[k])).collect();
    (fan(&keep(&poly, 2, z, -1.0)), fan(&keep(&poly, 2, z, 1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_s_digest_changes_with_what_casts_its_shadow() {
        let f = Flat {
            mesh: nwn_bake::Flat {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 2.0]],
                uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                groups: vec![("leaves".into(), 0, 1)],
                transparency: vec![0],
                ..Default::default()
            },
            ..Default::default()
        };
        let base = model_digest(&f);
        assert_eq!(base, model_digest(&f.clone()));
        let changed = |change: &dyn Fn(&mut Flat)| {
            let mut g = f.clone();
            change(&mut g);
            model_digest(&g)
        };
        assert_ne!(base, changed(&|g| g.positions[2][2] = 3.0), "a corner moved");
        assert_ne!(base, changed(&|g| g.uvs[1][0] = 0.5), "its texture coordinates");
        assert_ne!(base, changed(&|g| g.groups[0].0 = "bark".into()), "its texture");
        assert_ne!(base, changed(&|g| g.transparency[0] = 1), "its transparency");
    }

    #[test]
    fn an_object_whose_model_can_t_be_read_stands_with_no_triangles_and_blocks_nothing() {
        let o = |model: &str, x: f32| Object {
            model: model.into(),
            x,
            y: 5.0,
            z: 0.0,
            bearing: 0.0,
            scale: 1.0,
            solid: true,
            baked: true,
            appearance: None,
            id: None,
            top: None,
        };
        let list = [o("ls_no_such_mdl", 5.0), o("ls_no_such_mdl", 15.0), o("ls_nor_this_one", 25.0)];
        let scene = build(&list, 0, [30.0, 10.0], false, false);
        // (Kept in the list: the generator matches objects to the area's by index.)
        assert_eq!(scene.objects.len(), 3);
        assert!(scene.objects.iter().all(|p| p.positions.is_empty() && p.footprint.is_empty()));
        assert_eq!(scene.objects[1].min, [15.0, 5.0, 0.0]);
        assert_eq!(scene.missing, ["ls_no_such_mdl", "ls_nor_this_one"]);
        assert!(!scene.blocks(5.0, 5.0));
    }

    #[test]
    fn a_walkable_top_is_walked_where_it_covers_and_blocks_only_where_it_doesn_t() {
        // A 2 m box 1 m high, its footprint 3 m wide (wider than its top), and a plain one beside it.
        let quad = |z: f32, x0: f32, x1: f32| vec![[x0, -1.0, z], [x1, -1.0, z], [x1, 1.0, z], [x0, -1.0, z], [x1, 1.0, z], [x0, 1.0, z]];
        let mut f = Flat::default();
        f.mesh.positions =
            [quad(1.0, -1.0, 1.0), quad(0.0, -1.0, 1.0), vec![[-1.0, -1.0, 0.0], [-1.0, -1.0, 1.0], [-1.0, 1.0, 1.0]]].concat();
        f.mesh.footprint = vec![[[-1.5, -1.5], [1.5, -1.5], [1.5, 1.5]], [[-1.5, -1.5], [1.5, 1.5], [-1.5, 1.5]]];
        let f = Arc::new(f);
        let o = |x: f32, top: Option<u32>, baked: bool| Object {
            model: "box".into(),
            x,
            y: 5.0,
            z: 0.5,
            bearing: 0.0,
            scale: 1.0,
            solid: true,
            baked,
            appearance: None,
            id: None,
            top,
        };
        let list = [o(5.0, Some(5), true), o(15.0, None, true), o(25.0, Some(5), false)];
        let scene = build_with(&list, 0, [30.0, 10.0], false, false, &|_| Ok(f.clone()));
        // The highest face, whichever way it winds; nothing off the top.
        assert_eq!(scene.top_at(5.5, 5.5), Some((1.5, 5)));
        assert_eq!(scene.top_at(6.2, 5.0), None);
        assert!(!scene.blocks(5.5, 5.5) && scene.blocks(6.2, 5.0), "its footprint blocks only past its top");
        assert!(scene.blocks(15.5, 5.5) && scene.top_at(15.5, 5.5).is_none(), "the plain one only blocks");
        assert!(scene.blocks(25.5, 5.5) && scene.top_at(25.5, 5.5).is_none(), "a placeable's top isn't walked: its walkmesh blocks");
        assert!(scene.near_top(6.5, 5.0, 0.5) && !scene.near_top(15.0, 5.0, 0.5));
    }

    #[test]
    fn trees_as_placeables_takes_only_tall_objects_inside_the_area_out_of_the_tiles() {
        // A 6 m tree and a 2 m bush, as boxes of one triangle each.
        let model = |h: f32| {
            let mut f = Flat::default();
            f.mesh.positions = vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, h]];
            f.mesh.footprint = vec![[[-1.0, -1.0], [1.0, -1.0], [0.0, 1.0]]];
            Arc::new(f)
        };
        let (tree, bush) = (model(6.0), model(2.0));
        let o = |m: &str, x: f32, appearance: Option<u32>| Object {
            model: m.into(),
            x,
            y: 5.0,
            z: 0.0,
            bearing: 0.0,
            scale: 1.0,
            solid: true,
            baked: true,
            appearance,
            id: Some(1),
            top: None,
        };
        let list = [o("tree", 5.0, Some(1)), o("bush", 15.0, Some(2)), o("tree", 35.0, Some(1)), o("tree", 25.0, None)];
        let load = |m: &str| Ok(if m == "tree" { tree.clone() } else { bush.clone() });
        let placeable =
            |trees| build_with(&list, 0, [30.0, 10.0], true, trees, &load).objects.iter().map(|p| p.placeable).collect::<Vec<_>>();
        assert_eq!(placeable(false), [false; 4], "off: all baked, as before");
        // The bush stays baked, the halo's tree too (a placeable can't stand past the edge), and one with no placeables.2da row.
        assert_eq!(placeable(true), [true, false, false, false]);
        let scene = build_with(&list, 0, [30.0, 10.0], true, true, &load);
        assert!(scene.objects[0].baked, "it is still baked for shadows (occluders.rs takes the baked ones)");
        assert!(scene.blocks(5.0, 4.5), "and blocks walking");
    }

    #[test]
    fn a_triangle_across_a_tile_edge_is_split_between_the_tiles() {
        let tri = [[8.0, 2.0, 0.0], [12.0, 2.0, 1.0], [8.0, 6.0, 0.0]];
        let uv = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        // (Normals: west at the first corner, east at the second.)
        let nrm = [[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        let area = |ps: &[Piece]| {
            ps.iter()
                .map(|(t, ..)| ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1])).abs() / 2.0)
                .sum::<f32>()
        };
        let left = clip((tri, uv, nrm), 0.0, 10.0, 0.0, 10.0);
        let right = clip((tri, uv, nrm), 10.0, 20.0, 0.0, 10.0);
        assert!((area(&left) + area(&right) - 8.0).abs() < 1e-4);
        // Past x = 10: the corner (10, 2), (12, 2), (10, 4).
        assert!((area(&right) - 2.0).abs() < 1e-4);
        // The cut's height, UV and normal are interpolated, the normal made unit again. Halfway from west to east it is zero, and
        // stays zero rather than pointing anywhere.
        let cut = right
            .iter()
            .flat_map(|(t, u, n)| t.iter().zip(u).zip(n))
            .find(|((p, _), _)| (p[0] - 10.0).abs() < 1e-5 && (p[1] - 2.0).abs() < 1e-5)
            .unwrap();
        assert!((cut.0.0[2] - 0.5).abs() < 1e-5 && (cut.0.1[0] - 0.5).abs() < 1e-5);
        assert_eq!(*cut.1, [0.0; 3]);
        // Where (10, 4) cuts edge 1-2: from east (1, 0, 0) halfway to up (0, 0, 1), made unit.
        let far = right.iter().flat_map(|(t, _, n)| t.iter().zip(n)).find(|(p, _)| (p[1] - 4.0).abs() < 1e-5).unwrap().1;
        let h = std::f32::consts::FRAC_1_SQRT_2;
        assert!((far[0] - h).abs() < 1e-5 && far[1].abs() < 1e-6 && (far[2] - h).abs() < 1e-5, "{far:?}");
    }
}
