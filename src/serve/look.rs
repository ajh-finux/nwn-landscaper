// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Look in game: an AI participant's copy of a shared area drawn as the game would show it (docs/DESIGN-shared-editing.md, "AI
//! participants"). The MCP server keeps its own copy of the area from the session's log; it sends it here as a save holds it,
//! and the engine exports it into a scratch folder of its own (never the user's `hak/` or `modules/`), then has nwn-bake draw
//! one view of the module it made: straight down, or from a corner at 30°.
//!
//! An export takes minutes on a large area, so a look is a job: `POST` starts it (or answers at once from the cache, kept by the
//! area's bytes and the view) and says roughly how long it will take; `GET ?job=` says how it goes, and gives the picture (PNG,
//! base64) and its manifest (game metres to pixels) when it is done. It takes its turn with every other heavy job.
//!
//! - `POST /api/session/look?area=&pid=&view=top|sw|se|ne|nw` (the area as a save holds it): `{ job, running, eta_s }` (202), or
//!   `{ view, png, manifest, cached: true }` (200).
//! - `GET /api/session/look?area=&job=`: `{ job, running, step, elapsed_s, eta_s, error?, result? }`.

use std::collections::{HashMap, VecDeque};
use std::hash::Hasher;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use anyhow::{Context, Result};
use base64::Engine;
use nwn_bake::iso::{Background, Format, IsoOptions, View};
use tiny_http::Method;

use super::{Answer, Ask, json_response, read_body, refuse};

/// The longest side of a picture, pixels: what an AI's client takes in without scaling it down.
const LONG_SIDE: f32 = 1536.0;
/// Pixels a metre, at most (a small area's picture isn't blown up past what the game's textures show).
const MAX_SCALE: f32 = 8.0;
/// Pictures kept, across areas and people.
const CACHE_KEEP: usize = 8;
/// Before any look has been measured on this engine: seconds a look takes, and seconds a tile more. Measured on a 6-core VM
/// (docs/handbook/mcp.md).
const FIRST_GUESS: (f32, f32) = (20.0, 0.8);

/// A finished look: the picture and where game points land in it.
#[derive(Debug)]
struct Look {
    view: View,
    png: Vec<u8>,
    manifest: serde_json::Value,
    took_s: f32,
}

impl Look {
    fn json(&self, cached: bool) -> serde_json::Value {
        serde_json::json!({
            "view": self.view.name(),
            "png": base64::engine::general_purpose::STANDARD.encode(&self.png),
            "manifest": self.manifest,
            "took_s": self.took_s,
            "cached": cached,
        })
    }
}

/// A look under way, or the last one, for one person and area.
#[derive(Debug)]
struct Job {
    id: u64,
    /// What it draws: the area's bytes' hash and the view.
    key: (u64, View),
    started: Instant,
    eta_s: f32,
    step: &'static str,
    done: Option<Result<Arc<Look>, String>>,
}

impl Job {
    fn json(&self) -> serde_json::Value {
        let mut v = serde_json::json!({
            "job": self.id, "running": self.done.is_none(), "step": self.step,
            "elapsed_s": self.started.elapsed().as_secs_f32().round(), "eta_s": self.eta_s.round(),
        });
        match &self.done {
            Some(Ok(look)) => v["result"] = look.json(false),
            Some(Err(e)) => v["error"] = e.as_str().into(),
            None => {}
        }
        v
    }
}

/// (user, area) of whoever asked: each has one look at a time per area.
type Who = (String, String);

fn jobs() -> MutexGuard<'static, HashMap<Who, Job>> {
    static JOBS: std::sync::LazyLock<Mutex<HashMap<Who, Job>>> = std::sync::LazyLock::new(Default::default);
    JOBS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The pictures made, newest last: (user, area, hash, view).
struct Cache(VecDeque<((Who, u64, View), Arc<Look>)>);

