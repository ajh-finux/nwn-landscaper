// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! An imported area's untouched tiles, kept as the original tileset's own in the export.
//!
//! At import, `<name>.import/keep.json` records each original tile (its model, rotation, height, path node, minimap and lights)
//! and a fingerprint of everything an export draws a tile from (its heights and paint with a sample around it, its water, the
//! baked objects and ambience near it, its lights), plus one of what applies to the whole area (the ground style, the water's
//! look, the shadows, a cave's settings). At export, a tile whose fingerprint still matches, in an area whose own one does too, names the
//! original model in the generated `.set` instead of being made again: nothing of it goes in the hak, and the game draws and walks
//! it as before. The tiles around it are planned to meet it (its walkmesh and path node are fixed in the plan).
//!
//! An import made before this file existed has none, and an export rebuilds every tile, as before. `LS_REBUILD_ALL` does too.

use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};

use crate::heightmap::Heightmap;

/// keep.json's format (2: objects counted in the editor's save steps; 3: the original border, each tile's edge keys and the
/// tileset's edge table). Version 2 keeps tiles with the Landscaper's scenery past the edge; another is read as "no keep.json":
/// every tile is rebuilt.
pub const VERSION: u32 = 3;
/// The oldest keep.json whose tiles an export keeps.
const KEEPS_FROM: u32 = 2;
/// Samples a tile side (0.625 m each).
const PER: usize = 16;
/// Metres around a tile in which a baked object or ambience placement counts as the tile's (one standing beside it may reach in).
const NEAR: f32 = 5.0;

/// One original tile as the export places it again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tile {
    /// Its model (and walkmesh) resref.
    pub model: String,
    /// The area's `Tile_Orientation`: quarter turns anticlockwise.
    pub orientation: u8,
    /// The area's `Tile_Height`, in the original tileset's steps.
    pub height: i32,
    /// The original `.set`'s `PathNode` letter.
    pub path_node: char,
    /// The original `.set`'s `Orientation` (degrees: 0, 90, 180, 270).
    pub path_orientation: i32,
    /// `VisibilityNode` and `VisibilityOrientation`.
    pub visibility: (String, i32),
    /// `ImageMap2D`: its minimap.
    pub minimap: String,
    /// The `.set`'s MainLight1/2, SourceLight1/2, AnimLoop1-3 flags.
    pub set_flags: [bool; 7],
    /// The area's Tile_MainLight1/2, Tile_SrcLight1/2 and Tile_AnimLoop1-3.
    pub are: [u8; 7],
    /// What the tile looked like at import ([`fingerprints`]).
    pub fingerprint: String,
    /// Its `.set` corner terrains (TopLeft, TopRight, BottomLeft, BottomRight, `+` after a raised one) and crossers (Top, Right,
    /// Bottom, Left), in its own frame: the keys the game picks the border past it by (version 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<([String; 4], [String; 4])>,
    /// A boundary tile's outer side(s) at import ([`rims`]): rebuilt with them unchanged, it keeps the original border.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rim: String,
}

/// One row of a tileset's `<tileset>_edge.2da` (an empty corner or edge is `****` in the file).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeRow {
    pub corner1: String,
    pub edge: String,
    pub corner2: String,
    pub height: i32,
    pub model: String,
}

/// What an import recorded of its original tiles (`keep.json`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub version: u32,
    /// The original tileset.
    pub tileset: String,
    /// Its height step (m): the export's, so the original tiles stand where they stood.
    pub transition: f32,
    /// Its environment map (what shiny surfaces reflect).
    pub env_map: String,
    /// Its `[GRASS]` section, as the `.set` writes it.
    pub grass: String,
    /// The whole area's fingerprint at import ([`fingerprints`]).
    pub area: String,
    /// Each tile, rows from the south: None when it can't be kept (no model, say).
    pub tiles: Vec<Option<Tile>>,
    /// Tiles whose model draws on another's square (a 2 x 2 group's one model): kept or rebuilt together.
    pub joins: Vec<(usize, usize)>,
    /// The original tileset's edge table, from the module's haks or the game (version 3; None: it has none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_rows: Option<Vec<EdgeRow>>,
}

