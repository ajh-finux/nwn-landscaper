// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Area files: one area of the editor's with what it needs to open on another Landscaper, the builder's own computer's or a team
//! server's (`<name>.lsarea`, docs/TEAM-SERVER.md "Area files"). A zip of:
//!
//! - `manifest.json`: the format ([`FORMAT`]), the area's name, what made it, and what the area needs ([`AreaFile`]): the
//!   textures it carries, the ones it paints with that it couldn't, and the imports it uses with where each came from.
//! - `area.json`: the area as the editor saves it (its sculpting, paint, water, objects, things, settings...).
//! - `textures/<id>.png`: the library textures it paints with, but the starter set's ([`crate::textures::brought`]).
//! - `underlay`: its underlay picture, if it has one.
//! - `blueprints/<resref>.<ext>.json` and `scripts/<resref>.nss`: the builder's own blueprints, conversations and scripts it
//!   names, and the ones those name ([`crate::newbp::used_by`], as Publish finds them).
//!
//! An import's kept original and pictures (40 to 700 MB each, and the module's own area) never go in a file: the manifest names
//! each import and the area it came from, and the Landscaper the file opens on imports that area again, where it may.
//!
//! Reading one ([`AreaFile::read`]) takes only the names above, each within its size, and nothing else: a name is never made
//! into a path as it is, so nothing in a file can reach outside where it goes. A plain area JSON (the browser's Download area,
//! before area files) reads as a file with nothing but its area.

use std::io::{Read, Write};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::textures::brought::{self, Carried};

/// The manifest's `format`: a file of a newer one is refused, naming it, rather than half read.
pub const FORMAT: u64 = 1;
/// An area file's extension.
pub const EXT: &str = "lsarea";
/// The largest area file, as sent.
pub const MAX_FILE: usize = 128 << 20;
/// The most an area file may unpack to, all its files together.
const MAX_UNPACKED: u64 = 192 << 20;
/// The most files in one.
const MAX_ENTRIES: usize = 1024;
/// The largest manifest.
const MAX_MANIFEST: u64 = 1 << 20;
/// The largest area: what a save takes (`body_max::AREA` in serve.rs).
pub const MAX_AREA: u64 = 8 << 20;
/// The largest underlay picture: what the underlay route takes.
const MAX_UNDERLAY: u64 = 16 << 20;
/// The largest blueprint or conversation (a conversation's own limit, `body_max::DIALOG`).
const MAX_BLUEPRINT: u64 = 4 << 20;

/// An import an area uses (`@import:<name>` in its paint or objects).
#[derive(Debug, Clone, PartialEq)]
pub struct Import {
    /// Its name in the workspace.
    pub name: String,
    /// The existing area of the module it was imported from (its resref), empty for one of the builder's own files; `None`
    /// when the Landscaper that made the file hadn't got the import either.
    pub area: Option<String>,
    /// Where it came from, in words (`<file>:<area>` for an uploaded file).
    pub from: String,
}

/// An area file, read or to write.
#[derive(Debug, Default)]
pub struct AreaFile {
    /// The area, as the editor saves it.
    pub area: Vec<u8>,
    /// The textures it carries.
    pub textures: Vec<Carried>,
    /// The ids it paints with that the library it came from hadn't got.
    pub missing_textures: Vec<String>,
    /// The imports it uses.
    pub imports: Vec<Import>,
    /// Its underlay picture.
    pub underlay: Option<Vec<u8>>,
    /// The builder's own blueprints and conversations: (resref, extension, GFF JSON).
    pub blueprints: Vec<(String, String, String)>,
    /// The builder's own scripts: (resref, source).
    pub scripts: Vec<(String, String)>,
    /// What made it (`NWN Landscaper 0.9.0`), when it says.
    pub made_by: String,
    /// Whether it was a plain area JSON, not an area file.
    pub plain: bool,
}