impl Cache {
    fn get(&self, key: &(Who, u64, View)) -> Option<Arc<Look>> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, l)| l.clone())
    }

    fn put(&mut self, key: (Who, u64, View), look: Arc<Look>) {
        self.0.retain(|(k, _)| *k != key);
        self.0.push_back((key, look));
        while self.0.len() > CACHE_KEEP {
            self.0.pop_front();
        }
    }
}

fn cache() -> MutexGuard<'static, Cache> {
    static CACHE: Mutex<Cache> = Mutex::new(Cache(VecDeque::new()));
    CACHE.lock().unwrap_or_else(PoisonError::into_inner)
}

static NEXT_JOB: AtomicU64 = AtomicU64::new(0);
/// What the last look took: milliseconds a tile (0: none measured yet).
static MS_PER_TILE: AtomicU64 = AtomicU64::new(0);

/// Roughly how long a look of an area of `tiles` tiles takes, from the last one measured.
fn eta(tiles: usize) -> f32 {
    match MS_PER_TILE.load(Ordering::Relaxed) {
        0 => FIRST_GUESS.0 + FIRST_GUESS.1 * tiles as f32,
        ms => 5.0 + ms as f32 / 1000.0 * tiles as f32,
    }
}

/// A 64-bit hash of `bytes` (the same within a run): the cache's key for an area as it was sent.
fn hash(bytes: &[u8]) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    h.write(bytes);
    h.finish()
}

/// Whether the engine has the game's files to draw with: why not, when it hasn't. `has_game` is false for the web demo's
/// stand-in install; `root` is the game's install as found.
fn game_check(has_game: bool, root: Option<&Path>) -> Result<(), String> {
    if !has_game {
        return Err("this engine runs without the game's files, so it can't draw the area as the game shows it".into());
    }
    let Some(root) = root else {
        return Err("no game install was found: start the engine with --root, or set NWN_ROOT, to look in game".into());
    };
    if !root.join("data").is_dir() {
        return Err(format!("the game install has no data folder ({}): look in game needs the game's files", root.display()));
    }
    Ok(())
}

/// Answers `/api/session/look` for area `name` (its name already checked by the session's route).
pub(super) fn route(cx: &mut Ask<'_>, name: &str) -> Answer {
    // (An invitee can't export the area either.)
    if crate::workspace::guest_of().is_some() {
        return refuse(403, "looking in game isn't part of an invite: only the area's owner can");
    }
    let who = (cx.me.user.clone(), name.to_string());
    match cx.method {
        Method::Get => {
            let id = cx.query.number::<u64>("job").unwrap_or(0);
            match jobs().get(&who).filter(|j| j.id == id) {
                Some(j) => json_response(200, &j.json()),
                None => refuse(404, "no such look: it ended long ago, or was another area's"),
            }
        }
        Method::Post => start(cx, who),
        _ => refuse(405, "POST or GET /api/session/look"),
    }
}

