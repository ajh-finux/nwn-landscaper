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
//! An invitee never reaches either in someone else's workspace (`invites::guest_request` lets neither through), and an admin's
//! read-only view of another workspace refuses the open as it does every request that isn't a read.

use anyhow::{Context, Result};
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
            if area_name_ok(&target) && super::session::busy(&target) {
                return Some(super::areas::live(&target));
            }
            let opened = {
                let _job = super::job();
                open(file, &target, query.one("replace"))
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
    let (area, _) = load_area(name)?;
    let v: Value = serde_json::from_slice(&area).context("the area isn't JSON")?;
    guard_assignment(name, &imports_used(&v))?;
    let underlay = crate::atomic::read(&areas_dir().join(format!("{name}.underlay"))).ok();
    let file = AreaFile::gather(area, underlay)?;
    let ids: Vec<&str> = file.textures.iter().map(|t| t.id.as_str()).collect();
    let said = format!("textures: {}", if ids.is_empty() { "none".to_string() } else { ids.join(", ") });
    Ok((file.zip(name)?, said))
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
    anyhow::ensure!(v["tiles"].as_u64().is_some() && v["heights"].is_string(), "the file's area has no ground (tiles and heights)");
    anyhow::ensure!(area_name_ok(target), "an area's name is 1 to 9 lower case letters, digits or _, not {target:?}");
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
                if team_builder && !crate::assignments::allows(&crate::workspace::acting_user(), r)? {
                    return Err(Denied::NotAssigned(r.to_string()).into());
                }
                if area_exists(&to) {
                    return Err(Taken(to).into());
                }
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
    save_area(target, &body, !made_by_import, replace && !made_by_import, None)?;
    if let Some(u) = &file.underlay {
        if super::underlay::kind(u).is_some() {
            crate::atomic::write(&areas_dir().join(format!("{target}.underlay")), u)?;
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
    use super::renamed_import;

    #[test]
    fn an_area_opened_under_another_name_takes_its_own_import_ids_with_it() {
        assert_eq!(renamed_import("@import:bay1", "bay1", "bay2").as_deref(), Some("@import:bay2"));
        assert_eq!(renamed_import("@import:bay1:0003", "bay1", "bay2").as_deref(), Some("@import:bay2:0003"));
        assert_eq!(renamed_import("@import:bay10", "bay1", "bay2"), None, "another import");
        assert_eq!(renamed_import("grassMedium", "bay1", "bay2"), None);
    }
}
