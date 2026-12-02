// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Textures an area brings with it in an area file (`src/areafile.rs`, docs/TEAM-SERVER.md "Area files").
//!
//! - **What a file carries:** every library texture the area paints with, but the starter set's, which every library makes from
//!   its own copy of the game ([`to_carry`]). A pack's texture, a tileset's picked one and the builder's own pictures may be
//!   missing where the file goes.
//! - **What a library keeps:** a texture it has already, the same id and the same picture, is used as it is; so is one it
//!   brought in before under another id (its `original` is `brought:<hash of the picture>`). Anything else is added, in the
//!   palette's "Brought in" group, and is never written over a texture of the library: an id that is taken by another picture,
//!   the starter set's or a pack's gets a new one, and the area is painted with that ([`bring_in`]).
//! - **Taking them out again** is an admin's, one at a time, and refused while an area paints with one ([`remove`]), as for a
//!   pack's.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use mg_image::Rgba;
use serde_json::{Value, json};
use sha2::Digest;

use super::{Library, MAX_FOOT, MAX_ID, METRES, RENDER, REPEATS, STANDARD_METRES, Spec, opaque, parse_list, valid_id};
use crate::paint;

/// The palette group, and catalog category, of a texture an area brought in.
pub const CATEGORY: &str = "Brought in";
/// The largest picture a file may carry for one texture (a 512 x 512 RGBA PNG, uncompressed, is 1 MB).
pub const MAX_PNG: usize = 4 << 20;
/// The edges a texture's paint may have (`paint::Edge`).
const EDGES: [&str; 3] = ["crisp", "broken", "soft"];

/// One library texture as an area file carries it: its catalog entry's fields and its picture (the library's own, at most
/// [`RENDER`] px a side).
#[derive(Debug, Clone, PartialEq)]
pub struct Carried {
    /// Its id in the library it came from, as the area's palette names it.
    pub id: String,
    /// The palette's name for it.
    pub name: String,
    /// Its palette group where it came from.
    pub category: String,
    /// The `surfacemat.2da` row ground painted with it walks as.
    pub surface: u32,
    /// How its edge meets another texture's: `crisp`, `broken` or `soft`.
    pub edge: String,
    /// [`Spec::repeats`].
    pub repeats: u32,
    /// [`Spec::foot`].
    pub foot: f64,
    /// [`Spec::metres`].
    pub metres: f64,
    /// Its picture, a PNG.
    pub png: Vec<u8>,
}

impl Carried {
    /// Its file in an area file.
    pub fn file(&self) -> String {
        format!("textures/{}.png", self.id)
    }

    /// Its entry in an area file's manifest (everything but the picture).
    pub fn about(&self) -> Value {
        json!({
            "id": self.id, "name": self.name, "category": self.category, "surface": self.surface, "edge": self.edge,
            "repeats": self.repeats, "foot": self.foot, "metres": self.metres, "file": self.file(),
        })
    }

    /// A texture from its manifest entry `v` and picture `png`, its fields checked (the picture itself is checked by [`bring_in`],
    /// which decodes it).
    pub fn from_about(v: &Value, png: Vec<u8>) -> Result<Carried> {
        let id = v["id"].as_str().unwrap_or_default().to_string();
        ensure!(valid_id(&id), "the file names a texture {id:?}: an id is 1 to 16 letters and digits");
        let text = |k: &str, max: usize| {
            let s = v[k].as_str().unwrap_or_default().to_string();
            ensure!(crate::packs::plain_text(&s, max), "texture {id}: its {k} is empty or too long");
            Ok(s)
        };
        let (name, category) = (text("name", 80)?, text("category", 40)?);
        let surface = v["surface"].as_u64().unwrap_or(3);
        ensure!(surface <= 255, "texture {id}: surface {surface} is not a surfacemat.2da row");
        let edge = v["edge"].as_str().map_or_else(|| paint::edge_for(&category).name().to_string(), str::to_string);
        ensure!(EDGES.contains(&edge.as_str()), "texture {id}: edge is \"crisp\", \"broken\" or \"soft\"");
        let repeats = v["repeats"].as_u64().unwrap_or(1) as u32;
        ensure!(REPEATS.contains(&repeats), "texture {id}: repeats is 1, 2 or 4");
        let foot = v["foot"].as_f64().unwrap_or(0.0);
        ensure!((0.0..=MAX_FOOT).contains(&foot), "texture {id}: foot is 0 to {MAX_FOOT}");
        let metres = v["metres"].as_f64().unwrap_or(STANDARD_METRES);
        ensure!(METRES.contains(&metres), "texture {id}: metres is 1 to 64");
        ensure!(png.len() <= MAX_PNG, "texture {id}: its picture is over {} MB", MAX_PNG >> 20);
        Ok(Carried { id, name, category, surface: surface as u32, edge, repeats, foot, metres, png })
    }