fn start(cx: &mut Ask<'_>, who: Who) -> Answer {
    let name = who.1.clone();
    if let Err(r) = super::session::member_of(&name, &cx.query.text("pid"), &cx.me.user) {
        return r;
    }
    let view = match View::parse_list(&cx.query.text("view")) {
        Ok(v) if v.len() == 1 => v[0],
        _ => return refuse(400, "view is one of top, sw, se, ne or nw"),
    };
    // (Bounded as a save is.)
    let body = match read_body(cx.req, super::body_max::AREA) {
        Ok(b) => b,
        Err(refused) => return refused,
    };
    let (root, _) = crate::models::game_folders();
    if let Err(why) = game_check(crate::config::has_game(), root.as_deref()) {
        return json_response(503, &serde_json::json!({ "error": why, "no_game": true }));
    }
    let Ok(text) = String::from_utf8(body) else { return refuse(400, "the area is JSON, as a save holds it") };
    let area: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) if crate::editor_area::is_editor_area(&v) => v,
        _ => return refuse(400, "the area is JSON, as a save holds it (Area.toJSON)"),
    };
    if area["name"].as_str() != Some(name.as_str()) {
        return refuse(400, &format!("the area sent is not {name}"));
    }
    let tiles = area["tiles"].as_u64().unwrap_or(0) as usize * area["tilesY"].as_u64().or(area["tiles"].as_u64()).unwrap_or(0) as usize;
    let key = (hash(text.as_bytes()), view);
    if let Some(look) = cache().get(&(who.clone(), key.0, view)) {
        return json_response(200, &look.json(true));
    }
    let mut all = jobs();
    if let Some(j) = all.get(&who).filter(|j| j.done.is_none()) {
        if j.key == key {
            return json_response(202, &j.json());
        }
        return json_response(
            409,
            &serde_json::json!({ "error": "a look at this area is under way: wait for it, then ask again", "job": j.json() }),
        );
    }
    let id = NEXT_JOB.fetch_add(1, Ordering::Relaxed) + 1;
    let job = Job { id, key, started: Instant::now(), eta_s: eta(tiles), step: "waiting for its turn", done: None };
    let answer = job.json();
    all.insert(who.clone(), job);
    drop(all);
    let (workspace, user, admin) = (crate::workspace::user(), cx.me.user.clone(), cx.me.admin);
    std::thread::spawn(move || {
        // (As the request's own thread would: whose workspace, who acts.)
        crate::workspace::set_user(workspace);
        crate::workspace::set_acting(&user, admin);
        let t = Instant::now();
        let done = {
            let _turn = super::job();
            set_step(&who, id, "exporting the area");
            draw(&text, &name, view, &scratch_dir(&who), |s| set_step(&who, id, s))
        };
        let done = done.map(|(png, manifest)| Arc::new(Look { view, png, manifest, took_s: t.elapsed().as_secs_f32() }));
        match &done {
            Ok(look) => {
                if tiles > 0 {
                    MS_PER_TILE.store((t.elapsed().as_millis() as u64 / tiles as u64).max(1), Ordering::Relaxed);
                }
                cache().put((who.clone(), key.0, view), look.clone());
            }
            Err(e) => eprintln!("look in game ({name}): {e:#}"),
        }
        if let Some(j) = jobs().get_mut(&who).filter(|j| j.id == id) {
            j.step = if done.is_ok() { "done" } else { "failed" };
            j.done = Some(done.map_err(|e| crate::workspace::scrub(&format!("{e:#}"))));
        }
    });
    json_response(202, &answer)
}

fn set_step(who: &Who, id: u64, step: &'static str) {
    if let Some(j) = jobs().get_mut(who).filter(|j| j.id == id) {
        j.step = step;
    }
}

/// The scratch folder of `who`'s looks: the system's temporary folder, apart from every workspace and the user's game folder.
fn scratch_dir(who: &Who) -> PathBuf {
    std::env::temp_dir().join(format!("landscaper-look-{}", std::process::id())).join(&who.0).join(&who.1)
}

