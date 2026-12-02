// SPDX-FileCopyrightText: Copyright (C) 2026 Finux contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Explicit offline import roundtrip entrypoint. The ordinary exporter still
//! owns terrain, walkmesh, ARE/GIT and HAK generation. Only this CLI command
//! binds its newly generated area resource to the original native resref.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context, Result, ensure};
use mg_core::{ResRef, ResType};
use mg_gff::{Struct, Value};
use mg_module::Module;
use mg_resman::ResKey;
use serde_json::Value as Json;

static NATIVE_RESREF: OnceLock<ResRef> = OnceLock::new();

fn exact_resref(name: &str) -> Result<ResRef> {
    ensure!(
        (1..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
        "invalid native resref"
    );
    Ok(ResRef::from_str(name)?)
}

/// Called immediately after add_area_of, before adding the original's GIT,
/// setting the entry point, or naming walk-layer resources. No production or
/// imported module is opened for writing.
pub(crate) fn bind_generated_area(module: &mut Module, generated: ResRef) -> Result<ResRef> {
    let Some(&wanted) = NATIVE_RESREF.get() else { return Ok(generated) };
    rename_generated_area(module, generated, wanted)
}

fn rename_generated_area(module: &mut Module, generated: ResRef, wanted: ResRef) -> Result<ResRef> {
    ensure!(module.areas()?.as_slice() == [generated], "native roundtrip expects one freshly generated area");
    if generated == wanted {
        return Ok(wanted);
    }
    for restype in [ResType::ARE, ResType::GIT, ResType::GIC] {
        let from = ResKey { resref: generated, restype };
        let to = ResKey { resref: wanted, restype };
        ensure!(!module.contains(&to), "native area resref already exists");
        let Some(gff) = module.gff(&from) else {
            ensure!(restype == ResType::GIC, "fresh module lacks ARE or GIT");
            continue;
        };
        let mut gff = gff?;
        if restype == ResType::ARE {
            gff.root.set("ResRef", Value::resref(wanted));
        }
        module.set_gff(to, &gff)?;
        module.remove(&from);
    }
    let mut info = module.info()?;
    let list = info.root.list_mut("Mod_Area_list").context("fresh module lacks area list")?;
    ensure!(list.len() == 1 && list[0].resref("Area_Name") == Some(generated), "fresh area list differs");
    list[0].set("Area_Name", Value::resref(wanted));
    if info.root.resref("Mod_Entry_Area") == Some(generated) {
        info.root.set("Mod_Entry_Area", Value::resref(wanted));
    }
    module.set_info(&info)?;
    ensure!(module.areas()?.as_slice() == [wanted], "native resref binding failed");
    Ok(wanted)
}

/// The API's original list is a display projection, not the source of GIT
/// records. Verify its identity and exact native positions against the kept
/// binary GIT before allowing any saved original override to affect it.
fn verify_originals(git: &Struct, originals: &Json, saved: &Json) -> Result<()> {
    let mut expected = BTreeMap::new();
    for list in crate::things::LISTS {
        if crate::things::kind_of_list(list).is_none() {
            continue;
        }
        for (i, s) in git.list(list).unwrap_or(&[]).iter().enumerate() {
            let Some((xyz, bearing)) = crate::things::position_of(list, s) else { continue };
            let tag = s.string("Tag").map_or_default(|t| String::from_utf8_lossy(t).into_owned());
            let key = crate::things::orig_key(list, i, &tag);
            expected.insert(key, (xyz, bearing));
        }
    }
    let rows = originals["originals"].as_array().context("originals response has no originals list")?;
    let mut keys = BTreeSet::new();
    for row in rows {
        let key = row["key"].as_str().context("original response row lacks key")?;
        ensure!(keys.insert(key), "duplicate original response key");
        let (xyz, bearing) = expected.get(key).context("original response key does not exist in kept GIT")?;
        for (field, value) in ["x", "y", "z", "bearing"].into_iter().zip([xyz[0], xyz[1], xyz[2], *bearing]) {
            let observed = row[field].as_f64().context("original response lacks native position/facing")? as f32;
            ensure!(observed.is_finite() && observed == value, "original response position differs from kept GIT: {key}");
        }
    }
    ensure!(keys.len() == expected.len(), "original response omits GIT placements");
    let edits = &saved["originals"];
    for key in edits["removed"].as_array().into_iter().flatten() {
        ensure!(key.as_str().is_some_and(|k| keys.contains(k)), "stale original removal");
    }
    for field in ["moved", "edited"] {
        for key in edits[field].as_object().into_iter().flat_map(|m| m.keys()) {
            ensure!(keys.contains(key.as_str()), "stale original override: {key}");
        }
    }
    Ok(())
}

/// Imported records and newly authored Things have separate identities.
/// An adopted original can carry a historical ls_thing ID from its source
/// module; that ID does not consume the current editor's Things counter.
fn verify_adopted_originals(original: &Struct, exported: &Struct, saved: &Json) -> Result<()> {
    let edits = &saved["originals"];
    for list in crate::things::LISTS {
        let mut adopted = BTreeMap::new();
        for s in exported.list(list).unwrap_or(&[]) {
            if let Some(key) = crate::things::orig_mark(s) {
                ensure!(adopted.insert(key, s).is_none(), "duplicate adopted original in exported GIT");
            }
        }
        for (i, source) in original.list(list).unwrap_or(&[]).iter().enumerate() {
            let tag = source.string("Tag").map_or_default(|t| String::from_utf8_lossy(t).into_owned());
            let key = crate::things::orig_key(list, i, &tag);
            let actual = adopted.remove(&key);
            if edits["removed"].as_array().is_some_and(|r| r.iter().any(|k| k.as_str() == Some(key.as_str()))) {
                ensure!(actual.is_none(), "removed original still present: {key}");
                continue;
            }
            let actual = actual.with_context(|| format!("adopted original absent from exported GIT: {key}"))?;
            ensure!(crate::things::mark_of(actual) == crate::things::mark_of(source), "original historical Thing mark differs: {key}");
            if edits["moved"].get(&key).is_none() && edits["edited"].get(&key).is_none() {
                let mut expected = source.clone();
                crate::things::add_var(&mut expected, crate::things::ORIG, &serde_json::json!({ "type": "string", "value": key }));
                ensure!(*actual == expected, "unedited original record differs: {key}");
            }
        }
        ensure!(adopted.is_empty(), "unexpected adopted original in exported GIT: {list}");
    }
    Ok(())
}

fn verify_forest_things(git: &Struct, expected: &[&Json]) -> Result<()> {
    let list = git.list("Placeable List").unwrap_or(&[]);
    for thing in expected {
        let id = thing["id"].as_i64().context("owned forest Thing lacks ID")?;
        let tag = thing["tag"].as_str().context("owned forest Thing lacks tag")?;
        let blueprint = thing["blueprint"].as_str().context("owned forest Thing lacks blueprint")?;
        // Never count an adopted source record as a newly generated Thing,
        // even when its historical ls_thing ID and tag happen to match.
        let mut found = list.iter().filter(|s| crate::things::orig_mark(s).is_none() && crate::things::mark_of(s) == Some(id));
        let actual = found.next().context("owned forest Thing absent from exported GIT")?;
        ensure!(found.next().is_none(), "duplicate owned forest Thing in exported GIT");
        ensure!(actual.string("Tag") == Some(tag.as_bytes()), "owned forest Thing tag differs");
        ensure!(actual.resref("TemplateResRef").is_some_and(|r| r.to_string() == blueprint), "owned forest Thing blueprint differs");
        let (xyz, _) = crate::things::position_of("Placeable List", actual).context("owned forest Thing lacks pose")?;
        for (i, field) in ["x", "y"].into_iter().enumerate() {
            let intended = thing[field].as_f64().context("owned forest Thing lacks intended XY")? as f32;
            ensure!((xyz[i] - intended).abs() <= 0.001, "owned forest Thing XY differs");
        }
    }
    Ok(())
}

/// Explicit profiles are freshly staged by the bridge. Do not let this
/// specialized CLI command discover a default user or data directory.
fn exact_path(path: &Path, expected: &Path) -> Result<()> {
    ensure!(std::fs::canonicalize(path)? == expected, "native import path is outside its isolated profile");
    ensure!(!std::fs::symlink_metadata(path)?.file_type().is_symlink(), "symlink refused");
    Ok(())
}

fn no_links(dir: &Path) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        ensure!(kind.is_dir() || kind.is_file(), "nonregular staged profile entry: {}", entry.path().display());
        if kind.is_dir() {
            no_links(&entry.path())?;
        }
        #[cfg(unix)]
        if kind.is_file() {
            use std::os::unix::fs::MetadataExt;
            ensure!(entry.metadata()?.nlink() == 1, "hard-linked staged file refused");
        }
    }
    Ok(())
}

