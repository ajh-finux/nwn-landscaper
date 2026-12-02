// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Area files (`src/areafile.rs`) through the editor's File menu, docs/TEAM-SERVER.md "Area files":
//!
//! - `GET /api/area-file?name=`: the area as a file to keep or carry (`<name>.lsarea`), with what it needs.
//! - `POST /api/area-file?[as=][&replace=1]`: an area file (or an area's plain JSON) opened into the workspace. The checks are
//!   those of the routes that would make the same things one by one: the area's name, a name taken (409, with a free one to
//!   offer), the assignment of every existing area of the module it was imported from (403), the workspace's quota (413). Only
//!   then is anything written: its imports made again from the module, its textures brought into the library, the builder's
//!   own blueprints, conversations and scripts it names, its underlay, and last the area itself.
//!
//! Finux's authenticated workspace dispatcher rejects upstream invitation delegation. An admin's read-only view refuses
//! opens; the personal shared canvas authority also refuses opens while a live or frozen session owns a map.

use anyhow::{Context, Result};
use base64::Engine;
use serde_json::{Value, json};
use tiny_http::Method;

use super::areas::{Denied, Taken, area_exists, guard_assignment, guard_new_name, load_area, save_area};
use super::query::area_name_ok;
use super::{Answer, Ask, fail, json_response, read_body, refuse, response_header};
use crate::areafile::{AreaFile, imports_used};
use crate::workspace::areas_dir;

/// Answers the area file routes; `None` for any other request.
pub(super) fn route(cx: &mut Ask<'_>) -> Option<Answer> {
    if cx.path != "/api/area-file" {
        return None;
    }
    let query = cx.query;
    Some(match cx.method {
        Method::Get => {
            let name = query.text("name");
            match file_of(&name) {
                Ok((zip, said)) => {
                    crate::audit::log("area_file_save", Some(&name), true, &said);
                    tiny_http::Response::from_data(zip).with_header(response_header("Content-Type", "application/zip")).with_header(
                        response_header("Content-Disposition", format!("attachment; filename=\"{name}.{}\"", crate::areafile::EXT)),
                    )
                }
                Err(e) => {
                    crate::audit::log("area_file_save", Some(&name), false, &format!("{e:#}"));
                    fail(if e.downcast_ref::<Denied>().is_some() { 403 } else { 404 }, &e)
                }
            }
        }
        Method::Post => {
            let body = match read_body(cx.req, crate::areafile::MAX_FILE) {
                Ok(b) => b,
                Err(refused) => return Some(refused),
            };
            let file = match AreaFile::read(&body) {
                Ok(f) => f,
                Err(e) => return Some(fail(400, &e)),
            };
            let named = serde_json::from_slice::<Value>(&file.area).ok().and_then(|v| v["name"].as_str().map(str::to_string));
            let target = query.nonempty("as").or(named).unwrap_or_default();
            let opened = {
                let _job = super::job();
                match super::canvas::with_area_file_open(|| open(file, &target, query.one("replace"))) {
                    Ok(result) => result,
                    Err(answer) => return Some(answer),
                }
            };
            crate::quota::forget();
            match opened {
                Ok(v) => {
                    crate::audit::log("area_file_open", Some(&target), true, v["log"].as_str().unwrap_or(""));
                    json_response(200, &v)
                }
                Err(e) => {
                    let msg = crate::workspace::scrub(&format!("{e:#}"));
                    crate::audit::log("area_file_open", Some(&target), false, &msg);
                    if e.downcast_ref::<Taken>().is_some() {
                        json_response(409, &json!({ "error": msg, "exists": target, "free": free_name(&target) }))
                    } else if e.downcast_ref::<Denied>().is_some() {
                        refuse(403, &msg)
                    } else if e.downcast_ref::<crate::quota::Full>().is_some() {
                        refuse(413, &msg)
                    } else {
                        refuse(400, &msg)
                    }
                }
            }
        }
        _ => refuse(405, "GET or POST"),
    })
}

