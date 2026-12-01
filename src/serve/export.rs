// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! What leaves the editor: an export (or the editor's Check), publishing an area or a module through the review service, a
//! package to download instead, a version in Gitea, and a trial on the dev server.

use std::path::Path;

use anyhow::{Context, Result};
use tiny_http::{Method, Response};

use super::areas::{guard_assignment, guard_new_name, imports_in};
use super::query::{Query, area_name_ok, checked_area_name, short_name_ok};
use super::{Answer, Ask, fail, job, json_response, read_body, refuse, response_header};
use crate::workspace::{areas_dir, exports_dir};

/// Answers the routes of exports, publishing and trials; `None` for any other request.
pub(super) fn route(cx: &mut Ask<'_>) -> Option<Answer> {
    let query = cx.query;
    Some(match (&cx.method, cx.path) {
        (Method::Post, p @ ("/api/export" | "/api/check")) => {
            let check = p == "/api/check";
            let body = match read_body(cx.req, super::body_max::AREA) {
                Ok(b) => b,
                Err(refused) => return Some(refused),
            };
            let area = query.text("name");
            // (A team server's disk quota, crate::quota: a check writes its files too, in exports/.check.)
            if let Err(full) = crate::quota::room(&area, body.len() as u64) {
                return Some(refuse(413, &full.to_string()));
            }
            let (status, answer) = export_answer(query.as_str(), &body, check, &area, &|| true);
            json_response(status, &answer)
        }
        // The same export as a job (the editor's, with its progress bar): answered at once, its progress asked for after.
        (Method::Post, "/api/export/job") => {
            if cfg!(target_family = "wasm") {
                return Some(refuse(501, "the browser's engine exports with /api/export; its progress comes in its LS_PROGRESS lines"));
            }
            let body = match read_body(cx.req, super::body_max::AREA) {
                Ok(b) => b,
                Err(refused) => return Some(refused),
            };
            let area = query.text("name");
            if let Err(full) = crate::quota::room(&area, body.len() as u64) {
                return Some(refuse(413, &full.to_string()));
            }
            let query = query.as_str().to_string();
            start_job(cx, &area.clone(), move |turn| export_answer(&query, &body, false, &area, turn))
        }
        (Method::Get, "/api/export/job") => {
            let jobs = export_jobs();
            json_response(200, &jobs.get(&cx.me.user).map_or_else(|| serde_json::json!({ "job": 0, "running": false }), ExportJob::json))
        }
        (Method::Post, "/api/export/job/cancel") => {
            let mut jobs = export_jobs();
            let Some(j) = jobs.get_mut(&cx.me.user).filter(|j| j.running) else {
                return Some(refuse(409, "no export of yours is under way"));
            };
            // (Waiting for its turn: it never starts. Under way: it stops at its next tile or step.)
            j.cancelled = true;
            if j.started {
                crate::generator::cancel_export();
            }
            json_response(200, &j.json())
        }
        (Method::Post, "/api/publish") => {
            let name = query.text("name");
            let dry = query.one("dry");
            match publish_request(&name, &query.text("note"), dry) {
                Ok(v) => {
                    crate::audit::log(
                        if dry { "publish-check" } else { "publish" },
                        Some(&name),
                        true,
                        v["pr_urls"]["nwn_module"].as_str().unwrap_or(""),
                    );
                    json_response(200, &v)
                }
                Err(e) => {
                    crate::audit::log("publish", Some(&name), false, &format!("{e:#}"));
                    fail(400, &e)
                }
            }
        }
        // Publishing without a review service: what a package of the area would hold, and the package as a zip.
        (Method::Post, "/api/package") => match package_request(&query.text("name"), query.one("whole")) {
            Ok(v) => json_response(200, &v),
            Err(e) => fail(400, &e),
        },
        (Method::Get, "/api/package-download") => {
            let name = query.text("name");
            match package_download(&name, query.one("whole")) {
                Ok((zip, file)) => {
                    crate::audit::log("package", Some(&name), true, &file);
                    Response::from_data(zip)
                        .with_header(response_header("Content-Type", "application/zip"))
                        .with_header(response_header("Content-Disposition", format!("attachment; filename=\"{file}\"")))
                }
                Err(e) => fail(400, &e),
            }
        }
        // Try on dev: the areas Publish would send, on the dev server with no restart (one trial per builder).
        (Method::Get, "/api/dev-trial") => match crate::devtrial::status(query.flag("touch")) {
            Ok(mut v) => {
                v["join"] = crate::config::dev_join().into();
                json_response(200, &v)
            }
            Err(e) => fail(502, &e),
        },
        (Method::Post, "/api/dev-trial") => {
            let name = query.text("name");
            match trial_request(&name, query.one("whole"), &query.text("note")) {
                Ok(v) => {
                    let areas: Vec<&str> = v["revs"].as_object().into_iter().flatten().map(|(a, _)| a.as_str()).collect();
                    crate::audit::log("dev-trial", Some(&name), true, &areas.join(", "));
                    json_response(200, &v)
                }
                Err(e) => {
                    crate::audit::log("dev-trial", Some(&name), false, &format!("{e:#}"));
                    fail(400, &e)
                }
            }
        }
        (Method::Post, "/api/dev-trial/release") => match crate::devtrial::release() {
            Ok(v) => {
                crate::audit::log("dev-trial-release", None, true, "");
                json_response(200, &v)
            }
            Err(e) => fail(400, &e),
        },
        (Method::Post, "/api/publish-module") => {
            let module = query.text("module");
            let dry = query.one("dry");
            match publish_module_request(&module, &query.text("note"), dry) {
                Ok(v) => {
                    crate::audit::log(
                        if dry { "publish-check" } else { "publish" },
                        Some(&module),
                        true,
                        &format!("module: {}", v["pr_urls"]["nwn_module"].as_str().unwrap_or("")),
                    );
                    json_response(200, &v)
                }
                Err(e) => {
                    crate::audit::log("publish", Some(&module), false, &format!("module: {e:#}"));
                    fail(400, &e)
                }
            }
        }
        (Method::Post, "/api/version") => match version_request(&query.text("name"), query.get("note")) {
            Ok(v) => {
                crate::audit::log("version", query.get("name").as_deref(), true, v["commit"].as_str().unwrap_or(""));
                json_response(200, &v)
            }
            Err(e) => {
                crate::audit::log("version", query.get("name").as_deref(), false, &format!("{e:#}"));
                fail(400, &e)
            }
        },
        _ => return None,
    })
}