    /// Its picture, decoded and checked: a PNG of at most [`RENDER`] px a side (said before its pixels are read), opaque as the
    /// library keeps its pictures.
    fn picture(&self) -> Result<Rgba> {
        let label = self.file();
        let info = png::Decoder::new(std::io::Cursor::new(&self.png)).read_info().with_context(|| format!("{label}: not a PNG"))?;
        let (w, h) = (info.info().width, info.info().height);
        ensure!(w > 0 && h > 0 && w <= RENDER && h <= RENDER, "{label}: {w} x {h} px; at most {RENDER} a side");
        Ok(opaque(paint::decode_png(std::io::Cursor::new(&self.png), &label)?))
    }
}

/// What an area file carries of the library for an area: the textures, and the ids it paints with that this library hasn't got
/// (the file can't carry those; the editor's missing-texture dialog names them where it opens).
#[derive(Debug, Default)]
pub struct ToCarry {
    /// The textures it carries.
    pub textures: Vec<Carried>,
    /// Ids the area paints with that the library hasn't got.
    pub missing: Vec<String>,
}

/// The textures an area file carries for an area whose `palette`, `materials` and `blend` are these (a working copy's, as base64):
/// every one it paints with ([`super::packs::painted_ids`]), but an import's own ground (`@import:`) and the starter set's.
pub fn to_carry(palette: &[Value], materials: Option<&str>, blend: Option<&str>) -> Result<ToCarry> {
    let dir = paint::texture_dir();
    let library = Library::open(&dir)?;
    let starter: HashMap<String, String> = parse_list(super::STARTER)
        .map_or_default(|(_, specs)| specs.into_iter().map(|s| (s.id.to_ascii_lowercase(), format!("game:{}", s.resref))).collect());
    let mut out = ToCarry::default();
    for id in super::packs::painted_ids(Path::new(""), palette, materials, blend) {
        if id.is_empty() || id.starts_with('@') || out.textures.iter().any(|t| t.id.eq_ignore_ascii_case(&id)) {
            continue;
        }
        let Some(e) = library.entries.iter().find(|e| e["id"].as_str().is_some_and(|i| i.eq_ignore_ascii_case(&id))) else {
            out.missing.push(id);
            continue;
        };
        // (The starter set's, made from the game where it is: carried only when the builder replaced it with another picture.)
        if starter.get(&id.to_ascii_lowercase()).is_some_and(|o| e["original"].as_str() == Some(o.as_str())) {
            continue;
        }
        let render = library.render_of(&id).with_context(|| format!("texture {id}: the library names no picture"))?;
        anyhow::ensure!(crate::packs::plain_name(render), "texture {id}: the library's picture is {render:?}");
        let png = std::fs::read(dir.join(render)).with_context(|| format!("texture {id}: reading its picture"))?;
        let category = e["category"].as_str().unwrap_or("Custom").to_string();
        out.textures.push(Carried {
            id: e["id"].as_str().unwrap_or(&id).to_string(),
            name: e["name"].as_str().filter(|n| crate::packs::plain_text(n, 80)).unwrap_or(&id).to_string(),
            edge: e["edge"]
                .as_str()
                .filter(|x| EDGES.contains(x))
                .map_or_else(|| paint::edge_for(&category).name().to_string(), str::to_string),
            category: if crate::packs::plain_text(&category, 40) { category } else { "Custom".into() },
            surface: e["surface"].as_u64().unwrap_or(3).min(255) as u32,
            repeats: library.repeats_of(&id),
            foot: library.foot_of(&id),
            metres: library.metres_of(&id),
            png,
        });
    }
    Ok(out)
}