/// The tiles an export keeps.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// Each tile: Some when it is kept.
    pub tiles: Vec<Option<Tile>>,
    /// Each original tile, kept or not: a rebuilt one prefers its original's path node, which its kept neighbours' match.
    pub originals: Vec<Option<Tile>>,
    /// The original tileset, its height step, environment map and grass.
    pub tileset: String,
    pub transition: f32,
    pub env_map: String,
    pub grass: String,
    /// Why nothing could be kept, or why some tiles couldn't, in words for the builder.
    pub notes: Vec<String>,
    /// The original tileset's edge table, when the import recorded it (version 3).
    pub edge_rows: Option<Vec<EdgeRow>>,
    /// Each boundary tile's outer side(s) now ([`rims`]).
    pub rims: Vec<String>,
}

impl Plan {
    /// How many tiles are kept.
    pub fn count(&self) -> usize {
        self.tiles.iter().flatten().count()
    }
}

/// A short stable digest (sha1's first 8 bytes, as hex).
fn digest(h: sha1::Sha1) -> String {
    use sha1::Digest;
    h.finalize()[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// Steps an object's place is saved to by the editor (`area.js` OBJECT_STEPS: a millimetre, a ten-thousandth of a degree or of
/// its size), a particle's height by its export (`ambience.js`: a centimetre). A fingerprint counts them in these steps: an import's
/// objects are placed to the bit, and the editor's first save of it would otherwise change every tile they stand near.
const MM: f64 = 1000.0;
const CM: f64 = 100.0;
const TURN: f64 = 10000.0;

/// `v` in steps of `1 / per`, rounded as JavaScript's `Math.round` does (half up).
fn steps(v: f32, per: f64) -> i64 {
    (f64::from(v) * per + 0.5).floor() as i64
}

/// The area's fingerprint and each tile's (rows from the south): what the export draws a tile from. Equal before and after, the
/// tile would come out as the import found it.
pub fn fingerprints(hm: &Heightmap) -> (String, Vec<String>) {
    use sha1::Digest;
    let mut area = sha1::Sha1::new();
    area.update(format!("{} {} {}", hm.tiles, hm.tiles_y, hm.spacing).as_bytes());
    area.update(format!("{} {} {:?} {:?}", hm.underground, hm.interior, hm.roof, hm.shadow).as_bytes());
    // What changes how the Landscaper draws every tile (not light, fog or sky: the area's, the original tiles' as much as ours).
    // (The ground's choice as an import's record wrote it, from the atmosphere before the Export dialog: `"blended"` or nothing.)
    let blended =
        crate::export_settings::Settings::of(hm.export.as_ref(), hm.atmosphere.as_ref()).ground == crate::atmosphere::Ground::Blended;
    area.update(format!("ground={}", if blended { "\"blended\"" } else { "" }).as_bytes());
    let a = hm.atmosphere.as_ref();
    area.update(
        format!("water={}", a.and_then(|a| a.get("water")).filter(|v| !v.is_null()).map_or_default(ToString::to_string)).as_bytes(),
    );
    let (w, h) = (hm.tiles, hm.tiles_y);
    let edge = hm.halo.is_some() && hm.export_settings().edge;
    let mut tiles = Vec::with_capacity(w * h);
    let bits = |v: f32| if v.is_nan() { u32::MAX } else { v.to_bits() };
    for ty in 0..h {
        for tx in 0..w {
            let mut t = sha1::Sha1::new();
            // The tile's samples and one more around it (the walkmesh's slope test and the seams look one sample over).
            let (i0, i1) = ((tx * PER).saturating_sub(1), (tx * PER + PER + 1).min(hm.width - 1));
            let (j0, j1) = ((ty * PER).saturating_sub(1), (ty * PER + PER + 1).min(hm.height - 1));
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let k = j * hm.width + i;
                    t.update(bits(hm.data[k]).to_le_bytes());
                    // Paint by its texture, not its place in the palette (a texture added to it changes no tile).
                    let paint = |m: u8| hm.palette.get(usize::from(m)).map_or("", String::as_str);
                    t.update(paint(hm.materials.get(k).copied().unwrap_or(0)).as_bytes());
                    let [second, weight] = hm.blend.get(k).copied().unwrap_or([0, 0]);
                    t.update(paint(second).as_bytes());
                    t.update([0, weight]);
                    t.update(bits(hm.water.get(k).copied().unwrap_or(f32::NAN)).to_le_bytes());
                    t.update(bits(hm.ceiling.get(k).copied().unwrap_or(f32::NAN)).to_le_bytes());
                    t.update(bits(hm.rim.get(k).copied().unwrap_or(f32::NAN)).to_le_bytes());
                }
            }
            t.update(hm.lights.get(ty * w + tx).copied().unwrap_or([0, 0]));
            let (x0, y0) = (tx as f32 * 10.0 - NEAR, ty as f32 * 10.0 - NEAR);
            let near = |x: f32, y: f32| x >= x0 && x <= x0 + 10.0 + 2.0 * NEAR && y >= y0 && y <= y0 + 10.0 + 2.0 * NEAR;
            // (Which tiles are near goes by the saved place too.)
            let saved = |v: f32| (steps(v, MM) as f64 / MM) as f32;
            for o in hm.objects.iter().filter(|o| o.baked && near(saved(o.x), saved(o.y))) {
                let at = [steps(o.x, MM), steps(o.y, MM), steps(o.z, MM), steps(o.bearing, TURN), steps(o.scale, TURN)];
                t.update(format!("o {} {at:?}", o.model).as_bytes());
                t.update([u8::from(o.solid)]);
            }
            for p in hm.ambience.iter().filter(|p| near(saved(p.x), saved(p.y))) {
                let at = [steps(p.x, MM), steps(p.y, MM), steps(p.z, CM), steps(p.scale, TURN), steps(p.bearing, TURN)];
                t.update(format!("a {} {at:?}", p.kind).as_bytes());
            }
            for e in hm.entrances.iter().filter(|e| near(e.x, e.y) || e.width.max(e.depth) > NEAR) {
                t.update(format!("e {e:?}").as_bytes());
            }
            // The edge band is drawn by the boundary tiles' own models, when the export builds it (an import records none).
            if edge && (tx == 0 || ty == 0 || tx + 1 == w || ty + 1 == h) {
                t.update(b"halo");
            }
            tiles.push(digest(t));
        }
    }
    (digest(area), tiles)
}