/// An export or a check of area `area` from the editor's request (`query`, `body`), recorded in the activity log: its status and
/// JSON (the report, or `{ error }`). `turn` is called once the heavy jobs before it are done; false: it was cancelled meanwhile.
fn export_answer(query: &str, body: &[u8], check: bool, area: &str, turn: &dyn Fn() -> bool) -> (u16, serde_json::Value) {
    let done = {
        let _job = job();
        if turn() { export_request(query, body, check) } else { Err(crate::generator::Cancelled.into()) }
    };
    // (An export writes a module and a hak, of sizes known only now: measured again. A check is measured with the next walk.)
    if check {
        crate::quota::wrote(body.len() as u64);
    } else {
        crate::quota::forget();
    }
    match done {
        Ok(mut report) => {
            // (Where the module was built and installed, as the builder knows it: crate::workspace::shown.)
            for key in ["module", "installed_module"] {
                if let Some(path) = report[key].as_str().map(std::path::PathBuf::from) {
                    report[key] = crate::workspace::shown(&path).into();
                }
            }
            // (Checks run all the time as someone edits: only exports are recorded, their routes counted as the editor counts them.)
            if !check {
                crate::audit::log("export", Some(area), true, &crate::generator::routes_work(&report));
            }
            (200, report)
        }
        Err(e) => {
            let msg = format!("{e:#}");
            eprintln!("export failed: {msg}");
            // Being turned away (an ended assignment, a taken name) is recorded either way.
            if e.downcast_ref::<super::areas::Denied>().is_some() {
                crate::audit::log("denied", Some(area), false, &format!("{}: {msg}", if check { "check" } else { "export" }));
            } else if !check {
                crate::audit::log("export", Some(area), false, &msg);
            }
            let cancelled = e.downcast_ref::<crate::generator::Cancelled>().is_some();
            (400, serde_json::json!({ "error": crate::workspace::scrub(&msg), "cancelled": cancelled }))
        }
    }
}

/// A builder's export job under way or last ended (`/api/export/job`). Jobs take turns with every other heavy job (`job()`);
/// each builder has one at a time.
#[derive(Default)]
struct ExportJob {
    id: u64,
    area: String,
    running: bool,
    /// Its turn came: the export's progress is its own.
    started: bool,
    /// Its progress when it ended.
    progress: Option<serde_json::Value>,
    error: Option<String>,
    /// Its builder cancelled it.
    cancelled: bool,
    result: Option<serde_json::Value>,
}

impl ExportJob {
    fn json(&self) -> serde_json::Value {
        let progress = match &self.progress {
            Some(p) => p.clone(),
            None if self.started => crate::generator::export_progress(),
            None => serde_json::json!({ "step": "waiting" }),
        };
        serde_json::json!({
            "job": self.id, "area": self.area, "running": self.running, "progress": progress, "error": self.error,
            "cancelled": self.cancelled, "result": self.result,
        })
    }
}

/// Starts `work` as this builder's export job of `label` (one at a time; refused while theirs runs) on a thread of its own, as
/// the request's thread would run it: the job's JSON, answered 202. `work` gets the job's turn, which it calls once it holds the
/// engine's job lock (false: cancelled while waiting), and gives the answer's status and JSON. An export of several areas (a
/// canvas's pieces) runs the same way, each piece's export reporting its progress in turn.
pub(super) fn start_job(
    cx: &Ask<'_>,
    label: &str,
    work: impl FnOnce(&dyn Fn() -> bool) -> (u16, serde_json::Value) + Send + 'static,
) -> Answer {
    let user = cx.me.user.clone();
    let n = {
        let mut jobs = export_jobs();
        if jobs.get(&user).is_some_and(|j| j.running) {
            return refuse(409, "an export of yours is under way: wait for it to finish, or cancel it");
        }
        let n = NEXT_JOB.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        jobs.insert(user.clone(), ExportJob { id: n, area: label.to_string(), running: true, ..ExportJob::default() });
        n
    };
    let (admin, workspace, address) = (cx.me.admin, crate::workspace::user(), crate::audit::address());
    let who = user.clone();
    std::thread::spawn(move || {
        // (As the request's own thread would: whose workspace, who acts, from where.)
        crate::workspace::set_user(workspace);
        crate::workspace::set_acting(&who, admin);
        crate::audit::set_address(address);
        // (Its turn comes once the exports before it are done: its progress is the export's from then on.)
        let turn = || {
            let mut jobs = export_jobs();
            let Some(j) = jobs.get_mut(&who).filter(|j| j.id == n) else { return false };
            j.started = !j.cancelled;
            crate::generator::reset_progress();
            j.started
        };
        let (status, answer) = work(&turn);
        if let Some(j) = export_jobs().get_mut(&who).filter(|j| j.id == n) {
            j.running = false;
            j.progress = Some(if j.started { crate::generator::export_progress() } else { serde_json::json!({ "step": "failed" }) });
            if status == 200 {
                // (A cancel too late: it got through.)
                j.cancelled = false;
                j.result = Some(answer);
            } else {
                j.error = Some(answer["error"].as_str().unwrap_or("the export failed").to_string());
                j.cancelled = answer["cancelled"] == true;
            }
        }
    });
    json_response(202, &export_jobs()[&user].json())
}