/// The ids an area whose `palette`, `materials` and `blend` are these paints with that the library hasn't got (an import's own
/// ground aside).
pub fn missing(palette: &[Value], materials: Option<&str>, blend: Option<&str>) -> Result<Vec<String>> {
    let library = Library::open(&paint::texture_dir())?;
    let mut out: Vec<String> = super::packs::painted_ids(Path::new(""), palette, materials, blend)
        .into_iter()
        .filter(|id| !id.is_empty() && !id.starts_with('@') && !library.has(id))
        .collect();
    out.sort();
    out.dedup();
    Ok(out)
}

/// What bringing an area's textures in did.
#[derive(Debug, Default, PartialEq)]
pub struct Arrived {
    /// Ids the library had already, the same picture (under that id, or one an earlier bring-in gave it).
    pub matched: Vec<String>,
    /// Ids added to the library as they were.
    pub added: Vec<String>,
    /// Ids added under a new id, as (the file's id, the library's): theirs was another picture's.
    pub renamed: Vec<(String, String)>,
}

impl Arrived {
    /// What changed in the library, in words for the activity log.
    pub fn summary(&self) -> String {
        let mut said: Vec<String> = Vec::new();
        if !self.added.is_empty() {
            said.push(format!("added {}", self.added.join(", ")));
        }
        if !self.renamed.is_empty() {
            let r: Vec<String> = self.renamed.iter().map(|(a, b)| format!("{a} as {b}")).collect();
            said.push(format!("added {}", r.join(", ")));
        }
        if !self.matched.is_empty() {
            said.push(format!("had {}", self.matched.join(", ")));
        }
        said.join("; ")
    }
}

/// A picture's identity for matching: its size, pixels and metres, hashed (16 hex digits of a SHA-256).
fn content_key(img: &Rgba, metres: f64) -> String {
    let mut h = sha2::Sha256::new();
    h.update(img.width.to_le_bytes());
    h.update(img.height.to_le_bytes());
    h.update(&img.data);
    h.update(metres.to_bits().to_le_bytes());
    crate::packs::hex(&h.finalize())[..16].to_string()
}

impl Library {
    /// Whether `id` can join this library as it is: no texture has it or its resref in the hak, and it isn't the starter set's or
    /// starts with an installed pack's prefix (a later install of the starter set, or of the pack, would take it as theirs).
    fn free_for(&self, id: &str, starter: &[String]) -> bool {
        let hak = paint::resref(id);
        let lower = id.to_ascii_lowercase();
        !self.entries.iter().filter_map(|e| e["id"].as_str()).any(|i| i.eq_ignore_ascii_case(id) || paint::resref(i) == hak)
            && !starter.iter().any(|s| paint::resref(s) == hak)
            && !self.packs.iter().filter_map(|p| p["prefix"].as_str()).any(|p| lower.starts_with(p))
    }

    /// The first free id ([`Library::free_for`]) from `id`: `id2`, `id3`... cut to [`MAX_ID`].
    fn free_from(&self, id: &str, starter: &[String]) -> String {
        let base: String = id.chars().filter(char::is_ascii_alphanumeric).collect();
        (2u32..)
            .map(|n| {
                let tail = n.to_string();
                format!("{}{tail}", base.chars().take(MAX_ID - tail.len()).collect::<String>())
            })
            .find(|c| self.free_for(c, starter))
            .expect("some number is free")
    }

    /// Whether the library's texture `id` is `img` with `metres`.
    fn same_picture(&self, id: &str, img: &Rgba, metres: f64) -> bool {
        self.metres_of(id) == metres
            && self.render_of(id).filter(|r| crate::packs::plain_name(r)).and_then(|r| paint::read_png(&self.dir.join(r)).ok()).is_some_and(
                |mine| {
                    let mine = opaque(mine);
                    mine.width == img.width && mine.height == img.height && mine.data == img.data
                },
            )
    }
}

/// Brings the textures `carried` of area `area` into the library ([`Library`], see the module comment), for the person acting
/// now. Returns what it did, and the ids the area's palette must change (the file's id to the library's) where they differ.
/// Every picture is checked before anything is written; the catalog is written once, at the end.
pub fn bring_in(carried: &[Carried], area: &str) -> Result<(Arrived, HashMap<String, String>)> {
    bring_into(&paint::texture_dir(), carried, area)
}

