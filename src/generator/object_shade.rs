// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Baked objects shaded as the ground under them is: a tree in a cliff's shadow or under another's crown comes out as dark as the
//! ground there. Each vertex takes one shade value ([`crate::shade::object_vertex`]), sent as its second texture coordinates into
//! one small grey ramp (the area's [`ramp_name`]), and each baked texture an MTR drawing it with the tiles' own shaders (`ls_lm_vs`,
//! `ls_lm_fs`, shared.rs): so, as on the ground, only the sun or moon is shaded, local lights still light the shade, fog after.
//! `LS_UNSHADED_OBJECTS`: baked objects drawn by the game's own shader, unshaded, as before.
//!
//! Trees written as placeables ([`trees`]) are drawn with the game's own model, so their shade can't be in their vertices: each
//! placeable carries it as a material parameter in the area file, read by an MTR named after each of its textures.

use std::collections::{BTreeMap, BTreeSet};

use mg_core::ResType;

use super::tileset_name;
use crate::objects;

/// Texels along the ramp: one a step of an 8-bit shade.
const RAMP: u32 = 256;

/// Whether baked objects are shaded, with shadows `strength` (0: none).
pub(super) fn on(strength: f32) -> bool {
    strength > 0.0 && std::env::var_os("LS_UNSHADED_OBJECTS").is_none()
}

/// The area's shade ramp: texel `i` is grey `i`/255.
pub(super) fn ramp_name() -> String {
    format!("{}_sramp", tileset_name())
}

/// The ramp, a 32-bit TGA 256 x 4.
pub(super) fn ramp_tga() -> Vec<u8> {
    let mut img = mg_image::Rgba::new(RAMP, 4);
    for (k, p) in img.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let v = (k as u32 % RAMP) as u8;
        *p = [v, v, v, 255];
    }
    super::painter::tga32(&img)
}

/// Where shade `v` (0 dark to 1 unshaded) is read in the ramp: a texel's centre for each 8-bit step, read bilinear in between.
pub(super) fn uv(v: f32) -> [f32; 2] {
    let step = (v.clamp(0.0, 1.0) * (RAMP - 1) as f32).round();
    [(step + 0.5) / RAMP as f32, 0.5]
}

/// The baked textures an area's objects are shaded through: each one's MTR, by its name in lower case.
pub(super) struct Materials {
    by_texture: BTreeMap<String, String>,
}

impl Materials {
    /// The loaded scene's, when baked objects are shaded (`strength`, [`on`]); None when none are.
    pub(super) fn plan(strength: f32) -> Option<Materials> {
        if !on(strength) {
            return None;
        }
        let scene = objects::scene()?;
        let game = crate::models::game().ok()?;
        let mut by_texture = BTreeMap::new();
        for o in scene.objects.iter().filter(|o| o.baked && !o.placeable && !o.halo) {
            for (texture, _, _, _) in &o.groups {
                let key = texture.to_ascii_lowercase();
                if by_texture.contains_key(&key) || !shadeable(game, texture) {
                    continue;
                }
                let n = by_texture.len();
                by_texture.insert(key, format!("{}_s{n}", tileset_name()));
            }
        }
        (!by_texture.is_empty()).then_some(Materials { by_texture })
    }

    /// The MTR texture `texture`'s meshes are drawn through, if shaded.
    pub(super) fn of(&self, texture: &str) -> Option<&str> {
        self.by_texture.get(&texture.to_ascii_lowercase()).map(String::as_str)
    }

    /// Each MTR: (resref, text).
    pub(super) fn files(&self) -> Vec<(String, String)> {
        let ramp = ramp_name();
        self.by_texture.iter().map(|(t, m)| (m.clone(), mtr(t, &ramp))).collect()
    }
}

/// The MTR of a baked texture: drawn as the tiles are, the ramp at its second texture coordinates shading the sun or moon, and
/// without the light the tiles' steep ground takes bounced off the ground (`lsNoBounce`): unshaded, it is lit as the game lights it.
fn mtr(texture: &str, ramp: &str) -> String {
    format!(
        "// NWN Landscaper: a baked object, lit as usual, the shade where it stands shading the area's sun or moon\n\
         customshadervs ls_lm_vs\ncustomshaderfs ls_lm_fs\ntexture0 {texture}\ntexture7 {ramp}\nparameter float lsNoBounce 1\n"
    )
}