/// The imports an area's `palette` and `objects` use, by name, sorted.
pub fn imports_used(area: &Value) -> Vec<String> {
    let mut out: Vec<String> = area["palette"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p.as_str())
        .chain(area["objects"].as_array().into_iter().flatten().filter_map(|o| o["model"].as_str()))
        .filter_map(|p| p.strip_prefix(crate::paint::IMPORT))
        .map(|r| r.split(':').next().unwrap_or(r).to_string())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Every text of 1 to 16 characters in the area's things, objects and settings, lower case: the names the builder's own
/// blueprints, conversations and scripts could be referred to by.
fn short_texts(area: &Value) -> std::collections::BTreeSet<String> {
    fn walk(v: &Value, out: &mut std::collections::BTreeSet<String>) {
        match v {
            Value::String(s) if (1..=16).contains(&s.len()) => {
                out.insert(s.to_ascii_lowercase());
            }
            Value::Object(m) => m.values().for_each(|c| walk(c, out)),
            Value::Array(a) => a.iter().for_each(|c| walk(c, out)),
            _ => {}
        }
    }
    let mut out = std::collections::BTreeSet::new();
    for k in ["things", "objects", "settings"] {
        walk(&area[k], &mut out);
    }
    out
}

impl AreaFile {
    /// The area file of area `area` (its JSON, as the editor saves it) with its underlay picture, from the current workspace and
    /// library: the textures it paints with, the imports it uses and the builder's own blueprints, conversations and scripts it names.
    pub fn gather(area: Vec<u8>, underlay: Option<Vec<u8>>) -> Result<AreaFile> {
        let v: Value = serde_json::from_slice(&area).context("the area isn't JSON")?;
        let palette = v["palette"].as_array().cloned().unwrap_or_default();
        let carry = brought::to_carry(&palette, v["materials"].as_str(), v["blend"].as_str())?;
        let imports = imports_used(&v)
            .into_iter()
            .map(|name| {
                let note = std::fs::read(crate::paint::import_dir(&name).join("source.json"))
                    .ok()
                    .and_then(|d| serde_json::from_slice::<Value>(&d).ok());
                let area = note.as_ref().map(|n| n["area"].as_str().unwrap_or_default().to_string());
                let from = note.as_ref().map_or_default(|n| match &n["upload"] {
                    Value::Object(u) => format!("{}:{}", u["file"].as_str().unwrap_or("?"), u["area"].as_str().unwrap_or("?")),
                    _ => n["area"].as_str().unwrap_or_default().to_string(),
                });
                Import { name, area, from }
            })
            .collect();
        // (As Publish finds them: the names in the area as if each were a blueprint's, and what those name in turn.)
        let names: Vec<Value> = short_texts(&v).into_iter().map(|n| json!({ "TemplateResRef": { "value": n } })).collect();
        let (mut blueprints, mut scripts) = (Vec::new(), Vec::new());
        for (file, text) in crate::newbp::used_by(&[&Value::Array(names)]) {
            if let Some(resref) = file.strip_suffix(".nss") {
                scripts.push((resref.to_string(), text));
            } else if let Some((resref, ext)) = file.strip_suffix(".json").and_then(|f| f.split_once('.')) {
                blueprints.push((resref.to_string(), ext.to_string(), text));
            }
        }
        Ok(AreaFile {
            area,
            textures: carry.textures,
            missing_textures: carry.missing,
            imports,
            underlay,
            blueprints,
            scripts,
            made_by: format!("NWN Landscaper {}", crate::version::text()),
            plain: false,
        })
    }

    /// The manifest of this file for area `name`.
    fn manifest(&self, name: &str) -> Value {
        json!({
            "format": FORMAT, "kind": "landscaper-area", "name": name, "made_by": self.made_by,
            "textures": self.textures.iter().map(Carried::about).collect::<Vec<_>>(),
            "missing_textures": self.missing_textures,
            "imports": self.imports.iter().map(|i| json!({ "name": i.name, "area": i.area, "from": i.from })).collect::<Vec<_>>(),
            "underlay": self.underlay.as_ref().map(|_| "underlay"),
            "blueprints": self.blueprints.iter().map(|(r, e, _)| format!("blueprints/{r}.{e}.json")).collect::<Vec<_>>(),
            "scripts": self.scripts.iter().map(|(r, _)| format!("scripts/{r}.nss")).collect::<Vec<_>>(),
        })
    }

    /// This file as a zip, for area `name`: no times in it, so the same area makes the same bytes.
    pub fn zip(&self, name: &str) -> Result<Vec<u8>> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let at = zip::DateTime::default();
        let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(at);
        // (PNG is compressed already.)
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).last_modified_time(at);
        z.start_file("manifest.json", deflated)?;
        z.write_all(&serde_json::to_vec_pretty(&self.manifest(name))?)?;
        z.start_file("area.json", deflated)?;
        z.write_all(&self.area)?;
        for t in &self.textures {
            z.start_file(t.file(), stored)?;
            z.write_all(&t.png)?;
        }
        if let Some(u) = &self.underlay {
            z.start_file("underlay", stored)?;
            z.write_all(u)?;
        }
        for (r, e, text) in &self.blueprints {
            z.start_file(format!("blueprints/{r}.{e}.json"), deflated)?;
            z.write_all(text.as_bytes())?;
        }
        for (r, text) in &self.scripts {
            z.start_file(format!("scripts/{r}.nss"), deflated)?;
            z.write_all(text.as_bytes())?;
        }
        Ok(z.finish()?.into_inner())
    }

    /// An area file from its bytes (a zip, see the module comment), or a plain area JSON. Every file it holds is checked against
    /// the names and sizes it may have; anything else in it refuses the whole file.
    pub fn read(bytes: &[u8]) -> Result<AreaFile> {
        if bytes.starts_with(b"PK\x03\x04") {
            return read_zip(bytes);
        }
        if bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{') {
            ensure!(bytes.len() as u64 <= MAX_AREA, "an area is at most {} MB", MAX_AREA >> 20);
            return Ok(AreaFile { area: bytes.to_vec(), plain: true, ..AreaFile::default() });
        }
        bail!("that isn't an area file (.{EXT}) or an area's JSON")
    }
}