/// Exports area `text` (a save's JSON) into `scratch` (unless it holds an export of these same bytes) and draws `view` of it:
/// the PNG and its manifest.
fn draw(text: &str, name: &str, view: View, scratch: &Path, step: impl Fn(&'static str)) -> Result<(Vec<u8>, serde_json::Value)> {
    // nwn-bake draws a tile's own picture, not the blended ground's shader: the look bakes the paint into the tiles, small.
    let mut area: serde_json::Value = serde_json::from_str(text)?;
    area["export"]["ground"] = "baked".into();
    area["export"]["picture"] = 256.into();
    let request = crate::editor_area::request(&area.to_string())?;
    let user = scratch.join("nwn");
    let stamp = scratch.join("exported.key");
    let key = format!("{:016x}", hash(text.as_bytes()));
    if std::fs::read_to_string(&stamp).ok().as_deref() != Some(key.as_str()) {
        let _ = std::fs::remove_dir_all(scratch);
        std::fs::create_dir_all(user.join("hak"))?;
        std::fs::create_dir_all(user.join("modules"))?;
        std::fs::create_dir_all(scratch.join("exports"))?;
        let stamp_was = lend_shared(&user.join("hak"), &scratch.join("exports"))?;
        let exported = crate::workspace::with_scratch(scratch, || super::export::export_request(&request.query, &request.body, false));
        // (A shared hak built in the scratch folder wrote the data folder's stamp: put back, so the user's own is still rebuilt.)
        if let Some(was) = stamp_was {
            let _ = match was {
                Some(bytes) => std::fs::write(crate::shared::stamp_path(), bytes),
                None => std::fs::remove_file(crate::shared::stamp_path()),
            };
        }
        exported?;
        std::fs::write(&stamp, &key)?;
    }
    step("drawing the area in game");
    let module = std::fs::read_dir(user.join("modules"))?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mod")))
        .context("the export made no module")?;
    let source = nwn_bake::module::ModuleSource::open(&module)?;
    let haks = source.haks().to_vec();
    lend_haks(&haks, &user.join("hak"));
    let files = source.area(name)?;
    let game = nwn_bake::game::open(&nwn_bake::game::GameOptions {
        root: crate::config::game_root(),
        user: Some(user.clone()),
        haks: nwn_bake::game::Haks::List(haks),
        tlk: nwn_bake::game::Tlk::None,
    })?;
    let scene =
        nwn_bake::area::scene(&game, &files, &nwn_bake::area::SceneOptions { objects: true, threads: crate::config::export_threads() })?;
    let [sx, sy] = scene.size();
    let o = IsoOptions {
        views: vec![view],
        scale: scale_for(view, [sx, sy]),
        background: Background::Colour([20, 22, 26]),
        ..IsoOptions::default()
    };
    let rendered = nwn_bake::iso::render(&scene, &o)?;
    let p = rendered.pictures.into_iter().next().context("nwn-bake drew no picture")?;
    let png = nwn_bake::iso::encode(&p, Format::Png, true)?;
    let manifest = serde_json::json!({
        "view": view.name(),
        "width": p.width,
        "height": p.height,
        "area_m": [sx, sy],
        "pixels_per_m": o.scale,
        // (pixel x, y from the top left = matrix × (east, north, up, 1), in game metres)
        "matrix": p.transform.matrix,
        "elevation_deg": p.transform.elevation_deg,
        "notes": rendered.notes,
    });
    Ok((png, manifest))
}

/// Pixels a metre for `view` of an area `size` metres: its picture's longest side about [`LONG_SIDE`].
fn scale_for(view: View, size: [f32; 2]) -> f32 {
    // (A corner view's width is the area's diagonal across both sides, at 45°.)
    let across = if view == View::Top { size[0].max(size[1]) } else { (size[0] + size[1]) * std::f32::consts::FRAC_1_SQRT_2 };
    (LONG_SIDE / across.max(1.0)).min(MAX_SCALE)
}

/// Lends the scratch export what a real export reads from the user's folders without changing them: the shared texture hak
/// when it is current (else the export builds one in the scratch folder) and the imports' folders (an imported area's tiles and
/// pictures). The shared hak's stamp as it was, when the export will build its own: `Some(None)` for none.
fn lend_shared(scratch_hak: &Path, scratch_exports: &Path) -> Result<Option<Option<Vec<u8>>>> {
    let hak = format!("{}.hak", crate::shared::HAK);
    let real = crate::workspace::nwn_user_dir().map(|u| u.join("hak"));
    let stamp_was = match real {
        Some(real) if crate::shared::current(&real)? => {
            lend(&real.join(&hak), &scratch_hak.join(&hak));
            None
        }
        _ => Some(std::fs::read(crate::shared::stamp_path()).ok()),
    };
    for e in std::fs::read_dir(crate::workspace::exports_dir()).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().ends_with(".import") {
            lend(&e.path(), &scratch_exports.join(e.file_name()));
        }
    }
    Ok(stamp_was)
}