/// Names what the acting builder's running export job is on (a canvas export: its piece), shown as the job's `area`.
pub(super) fn job_label(label: &str) {
    if let Some(j) = export_jobs().get_mut(&crate::workspace::acting_user()).filter(|j| j.running) {
        j.area = label.to_string();
    }
}

/// Each builder's export job, by user.
fn export_jobs() -> std::sync::MutexGuard<'static, std::collections::HashMap<String, ExportJob>> {
    static JOBS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, ExportJob>>> =
        std::sync::LazyLock::new(Default::default);
    JOBS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

static NEXT_JOB: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// What an export's query string may no longer carry: lists and objects, which come in its body's JSON (see [`export_request`]).
/// They made the request's line grow with the area (an area's entrances, its water's shores), up to the 1 MB a request's head
/// may take.
const IN_BODY: [&str; 4] = ["palette", "water", "entrances", "atmosphere"];

/// Export (or with `check`, only analyse: the editor's Check paths, in a scratch folder so the last export's files, which
/// re-exports read, stay).
///
/// The query string has the area's name and its simple settings: `tiles`, `tilesY`, `shadow`, `module`, `kind`, `roof` and
/// `clearance`. The body is the heights (f32 a sample, rows from the south), then the paint (one byte a sample: an index into the
/// palette), then JSON: `palette` (the paint's texture ids), `blend` (soft paint's second texture and weight, two bytes a sample
/// in base64, see heightmap.rs; in the JSON so an older engine ignores it), `water`, `chasm`, `lights`, `entrances`, `atmosphere`, `objects`,
/// `things`, `settings`, `originals` and `ambience`. A query string that still has one of [`IN_BODY`] (an editor older than this
/// engine) is refused.
pub(super) fn export_request(query: &str, body: &[u8], check: bool) -> Result<serde_json::Value> {
    let query = Query::new(query);
    if let Some(key) = IN_BODY.iter().find(|k| query.raw(k).is_some()) {
        anyhow::bail!(
            "the export's {key} goes in the request's JSON body now, not its query string: this editor is older than the engine, \
             reload the page"
        );
    }
    let param = |k: &str| query.get(k);
    // Checked before anything is written: the name becomes file names in the exports folder.
    let name = checked_area_name(&query.required("name")?)?;
    // Tiles across, and up (as many as across when not given).
    let tiles: usize = query.required("tiles")?.parse().context("tiles")?;
    let tiles_y: usize = match param("tilesY") {
        Some(v) => v.parse().context("tilesY")?,
        None => tiles,
    };
    anyhow::ensure!(TILES.contains(&tiles) && TILES.contains(&tiles_y), "an area is 3 to 32 tiles each way, not {tiles} by {tiles_y}");
    let (nx, ny) = (tiles * 16 + 1, tiles_y * 16 + 1);
    // The band round the area, its halo (samples a side): the heights and paint cover it too, the area in their middle.
    let halo: usize = match param("halo") {
        Some(v) => v.parse().context("halo")?,
        None => 0,
    };
    anyhow::ensure!(
        halo.is_multiple_of(16) && halo <= crate::heightmap::MAX_HALO_TILES * 16,
        "halo {halo}: whole tiles of samples (16 a tile), at most {} tiles",
        crate::heightmap::MAX_HALO_TILES
    );
    let samples = (nx + 2 * halo) * (ny + 2 * halo);
    // Heights, then the paint and the JSON, when there are (see above).
    let (heights, rest) = body.split_at(body.len().min(samples * 4));
    let (materials, tail) = if rest.len() >= samples { rest.split_at(samples) } else { (rest, &[][..]) };
    let extra: serde_json::Value = if tail.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(tail).context("the JSON after the heights and materials")?
    };
    anyhow::ensure!(
        heights.len() == samples * 4,
        "expected {} bytes of heights for {tiles} by {tiles_y} tiles and a halo of {halo}, got {}",
        samples * 4,
        body.len()
    );
    // Validate before the optional metadata allowlist can discard an explicit null.
    crate::editor_area::validate_authoring_layers(extra.get("authoringLayers"))?;
    let palette: Vec<String> = match extra.get("palette").filter(|p| !p.is_null()) {
        Some(p) => serde_json::from_value(p.clone()).context("palette: a list of texture ids")?,
        None => Vec::new(),
    };
    let blend = match extra.get("blend").and_then(serde_json::Value::as_str).filter(|b| !b.is_empty() && !materials.is_empty()) {
        Some(b) => {
            use base64::Engine;
            let bytes = base64::engine::general_purpose::STANDARD.decode(b).context("blend: not base64")?;
            crate::heightmap::blend_of(&bytes, samples, palette.len())?
        }
        None => Vec::new(),
    };
    // (Anything built from an existing area: its imports are named in the paint's palette and in its objects.)
    let imports = imports_in(&palette, &extra);
    let mut header = serde_json::json!({
        "name": name, "tiles": tiles, "tilesY": tiles_y, "spacing": 0.625, "width": nx, "height": ny,
    });
    if halo > 0 {
        header["halo"] = halo.into();
    }
    if !materials.is_empty() {
        header["palette"] = palette.into();
    }
    if let Some(v) = query.number::<f64>("shadow") {
        header["shadow"] = v.into();
    }
    // The module it goes in (another area's, to link them), else its own.
    let module = param("module").filter(|m| short_name_ok(m)).map_or_else(|| name.clone(), |m| m.to_ascii_lowercase());
    header["module"] = module.into();
    if let Some(kind) = param("kind").filter(|k| k == "underground" || k == "interior") {
        header["kind"] = kind.into();
        if let Some(r) = query.number::<f64>("roof") {
            header["roof"] = r.into();
        }
        if let Some(c) = query.number::<f64>("clearance").filter(|c| *c > 0.0) {
            header["clearance"] = c.into();
        }
    }
    if let Some(objects) = extra.get("objects") {
        header["objects"] = objects.clone();
    }
    // Preserve the editor's authoring metadata as well as upstream export settings and bridges.
    for key in [
        "things",
        "settings",
        "originals",
        "ambience",
        "groups",
        "editorThings",
        "paintCurves",
        "nextObjectId",
        "nextThingId",
        "created",
        "authoringLayers",
        "export",
        "bridges",
    ] {
        if let Some(v) = extra.get(key).filter(|v| !v.is_null()) {
            header[key] = v.clone();
        }
    }
    if let Some(entrances) = extra.get("entrances").filter(|e| !e.is_null()) {
        header["entrances"] = entrances.clone();
    }
    // (The editor gives the water's samples and the chasm's in the area's own grid; with a halo the header counts them in the
    // larger one.)
    if let Some(water) = extra.get("water") {
        header["water"] = into_halo_water(water, halo);
    }
    // (checked as the header is read, `heightmap::chasm_of` and `heightmap::lights_of`)
    for key in ["chasm", "lights"] {
        if let Some(v) = extra.get(key).filter(|v| !v.is_null()) {
            header[key] = if key == "chasm" { into_halo_chasm(v, nx, ny, halo)? } else { v.clone() };
        }
    }
    if let Some(a) = extra.get("atmosphere") {
        header["atmosphere"] = a.clone();
    }
    export_area(&name, header, heights, materials, blend.as_flattened(), &imports, check)
}