/// What a file in an area file is, from its name.
enum Part {
    Manifest,
    Area,
    Underlay,
    Texture(String),
    Blueprint(String, String),
    Script(String),
}

impl Part {
    /// The part named `name`, or `None` for a name an area file doesn't have.
    fn of(name: &str) -> Option<Part> {
        let id_ok = |id: &str| !id.is_empty() && id.len() <= 16 && id.chars().all(|c| c.is_ascii_alphanumeric());
        Some(match name {
            "manifest.json" => Part::Manifest,
            "area.json" => Part::Area,
            "underlay" => Part::Underlay,
            _ => {
                if let Some(id) = name.strip_prefix("textures/").and_then(|f| f.strip_suffix(".png")).filter(|id| id_ok(id)) {
                    Part::Texture(id.to_string())
                } else if let Some((r, e)) =
                    name.strip_prefix("blueprints/").and_then(|f| f.strip_suffix(".json")).and_then(|f| f.split_once('.'))
                    && crate::newbp::resref_ok(r)
                    && crate::newbp::EXTS.contains(&e)
                {
                    Part::Blueprint(r.to_string(), e.to_string())
                } else {
                    let r = name.strip_prefix("scripts/").and_then(|f| f.strip_suffix(".nss")).filter(|r| crate::newbp::resref_ok(r))?;
                    Part::Script(r.to_string())
                }
            }
        })
    }

    /// The most bytes it may unpack to.
    fn max(&self) -> u64 {
        match self {
            Part::Manifest => MAX_MANIFEST,
            Part::Area => MAX_AREA,
            Part::Underlay => MAX_UNDERLAY,
            Part::Texture(_) => brought::MAX_PNG as u64,
            Part::Blueprint(..) => MAX_BLUEPRINT,
            Part::Script(_) => crate::newscript::MAX_BYTES as u64,
        }
    }
}