fn bring_into(dir: &Path, carried: &[Carried], area: &str) -> Result<(Arrived, HashMap<String, String>)> {
    let pictures: Vec<(Rgba, String)> = carried
        .iter()
        .map(|c| {
            let img = c.picture()?;
            let key = content_key(&img, c.metres);
            Ok((img, key))
        })
        .collect::<Result<_>>()?;
    let _one = super::lock();
    let mut library = Library::open(dir)?;
    let starter = super::starter_ids();
    let (mut arrived, mut remap) = (Arrived::default(), HashMap::new());
    let (by, at) = (crate::workspace::acting_user(), crate::assignments::now());
    for (c, (img, key)) in carried.iter().zip(pictures) {
        if library.has(&c.id) && library.same_picture(&c.id, &img, c.metres) {
            arrived.matched.push(c.id.clone());
            continue;
        }
        let original = format!("brought:{key}");
        if let Some(had) = library.id_from(&original) {
            arrived.matched.push(c.id.clone());
            if had != c.id {
                remap.insert(c.id.clone(), had);
            }
            continue;
        }
        let id = if library.free_for(&c.id, &starter) { c.id.clone() } else { library.free_from(&c.id, &starter) };
        let spec = Spec {
            id: id.clone(),
            name: c.name.clone(),
            category: CATEGORY.into(),
            surface: c.surface,
            resref: String::new(),
            repeats: c.repeats,
            foot: c.foot,
            metres: c.metres,
        };
        library.put(&spec, &format!("Brought in with {area}"), &original, img)?;
        if let Some(e) = library.entries.iter_mut().find(|e| e["id"] == id.as_str()) {
            e["edge"] = c.edge.clone().into();
            e["brought"] = json!({ "by": by, "area": area, "at": at, "id": c.id, "category": c.category });
        }
        if id == c.id {
            arrived.added.push(id);
        } else {
            remap.insert(c.id.clone(), id.clone());
            arrived.renamed.push((c.id.clone(), id));
        }
    }
    if !arrived.added.is_empty() || !arrived.renamed.is_empty() {
        library.save()?;
    }
    Ok((arrived, remap))
}

/// The textures areas brought in, as the catalog has them, each with who brought it, with which area and when (`brought`).
pub fn list() -> Result<Vec<Value>> {
    Ok(Library::open(&paint::texture_dir())?.entries.into_iter().filter(|e| e.get("brought").is_some()).collect())
}

/// A brought-in texture that areas still paint with (answered 409, as a pack's).
#[derive(Debug)]
pub struct InUse {
    /// The texture's id.
    pub id: String,
    /// The areas, as `area` or `user: area` on a team server.
    pub areas: Vec<String>,
}

impl std::fmt::Display for InUse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let shown: Vec<&str> = self.areas.iter().take(10).map(String::as_str).collect();
        let more = if self.areas.len() > 10 { format!(" and {} more", self.areas.len() - 10) } else { String::new() };
        write!(
            f,
            "{} paint{} with {}: {}{more}. Paint over it and export again first: an area whose textures are gone doesn't export",
            if self.areas.len() == 1 { "1 area" } else { "areas" },
            if self.areas.len() == 1 { "s" } else { "" },
            self.id,
            shown.join(", ")
        )
    }
}

impl std::error::Error for InUse {}

/// Takes the brought-in texture `id` out of the library: its entry, then its pictures. Refused ([`InUse`]) while an area paints
/// with it, and for a texture that wasn't brought in (a pack's goes with its pack; the rest are the library's own).
pub fn remove(id: &str) -> Result<Value> {
    remove_from(&paint::texture_dir(), id, &super::packs::areas_using)
}