/// Exports (or with `check`, only analyses) area `name` from its `header` as the engine reads it (grids counted with its halo,
/// without its file names, which this gives), its `heights`, `materials` (empty: unpainted) and `blend` layer (two bytes a
/// sample, empty: none): the editor's export of one area, and each piece of a canvas's. `imports` are the existing areas it is built from, whose assignments must stand.
pub(super) fn export_area(
    name: &str,
    mut header: serde_json::Value,
    heights: &[u8],
    materials: &[u8],
    blend: &[u8],
    imports: &[String],
    check: bool,
) -> Result<serde_json::Value> {
    crate::editor_area::validate_authoring_layers(header.get("authoringLayers"))?;
    // On a team server: a new area can't take an existing area's name, and
    // anything built from an existing area needs the assignment to stand.
    guard_new_name(name)?;
    // (guard_assignment also refuses an import named with anything but a plain name.)
    guard_assignment(name, imports)?;
    let dir = if check { exports_dir().join(".check") } else { exports_dir() };
    std::fs::create_dir_all(&dir)?;
    // The ground the installed module was last built on, so its objects can follow the terrain's changes.
    let old = previous_heights(&dir, name);
    // The last export's header, a check's too: the scratch copy is only the last check's, by which an entrance undone and
    // redone between checks looked like a taken-out entrance's id given again.
    // (Freshly imported, not exported since: the installed module has never had this light, whatever the header says.)
    // (One that can't be read stops the export: taken as none, the area's entrance ids would start again, and a door's tag
    // could be given twice.)
    let old_header = match crate::atomic::read(&exports_dir().join(format!("{name}.json"))) {
        Ok(d) => Some(serde_json::from_slice::<serde_json::Value>(&d).with_context(|| {
            format!("{name}'s last export ({name}.json in its exports) doesn't parse: nothing was exported; restore it, or remove it to export afresh")
        })?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => anyhow::bail!("{name}'s last export ({name}.json in its exports) can't be read ({e}): nothing was exported; fix or restore it"),
    };
    let just_imported = old_header.as_ref().is_some_and(|h| h["imported"].as_bool() == Some(true));
    // The entrances (each with its id) and the area's next entrance id, which never goes down: an id is never given twice.
    let entrance_next = crate::heightmap::next_entrance_id(&header["entrances"], old_header.as_ref())?;
    let old_settings = old_header.as_ref().filter(|_| !just_imported).map(|h| h["settings"].clone());
    let old_originals = old_header.as_ref().map(|h| h["originals"].clone()).filter(serde_json::Value::is_object);
    let old_atmosphere = old_header.filter(|_| !just_imported).map(|h| h["atmosphere"].clone());
    // (A check works in its own folder and never installs anything: nothing of it needs putting back.)
    let rollback = (!check).then(|| Rollback::of(&dir, name));
    crate::atomic::write(&dir.join(format!("{name}.f32")), heights)?;
    header["data"] = format!("{name}.f32").into();
    if materials.is_empty() {
        if let Some(h) = header.as_object_mut() {
            h.remove("palette");
        }
    } else {
        crate::atomic::write(&dir.join(format!("{name}.materials")), materials)?;
        header["materials"] = format!("{name}.materials").into();
    }
    // (All weights 0 is no layer: the export is the same as without one.)
    if !materials.is_empty() && blend.chunks(2).any(|p| p[1] > 0) {
        crate::atomic::write(&dir.join(format!("{name}.blend")), blend)?;
        header["blend"] = format!("{name}.blend").into();
    } else {
        let _ = std::fs::remove_file(dir.join(format!("{name}.blend")));
    }
    header["entranceNextId"] = entrance_next.into();
    // Without one (an export not from the editor), the last one carries on.
    if header["atmosphere"].is_null()
        && let Some(a) = old_atmosphere.as_ref().filter(|a| a.is_object())
    {
        header["atmosphere"] = a.clone();
    }
    let json = dir.join(format!("{name}.json"));
    crate::atomic::write(&json, serde_json::to_string_pretty(&header)?.as_bytes())?;
    if check {
        return crate::generator::check(&json);
    }
    let before = crate::generator::Before {
        heights: old,
        atmosphere: old_atmosphere,
        settings: old_settings,
        originals: old_originals,
        just_imported,
        things: header["things"].is_array(),
    };
    let report = crate::generator::export(&json, &before)?;
    if let Some(r) = rollback {
        r.keep();
    }
    Ok(report)
}

/// What an export replaces before it knows whether it will work, held so a failure can put it back: the last export's header,
/// heights and paint (what the next export compares against: `old_atmosphere`, `old_settings`, `previous_heights`) and the
/// area's hak. Without this, an export that failed (a missing model, say) left its header behind as "the last export", the next
/// one saw no change in light, fog or settings and didn't write them to the module, and objects followed the failed attempt's
/// ground. Put back when dropped (an error or a panic) before [`Rollback::keep`].
///
/// Each file is held by a hard link beside it (`.<file>.rollback`), not read into memory: a 32 by 32 area's hak is over 100 MB.
/// That works because an export replaces each of them by a rename ([`crate::atomic::write`]), which leaves the link holding the
/// old file; a file written in place would change under the link too.
struct Rollback {
    /// Each file, and its link (None: it wasn't there).
    files: Vec<(std::path::PathBuf, Option<std::path::PathBuf>)>,
    kept: bool,
}

impl Rollback {
    fn of(dir: &Path, name: &str) -> Rollback {
        let mut paths: Vec<std::path::PathBuf> =
            ["json", "f32", "materials", "blend"].iter().map(|e| dir.join(format!("{name}.{e}"))).collect();
        paths.extend(crate::workspace::nwn_user_dir().map(|u| u.join("hak").join(format!("{name}.hak"))));
        Rollback::holding(paths)
    }

    /// A rollback of these files.
    fn holding(paths: Vec<std::path::PathBuf>) -> Rollback {
        let files = paths
            .into_iter()
            .map(|p| {
                let held = Rollback::link_of(&p);
                // (One left by a server that stopped in the middle of an export: what is in place now is newer.)
                let _ = std::fs::remove_file(&held);
                // (Without hard links, a copy.)
                let was = p.is_file() && (std::fs::hard_link(&p, &held).is_ok() || std::fs::copy(&p, &held).is_ok());
                (p, was.then_some(held))
            })
            .collect();
        Rollback { files, kept: false }
    }

    /// Where `path`'s old file is held: a hidden name beside it.
    fn link_of(path: &Path) -> std::path::PathBuf {
        let name = path.file_name().map_or_default(|n| n.to_string_lossy().into_owned());
        path.with_file_name(format!(".{name}.rollback"))
    }

    /// The export worked: what it wrote stays.
    fn keep(mut self) {
        self.kept = true;
    }
}

impl Drop for Rollback {
    fn drop(&mut self) {
        for (path, held) in &self.files {
            if self.kept {
                if let Some(h) = held {
                    let _ = std::fs::remove_file(h);
                }
                continue;
            }
            let put_back = match held {
                Some(h) => std::fs::rename(h, path),
                None => std::fs::remove_file(path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
            };
            if let Err(e) = put_back {
                eprintln!("a failed export couldn't put back {}: {e:#}", path.display());
            }
        }
    }
}

/// Water bodies `water` as the editor gives them (samples of the area's own grid) counted in a grid `halo` samples wider on each
/// side: each one's seed and bounds moved by `halo`.
fn into_halo_water(water: &serde_json::Value, halo: usize) -> serde_json::Value {
    let mut water = water.clone();
    if halo == 0 {
        return water;
    }
    for b in water.as_array_mut().into_iter().flatten() {
        for k in ["i", "j"] {
            if let Some(v) = b[k].as_u64() {
                b[k] = (v + halo as u64).into();
            }
        }
        if let Some(bounds) = b["bounds"].as_array_mut() {
            for v in bounds.iter_mut() {
                if let Some(x) = v.as_u64() {
                    *v = (x + halo as u64).into();
                }
            }
        }
    }
    water
}

/// Chasm runs `runs` over an `nx` by `ny` area's samples, counted in a grid `halo` samples wider on each side (a run that
/// crosses a row's end splits there).
fn into_halo_chasm(runs: &serde_json::Value, nx: usize, ny: usize, halo: usize) -> Result<serde_json::Value> {
    if halo == 0 {
        return Ok(runs.clone());
    }
    let mask = crate::heightmap::chasm_of(runs, nx * ny)?;
    let fw = nx + 2 * halo;
    let mut out: Vec<[usize; 2]> = Vec::new();
    for j in 0..ny {
        let mut i = 0;
        while i < nx {
            if !mask[j * nx + i] {
                i += 1;
                continue;
            }
            let first = i;
            while i < nx && mask[j * nx + i] {
                i += 1;
            }
            out.push([(j + halo) * fw + first + halo, i - first]);
        }
    }
    Ok(serde_json::json!(out))
}

/// The heights of the last export of `name`, if its files are complete (with a halo, the area's own out of its middle).
fn previous_heights(dir: &Path, name: &str) -> Option<crate::heightmap::Heightmap> {
    let header: serde_json::Value = serde_json::from_str(&crate::atomic::read_to_string(&dir.join(format!("{name}.json"))).ok()?).ok()?;
    let tiles = header["tiles"].as_u64()? as usize;
    let tiles_y = header["tilesY"].as_u64().map_or(tiles, |v| v as usize);
    let (nx, ny) = (tiles * 16 + 1, tiles_y * 16 + 1);
    let halo = header["halo"].as_u64().unwrap_or(0) as usize;
    let bytes = crate::atomic::read(&dir.join(format!("{name}.f32"))).ok()?;
    let fw = nx + 2 * halo;
    if bytes.len() != fw * (ny + 2 * halo) * 4 {
        return None;
    }
    let bytes: Vec<u8> =
        (0..ny).flat_map(|j| bytes[((j + halo) * fw + halo) * 4..((j + halo) * fw + halo + nx) * 4].iter().copied()).collect();
    Some(crate::heightmap::Heightmap {
        name: name.to_string(),
        tiles,
        tiles_y,
        spacing: 0.625,
        width: nx,
        height: ny,
        data: bytes.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect(),
        materials: Vec::new(),
        blend: Vec::new(),
        palette: Vec::new(),
        atmosphere: None,
        export: None,
        things: Vec::new(),
        settings: None,
        originals: None,
        water: Vec::new(),
        shadow: None,
        lights: Vec::new(),
        entrances: Vec::new(),
        objects: Vec::new(),
        ambience: Vec::new(),
        underground: false,
        interior: false,
        roof: None,
        ceiling: Vec::new(),
        rim: Vec::new(),
        serial: 0,
        halo: None,
        tag_prefix: name.to_string(),
        normals: Default::default(),
        walk_deep: Default::default(),
        bridges: Vec::new(),
    })
}

/// How many tiles an area may be each way (as `heightmap::load` checks once the files are written).
const TILES: std::ops::RangeInclusive<usize> = 3..=32;

/// The header of `name`'s last export (`<name>.json` in the exports folder), the file a publish or a package is built from.
fn exported(name: &str) -> Result<serde_json::Value> {
    crate::atomic::read(&exports_dir().join(format!("{name}.json")))
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .with_context(|| format!("{name} hasn't been exported yet"))
}

/// Refuses `header`'s area unless the acting builder may build on it and on every import it uses (see [`guard_assignment`]).
fn guard_area(name: &str, header: &serde_json::Value) -> Result<()> {
    let palette: Vec<String> = header["palette"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(str::to_string)).collect();
    guard_assignment(name, &imports_in(&palette, header))
}

/// The last export of `name`, once the name, the production name and the assignment checks pass: the one gate that a publish,
/// a package and a module publish all go through, so they can't drift apart.
pub(super) fn guarded_export(name: &str) -> Result<serde_json::Value> {
    anyhow::ensure!(area_name_ok(name), "bad area name {name:?}");
    guard_new_name(name)?;
    let header = exported(name)?;
    guard_area(name, &header)?;
    Ok(header)
}

/// Every area exported into `module`, sorted by name: an area's module is its header's `module`, else its own name.
fn areas_in_module(module: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for e in std::fs::read_dir(exports_dir()).into_iter().flatten().flatten() {
        let file = e.file_name().to_string_lossy().into_owned();
        let Some(name) = file.strip_suffix(".json").filter(|n| area_name_ok(n)) else { continue };
        let Some(h) = crate::atomic::read(&e.path()).ok().and_then(|d| serde_json::from_slice::<serde_json::Value>(&d).ok()) else {
            continue;
        };
        if h["tiles"].is_u64() && h["module"].as_str().unwrap_or(name) == module {
            names.push(name.to_string());
        }
    }
    names.sort();
    names
}

/// Publishes the last export of `name` as PRs (or, with `dry`, only checks what they would hold).
fn publish_request(name: &str, note: &str, dry: bool) -> Result<serde_json::Value> {
    guarded_export(name)?;
    let findings = crate::publish::findings(name)?;
    refuse_errors(&findings, dry)?;
    let mut v = crate::publish::publish(name, note, dry)?;
    v["findings"] = serde_json::to_value(&findings)?;
    Ok(v)
}

/// What the check found wrong stops a real publish (a check on its own only reports it).
fn refuse_errors(findings: &[crate::validate::Finding], dry: bool) -> Result<()> {
    let errors: Vec<String> = findings
        .iter()
        .filter(|f| f.level == "error")
        .map(|f| if f.what.is_empty() { f.msg.clone() } else { format!("{}: {}", f.what, f.msg) })
        .collect();
    anyhow::ensure!(
        dry || errors.is_empty(),
        "fix these first ({} problem{}): {}",
        errors.len(),
        if errors.len() == 1 { "" } else { "s" },
        errors.iter().take(5).cloned().collect::<Vec<_>>().join("; ")
    );
    Ok(())
}

/// Tries `name` (or with `whole` its module) on dev: the areas a publish would send, checked as a publish is.
fn trial_request(name: &str, whole: bool, note: &str) -> Result<serde_json::Value> {
    let (names, findings) = package_areas(name, whole, false)?;
    let mut v = crate::devtrial::start(&names, note)?;
    v["findings"] = serde_json::to_value(&findings)?;
    Ok(v)
}

/// The areas a package, a publish or a trial on dev covers: `name`, or with `whole` every area exported into its module; each checked
/// (name guard, assignment, the pre-publish findings). Errors stop a package (not its check, `dry`).
fn package_areas(name: &str, whole: bool, dry: bool) -> Result<(Vec<String>, Vec<crate::validate::Finding>)> {
    checked_area_name(name)?;
    let names: Vec<String> = if whole {
        let header = exported(name)?;
        areas_in_module(header["module"].as_str().unwrap_or(name))
    } else {
        vec![name.to_string()]
    };
    anyhow::ensure!(!names.is_empty(), "no area has been exported");
    let findings = checked_areas(&names, dry)?;
    Ok((names, findings))
}

/// Each of `names` checked as a publish checks it (name guard, assignment, the pre-publish findings, each named when there are
/// several). Errors stop it unless `dry`.
pub(super) fn checked_areas(names: &[String], dry: bool) -> Result<Vec<crate::validate::Finding>> {
    let mut findings = Vec::new();
    for n in names {
        guarded_export(n)?;
        for mut f in crate::publish::findings(n)? {
            if names.len() > 1 {
                f.msg = format!("{n}: {}", f.msg);
            }
            findings.push(f);
        }
    }
    refuse_errors(&findings, dry)?;
    Ok(findings)
}

/// What a package of `name` (or its module) would hold, and what the check found.
fn package_request(name: &str, whole: bool) -> Result<serde_json::Value> {
    let (names, findings) = package_areas(name, whole, true)?;
    let (_, mut plan) = crate::publish::package(&names)?;
    plan["findings"] = serde_json::to_value(&findings)?;
    Ok(serde_json::json!({ "plan": plan, "findings": findings }))
}

/// The package itself as a zip, and a name for the file.
fn package_download(name: &str, whole: bool) -> Result<(Vec<u8>, String)> {
    let (names, _) = package_areas(name, whole, false)?;
    let (files, _) = crate::publish::package(&names)?;
    let file = if whole { format!("{}-package.zip", names.first().map_or(name, String::as_str)) } else { format!("{name}-package.zip") };
    Ok((crate::publish::package_zip(&files)?, file))
}

/// Every area exported into `module` (this workspace's), published as one set. Each area is checked as for a
/// single publish; one that isn't ready stops the lot, named.
fn publish_module_request(module: &str, note: &str, dry: bool) -> Result<serde_json::Value> {
    anyhow::ensure!(short_name_ok(module), "bad module name {module:?}");
    let names = areas_in_module(module);
    anyhow::ensure!(!names.is_empty(), "no area has been exported into module {module}");
    for name in &names {
        guarded_export(name)?;
    }
    let mut findings = Vec::new();
    for name in &names {
        for mut f in crate::publish::findings(name)? {
            f.msg = format!("{name}: {}", f.msg);
            findings.push(f);
        }
    }
    refuse_errors(&findings, dry)?;
    let mut v = crate::publish::publish_module(&names, note, dry)?;
    v["findings"] = serde_json::to_value(&findings)?;
    Ok(v)
}

/// Saves the editor's copy of `name` as a version in Gitea (a commit on
/// `build/<user>/<name>`). Autosave never does this; the builder asks.
fn version_request(name: &str, note: Option<String>) -> Result<serde_json::Value> {
    anyhow::ensure!(area_name_ok(name), "bad area name {name:?}");
    guard_new_name(name)?;
    let user = crate::workspace::acting_user();
    let body = crate::atomic::read(&areas_dir().join(format!("{name}.json"))).with_context(|| format!("{name} hasn't been saved yet"))?;
    let v: serde_json::Value = serde_json::from_slice(&body).context("the saved area isn't JSON")?;
    // The working copy, not the export: a version saves what the builder has now, so it is what must stand.
    guard_area(name, &v)?;
    let mut files = vec![(format!("{user}/{name}/area.json"), body)];
    if let Ok(src) = std::fs::read(exports_dir().join(format!("{name}.import")).join("source.json")) {
        files.push((format!("{user}/{name}/source.json"), src));
    }
    let note = note.map(|n| n.trim().chars().take(200).collect::<String>()).filter(|n| !n.is_empty());
    let message = format!("{user}: {name}{}", note.map_or_default(|n| format!(" - {n}")));
    crate::gitea::commit(&format!("build/{user}/{name}"), &files, &message, &user)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch folder with a last export's header and heights and its hak (`area.hak`), as an export finds them; no paint.
    fn last_export(test: &str) -> (std::path::PathBuf, Vec<std::path::PathBuf>) {
        let dir = std::env::temp_dir().join(format!("landscaper-rollback-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths: Vec<std::path::PathBuf> = ["area.json", "area.f32", "area.materials", "area.hak"].iter().map(|f| dir.join(f)).collect();
        for p in paths.iter().filter(|p| !p.ends_with("area.materials")) {
            std::fs::write(p, format!("last {}", p.display())).unwrap();
        }
        (dir, paths)
    }

    /// What the folder holds: each file and its content.
    fn contents(dir: &Path) -> Vec<(String, String)> {
        let mut all: Vec<(String, String)> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read_to_string(e.path()).unwrap()))
            .collect();
        all.sort();
        all
    }

    /// What an export does to the files: each replaced whole (as `atomic::write` does), the paint made.
    fn export_over(paths: &[std::path::PathBuf]) {
        for p in paths {
            crate::atomic::write(p, b"new").unwrap();
        }
    }

    #[test]
    fn the_editor_s_water_and_chasm_move_into_the_halo_s_grid() {
        let water = serde_json::json!([{ "i": 3, "j": 4, "level": 2.5, "bounds": [0, 1, 10, 12] }]);
        let moved = into_halo_water(&water, 16);
        assert_eq!(moved, serde_json::json!([{ "i": 19, "j": 20, "level": 2.5, "bounds": [16, 17, 26, 28] }]));
        assert_eq!(into_halo_water(&water, 0), water);
        // A 4 by 3 grid: a run from the end of row 0 into row 1 splits at the row's end.
        let runs = serde_json::json!([[2, 4], [11, 1]]);
        let fw = 4 + 2 * 16;
        let at = |i: usize, j: usize| (j + 16) * fw + i + 16;
        assert_eq!(into_halo_chasm(&runs, 4, 3, 16).unwrap(), serde_json::json!([[at(2, 0), 2], [at(0, 1), 2], [at(3, 2), 1]]));
    }

    #[test]
    fn the_last_export_s_heights_are_the_area_s_out_of_its_halo() {
        let dir = std::env::temp_dir().join(format!("landscaper-prev-halo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (n, halo) = (49, 16);
        let fw = n + 2 * halo;
        let heights: Vec<u8> = (0..fw * fw).flat_map(|k| ((k % fw) as f32).to_le_bytes()).collect();
        std::fs::write(dir.join("a.f32"), heights).unwrap();
        std::fs::write(dir.join("a.json"), serde_json::json!({ "tiles": 3, "halo": halo }).to_string()).unwrap();
        let hm = previous_heights(&dir, "a").unwrap();
        assert_eq!((hm.width, hm.data.len()), (n, n * n));
        assert_eq!((hm.data[0], hm.data[n - 1]), (16.0, 64.0));
    }

    #[test]
    fn a_failed_export_puts_back_the_hak_and_the_last_exports_files() {
        let (dir, paths) = last_export("failed");
        let before = contents(&dir);
        let rollback = Rollback::holding(paths.clone());
        // The hak is held by a second link, not a copy in memory.
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::MetadataExt::nlink(&std::fs::metadata(&paths[3]).unwrap()), 2);
        export_over(&paths);
        drop(rollback);
        // The hak and the header and heights as they were, the paint that wasn't there gone, nothing held left behind.
        assert_eq!(contents(&dir), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_finished_export_keeps_what_it_wrote() {
        let (dir, paths) = last_export("kept");
        let rollback = Rollback::holding(paths.clone());
        export_over(&paths);
        rollback.keep();
        let names = ["area.f32", "area.hak", "area.json", "area.materials"];
        assert_eq!(contents(&dir), names.map(|n| (n.to_string(), "new".to_string())));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod authoring_layer_tests {
    use super::*;

    #[test]
    fn direct_export_refuses_invalid_envelopes_before_writing() {
        for invalid in [serde_json::Value::Null, serde_json::json!({"version":2}), serde_json::json!({"version":1,"layers":{}})] {
            let mut body = vec![0u8; 49 * 49 * 5];
            body.extend(serde_json::to_vec(&serde_json::json!({"authoringLayers":invalid})).unwrap());
            let error = export_request("name=layerbad&tiles=3", &body, true).unwrap_err();
            assert!(error.to_string().contains("authoringLayers"), "{error}");
        }
    }
}