fn read_zip(bytes: &[u8]) -> Result<AreaFile> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).context("the area file isn't a zip, or it was cut off")?;
    ensure!(archive.len() <= MAX_ENTRIES, "the area file holds {} files; at most {MAX_ENTRIES}", archive.len());
    let (mut manifest, mut file) = (None, AreaFile::default());
    let mut pictures = std::collections::HashMap::new();
    let (mut seen, mut total) = (std::collections::HashSet::new(), 0u64);
    for k in 0..archive.len() {
        let mut entry = archive.by_index(k)?;
        let name = entry.name().to_string();
        if entry.is_dir() && ["textures/", "blueprints/", "scripts/"].contains(&name.as_str()) {
            continue;
        }
        let part = Part::of(&name)
            .filter(|_| entry.enclosed_name().is_some() && !entry.is_dir() && !entry.is_symlink())
            .with_context(|| format!("the area file holds {name:?}, which isn't part of an area file"))?;
        ensure!(seen.insert(name.to_ascii_lowercase()), "the area file holds {name} twice");
        let max = part.max();
        ensure!(entry.size() <= max, "{name} is over {} KB", max >> 10);
        let mut data = Vec::new();
        (&mut entry).take(max + 1).read_to_end(&mut data).with_context(|| format!("reading {name} from the area file"))?;
        ensure!(data.len() as u64 <= max, "{name} is over {} KB", max >> 10);
        total += data.len() as u64;
        ensure!(total <= MAX_UNPACKED, "the area file unpacks to over {} MB", MAX_UNPACKED >> 20);
        let text = |data: Vec<u8>| String::from_utf8(data).with_context(|| format!("{name} isn't text"));
        match part {
            Part::Manifest => manifest = Some(serde_json::from_slice::<Value>(&data).context("manifest.json isn't JSON")?),
            Part::Area => file.area = data,
            Part::Underlay => file.underlay = Some(data),
            Part::Texture(id) => {
                pictures.insert(id, data);
            }
            Part::Blueprint(r, e) => file.blueprints.push((r, e, text(data)?)),
            Part::Script(r) => file.scripts.push((r, text(data)?)),
        }
    }
    let m = manifest.context("the area file has no manifest.json")?;
    let format = m["format"].as_u64().context("manifest.json says no format")?;
    ensure!(format <= FORMAT, "the area file is of format {format}, from a newer Landscaper: update this one to open it");
    ensure!(!file.area.is_empty(), "the area file has no area.json");
    file.made_by = m["made_by"].as_str().filter(|s| crate::packs::plain_text(s, 80)).unwrap_or_default().to_string();
    for t in m["textures"].as_array().into_iter().flatten() {
        let id = t["id"].as_str().unwrap_or_default();
        let png = pictures.remove(id).with_context(|| format!("manifest.json lists texture {id:?}, which the area file doesn't hold"))?;
        file.textures.push(Carried::from_about(t, png)?);
    }
    if let Some(id) = pictures.keys().next() {
        bail!("the area file holds textures/{id}.png, which manifest.json doesn't list");
    }
    file.missing_textures = m["missing_textures"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str())
        .filter(|s| crate::packs::plain_text(s, 80))
        .map(str::to_string)
        .collect();
    for i in m["imports"].as_array().into_iter().flatten() {
        let name = i["name"].as_str().unwrap_or_default().to_string();
        ensure!(crate::workspace::plain_name(&name) && name.len() <= 16, "manifest.json names an import {name:?}");
        let area = i["area"].as_str().map(str::to_ascii_lowercase);
        ensure!(area.as_deref().is_none_or(|a| a.is_empty() || crate::newbp::resref_ok(a)), "import {name}: its area isn't a resref");
        let from = i["from"].as_str().filter(|s| crate::packs::plain_text(s, 120)).unwrap_or_default().to_string();
        file.imports.push(Import { name, area, from });
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (n, d) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    const MANIFEST: &[u8] = br#"{"format":1,"textures":[],"imports":[{"name":"bay1","area":"Bay1","from":"bay1"}]}"#;
    const AREA: &[u8] = br#"{"name":"bay1","tiles":3,"heights":"AAAA","palette":["@import:bay1"]}"#;

    #[test]
    fn a_file_holds_only_the_parts_of_an_area_file() {
        let f =
            AreaFile::read(&zip_of(&[("manifest.json", MANIFEST), ("area.json", AREA), ("scripts/my_ent.nss", b"void main(){}")])).unwrap();
        assert_eq!(f.imports, vec![Import { name: "bay1".into(), area: Some("bay1".into()), from: "bay1".into() }]);
        assert_eq!(f.scripts, vec![("my_ent".to_string(), "void main(){}".to_string())]);
        // Anything else, a path out of it, a texture the manifest doesn't list, a newer format: the whole file is refused.
        for (bad, why) in [
            ("../area.json", "isn't part of an area file"),
            ("/etc/passwd", "isn't part of an area file"),
            ("textures/../../x.png", "isn't part of an area file"),
            ("scripts/A.nss", "isn't part of an area file"),
            ("blueprints/x.exe.json", "isn't part of an area file"),
            ("textures/moss.png", "doesn't list"),
        ] {
            let e = AreaFile::read(&zip_of(&[("manifest.json", MANIFEST), ("area.json", AREA), (bad, b"x")])).unwrap_err();
            assert!(format!("{e:#}").contains(why), "{bad}: {e:#}");
        }
        let newer = AreaFile::read(&zip_of(&[("manifest.json", br#"{"format":9}"#), ("area.json", AREA)])).unwrap_err();
        assert!(format!("{newer:#}").contains("newer Landscaper"), "{newer:#}");
        assert!(AreaFile::read(&zip_of(&[("area.json", AREA)])).is_err(), "no manifest");
        assert!(AreaFile::read(b"<html>").is_err());
        // A plain area JSON is an area file of its area alone.
        let plain = AreaFile::read(AREA).unwrap();
        assert!(plain.plain && plain.textures.is_empty() && plain.area == AREA);
    }

    #[test]
    fn a_part_over_its_size_is_refused_before_it_is_unpacked_whole() {
        let big = vec![b' '; (MAX_AREA + 10) as usize];
        let e = AreaFile::read(&zip_of(&[("manifest.json", MANIFEST), ("area.json", &big)])).unwrap_err();
        assert!(format!("{e:#}").contains("area.json is over"), "{e:#}");
    }

    #[test]
    fn what_a_file_writes_it_reads_back() {
        let f = AreaFile {
            area: AREA.to_vec(),
            imports: vec![Import { name: "bay1".into(), area: Some(String::new()), from: "mine.mod:cave1".into() }],
            underlay: Some(b"\x89PNG\r\n\x1a\n".to_vec()),
            blueprints: vec![("my_wolf".into(), "utc".into(), "{}".into())],
            made_by: "NWN Landscaper 0.9.0".into(),
            ..AreaFile::default()
        };
        assert_eq!(f.zip("bay1").unwrap(), f.zip("bay1").unwrap(), "the same bytes each time");
        let back = AreaFile::read(&f.zip("bay1").unwrap()).unwrap();
        assert_eq!((back.area, back.imports, back.underlay, back.blueprints), (f.area, f.imports, f.underlay, f.blueprints));
    }
}