fn remove_from(dir: &Path, id: &str, used: &dyn Fn(&[String]) -> Vec<String>) -> Result<Value> {
    let _one = super::lock();
    let mut library = Library::open(dir)?;
    let at = library.entries.iter().position(|e| e["id"].as_str().is_some_and(|i| i.eq_ignore_ascii_case(id)));
    let at = at.with_context(|| format!("the library has no texture {id}"))?;
    let entry = library.entries[at].clone();
    ensure!(entry.get("brought").is_some(), "{id} wasn't brought in with an area: only those are taken out one by one");
    let id = entry["id"].as_str().unwrap_or(id).to_string();
    let areas = used(std::slice::from_ref(&id));
    if !areas.is_empty() {
        return Err(InUse { id, areas }.into());
    }
    library.entries.remove(at);
    library.save()?;
    // (After the catalog: it never names a picture that is gone.)
    for k in ["render", "file", "swatch"] {
        if let Some(f) = entry[k].as_str().filter(|f| crate::packs::plain_name(f)) {
            let _ = std::fs::remove_file(dir.join(f));
        }
    }
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_of(colour: [u8; 3], side: u32) -> Vec<u8> {
        let img =
            paint::picture(side, side, |_, _| [f32::from(colour[0]) / 255.0, f32::from(colour[1]) / 255.0, f32::from(colour[2]) / 255.0]);
        // (a folder of its own each time: tests run at once, and one would read another's picture)
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = scratch(&format!("png{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let p = dir.join("p.png");
        paint::write_png(&p, &img).unwrap();
        std::fs::read(&p).unwrap()
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ls-brought-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn carried(id: &str, colour: [u8; 3]) -> Carried {
        Carried::from_about(&json!({ "id": id, "name": id, "category": "Moss", "surface": 3 }), png_of(colour, 8)).unwrap()
    }

    #[test]
    fn a_texture_the_library_has_is_used_a_new_one_added_and_a_clash_gets_a_new_id() {
        let dir = scratch("lib");
        let none = |_: &[String]| Vec::new();
        // The library's own `moss`, green.
        let (a, remap) = bring_into(&dir, &[carried("moss", [0, 200, 0])], "first").unwrap();
        assert_eq!((a.added, remap.len()), (vec!["moss".to_string()], 0));
        // The same picture again: matched, nothing changes.
        let (a, remap) = bring_into(&dir, &[carried("moss", [0, 200, 0])], "second").unwrap();
        assert_eq!((a.matched, a.added.len(), remap.len()), (vec!["moss".to_string()], 0, 0));
        // Another `moss`, red: never over the library's; a new id, and the area remapped to it.
        let (a, remap) = bring_into(&dir, &[carried("moss", [200, 0, 0])], "third").unwrap();
        assert_eq!(a.renamed, vec![("moss".to_string(), "moss2".to_string())]);
        assert_eq!(remap.get("moss").map(String::as_str), Some("moss2"));
        let lib = Library::open(&dir).unwrap();
        assert!(lib.same_picture("moss", &opaque(paint::decode_png(std::io::Cursor::new(png_of([0, 200, 0], 8)), "x").unwrap()), 4.0));
        // The red one a second time: found under the id it was given.
        let (a, remap) = bring_into(&dir, &[carried("moss", [200, 0, 0])], "fourth").unwrap();
        assert_eq!((a.matched.len(), remap.get("moss").map(String::as_str)), (1, Some("moss2")));
        let entry = Library::open(&dir).unwrap().entries.into_iter().find(|e| e["id"] == "moss2").unwrap();
        assert_eq!((entry["category"].as_str(), entry["brought"]["area"].as_str()), (Some(CATEGORY), Some("third")));
        // A starter set's id is never taken, even where the library lacks it.
        let (a, _) = bring_into(&dir, &[carried("grassMedium", [1, 2, 3])], "fifth").unwrap();
        assert_eq!(a.renamed[0].0, "grassMedium");
        // Taken out: refused while an area paints with it, then gone with its pictures.
        let busy = |_: &[String]| vec!["bob: town".to_string()];
        let e = remove_from(&dir, "moss2", &busy).unwrap_err();
        assert!(e.downcast_ref::<InUse>().is_some() && format!("{e}").contains("bob: town"), "{e}");
        remove_from(&dir, "moss2", &none).unwrap();
        assert!(!dir.join("moss2.png").exists() && !Library::open(&dir).unwrap().has("moss2"));
    }

    #[test]
    fn a_carried_picture_is_checked_before_anything_is_written() {
        let dir = scratch("bad");
        let big = Carried::from_about(&json!({ "id": "big", "name": "Big", "category": "Moss" }), png_of([9, 9, 9], 600)).unwrap();
        let e = bring_into(&dir, &[carried("fine", [1, 1, 1]), big], "x").unwrap_err();
        assert!(format!("{e:#}").contains("600 x 600"), "{e:#}");
        assert!(!dir.join("fine.png").exists(), "nothing was added");
        let not_png = Carried { png: b"<html>".to_vec(), ..carried("fake", [1, 1, 1]) };
        assert!(bring_into(&dir, &[not_png], "x").is_err());
        for bad in [json!({ "id": "../x", "name": "n", "category": "c" }), json!({ "id": "ok", "name": "", "category": "c" })] {
            assert!(Carried::from_about(&bad, png_of([1, 1, 1], 4)).is_err(), "{bad}");
        }
    }
}