fn checked_profile(profile: &Path) -> Result<PathBuf> {
    ensure!(!crate::workspace::team(), "native import roundtrip is offline/personal only");
    let profile = std::fs::canonicalize(profile)?;
    no_links(&profile)?;
    let marker = profile.join("finux-native-import-profile.json");
    exact_path(&marker, &marker)?;
    let marker: Json = serde_json::from_slice(&std::fs::read(marker)?)?;
    ensure!(marker["format"] == "finux-native-import-profile" && marker["version"] == 1, "not a staged native import profile");
    let data = profile.join("data/landscaper");
    exact_path(&crate::paint::data_dir(), &data)?;
    exact_path(&crate::workspace::exports_dir(), &data.join("exports"))?;
    exact_path(&crate::config::game_user().context("explicit --user is required")?, &profile.join("nwn"))?;
    for subdir in ["nwn/hak", "nwn/modules", "data/landscaper/areas"] {
        let path = profile.join(subdir);
        exact_path(&path, &path)?;
        ensure!(path.is_dir(), "missing staged profile directory");
    }
    let game = std::fs::canonicalize(crate::config::game_root().context("explicit --root is required")?)?;
    ensure!(!profile.starts_with(&game) && !game.starts_with(&profile), "game and staged profile overlap");
    Ok(profile)
}

