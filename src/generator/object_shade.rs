// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Baked objects shaded as the ground under them is: a tree in a cliff's shadow or under another's crown comes out as dark as the
//! ground there. Each vertex takes one shade value ([`crate::shade::object_vertex`]), sent as its second texture coordinates into
//! one small grey ramp (the area's [`ramp_name`]), and each baked texture an MTR drawing it with the tiles' own shaders (`ls_lm_vs`,
//! `ls_lm_fs`, shared.rs): so, as on the ground, only the sun or moon is shaded, local lights still light the shade, fog after.
//! `LS_UNSHADED_OBJECTS`: baked objects drawn by the game's own shader, unshaded, as before.

use std::collections::BTreeMap;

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