/// The area file of area `name` of the workspace, and a few words on what it holds for the activity log. Refused, as an export
/// is, when an assignment it needs has ended: the file takes the area off the server.
fn file_of(name: &str) -> Result<(Vec<u8>, String)> {
    anyhow::ensure!(area_name_ok(name), "bad area name {name:?}");
    anyhow::ensure!(area_exists(name), "there is no saved area called {name}: a new area is saved with its first change");
    guard_assignment(name, &[])?;
    let dir = areas_dir();
    let lock = super::areas::area_lock(&dir.join(format!("{name}.json")));
    let _turn = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (area, _) = load_area(name)?;
    anyhow::ensure!(area.len() as u64 <= crate::areafile::MAX_AREA, "area exceeds bundle size limit");
    let v: Value = serde_json::from_slice(&area).context("the area isn't JSON")?;
    anyhow::ensure!(v["name"].as_str() == Some(name), "saved area name differs from its file");
    validate_ground(&v)?;
    let referenced = import_targets(&v, name, name)?;
    guard_assignment(name, &referenced)?;
    anyhow::ensure!(
        !crate::paint::import_dir(name).is_dir() || referenced.iter().any(|n| n == name),
        "this area's own import is not referenced by its palette or objects; the bundle would lose its original source"
    );
    let path = dir.join(format!("{name}.underlay"));
    let underlay = match std::fs::symlink_metadata(&path) {
        Ok(_) => Some(super::underlay::read_picture_locked(&dir, name, None)?.0),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    validate_images(&v, name, underlay.as_deref())?;
    let file = AreaFile::gather(area, underlay)?;
    let ids: Vec<&str> = file.textures.iter().map(|t| t.id.as_str()).collect();
    let said = format!("textures: {}", if ids.is_empty() { "none".to_string() } else { ids.join(", ") });
    let zip = file.zip(name)?;
    anyhow::ensure!(zip.len() <= crate::areafile::MAX_FILE, "area file exceeds bundle size limit");
    Ok((zip, said))
}

/// Check the saved ground before a bundle is allowed to install any resources.
/// Keep the engine's existing grid convention and the additive Finux envelope.
fn validate_ground(v: &Value) -> Result<()> {
    let tiles = v["tiles"].as_u64().context("the file's area has no tiles")?;
    let tiles_y = match v.get("tilesY") {
        None | Some(Value::Null) => tiles,
        Some(y) => y.as_u64().context("invalid tilesY")?,
    };
    anyhow::ensure!((3..=32).contains(&tiles) && (3..=32).contains(&tiles_y), "an area is 3 to 32 tiles each way");
    let n = ((tiles * 16 + 1) * (tiles_y * 16 + 1)) as usize;
    let b64 = base64::engine::general_purpose::STANDARD;
    let heights = b64.decode(v["heights"].as_str().context("the file's area has no heights")?).context("invalid heights")?;
    anyhow::ensure!(heights.len() == n * 4, "wrong height grid size");
    anyhow::ensure!(heights.chunks_exact(4).all(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]).is_finite()), "non-finite height");
    if let Some(materials) = v["materials"].as_str().filter(|s| !s.is_empty()) {
        anyhow::ensure!(b64.decode(materials)?.len() == n, "wrong material grid size");
    }
    crate::editor_area::validate_authoring_layers(v.get("authoringLayers"))
}

/// The bundle's import aliases become workspace path components. Check the
/// JSON references as well as the manifest: a manifest can omit an alias.
fn import_targets(v: &Value, own: &str, target: &str) -> Result<Vec<String>> {
    anyhow::ensure!(area_name_ok(own) && area_name_ok(target), "invalid area name");
    let mut out = Vec::new();
    for name in imports_used(v) {
        anyhow::ensure!(area_name_ok(&name), "invalid import name {name:?}");
        let to = if name == own { target.to_string() } else { name };
        anyhow::ensure!(!out.contains(&to), "import aliases collide at {to}");
        out.push(to);
    }
    Ok(out)
}