pub(crate) fn run(area: &Path, resref: &str, originals: &Path, profile: &Path) -> Result<()> {
    let profile = checked_profile(profile)?;
    let wanted = exact_resref(resref)?;
    let alias = area.file_stem().and_then(|s| s.to_str()).context("area has no editor alias")?;
    ensure!((1..=9).contains(&alias.len()) && exact_resref(alias).is_ok(), "invalid editor alias");
    let exports = profile.join("data/landscaper/exports");
    exact_path(area, &profile.join("data/landscaper/areas").join(format!("{alias}.json")))?;
    let text = std::fs::read_to_string(area)?;
    let saved: Json = serde_json::from_str(&text)?;
    ensure!(crate::editor_area::is_editor_area(&saved) && saved["name"] == alias, "expected bound editable area JSON");
    exact_resref(saved["module"].as_str().unwrap_or(alias))?;
    let marker: Json = serde_json::from_slice(&std::fs::read(profile.join("finux-native-import-profile.json"))?)?;
    ensure!(marker["areas"][alias] == resref, "profile does not bind this native area");
    let evidence = profile.parent().context("profile has no staging root")?.join("evidence/originals").join(format!("{alias}.json"));
    exact_path(originals, &evidence)?;
    let header = exports.join(format!("{alias}.json"));
    exact_path(&header, &header)?;
    let original_header: Json = serde_json::from_slice(&std::fs::read(&header)?)?;
    ensure!(original_header["imported"] == true && original_header["name"] == alias, "missing original native descriptor");
    ensure!(
        original_header["data"] == format!("{alias}.f32") && original_header["materials"] == format!("{alias}.materials"),
        "unexpected native grid names"
    );
    for ext in ["f32", "materials"] {
        let path = exports.join(format!("{alias}.{ext}"));
        exact_path(&path, &path)?;
    }
    if let Some(blend) = original_header["blend"].as_str() {
        ensure!(blend == format!("{alias}.blend"), "unexpected blend filename");
        let path = exports.join(blend);
        exact_path(&path, &path)?;
    }
    for name in ["area.are", "area.git", "source.json", "haks.json", "keep.json"] {
        let path = exports.join(format!("{alias}.import")).join(name);
        exact_path(&path, &path)?;
    }
    ensure!(crate::import::recorded(alias)?.as_deref() == Some(resref), "native resref does not match recorded source");
    let original = crate::import::original(alias).context("cannot read original ARE")?;
    let git = original.git.as_ref().context("cannot read original GIT")?;
    verify_originals(git, &serde_json::from_slice(&std::fs::read(originals)?)?, &saved)?;
    // Require the original keep fingerprints to describe the exact original
    // grid. Never regenerate keep.json against the modified input.
    let before = crate::heightmap::read(&header)?;
    let keep_path = exports.join(format!("{alias}.import/keep.json"));
    let keep: crate::keep::Record = serde_json::from_slice(&std::fs::read(keep_path)?)?;
    let original_fingerprints = crate::keep::fingerprints(&before);
    ensure!(
        keep.area == original_fingerprints.0
            && keep.tiles.len() == original_fingerprints.1.len()
            && keep
                .tiles
                .iter()
                .zip(&original_fingerprints.1)
                .all(|(tile, fingerprint)| { tile.as_ref().is_none_or(|t| t.fingerprint == *fingerprint) }),
        "original keep fingerprints do not match frozen native descriptor"
    );
    let game = crate::models::opened()?;
    ensure!(game.missing_haks().is_empty(), "native import dependencies missing: {:?}", game.missing_haks());
    let hak = profile.join("nwn/hak").join(format!("{alias}.hak"));
    ensure!(!hak.exists(), "native roundtrip refuses to replace an existing area hak");
    let out_dir = exports.join(format!("{alias}_nwn"));
    ensure!(!out_dir.exists(), "native roundtrip refuses to replace an existing export");
    NATIVE_RESREF.set(wanted).map_err(|_| anyhow::anyhow!("native resref already bound"))?;
    let report = crate::serve::export_saved(&text, false)?;
    ensure!(report["missing_models"].as_array().is_some_and(Vec::is_empty), "native export omitted models");
    let now = crate::heightmap::current().context("native export did not load its generated terrain")?;
    ensure!(now.width == before.width && now.height == before.height && now.spacing == before.spacing, "export changed native grid frame");
    let current_fingerprints = crate::keep::fingerprints(&now);
    let mut rebuilt = Vec::new();
    for (i, (old, new)) in original_fingerprints.1.iter().zip(&current_fingerprints.1).enumerate() {
        if old != new || original_fingerprints.0 != current_fingerprints.0 {
            let tx = i % now.tiles;
            let ty = i / now.tiles;
            ensure!(crate::keep::kept(tx, ty).is_none(), "changed tile was kept rather than regenerated: {tx},{ty}");
            rebuilt.push([tx, ty]);
        }
    }
    // A forest-only edit deliberately does not modify terrain samples.
    // Require the actual exported GIT to contain every owned native Thing
    // exactly once, rather than treating an unchanged tile fingerprint as failure.
    let expected_forest: Vec<&Json> =
        saved["things"].as_array().into_iter().flatten().filter(|t| t.get("proceduralForest").is_some()).collect();
    ensure!(!rebuilt.is_empty() || !expected_forest.is_empty(), "native export made no fingerprint-visible terrain or forest changes");
    let fresh = Module::open(&out_dir.join(format!("{alias}.mod")))?;
    ensure!(fresh.areas()?.as_slice() == [wanted], "native exported area resref differs from original");
    let installed = crate::workspace::nwn_user_dir()
        .context("no isolated user directory")?
        .join("modules")
        .join(format!("{}.mod", saved["module"].as_str().unwrap_or(alias)));
    let installed = Module::open(&installed)?;
    ensure!(installed.areas()?.contains(&wanted), "isolated module omitted native area identity");
    for module in [&fresh, &installed] {
        let exported_git = module.gff(&ResKey { resref: wanted, restype: ResType::GIT }).context("exported area lacks GIT")??;
        verify_adopted_originals(git, &exported_git.root, &saved)?;
        verify_forest_things(&exported_git.root, &expected_forest)?;
    }
    let evidence = serde_json::json!({
        "format": "finux-native-import-export-evidence", "version": 1, "alias": alias, "resref": resref,
        "changedTilesRebuilt": rebuilt, "originalsVerified": true, "nativeResrefVerified": true,
        "forestThingsVerified": expected_forest.len()
    });
    crate::atomic::write(&out_dir.join("roundtrip-evidence.json"), &serde_json::to_vec_pretty(&evidence)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_response_is_bound_to_binary_git_identity_and_pose() {
        let mut git = Struct::new(0);
        let mut door = Struct::new(0);
        door.set("Tag", Value::String(b"door_a".to_vec()));
        door.set("X", Value::Float(2.0));
        door.set("Y", Value::Float(3.0));
        door.set("Z", Value::Float(4.0));
        door.set("Bearing", Value::Float(0.5));
        git.set("Door List", Value::List(vec![door]));
        let mut response = serde_json::json!({"originals":[{"key":"Door List:0:door_a","x":2,"y":3,"z":4,"bearing":0.5}]});
        let saved = serde_json::json!({"originals":{"removed":["Door List:0:door_a"]}});
        assert!(verify_originals(&git, &response, &saved).is_ok());
        response["originals"][0]["x"] = 5.into();
        assert!(verify_originals(&git, &response, &saved).is_err());
        assert!(verify_originals(&git, &serde_json::json!({"originals":[]}), &saved).is_err());
    }

    #[test]
    fn adopted_original_and_generated_forest_can_share_a_historical_thing_id() {
        fn tree(tag: &str) -> Struct {
            let mut s = Struct::new(0);
            s.set("Tag", Value::String(tag.as_bytes().to_vec()));
            s.set("TemplateResRef", Value::resref(exact_resref("plc_tree").unwrap()));
            s.set("X", Value::Float(2.0));
            s.set("Y", Value::Float(3.0));
            s.set("Z", Value::Float(4.0));
            s.set("Bearing", Value::Float(0.0));
            crate::things::add_var(&mut s, crate::things::MARK, &serde_json::json!({ "type": "int", "value": 1 }));
            s
        }
        let source_tree = tree("source_tree");
        let mut source = Struct::new(0);
        source.set("Placeable List", Value::List(vec![source_tree.clone()]));
        let mut adopted = source_tree.clone();
        crate::things::add_var(
            &mut adopted,
            crate::things::ORIG,
            &serde_json::json!({ "type": "string", "value": "Placeable List:0:source_tree" }),
        );
        let generated = tree("r0000000_forest_1");
        let expected = serde_json::json!({"id":1,"tag":"r0000000_forest_1","blueprint":"plc_tree","x":2,"y":3});
        let saved = serde_json::json!({"originals":{"removed":[],"moved":{},"edited":{}}});
        let output = |items| {
            let mut git = Struct::new(0);
            git.set("Placeable List", Value::List(items));
            git
        };
        let both = output(vec![adopted.clone(), generated.clone()]);
        assert!(verify_adopted_originals(&source, &both, &saved).is_ok());
        assert!(verify_forest_things(&both, &[&expected]).is_ok());
        assert!(verify_forest_things(&output(vec![adopted.clone()]), &[&expected]).is_err());
        assert!(verify_forest_things(&output(vec![adopted.clone(), generated.clone(), generated.clone()]), &[&expected]).is_err());
        assert!(verify_forest_things(&output(vec![adopted.clone(), tree("wrong_tag")]), &[&expected]).is_err());
        assert!(verify_adopted_originals(&source, &output(vec![generated.clone()]), &saved).is_err());
        let mut changed = adopted.clone();
        changed.set("Z", Value::Float(9.0));
        assert!(verify_adopted_originals(&source, &output(vec![changed, generated]), &saved).is_err());
        assert_eq!(source.list("Placeable List").unwrap(), &[source_tree]);
    }

    #[test]
    fn rename_preserves_git_and_binds_module_area_list() {
        let mut m = Module::new();
        let old = exact_resref("generated").unwrap();
        let wanted = exact_resref("hv_wg_4_5").unwrap();
        let mut info = mg_gff::Gff::new(*b"IFO ");
        let mut entry = Struct::new(6);
        entry.set("Area_Name", Value::resref(old));
        info.root.set("Mod_Area_list", Value::List(vec![entry]));
        info.root.set("Mod_Entry_Area", Value::resref(old));
        m.set_info(&info).unwrap();
        let mut are = mg_gff::Gff::new(*b"ARE ");
        are.root.set("ResRef", Value::resref(old));
        m.set_gff(ResKey { resref: old, restype: ResType::ARE }, &are).unwrap();
        let mut git = mg_gff::Gff::new(*b"GIT ");
        git.root.set("Tag", Value::String(b"original".to_vec()));
        m.set_gff(ResKey { resref: old, restype: ResType::GIT }, &git).unwrap();
        assert_eq!(rename_generated_area(&mut m, old, wanted).unwrap(), wanted);
        assert_eq!(m.areas().unwrap().as_slice(), &[wanted]);
        assert!(!m.contains(&ResKey { resref: old, restype: ResType::GIT }));
        assert!(m.contains(&ResKey { resref: wanted, restype: ResType::GIT }));
        assert_eq!(m.info().unwrap().root.resref("Mod_Entry_Area"), Some(wanted));
    }

    #[test]
    fn native_resrefs_are_distinct_from_short_editor_aliases() {
        assert!(exact_resref("hv_wg_4_5_long").is_ok());
        assert!(exact_resref("../escape").is_err());
        assert!(exact_resref("HV_WG_4_5").is_err());
    }
}