/// The tree shader, `ls_tr_fs` ([`crate::shared::tree_shader`]): `ls_lm_fs` with its shade from [`TREE_PARAM`].
pub(super) const TREE_FS: &str = "ls_tr_fs";

/// The material parameter a tree placeable's shade goes in: its shade at its foot and its top, and their heights (area metres).
const TREE_PARAM: &str = "lsTreeShade";

/// The vertices of a tree its shade is fitted to, at most.
const TREE_SAMPLES: usize = 160;

/// Trees written as placeables, shaded as baked ones are: each tree's [`TREE_PARAM`] by its index in the scene, and the MTRs of
/// their textures. The MTRs are named after the textures themselves, so the game's own models draw through them; unset, the
/// parameter is zero and the tree is lit as stock (another area's, or a builder's). `LS_UNSHADED_TREES`: none, as before.
pub(super) fn trees(strength: f32) -> Option<(objects::TreeShades, Vec<(String, String)>)> {
    if !on(strength) || std::env::var_os("LS_UNSHADED_TREES").is_some() {
        return None;
    }
    let scene = objects::scene()?;
    let game = crate::models::game().ok()?;
    let list: Vec<usize> = (0..scene.objects.len()).filter(|&i| scene.objects[i].baked && scene.objects[i].placeable).collect();
    if list.is_empty() {
        return None;
    }
    let terrain = crate::heightmap::current();
    let ground = |x: f32, y: f32| terrain.as_ref().map_or_else(|| super::height(x, y), |t| t.at(x, y));
    let sun = !terrain.as_ref().is_some_and(|h| h.underground);
    let mut textures = BTreeSet::new();
    let mut shades = BTreeMap::new();
    let fitted = super::in_parallel(&list, |i| {
        let o = &scene.objects[i];
        fit(&o.positions, o.min[2], o.max[2], |p| {
            crate::shade::object_vertex(scene.occluders(), p, i, strength, sun, &ground) * super::entrance::darkness(p[0], p[1])
        })
    });
    for (&i, shade) in list.iter().zip(fitted) {
        let mut own: Vec<String> = scene.objects[i].groups.iter().map(|g| g.0.to_ascii_lowercase()).collect();
        own.sort();
        own.dedup();
        own.retain(|t| shadeable(game, t));
        if own.is_empty() {
            continue;
        }
        shades.insert(i, tree_material(&own, shade));
        textures.extend(own);
    }
    let mtrs = textures.into_iter().map(|t| (t.clone(), tree_mtr(&t))).collect();
    (!shades.is_empty()).then_some((shades, mtrs))
}

/// The shade along a tree's height: the line through the shade of (up to [`TREE_SAMPLES`] of) its vertices `positions` by
/// height, as its shade at `z0` and `z1`, and those heights. A tree's lower crown and trunk are what other crowns shade most.
fn fit(positions: &[[f32; 3]], z0: f32, z1: f32, shade: impl Fn([f32; 3]) -> f32) -> [f32; 4] {
    let h = (z1 - z0).max(0.01);
    let step = positions.len().div_ceil(TREE_SAMPLES).max(1);
    let (mut n, mut st, mut sv, mut stt, mut stv) = (0.0f32, 0.0, 0.0, 0.0, 0.0);
    for &p in positions.iter().step_by(step) {
        let (t, v) = ((p[2] - z0) / h, shade(p));
        n += 1.0;
        st += t;
        sv += v;
        stt += t * t;
        stv += t * v;
    }
    if n == 0.0 {
        return [1.0, 1.0, z0, z0 + h];
    }
    let d = n * stt - st * st;
    let b = if d.abs() > 1e-6 { (n * stv - st * sv) / d } else { 0.0 };
    let a = (sv - b * st) / n;
    [a.clamp(0.0, 1.0), (a + b).clamp(0.0, 1.0), z0, z0 + h]
}