/// Upstream 0.10.2 carries one legacy underlay, not Finux's separate layered
/// image files. Preserve self-references to that image; refuse anything the
/// format cannot carry rather than opening a dangling or unrelated reference.
fn validate_images(v: &Value, own: &str, underlay: Option<&[u8]>) -> Result<()> {
    if let Some(bytes) = underlay {
        anyhow::ensure!(bytes.len() <= super::body_max::UNDERLAY && super::underlay::kind(bytes).is_some(), "invalid bundle underlay");
    }
    for image in v["authoringLayers"]["images"].as_array().into_iter().flatten() {
        let source = &image["source"];
        anyhow::ensure!(
            source["name"].as_str() == Some(own) && source.get("layer").is_none() && underlay.is_some(),
            "this area file format cannot carry layered, external or missing reference images"
        );
    }
    Ok(())
}

/// The first name from `name` the workspace hasn't got (an area or a canvas): `name2`, `name3`... cut to 9 characters.
fn free_name(name: &str) -> String {
    let base: String = name.chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_').collect();
    (2u32..1000)
        .map(|n| {
            let tail = n.to_string();
            format!("{}{tail}", base.chars().take(9 - tail.len()).collect::<String>())
        })
        .find(|c| area_name_ok(c) && !area_exists(c) && !super::canvases::canvas_exists(c))
        .unwrap_or_default()
}

/// What to do about one import an area uses.
enum Plan {
    /// The workspace has it, from the same area of the module.
    Have,
    /// Import that area of the module as it.
    Import(String),
    /// It can't come along; why, in words.
    Missing(String),
}

/// An import's `@import:<from>` (and `@import:<from>:...`) in `id`, as `@import:<to>`.
fn renamed_import(id: &str, from: &str, to: &str) -> Option<String> {
    let rest = id.strip_prefix(crate::paint::IMPORT)?.strip_prefix(from)?;
    (rest.is_empty() || rest.starts_with(':')).then(|| format!("{}{to}{rest}", crate::paint::IMPORT))
}