/// Lends the scratch user folder the module's haks it hasn't (the editor's own, from the user's `hak/`).
fn lend_haks(haks: &[String], scratch_hak: &Path) {
    let Some(real) = crate::workspace::nwn_user_dir().map(|u| u.join("hak")) else { return };
    for h in haks {
        let file = format!("{h}.hak");
        if !scratch_hak.join(&file).exists() {
            lend(&real.join(&file), &scratch_hak.join(&file));
        }
    }
}

/// Makes `to` show `from` without copying it (a symbolic link; elsewhere a hard link, else a copy). Nothing when `from` is
/// missing: the export or the drawing then says what it lacks.
fn lend(from: &Path, to: &Path) {
    if !from.exists() || to.exists() {
        return;
    }
    #[cfg(unix)]
    let lent = std::os::unix::fs::symlink(from, to);
    #[cfg(not(unix))]
    let lent = if from.is_dir() {
        Err(std::io::Error::other("a folder is not lent"))
    } else {
        std::fs::hard_link(from, to).or_else(|_| std::fs::copy(from, to).map(drop))
    };
    if let Err(e) = lent {
        eprintln!("look in game: {} not lent: {e}", from.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(n: u8) -> Arc<Look> {
        Arc::new(Look { view: View::Top, png: vec![n], manifest: serde_json::Value::Null, took_s: 0.0 })
    }

    #[test]
    fn without_the_games_files_a_look_is_refused_saying_why() {
        let dir = std::env::temp_dir().join(format!("landscaper-look-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(game_check(false, Some(&dir)).unwrap_err().contains("without the game's files"));
        assert!(game_check(true, None).unwrap_err().contains("NWN_ROOT"));
        assert!(game_check(true, Some(&dir)).unwrap_err().contains("no data folder"));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        assert!(game_check(true, Some(&dir)).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cache_answers_the_same_area_and_view_and_keeps_the_newest() {
        let mut c = Cache(VecDeque::new());
        let who = ("local".to_string(), "town".to_string());
        c.put((who.clone(), 1, View::Top), look(1));
        assert_eq!(c.get(&(who.clone(), 1, View::Top)).unwrap().png, [1]);
        assert!(c.get(&(who.clone(), 1, View::Sw)).is_none(), "another view");
        assert!(c.get(&(who.clone(), 2, View::Top)).is_none(), "the area changed");
        assert!(c.get(&(("bob".into(), "town".into()), 1, View::Top)).is_none(), "someone else's");
        for k in 2..=(CACHE_KEEP as u64 + 1) {
            c.put((who.clone(), k, View::Top), look(k as u8));
        }
        assert_eq!(c.0.len(), CACHE_KEEP);
        assert!(c.get(&(who.clone(), 1, View::Top)).is_none(), "the oldest went");
        c.put((who.clone(), 5, View::Top), look(9));
        assert_eq!(c.get(&(who, 5, View::Top)).unwrap().png, [9], "drawn again: the new one");
    }

    #[test]
    fn a_picture_is_about_the_long_side_and_never_blown_up() {
        assert_eq!(scale_for(View::Top, [320.0, 240.0]), LONG_SIDE / 320.0);
        assert!((scale_for(View::Sw, [320.0, 320.0]) * 640.0 * std::f32::consts::FRAC_1_SQRT_2 - LONG_SIDE).abs() < 0.5);
        assert_eq!(scale_for(View::Top, [30.0, 30.0]), MAX_SCALE);
    }

    #[test]
    fn the_guess_of_how_long_grows_with_the_area() {
        assert!(eta(9) < eta(256));
        assert_eq!(hash(b"a"), hash(b"a"));
        assert_ne!(hash(b"a"), hash(b"b"));
    }
}