/// Every tile's original walkmesh as faces (tile-centred, turned as placed, z above the tile's base) and their surfacemat rows.
pub fn walkmesh(game: &mg_rules::GameData, model: &str, orientation: u8) -> Result<Vec<([Vec3; 3], u32)>> {
    use mg_mdl::NodeKind;
    use mg_mdl::walkmesh::{Walkmesh, WalkmeshKind};
    let data = game.resman.get_named(model, mg_core::ResType::WOK).with_context(|| format!("no walkmesh {model}"))?;
    let wok = Walkmesh::read(&data, WalkmeshKind::Tile)?;
    let turn = Mat4::from_rotation_z(f32::from(orientation % 4) * std::f32::consts::FRAC_PI_2);
    let mut pose: Vec<Mat4> = Vec::with_capacity(wok.model.nodes.len());
    let mut out = Vec::new();
    for (i, n) in wok.model.nodes.iter().enumerate() {
        let local = Mat4::from_scale_rotation_translation(
            Vec3::splat(n.scale),
            glam::Quat::from_array(n.orientation).normalize(),
            Vec3::from_array(n.position),
        );
        pose.push(match n.parent.filter(|&p| p < i) {
            Some(p) => pose[p] * local,
            None => local,
        });
        let NodeKind::Mesh(mesh) = &n.kind else { continue };
        for f in &mesh.faces {
            out.push((
                f.vertices.map(|v| turn.transform_point3(pose[i].transform_point3(Vec3::from_array(mesh.vertices[v as usize])))),
                f.material,
            ));
        }
    }
    Ok(out)
}

/// The path-node orientation (0-3) a kept tile's layout has in the area's frame: the `.set`'s, turned with the tile (both turn
/// anticlockwise, tileset spec SET-FILE-011, SET-NODE-002, SET-TILE-003).
pub fn area_path_orientation(t: &Tile) -> u8 {
    (((t.path_orientation.rem_euclid(360) / 90) as u8) + t.orientation) % 4
}