/// Opens area file `file` into the workspace as area `target` (its own name, or the one the builder chose), over an area of that
/// name only with `replace`. See the module comment for the order of things. Returns what it did: `notes`, sentences for the
/// builder on what didn't come along or changed, and `log`, the same in short for the activity log.
fn open(file: AreaFile, target: &str, replace: bool) -> Result<Value> {
    let mut v: Value = serde_json::from_slice(&file.area).context("the file's area isn't JSON")?;
    let own = v["name"].as_str().context("the file's area has no name")?.to_string();
    validate_ground(&v)?;
    validate_images(&v, &own, file.underlay.as_deref())?;
    let referenced = import_targets(&v, &own, target)?;
    // Never let a bundle revive an expired assignment on an existing target
    // or a reused import, including the Plan::Have case below.
    guard_assignment(target, &referenced)?;
    let mut declared = std::collections::HashSet::new();
    for import in &file.imports {
        anyhow::ensure!(area_name_ok(&import.name) && declared.insert(&import.name), "invalid or duplicate manifest import");
    }
    anyhow::ensure!(!super::canvases::canvas_exists(target), "there is a canvas called {target}: open the area under another name");
    if area_exists(target) && !replace {
        return Err(Taken(target.to_string()).into());
    }
    let mut notes: Vec<String> = Vec::new();

    // The imports: each one the workspace has from the same area, or one of the module's to import again (with the assignment a
    // builder needs for it), or one that can't come along. All decided before anything is imported.
    let team_builder = crate::workspace::team() && !crate::workspace::acting_admin();
    let sources = crate::import::sources().unwrap_or_default();
    let mut plans: Vec<(String, Plan)> = Vec::new();
    for name in imports_used(&v) {
        let to = if name == own { target.to_string() } else { name.clone() };
        let said = file.imports.iter().find(|i| i.name == name);
        let from = said.and_then(|i| i.area.clone());
        let label = said.map_or_default(|i| if i.from.is_empty() { name.clone() } else { i.from.clone() });
        if let Some(r) = from.as_deref().filter(|r| !r.is_empty())
            && team_builder
            && !crate::assignments::allows(&crate::workspace::acting_user(), r)?
        {
            return Err(Denied::NotAssigned(r.to_string()).into());
        }
        let here = crate::paint::import_dir(&to).is_dir();
        let plan = match (here, from.as_deref()) {
            (true, Some(r)) if !r.is_empty() && crate::import::recorded(&to)?.as_deref() == Some(r) => Plan::Have,
            (true, _) if to != target || !replace => {
                let theirs = crate::import::recorded(&to)?.unwrap_or_else(|| "a file of yours".into());
                anyhow::bail!(
                    "this area uses the import {to} (from {label}), and your workspace has another import of that name (from {theirs}): \
                     rename yours, or open the area in a workspace without it"
                );
            }
            (true, _) => anyhow::bail!(
                "your {target} was imported from somewhere else than this area's ground ({label}): open the area under another name"
            ),
            (false, Some(r)) if !r.is_empty() && sources.iter().any(|s| s["area"].as_str().is_some_and(|a| a.eq_ignore_ascii_case(r))) => {
                if area_exists(&to) || super::canvases::canvas_exists(&to) {
                    return Err(Taken(to).into());
                }
                guard_new_name(&to)?;
                Plan::Import(r.to_string())
            }
            (false, Some(r)) if !r.is_empty() => {
                Plan::Missing(format!("it was imported from {label} ({r}), which this Landscaper's module hasn't got to import again"))
            }
            (false, Some(_)) => {
                Plan::Missing(format!("it was imported from a file of yours ({label}): upload that file to import it here"))
            }
            (false, None) => Plan::Missing("the Landscaper the file came from hadn't got it either".into()),
        };
        plans.push((to, plan));
    }
    // A replacement may not inherit an unrelated import directory (including
    // original objects) merely by taking the same name. Require the bundle's
    // own import, already proved to match the recorded source by Plan::Have.
    if crate::paint::import_dir(target).is_dir() {
        anyhow::ensure!(
            imports_used(&v).iter().any(|n| n == &own) && plans.iter().any(|(to, p)| to == target && matches!(p, Plan::Have)),
            "the target has its own import; open this area under another name"
        );
    }
    // A new area (not one whose own import comes along) may not take the name of an existing area of the module.
    if !plans.iter().any(|(to, p)| to == target && !matches!(p, Plan::Missing(_))) {
        guard_new_name(target)?;
    }
    let size = file.area.len() + file.underlay.as_ref().map_or(0, Vec::len);
    crate::quota::room(target, size as u64)?;

    // From here on things are written.
    let mut log: Vec<String> = Vec::new();
    let mut imported = Vec::new();
    for (to, plan) in &plans {
        match plan {
            Plan::Have => {}
            Plan::Import(r) => {
                super::import::import_request(Some(r.clone()), None, to.clone(), None)
                    .with_context(|| format!("importing {r} as {to} again, which the area's ground and objects come from"))?;
                crate::audit::log("import", Some(r), true, &format!("as {to}, for an area file"));
                imported.push(format!("{r} as {to}"));
            }
            Plan::Missing(why) => notes.push(format!(
                "The import {to} didn't come along: {why}. The ground painted from it and its original objects are missing until it is imported again."
            )),
        }
    }
    if !imported.is_empty() {
        notes.push(format!("Imported again from the module: {}.", imported.join(", ")));
        log.push(format!("imported {}", imported.join(", ")));
    }

    // The textures: brought into the library, and the palette moved to the ids they have there.
    let (arrived, remap) = crate::textures::brought::bring_in(&file.textures, target)?;
    if !arrived.added.is_empty() || !arrived.renamed.is_empty() {
        crate::audit::log("texture_brought", Some(target), true, &arrived.summary());
        let mut added: Vec<String> = arrived.added.clone();
        added.extend(arrived.renamed.iter().map(|(a, b)| format!("{a} (as {b}: the library's {a} is another picture)")));
        notes.push(format!("Added to the texture library, under \"{}\": {}.", crate::textures::brought::CATEGORY, added.join(", ")));
    }
    if !arrived.summary().is_empty() {
        log.push(format!("textures: {}", arrived.summary()));
    }
    // The area under its new name: its own import's ids follow it.
    if target != own {
        v["name"] = target.into();
        if v["module"].as_str() == Some(own.as_str()) {
            v["module"] = target.into();
        }
        if let Some(images) = v.get_mut("authoringLayers").and_then(|layers| layers.get_mut("images")).and_then(Value::as_array_mut) {
            for image in images {
                // validate_images proved this is the one bundled self-underlay.
                image["source"]["name"] = target.into();
            }
        }
    }
    if let Some(p) = v["palette"].as_array_mut() {
        for id in p.iter_mut() {
            let Some(s) = id.as_str() else { continue };
            if let Some(to) = remap.get(s) {
                *id = to.clone().into();
            } else if let Some(r) = renamed_import(s, &own, target).filter(|_| target != own) {
                *id = r.into();
            }
        }
    }
    if target != own {
        for o in v["objects"].as_array_mut().into_iter().flatten() {
            if let Some(r) = o["model"].as_str().and_then(|m| renamed_import(m, &own, target)) {
                o["model"] = r.into();
            }
        }
    }
    let palette = v["palette"].as_array().cloned().unwrap_or_default();
    let missing = crate::textures::brought::missing(&palette, v["materials"].as_str(), v["blend"].as_str())?;
    if !missing.is_empty() {
        notes.push(format!(
            "Textures it paints with that neither the file nor the library has: {}. Swap them for library textures, or ask an admin.",
            missing.join(", ")
        ));
    }

    // The builder's own blueprints, conversations and scripts.
    let game = crate::models::game().ok();
    let (mut kept, mut refused, mut added) = (Vec::new(), Vec::new(), Vec::new());
    for (r, e, text) in &file.blueprints {
        match crate::newbp::bring(game, e, r, text)? {
            crate::newbp::Brought::Added => added.push(format!("{r}.{e}")),
            crate::newbp::Brought::Had => {}
            crate::newbp::Brought::KeptYours => kept.push(format!("{r}.{e}")),
            crate::newbp::Brought::Refused(why) => refused.push(format!("{r}.{e} ({why})")),
        }
    }
    let scripts_here = !crate::workspace::team() || crate::workspace::acting_admin();
    for (r, text) in &file.scripts {
        if !scripts_here {
            refused.push(format!("{r}.nss (only an admin writes scripts on this server)"));
            continue;
        }
        match crate::newscript::bring(game, r, text)? {
            crate::newbp::Brought::Added => added.push(format!("{r}.nss")),
            crate::newbp::Brought::Had => {}
            crate::newbp::Brought::KeptYours => kept.push(format!("{r}.nss")),
            crate::newbp::Brought::Refused(why) => refused.push(format!("{r}.nss ({why})")),
        }
    }
    if !added.is_empty() {
        notes.push(format!("Your own blueprints, conversations and scripts it uses, added here: {}.", added.join(", ")));
        log.push(format!("added {}", added.join(", ")));
    }
    if !kept.is_empty() {
        notes.push(format!("You have your own of these here already, which stay as they are: {}.", kept.join(", ")));
    }
    if !refused.is_empty() {
        notes.push(format!("Not added: {}.", refused.join(", ")));
    }

    // The area, then its underlay (which needs the area saved).
    let made_by_import = plans.iter().any(|(to, p)| to == target && matches!(p, Plan::Import(_)));
    let body = serde_json::to_vec(&v)?;
    anyhow::ensure!(body.len() as u64 <= crate::areafile::MAX_AREA, "the area is over {} MB", crate::areafile::MAX_AREA >> 20);
    // A fresh import made an export, not a working copy. Do not save over a
    // competing editor's working copy that appeared after the preflight.
    let (_, saved_version) =
        save_area(target, &body, !made_by_import, replace && !made_by_import, made_by_import.then_some(super::areas::NO_COPY))?;
    if let Some(u) = &file.underlay {
        if super::underlay::kind(u).is_some() {
            let dir = areas_dir();
            let area_path = dir.join(format!("{target}.json"));
            let lock = super::areas::area_lock(&area_path);
            let _turn = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            guard_assignment(target, &[])?;
            let current = super::areas::saved_copy(&area_path, target)?;
            anyhow::ensure!(
                super::areas::version(current.as_deref()) == saved_version,
                "area changed during bundle open: its underlay was not installed"
            );
            crate::quota::room(target, u.len() as u64)?;
            crate::atomic::write(&super::underlay::asset_path(&dir, target, None)?, u)?;
            crate::quota::wrote(u.len() as u64);
        } else {
            notes.push("Its underlay isn't a picture this Landscaper shows, so it was left out.".into());
        }
    }
    notes.extend(unknown_here(&v));
    if target != own {
        notes.insert(0, format!("Opened as {target} (the file's area is {own})."));
    }
    log.push(format!("from {}", if file.plain { "a plain area JSON".to_string() } else { format!("{own}.{}", crate::areafile::EXT) }));
    Ok(json!({ "name": target, "notes": notes, "log": log.join("; ") }))
}