/// A tree texture's MTR (named as the texture): drawn as the game draws it, through [`TREE_FS`], its shade [`TREE_PARAM`] zero
/// (none) unless a placeable sets it.
fn tree_mtr(texture: &str) -> String {
    format!(
        "// NWN Landscaper: a tree placeable's texture, shaded by the shade its placeable sets\n\
         customshadervs ls_lm_vs\ncustomshaderfs {TREE_FS}\ntexture0 {texture}\nparameter float lsNoBounce 1\n\
         parameter float {TREE_PARAM} 0 0 0 0\n"
    )
}

/// A tree placeable's `Material` struct: [`TREE_PARAM`] set to `shade` on each of its textures' materials.
fn tree_material(textures: &[String], shade: [f32; 4]) -> mg_gff::Struct {
    use mg_gff::Value;
    let params = textures
        .iter()
        .map(|t| {
            let mut p = mg_gff::Struct::new(0);
            p.set("Material", Value::String(t.clone().into_bytes()));
            p.set("Param", Value::String(TREE_PARAM.as_bytes().to_vec()));
            // (2: a vec4; 1 an int)
            p.set("Type", Value::Byte(2));
            for (k, v) in shade.iter().enumerate() {
                p.set(&format!("Float{}", k + 1), Value::Float(*v));
            }
            p.set("Int", Value::Int(0));
            p
        })
        .collect();
    let mut m = mg_gff::Struct::new(0);
    m.set("ShaderParams", Value::List(params));
    m
}

/// Whether texture `name` can be drawn through our MTR as the game draws it by itself: a plain picture (a TGA or DDS), not a
/// material of its own, and not one whose TXI makes it additive or an environment map (the stock shader's branches for those
/// aren't ours). The rest stay as they were, unshaded.
fn shadeable(game: &mg_rules::GameData, name: &str) -> bool {
    if game.resman.get_named(name, ResType::MTR).is_ok() {
        return false;
    }
    if let Ok(d) = game.resman.get_named(name, ResType::TXI) {
        let t = mg_image::txi::Txi::parse(&d);
        if t.blending() == mg_image::txi::Blending::Additive || t.envmap().is_some() {
            return false;
        }
    }
    crate::models::import_texture(name).is_some()
        || game.resman.get_named(name, ResType::DDS).is_ok()
        || game.resman.get_named(name, ResType::TGA).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_s_shade_is_fitted_along_its_height() {
        // Dark at the foot (0.2), lit at the top (1.0), linear between.
        let pts: Vec<[f32; 3]> = (0..=10).map(|k| [0.0, 0.0, 2.0 + k as f32]).collect();
        let [a, b, z0, z1] = fit(&pts, 2.0, 12.0, |p| 0.2 + 0.08 * (p[2] - 2.0));
        assert!((a - 0.2).abs() < 1e-4 && (b - 1.0).abs() < 1e-4, "{a} {b}");
        assert_eq!((z0, z1), (2.0, 12.0));
        // Even shade: the same at both ends.
        let [a, b, ..] = fit(&pts, 2.0, 12.0, |_| 0.5);
        assert!((a - 0.5).abs() < 1e-4 && (b - 0.5).abs() < 1e-4);
    }

    #[test]
    fn a_shade_reads_back_from_the_ramp_as_itself() {
        for v in [0.0f32, 0.15, 0.5, 0.731, 1.0] {
            let [u, t] = uv(v);
            assert_eq!(t, 0.5);
            // The texel whose centre it is, and its grey.
            let texel = (u * RAMP as f32 - 0.5).round() as u32;
            assert!((texel as f32 / 255.0 - v).abs() <= 0.5 / 255.0 + 1e-6, "{v}: texel {texel}");
        }
        let tga = ramp_tga();
        let img = mg_image::read(ResType::TGA, &tga).unwrap().to_rgba();
        assert_eq!((img.width, img.height), (256, 4));
        assert_eq!(&img.data[..8], &[0, 0, 0, 255, 1, 1, 1, 255]);
        assert_eq!(img.data[4 * 255], 255);
    }
}