/// The tiles kept: those whose fingerprint at import matches now, in an area whose own one does too, and every tile joined to
/// them kept too. `now`: [`fingerprints`] of the area as it is.
pub fn plan_of(rec: &Record, now: &(String, Vec<String>)) -> Plan {
    let mut plan = Plan {
        tileset: rec.tileset.clone(),
        transition: rec.transition,
        env_map: rec.env_map.clone(),
        grass: rec.grass.clone(),
        ..Plan::default()
    };
    if !(KEEPS_FROM..=VERSION).contains(&rec.version) || rec.tiles.len() != now.1.len() {
        plan.notes.push("every tile rebuilt: this import is from an older Landscaper (import the area again to keep its tiles)".into());
        return plan;
    }
    if rec.area != now.0 {
        plan.notes.push(
            "every tile rebuilt: something that changes every tile changed (the ground style, the water's look, the shadows or the \
             cave settings)"
                .into(),
        );
        return plan;
    }
    let mut keep: Vec<bool> = rec.tiles.iter().zip(&now.1).map(|(t, f)| t.as_ref().is_some_and(|t| t.fingerprint == *f)).collect();
    // Joined tiles: rebuilt if any of them is.
    loop {
        let mut changed = false;
        for &(a, b) in &rec.joins {
            if a < keep.len() && b < keep.len() && keep[a] != keep[b] {
                keep[a] = false;
                keep[b] = false;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    plan.originals.clone_from(&rec.tiles);
    plan.edge_rows.clone_from(&rec.edge_rows);
    plan.tiles = rec.tiles.iter().zip(&keep).map(|(t, k)| if *k { t.clone() } else { None }).collect();
    plan
}

/// keep.json of the import called `name`, if it has one that reads.
fn record(name: &str) -> Option<Record> {
    let d = std::fs::read(crate::paint::import_dir(name).join("keep.json")).ok()?;
    serde_json::from_slice(&d).ok()
}

/// The current area's kept tiles (None: an area that isn't an import, or one whose export settings rebuild every tile, or
/// `LS_REBUILD_ALL`), worked out once a terrain load.
pub fn plan() -> Option<Arc<Plan>> {
    static CACHE: Mutex<Option<(u64, Option<Arc<Plan>>)>> = Mutex::new(None);
    let hm = crate::heightmap::current()?;
    let mut cache = CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((serial, p)) = cache.as_ref()
        && *serial == hm.serial
    {
        return p.clone();
    }
    let p = compute(&hm).map(Arc::new);
    *cache = Some((hm.serial, p.clone()));
    p
}

fn compute(hm: &Heightmap) -> Option<Plan> {
    if hm.export_settings().rebuild_all || std::env::var_os("LS_NO_ORIGINAL").is_some() || std::env::var_os("LS_REUSE").is_some() {
        return None;
    }
    let name = hm
        .palette
        .iter()
        .map(String::as_str)
        .chain(hm.objects.iter().map(|o| o.model.as_str()))
        .find_map(|id| id.strip_prefix(crate::paint::IMPORT))
        .map(|rest| rest.split(':').next().unwrap_or(rest).to_string())?;
    let Some(rec) = record(&name) else {
        return Some(Plan {
            notes: vec!["every tile rebuilt: this import is from an older Landscaper (import the area again to keep its tiles)".into()],
            ..Plan::default()
        });
    };
    let mut p = plan_of(&rec, &fingerprints(hm));
    p.rims = rims(hm);
    // The plan reads a kept tile's walkmesh from the editor's game: one it can't find is rebuilt (its tileset's hak isn't among the
    // editor's haks), rather than planned around nothing.
    if let Ok(game) = crate::models::game() {
        let (mut missing, mut tiles) = (std::collections::BTreeSet::new(), 0);
        for t in &mut p.tiles {
            if t.as_ref().is_some_and(|k| game.resman.get_named(&k.model, mg_core::ResType::WOK).is_err()) {
                missing.insert(t.take().map_or_default(|k| k.model));
                tiles += 1;
            }
        }
        if !missing.is_empty() {
            p.notes.push(format!(
                "{tiles} original tiles rebuilt: the {} tileset's walkmeshes ({}...) aren't in the editor's haks (set the module's haks)",
                rec.tileset,
                missing.iter().next().map_or("", String::as_str)
            ));
        }
    }
    (p.count() > 0 || !p.notes.is_empty()).then_some(p)
}

/// The kept tile at (tx, ty), if it is.
pub fn kept(tx: usize, ty: usize) -> Option<Tile> {
    let p = plan()?;
    let w = crate::heightmap::current()?.tiles;
    p.tiles.get(ty * w + tx).cloned().flatten()
}

/// The original tile at (tx, ty) of an import whose export keeps some, kept or not.
pub fn original(tx: usize, ty: usize) -> Option<Tile> {
    let p = plan().filter(|p| p.count() > 0)?;
    let w = crate::heightmap::current()?.tiles;
    p.originals.get(ty * w + tx).cloned().flatten()
}

/// The original tile whose own border the game draws past boundary tile (tx, ty): with the original border chosen (the export
/// settings' default for an import), no band built past the edge, an import that recorded its tileset's edge table, and the tile
/// kept, or rebuilt with its outer sides as the import found them.
pub fn border(tx: usize, ty: usize) -> Option<Tile> {
    let hm = crate::heightmap::current()?;
    let p = plan()?;
    p.edge_rows.as_ref()?;
    if !hm.export_settings().original_border || hm.halo.is_some() {
        return None;
    }
    border_of(&p, hm.tiles, hm.tiles_y, tx, ty)
}

/// [`border`] in plan `p` of a `w` by `h` tile area.
pub fn border_of(p: &Plan, w: usize, h: usize, tx: usize, ty: usize) -> Option<Tile> {
    if !(tx == 0 || ty == 0 || tx + 1 == w || ty + 1 == h) {
        return None;
    }
    let i = ty * w + tx;
    let t = p.originals.get(i).cloned().flatten().filter(|t| t.keys.is_some())?;
    let kept = p.tiles.get(i).is_some_and(Option::is_some);
    (kept || (!t.rim.is_empty() && p.rims.get(i) == Some(&t.rim))).then_some(t)
}

/// Each tile's outer sides' digest (rows from the south; empty inside the area): the boundary's samples and the next ones in,
/// their heights, paint and water. What the border past it is drawn to meet.
pub fn rims(hm: &Heightmap) -> Vec<String> {
    use sha1::Digest;
    let (w, h) = (hm.tiles, hm.tiles_y);
    let bits = |v: f32| if v.is_nan() { u32::MAX } else { v.to_bits() };
    let paint = |m: u8| hm.palette.get(usize::from(m)).map_or("", String::as_str);
    let mut out = Vec::with_capacity(w * h);
    for ty in 0..h {
        for tx in 0..w {
            let sides = [ty + 1 == h, tx + 1 == w, ty == 0, tx == 0];
            if !sides.contains(&true) {
                out.push(String::new());
                continue;
            }
            let mut d = sha1::Sha1::new();
            let (i0, i1, j0, j1) = (tx * PER, (tx * PER + PER).min(hm.width - 1), ty * PER, (ty * PER + PER).min(hm.height - 1));
            let mut cells = Vec::new();
            for (s, on) in sides.iter().enumerate() {
                if !on {
                    continue;
                }
                for k in 0..=PER {
                    for depth in 0..2 {
                        cells.push(match s {
                            0 => ((i0 + k).min(i1), j1 - depth),
                            1 => (i1 - depth, (j0 + k).min(j1)),
                            2 => ((i0 + k).min(i1), j0 + depth),
                            _ => (i0 + depth, (j0 + k).min(j1)),
                        });
                    }
                }
            }
            for (i, j) in cells {
                let k = j * hm.width + i;
                d.update(bits(hm.data[k]).to_le_bytes());
                d.update(paint(hm.materials.get(k).copied().unwrap_or(0)).as_bytes());
                let [second, weight] = hm.blend.get(k).copied().unwrap_or([0, 0]);
                d.update(paint(second).as_bytes());
                d.update([0, weight]);
                d.update(bits(hm.water.get(k).copied().unwrap_or(f32::NAN)).to_le_bytes());
            }
            out.push(digest(d));
        }
    }
    out
}

/// A `.set` tile's edge keys as the game stores them ([`Tile::keys`]): a corner with a height gets one `+` (tileset spec
/// SET-FILE-021).
pub fn set_keys(s: &mg_set::Tile) -> ([String; 4], [String; 4]) {
    let corners = s.corners.clone().map(|(name, height)| if height != 0 { format!("{name}+") } else { name });
    (corners, s.edges.clone())
}

/// The rows of an `_edge` 2da, in file order (`****` read as empty). A row without a model is kept: it leaves its cells empty.
pub fn edge_rows_of(t: &mg_2da::TwoDa) -> Vec<EdgeRow> {
    let text = |row: usize, col: &str| t.get(row, col).map(str::trim).filter(|v| *v != "****").unwrap_or("").to_string();
    (0..t.len())
        .map(|row| EdgeRow {
            corner1: text(row, "Corner1"),
            edge: text(row, "Edge"),
            corner2: text(row, "Corner2"),
            height: t.get_int(row, "Height").unwrap_or(0),
            model: text(row, "Model"),
        })
        .collect()
}

/// The `[GRASS]` section of a tileset's grass.
pub fn grass_section(g: &mg_set::Grass) -> String {
    if !g.enabled {
        return "[GRASS]\nGrass=0\n\n".into();
    }
    let ([ar, ag, ab], [dr, dg, db]) = (g.ambient, g.diffuse);
    format!(
        "[GRASS]\nGrass=1\nGrassTextureName={}\nDensity={:.3}\nHeight={:.3}\nAmbientRed={ar:.3}\nAmbientGreen={ag:.3}\n\
         AmbientBlue={ab:.3}\nDiffuseRed={dr:.3}\nDiffuseGreen={dg:.3}\nDiffuseBlue={db:.3}\n\n",
        g.texture.as_deref().unwrap_or("grass"),
        g.density,
        g.height
    )
}

/// Writes `keep.json` for the import whose heightmap header is `header` (already written), from its original tiles.
pub fn write(dir: &std::path::Path, header: &std::path::Path, mut rec: Record) -> Result<()> {
    let hm = crate::heightmap::read(header)?;
    let (area, tiles) = fingerprints(&hm);
    rec.version = VERSION;
    rec.area = area;
    for ((t, f), r) in rec.tiles.iter_mut().zip(tiles).zip(rims(&hm)) {
        if let Some(t) = t {
            t.fingerprint = f;
            t.rim = r;
        }
    }
    std::fs::write(dir.join("keep.json"), serde_json::to_vec(&rec)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 3 by 3 tile area at `dir`, flat at 1 m, read back.
    fn area(dir: &std::path::Path, edit: impl Fn(&mut Vec<f32>, &mut serde_json::Value)) -> Arc<Heightmap> {
        std::fs::create_dir_all(dir).unwrap();
        let n = 3 * PER + 1;
        let mut heights = vec![1.0f32; n * n];
        let mut header = serde_json::json!({
            "name": "t", "tiles": 3, "spacing": 0.625, "width": n, "height": n, "data": "t.f32",
            "palette": ["@import:t"],
            "objects": [{ "model": "@import:t:0101_1", "x": 15.0, "y": 15.0, "z": 1.0, "bearing": 0.0, "scale": 1.0, "solid": true, "baked": true }],
        });
        edit(&mut heights, &mut header);
        std::fs::write(dir.join("t.f32"), heights.iter().flat_map(|h| h.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        std::fs::write(dir.join("t.json"), header.to_string()).unwrap();
        crate::heightmap::read(&dir.join("t.json")).unwrap()
    }

    fn changed(a: &(String, Vec<String>), b: &(String, Vec<String>)) -> Vec<usize> {
        a.1.iter().zip(&b.1).enumerate().filter(|(_, (x, y))| x != y).map(|(i, _)| i).collect()
    }

    #[test]
    fn a_tile_counts_as_changed_only_where_its_own_ground_or_whats_on_it_changed() {
        let dir = std::env::temp_dir().join(format!("ls-keep-{}", std::process::id()));
        let n = 3 * PER + 1;
        let before = fingerprints(&area(&dir, |_, _| {}));
        assert_eq!(before, fingerprints(&area(&dir, |_, _| {})), "the same area, the same fingerprints");
        // A hill in the middle of the south-west tile: that tile alone.
        let hill = fingerprints(&area(&dir, |h, _| h[8 * n + 8] = 3.0));
        assert_eq!(before.0, hill.0);
        assert_eq!(changed(&before, &hill), vec![0]);
        // A sample on the edge between tiles 0 and 1 (and one in from it): both; the one sample past the edge counts too.
        assert_eq!(changed(&before, &fingerprints(&area(&dir, |h, _| h[8 * n + PER] = 3.0))), vec![0, 1]);
        assert_eq!(changed(&before, &fingerprints(&area(&dir, |h, _| h[8 * n + PER + 1] = 3.0))), vec![0, 1]);
        // The middle tile's tree moved a little: it and the tiles within reach of it.
        let moved = fingerprints(&area(&dir, |_, j| j["objects"][0]["x"] = serde_json::json!(15.5)));
        assert_eq!(changed(&before, &moved), (0..9).collect::<Vec<_>>(), "5 m around the middle tile is all of a 3 x 3 area");
        // Placed to the bit at import, saved by the editor to the millimetre: the same.
        let saved = fingerprints(&area(&dir, |_, j| {
            j["objects"][0]["x"] = serde_json::json!(15.000_3);
            j["objects"][0]["z"] = serde_json::json!(0.999_8);
        }));
        assert_eq!(before, saved, "the editor's save of an untouched object changes no tile");
        // The ground style: the whole area. An area that never chose is blended.
        let blended = fingerprints(&area(&dir, |_, j| j["atmosphere"] = serde_json::json!({ "ground": "blended" })));
        assert_eq!(before, blended);
        let baked = fingerprints(&area(&dir, |_, j| j["export"] = serde_json::json!({ "ground": "baked" })));
        assert_ne!(before.0, baked.0);
        // The fog doesn't.
        let fog = fingerprints(&area(&dir, |_, j| j["atmosphere"] = serde_json::json!({ "fogClip": 80 })));
        assert_eq!(before, fog);
        // The Export dialog's blended ground is the old atmosphere's: an import's record stays good.
        let chosen = fingerprints(&area(&dir, |_, j| j["export"] = serde_json::json!({ "ground": "blended" })));
        assert_eq!(chosen, blended);
        // Its other settings change no tile: the picture size only changes the tiles built anyway.
        let other = fingerprints(&area(&dir, |_, j| j["export"] = serde_json::json!({ "picture": 1024, "edge": "none" })));
        assert_eq!(before, other);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_band_past_the_edge_changes_the_edge_tiles_only_when_the_export_builds_scenery_on_it() {
        let dir = std::env::temp_dir().join(format!("ls-keep-band-{}", std::process::id()));
        let n = 3 * PER + 1;
        let before = fingerprints(&area(&dir, |_, _| {}));
        // The editor's band: a tile of samples more on each side, the area's own in its middle, a ridge along its far south.
        let band = |h: &mut Vec<f32>, j: &mut serde_json::Value, export: serde_json::Value| {
            let full = n + 2 * PER;
            *h = vec![1.0; full * full];
            h[..full].fill(4.0);
            j["halo"] = PER.into();
            j["export"] = export;
        };
        let built = fingerprints(&area(&dir, |h, j| band(h, j, serde_json::json!({}))));
        assert_eq!(before.0, built.0);
        assert_eq!(changed(&before, &built), [0, 1, 2, 3, 5, 6, 7, 8], "the edge tiles draw the scenery past them");
        let none = fingerprints(&area(&dir, |h, j| band(h, j, serde_json::json!({ "edge": "none" }))));
        assert_eq!(before, none, "with no scenery past the edge, the band draws in no tile");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rebuild_every_tile_in_the_export_settings_keeps_none() {
        if std::env::var_os("LS_REBUILD_ALL").is_some() {
            return; // (the switch rebuilds every area's tiles)
        }
        let dir = std::env::temp_dir().join(format!("ls-keep-all-{}", std::process::id()));
        // (An import without its record keeps none either, but plans: it says why.)
        assert!(compute(&area(&dir, |_, _| {})).is_some());
        assert!(compute(&area(&dir, |_, j| j["export"] = serde_json::json!({ "tiles": "rebuild" }))).is_none());
        assert!(compute(&area(&dir, |_, j| j["export"] = serde_json::json!({ "tiles": "keep" }))).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tile(f: &str) -> Option<Tile> {
        Some(Tile {
            model: "ttr01_a01_01".into(),
            orientation: 1,
            height: 0,
            path_node: 'c',
            path_orientation: 270,
            visibility: ("A".into(), 0),
            minimap: "mitr01_a01".into(),
            set_flags: [true; 7],
            are: [0; 7],
            fingerprint: f.into(),
            keys: None,
            rim: String::new(),
        })
    }

    #[test]
    fn kept_tiles_are_the_matching_ones_and_joined_tiles_go_together() {
        let rec = Record {
            version: VERSION,
            transition: 5.0,
            area: "a".into(),
            tiles: vec![tile("0"), tile("1"), tile("2"), None],
            joins: vec![(1, 2)],
            ..Record::default()
        };
        let now = |f: [&str; 4]| ("a".to_string(), f.iter().map(ToString::to_string).collect::<Vec<_>>());
        let p = plan_of(&rec, &now(["0", "1", "2", "3"]));
        assert_eq!(p.tiles.iter().map(Option::is_some).collect::<Vec<_>>(), [true, true, true, false]);
        // Tile 2 changed: 1 is joined to it, so it is rebuilt too.
        let p = plan_of(&rec, &now(["0", "1", "x", "3"]));
        assert_eq!(p.tiles.iter().map(Option::is_some).collect::<Vec<_>>(), [true, false, false, false]);
        // The area changed, or the record is another version: none kept, and a note says why.
        let p = plan_of(&rec, &("b".into(), now(["0", "1", "2", "3"]).1));
        assert_eq!((p.count(), p.notes.len()), (0, 1));
        let p = plan_of(&Record { version: 0, ..rec.clone() }, &now(["0", "1", "2", "3"]));
        assert_eq!((p.count(), p.notes.len()), (0, 1));
    }

    #[test]
    fn the_original_border_shows_past_kept_edge_tiles_and_rebuilt_ones_whose_outer_side_is_unchanged() {
        // A 3 by 3 area, rows from the south: the middle tile (4) is inside; tile 1 (south middle) is rebuilt.
        let keyed = |f: &str, rim: &str| {
            tile(f).map(|t| Tile { keys: Some((["a", "b", "c", "d"].map(String::from), Default::default())), rim: rim.into(), ..t })
        };
        let rec = Record {
            version: VERSION,
            area: "a".into(),
            tiles: (0..9).map(|i| keyed(&i.to_string(), &format!("r{i}"))).collect(),
            edge_rows: Some(vec![]),
            ..Record::default()
        };
        let now: Vec<String> = (0..9).map(|i| if i == 1 { "x".into() } else { i.to_string() }).collect();
        let mut p = plan_of(&rec, &("a".into(), now));
        assert_eq!(p.edge_rows, Some(vec![]));
        p.rims = (0..9).map(|i| format!("r{i}")).collect();
        let shows = |p: &Plan| (0..9).map(|i| border_of(p, 3, 3, i % 3, i / 3).is_some()).collect::<Vec<_>>();
        assert_eq!(shows(&p), [true, true, true, true, false, true, true, true, true], "the rebuilt tile's south side as it was");
        p.rims[1] = "changed".into();
        assert_eq!(shows(&p)[..3], [true, false, true], "its south side changed: the Landscaper's scenery past it");
    }

    #[test]
    fn an_older_import_keeps_its_tiles_with_the_landscapers_border_or_none_at_all() {
        // Version 2 (before the border was recorded): its tiles kept, none showing the original border.
        let rec = Record { version: 2, area: "a".into(), tiles: vec![tile("0"); 9], ..Record::default() };
        let now = ("a".to_string(), vec!["0".to_string(); 9]);
        let mut p = plan_of(&rec, &now);
        p.rims = vec!["r".into(); 9];
        assert_eq!((p.count(), p.edge_rows.is_none()), (9, true));
        assert!((0..9).all(|i| border_of(&p, 3, 3, i % 3, i / 3).is_none()));
        // A version 2 file reads (it has neither field).
        let old = r#"{"version":2,"tileset":"ttr01","transition":5,"envMap":"","grass":"","area":"a","tiles":[{"model":"m",
            "orientation":0,"height":0,"pathNode":"A","pathOrientation":0,"visibility":["A",0],"minimap":"","setFlags":[false,false,
            false,false,false,false,false],"are":[0,0,0,0,0,0,0],"fingerprint":"0"}],"joins":[]}"#;
        let r: Record = serde_json::from_str(old).unwrap();
        assert_eq!((r.tiles[0].as_ref().unwrap().keys.clone(), r.edge_rows), (None, None));
        // Version 1: every tile rebuilt.
        let p = plan_of(&Record { version: 1, ..rec }, &now);
        assert_eq!((p.count(), p.notes.len()), (0, 1));
    }

    #[test]
    fn a_kept_tiles_path_nodes_turn_with_it() {
        let t = tile("0").unwrap();
        assert_eq!(area_path_orientation(&t), 0, "270 degrees and a quarter turn more");
        assert_eq!(area_path_orientation(&Tile { orientation: 0, path_orientation: 90, ..t.clone() }), 1);
        assert_eq!(area_path_orientation(&Tile { orientation: 2, path_orientation: 180, ..t }), 0);
    }
}