/// What the area names that this Landscaper hasn't got and no file carries: object models the game and the module's haks lack,
/// and a sky no installed sky pack has. Sentences for the builder; none when the game's files aren't there to look in.
fn unknown_here(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if crate::config::has_game()
        && let Ok(g) = crate::models::game()
    {
        let mut gone: Vec<String> = v["objects"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|o| o["model"].as_str())
            .filter(|m| !m.starts_with('@'))
            .filter(|m| mg_resman::ResKey::parse(m, mg_core::ResType::MDL).is_none_or(|k| !g.resman.contains(&k)))
            .map(str::to_ascii_lowercase)
            .collect();
        gone.sort();
        gone.dedup();
        if !gone.is_empty() {
            let more = if gone.len() > 12 { format!(" and {} more", gone.len() - 12) } else { String::new() };
            gone.truncate(12);
            out.push(format!(
                "Models its objects use that the game and the module's haks here haven't got: {}{more}. They show as boxes and don't export.",
                gone.join(", ")
            ));
        }
    }
    if let Some(sky) = v["atmosphere"]["sky"].as_str().filter(|s| !s.is_empty()) {
        let have = crate::skies::installed().is_ok_and(|(skies, _)| skies.iter().any(|s| s["id"] == sky));
        if !have {
            out.push(format!(
                "Its sky {sky} isn't installed here: an admin installs its sky pack (Skies), or the export uses the game's sky nearest to it."
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_import_names_are_checked_even_without_manifest_entries() {
        let area = json!({ "palette": ["@import:../evil", "grassMedium"] });
        assert!(import_targets(&area, "town", "copy").is_err());
        let area = json!({ "palette": ["@import:town", "@import:copy"] });
        assert!(import_targets(&area, "town", "copy").is_err());
        let area = json!({ "palette": ["@import:town", "@import:other"], "objects": [{"model":"@import:town:0001"}] });
        assert_eq!(import_targets(&area, "town", "copy").unwrap(), ["other", "copy"]);
    }

    #[test]
    fn bundle_ground_and_image_preflight_refuse_invalid_or_unportable_data() {
        let mut area =
            json!({"name":"town", "tiles":3, "heights":base64::engine::general_purpose::STANDARD.encode(vec![0u8; 49 * 49 * 4])});
        assert!(validate_ground(&area).is_ok());
        area["tilesY"] = 33.into();
        assert!(validate_ground(&area).is_err());
        area["tilesY"] = 3.into();
        area["heights"] = "AA==".into();
        assert!(validate_ground(&area).is_err());
        let mut images = json!({"authoringLayers":{"images":[{"source":{"name":"town"}}]}});
        let png = b"\x89PNG\r\n\x1a\n";
        assert!(validate_images(&images, "town", Some(png)).is_ok());
        assert!(validate_images(&images, "town", None).is_err());
        images["authoringLayers"]["images"][0]["source"]["layer"] = "scan".into();
        assert!(validate_images(&images, "town", Some(png)).is_err());
        images["authoringLayers"]["images"][0]["source"] = json!({"name":"other"});
        assert!(validate_images(&images, "town", Some(png)).is_err());
    }

    #[test]
    fn an_area_opened_under_another_name_takes_its_own_import_ids_with_it() {
        assert_eq!(renamed_import("@import:bay1", "bay1", "bay2").as_deref(), Some("@import:bay2"));
        assert_eq!(renamed_import("@import:bay1:0003", "bay1", "bay2").as_deref(), Some("@import:bay2:0003"));
        assert_eq!(renamed_import("@import:bay10", "bay1", "bay2"), None, "another import");
        assert_eq!(renamed_import("grassMedium", "bay1", "bay2"), None);
    }
}
