// SPDX-FileCopyrightText: Copyright (C) 2026 Finux contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A bounded, local relay. The host browser owns Area/brush mathematics and undo;
//! the relay orders inputs, deduplicates retries, keeps the latest acknowledged
//! snapshot for guests, and guards the sole autosave writer. No host migration.
use super::{Answer, Ask, json_response, read_body, refuse, response_header};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tiny_http::Method;

const LEASE: Duration = Duration::from_secs(60);
const MAX_INPUTS: usize = 100000;
static WAKE: Condvar = Condvar::new();
static LIVE: LazyLock<Mutex<Option<Session>>> = LazyLock::new(Default::default);
struct Contributor {
    id: String,
    name: String,
    seen: Instant,
    presence: Value,
    kind: String,
}
struct Session {
    id: String,
    host: String,
    seen: Instant,
    area: String,
    // Captured from the authenticated host's server-side workspace, never a request parameter.
    host_areas: PathBuf,
    snapshot: Value,
    originals: Value,
    view: Value,
    check: Value,
    revision: u64,
    cursor: u64,
    next: u64,
    people: HashMap<String, Contributor>,
    queue: VecDeque<Value>,
    inputs: HashMap<String, Value>,
    events: VecDeque<Value>,
    chat: VecDeque<Value>,
    chat_next: u64,
    assistant: Value,
}
fn token() -> String {
    format!("{:032x}", fastrand::u128(..))
}
fn header(cx: &Ask<'_>, key: &'static str) -> String {
    cx.req.headers().iter().find(|h| h.field.equiv(key)).map_or_default(|h| h.value.to_string())
}
fn alive(s: &Session) -> bool {
    s.seen.elapsed() < LEASE
}
fn status(s: &Session) -> Value {
    json!({"session":s.id,"area":s.area,"revision":s.revision,"cursor":s.cursor,
        "connected":alive(s),"view":s.view,"check":s.check,"contributors":s.people.values().map(|p|json!({
            "id":p.id,"name":p.name,"kind":p.kind,"connected":p.seen.elapsed()<LEASE,"presence":p.presence
        })).collect::<Vec<_>>()})
}
fn text<'a>(v: &'a Value, field: &str) -> Result<&'a str> {
    let s = v[field].as_str().context(format!("missing {field}"))?;
    ensure!(!s.is_empty() && s.len() <= 160, "invalid {field}");
    Ok(s)
}
fn create(v: Value) -> Result<(Session, String)> {
    let area = text(&v["snapshot"], "name")?.to_string();
    ensure!(crate::workspace::plain_name(&area), "invalid area name");
    super::areas::guard_assignment(&area, &[])?;
    let host = token();
    let mut people = HashMap::new();
    people.insert(
        host.clone(),
        Contributor { id: token(), name: text(&v, "name")?.to_string(), seen: Instant::now(), presence: json!({}), kind: "human".into() },
    );
    Ok((
        Session {
            id: token(),
            host: host.clone(),
            seen: Instant::now(),
            area,
            host_areas: crate::workspace::areas_dir(),
            snapshot: v["snapshot"].clone(),
            originals: v["originals"].clone(),
            view: Value::Null,
            check: Value::Null,
            revision: 0,
            cursor: 0,
            next: 0,
            people,
            queue: VecDeque::new(),
            inputs: HashMap::new(),
            events: VecDeque::new(),
            chat: VecDeque::new(),
            chat_next: 0,
            assistant: Value::Null,
        },
        host,
    ))
}
fn enqueue(s: &mut Session, who: &str, v: &Value) -> Result<Value> {
    let op = text(v, "op")?;
    let key = format!("{who}:{op}");
    if let Some(old) = s.inputs.get(&key) {
        return Ok(old.clone());
    }
    ensure!(s.inputs.len() < MAX_INPUTS, "session input limit reached; save and start a new session");
    ensure!(s.queue.len() < 256, "host is behind; retry this operation later");
    let kind = text(&v["command"], "type")?;
    ensure!(
        [
            "select",
            "focus",
            "move",
            "group",
            "group-transform",
            "terrain",
            "brush",
            "water",
            "room",
            "ramp",
            "descent",
            "create",
            "edit",
            "remove",
            "restore",
            "revert",
            "scatter",
            "entrance",
            "properties",
            "file",
            "undo",
            "redo",
            "checkpoint",
            "check",
            "camera",
            "presence"
        ]
        .contains(&kind),
        "unsupported shared command"
    );
    let area = v["area"].as_str().unwrap_or(&s.area);
    ensure!(area == s.area, "map changed; inspect the current session before editing");
    s.next += 1;
    let input = json!({"area":area,"seq":s.next,"op":op,"contributor":who,"command":v["command"],"key":key});
    let receipt = json!({"seq":s.next,"op":op,"contributor":who,"status":"queued","revision":s.revision});
    s.queue.push_back(input);
    WAKE.notify_all();
    s.inputs.insert(key, receipt.clone());
    Ok(receipt)
}
// Chat has its own sequence and never enters the map queue, undo or autosave.
fn chat(s: &mut Session, who: &str, v: &Value) -> Result<Value> {
    let op = text(v, "op")?;
    let key = format!("chat:{who}:{op}");
    if let Some(old) = s.inputs.get(&key) {
        return Ok(old.clone());
    }
    ensure!(s.inputs.len() < MAX_INPUTS, "session input limit reached; start a new session");
    let body = v["text"].as_str().context("missing chat text")?.trim();
    ensure!(!body.is_empty() && body.chars().count() <= 1000, "chat needs 1–1000 characters");
    ensure!(!body.chars().any(|c| c.is_control() && c != '\n' && c != '\t'), "unsupported chat control character");
    ensure!(
        v["reply_to"].is_null() || v["reply_to"].as_u64().is_some_and(|id| id > 0 && id <= s.chat_next),
        "invalid chat reply reference"
    );
    let person = s.people.values().find(|p| p.id == who).context("unknown contributor")?;
    s.chat_next += 1;
    let sent_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
    let message = json!({"id":s.chat_next,"contributor":who,"name":person.name,"kind":person.kind,"text":body,"sent_at":sent_at,"reply_to":v["reply_to"]});
    s.chat.push_back(message.clone());
    if s.chat.len() > 100 {
        s.chat.pop_front();
    }
    let receipt = json!({"changed":false,"revision":s.revision,"error":null,"sent":true,"message":message,"operation_id":op});
    s.inputs.insert(key, receipt.clone());
    WAKE.notify_all();
    Ok(receipt)
}
fn acknowledge(s: &mut Session, v: &Value) -> Result<Value> {
    let seq = v["seq"].as_u64().context("missing sequence")?;
    if seq <= s.cursor {
        return Ok(json!({"cursor":s.cursor,"revision":s.revision}));
    }
    let input = s.queue.front().context("no pending input")?;
    ensure!(input["seq"].as_u64() == Some(seq), "inputs must be acknowledged in arrival order");
    let changed = v["changed"].as_bool().unwrap_or(false);
    if changed {
        if input["command"]["type"] == "file" && input["command"]["action"] == "open" {
            let name = text(&input["command"], "name")?;
            ensure!(super::query::area_name_ok(name) && v["snapshot"]["name"] == name, "opened snapshot names another map");
            s.area = name.to_string();
            s.originals = v["patch"]["originals"].clone();
            s.check = Value::Null;
        } else {
            ensure!(v["snapshot"]["name"] == s.area, "snapshot names another map");
        }
        s.snapshot = v["snapshot"].clone();
        s.revision += 1;
    }
    let input = s.queue.pop_front().expect("checked queue");
    let receipt = json!({"seq":seq,"op":input["op"],"contributor":input["contributor"],"status":"applied", "revision":s.revision,"changed":changed,"error":v["error"],"result":v["result"]});
    s.inputs.insert(input["key"].as_str().expect("relay key").to_string(), receipt.clone());
    let event = json!({"seq":seq,"command":input["command"],"receipt":receipt,"patch":v["patch"]});
    if !v["result"]["camera"].is_null() {
        s.view = v["result"]["camera"].clone();
    }
    if !v["result"]["check"].is_null() {
        s.check = v["result"]["check"].clone();
    }
    if (input["command"]["type"] == "presence" || input["command"]["type"] == "select" || input["command"]["type"] == "focus")
        && let Some(p) = s.people.values_mut().find(|p| p.id == input["contributor"])
    {
        if input["command"]["type"] == "presence" {
            p.presence = v["result"].clone();
        } else {
            p.presence["selection"] = v["result"]["selection"].clone();
        }
    }
    s.cursor = seq;
    s.events.push_back(event);
    if s.events.len() > 256 {
        s.events.pop_front();
    }
    Ok(json!({"cursor":s.cursor,"revision":s.revision}))
}

// All selectors, including the session ID and participant token, travel in
// headers. Neither credentials nor client-supplied paths enter URLs or errors.
#[derive(Clone, Copy)]
struct ImageRequest<'a> {
    session: &'a str,
    token: &'a str,
    area: &'a str,
    image: &'a str,
    layer: &'a str,
}

#[derive(PartialEq, Eq)]
struct ImageTarget {
    dir: PathBuf,
    area: String,
    layer: Option<String>,
}

type ImageDenied = (u16, &'static str);

fn authorize_image(s: Option<&Session>, req: &ImageRequest<'_>) -> std::result::Result<ImageTarget, ImageDenied> {
    let s = s.ok_or((409, "shared session ended"))?;
    if req.session != s.id || !alive(s) {
        return Err((409, "shared session ended or expired"));
    }
    if req.token.is_empty() || !s.people.contains_key(req.token) {
        return Err((403, "join the shared session before reading images"));
    }
    if !super::query::area_name_ok(req.area)
        || !crate::editor_area::layer_token(req.image)
        || (!req.layer.is_empty() && !crate::editor_area::layer_token(req.layer))
    {
        return Err((400, "invalid image selector"));
    }
    if req.area != s.area || s.snapshot["name"] != s.area {
        return Err((409, "shared map changed; refresh its snapshot"));
    }
    let layers = &s.snapshot["authoringLayers"];
    if layers["version"].as_f64() != Some(1.0) {
        return Err((404, "no acknowledged reference image"));
    }
    let images = layers["images"].as_array().filter(|a| a.len() <= 4096).ok_or((404, "no acknowledged reference image"))?;
    let mut matches = images.iter().filter(|i| i.get("areaId").is_none() && i["id"] == req.image);
    let image = matches.next().ok_or((404, "no acknowledged reference image"))?;
    if matches.next().is_some() {
        return Err((404, "ambiguous reference image"));
    }
    // Resolve from the acknowledged record, never from a caller's path or
    // a queued (not yet accepted) edit. The explicit source selector also
    // rejects a stale request if a deleted image ID is reused.
    let source = &image["source"];
    if source["kind"] != "underlay" || source["name"] != s.area {
        return Err((404, "reference is not on the current shared area"));
    }
    let layer = match source.get("layer") {
        None if req.layer.is_empty() => None,
        Some(v) => {
            let layer =
                v.as_str().filter(|id| crate::editor_area::layer_token(id)).ok_or((404, "reference source changed or is invalid"))?;
            if layer != req.layer {
                return Err((404, "reference source changed or is invalid"));
            }
            Some(layer.to_string())
        }
        _ => return Err((404, "reference source changed or is invalid")),
    };
    // An explicitly referenced legacy per-area underlay (no source.layer) is
    // supported. A standalone snapshot.underlay is not a canonical image and
    // cannot be selected through this endpoint.
    let definitions = layers["layers"].as_array().filter(|a| a.len() <= 1024).ok_or((404, "no acknowledged reference layer"))?;
    let owner =
        image["layerId"].as_str().filter(|id| crate::editor_area::layer_token(id)).ok_or((404, "no acknowledged reference layer"))?;
    if definitions.iter().filter(|l| l["id"] == owner).count() != 1 {
        return Err((404, "no unambiguous reference layer"));
    }
    Ok(ImageTarget { dir: s.host_areas.clone(), area: s.area.clone(), layer })
}

fn refuse_image(status: u16, why: &str) -> Answer {
    refuse(status, why).with_header(response_header("Cache-Control", "no-store"))
}

fn shared_image_reply(live: &Mutex<Option<Session>>, method: &Method, req: &ImageRequest<'_>) -> Answer {
    shared_image_reply_with(live, method, req, |target| {
        super::underlay::read_shared_picture(&target.dir, &target.area, target.layer.as_deref())
    })
}

/// Binary response path, deliberately outside the relay's JSON command lock.
/// Authorize again after the bounded read so a concurrent map switch, undo,
/// session end, or removed reference cannot release stale bytes.
fn shared_image_reply_with(
    live: &Mutex<Option<Session>>,
    method: &Method,
    req: &ImageRequest<'_>,
    read_picture: impl FnOnce(&ImageTarget) -> Result<(Vec<u8>, &'static str)>,
) -> Answer {
    if *method != Method::Get {
        return refuse_image(405, "shared reference images are GET only");
    }
    let resolve = || {
        let live = live.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        authorize_image(live.as_ref(), req)
    };
    let target = match resolve() {
        Ok(target) => target,
        Err((status, why)) => return refuse_image(status, why),
    };
    let Ok((picture, mime)) = read_picture(&target) else {
        return refuse_image(404, "shared reference image unavailable");
    };
    match resolve() {
        Ok(current) if current == target => tiny_http::Response::from_data(picture)
            .with_header(response_header("Content-Type", mime))
            .with_header(response_header("Cache-Control", "no-store")),
        Ok(_) => refuse_image(409, "shared image changed; refresh its snapshot"),
        Err((status, why)) => refuse_image(status, why),
    }
}

/// Opening a portable bundle can install several imports before it saves its
/// target. Do not race that multi-step operation with the personal live host,
/// including a frozen session that still owns its map. Hold the existing
/// authority lock through the open only when there is no session to interrupt.
/// Team workspaces never participate in the personal live protocol.
pub(super) fn with_area_file_open<T>(open: impl FnOnce() -> T) -> std::result::Result<T, Answer> {
    if crate::workspace::team() {
        return Ok(open());
    }
    with_area_file_open_in(&LIVE, open)
}

fn with_area_file_open_in<T>(live: &Mutex<Option<Session>>, open: impl FnOnce() -> T) -> std::result::Result<T, Answer> {
    let guard = live.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.is_some() {
        return Err(refuse(409, "end the shared canvas session before opening an area file"));
    }
    let result = open();
    drop(guard);
    Ok(result)
}

pub(super) fn route(cx: &mut Ask<'_>) -> Option<Answer> {
    // The upstream persistent canvas API uses hyphenated routes and /api/canvas?name=.
    // The live session API uses slash routes and /api/canvas?session=. Never consume the other API's body.
    if cx.path == "/api/canvas" && cx.query.raw("session").is_some() && (cx.query.raw("name").is_some() || cx.method != Method::Get) {
        return Some(refuse(400, "choose either a saved canvas name or a live session"));
    }
    let shared =
        cx.path.starts_with("/api/canvas/") || (cx.path == "/api/canvas" && cx.method == Method::Get && cx.query.raw("session").is_some());
    // A live map cannot be replaced, deleted, re-imported or saved by a guest (or a stale single-user tab).
    if !shared {
        if matches!(cx.path, "/api/save" | "/api/area" | "/api/import" | "/api/reimport" | "/api/copy") && cx.method != Method::Get {
            let live = LIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(s) = live.as_ref().filter(|s| s.area == cx.query.text("name")) {
                if header(cx, "X-Canvas-Host") != s.host || !alive(s) {
                    return Some(refuse(409, "this map belongs to a shared session; only its connected host may save it"));
                }
                if cx.path != "/api/save" {
                    return Some(refuse(409, "end the shared session before replacing its map"));
                }
            }
        }
        return None;
    }
    if crate::workspace::team() {
        return Some(refuse(403, "shared canvas currently requires the personal local editor"));
    }
    if cx.path == "/api/canvas/image" {
        if !cx.query.as_str().is_empty() {
            return Some(refuse_image(400, "shared image selectors must be sent in headers"));
        }
        return Some(shared_image_reply(
            &LIVE,
            &cx.method,
            &ImageRequest {
                session: &header(cx, "X-Canvas-Session"),
                token: &header(cx, "X-Canvas-Token"),
                area: &header(cx, "X-Canvas-Area"),
                image: &header(cx, "X-Canvas-Image"),
                layer: &header(cx, "X-Canvas-Image-Layer"),
            },
        ));
    }
    let v = if cx.method == Method::Post {
        let max = if matches!(cx.path, "/api/canvas/start" | "/api/canvas/ack") { super::body_max::AREA } else { super::body_max::FIELDS };
        match read_body(cx.req, max) {
            Ok(b) => match serde_json::from_slice::<Value>(&b) {
                Ok(v) => v,
                Err(e) => return Some(refuse(400, &e.to_string())),
            },
            Err(r) => return Some(r),
        }
    } else {
        json!({})
    };
    let result = (|| -> Result<Value> {
        let mut live = LIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if cx.path == "/api/canvas/sessions" && cx.method == Method::Get {
            return Ok(json!({"sessions":live.as_ref().filter(|s|alive(s)).map(status).into_iter().collect::<Vec<_>>() }));
        }
        if cx.path == "/api/canvas/start" && cx.method == Method::Post {
            ensure!(live.is_none(), "a session already exists; end it explicitly before starting another");
            let (s, host) = create(v.clone())?;
            let answer = json!({"session":s.id,"token":host,"contributor":s.people[&host].id});
            *live = Some(s);
            return Ok(answer);
        }
        // Network-driven wakeups keep a hidden host responsive even when the
        // browser throttles timers. One authenticated poll releases the map lock
        // while it waits; other requests and path checks continue on the pool.
        if cx.path == "/api/canvas/wake" && cx.method == Method::Get {
            let t = header(cx, "X-Canvas-Token");
            {
                let s = live.as_mut().context("authoritative session is gone")?;
                ensure!(cx.query.text("session") == s.id && t == s.host, "only the existing host may wait for commands");
                s.seen = Instant::now();
            }
            if live.as_ref().is_some_and(|s| s.queue.is_empty()) {
                let (next, _) = WAKE.wait_timeout(live, Duration::from_secs(2)).unwrap_or_else(std::sync::PoisonError::into_inner);
                live = next;
            }
            let s = live.as_mut().context("authoritative session ended")?;
            ensure!(cx.query.text("session") == s.id && t == s.host, "session ended or changed");
            s.seen = Instant::now();
            return Ok(json!({"wake":true}));
        }
        let s = live.as_mut().context("authoritative session is gone; no edits were forked")?;
        ensure!(cx.query.text("session") == s.id, "session was replaced or ended");
        let t = header(cx, "X-Canvas-Token");
        if t == s.host {
            s.seen = Instant::now();
        }
        ensure!(alive(s), "authoritative host disappeared; map is frozen; retain the host tab and recover its saved copy");
        if cx.path == "/api/canvas/join" && cx.method == Method::Post {
            ensure!(s.people.len() < 32, "session is full");
            let kind = v["kind"].as_str().unwrap_or("human");
            ensure!(["human", "agent"].contains(&kind), "invalid contributor kind");
            let t = token();
            let id = token();
            s.people.insert(
                t.clone(),
                Contributor {
                    id: id.clone(),
                    name: text(&v, "name")?.to_string(),
                    seen: Instant::now(),
                    presence: json!({}),
                    kind: kind.to_string(),
                },
            );
            return Ok(json!({"session":s.id,"token":t,"contributor":id}));
        }
        // A host token may explicitly end its frozen session, preserving its last snapshot on disk through normal autosave.
        let is_host = t == s.host;
        let who = {
            let p = s.people.get_mut(&t).context("unknown contributor; join the session")?;
            p.seen = Instant::now();
            p.id.clone()
        };
        if is_host {
            s.seen = Instant::now();
        }
        match (cx.method.clone(), cx.path) {
            (Method::Get, "/api/canvas") => {
                let mut out = status(s);
                out["chat"] = json!(s.chat);
                out["assistant"] = s.assistant.clone();
                let after = cx.query.text("after").parse::<u64>().unwrap_or(0);
                out["events"] = json!(s.events.iter().filter(|e| e["seq"].as_u64().is_some_and(|n| n > after)).collect::<Vec<_>>());
                let gap = s.events.front().is_some_and(|e| e["seq"].as_u64().unwrap_or(0) > after + 1);
                if cx.query.one("snapshot") || gap {
                    out["snapshot"] = s.snapshot.clone();
                    out["originals"] = s.originals.clone();
                    out["resync"] = json!(true);
                }
                if is_host {
                    out["pending"] = json!(s.queue.front());
                }
                Ok(out)
            }
            (Method::Post, "/api/canvas/command") => {
                if !v["command"]["catalog"].is_null() {
                    ensure!(is_host, "only the host may navigate from the module catalog");
                }
                enqueue(s, &who, &v)
            }
            (Method::Post, "/api/canvas/chat") => chat(s, &who, &v),
            (Method::Post, "/api/canvas/assistant") => {
                ensure!(s.people[&t].kind == "agent", "only an agent contributor publishes assistant status");
                let state = text(&v, "state")?;
                ensure!(["ready", "working", "queued", "error"].contains(&state), "invalid assistant state");
                let detail = text(&v, "detail")?;
                let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
                s.assistant = json!({"state":state,"detail":detail,"updated_at":at,"contributor":who});
                Ok(json!({"changed":false,"revision":s.revision}))
            }
            (Method::Get, "/api/canvas/result") => {
                Ok(s.inputs.get(&format!("{who}:{}", cx.query.text("op"))).context("unknown operation")?.clone())
            }
            (Method::Post, "/api/canvas/check-result") => {
                ensure!(is_host, "only the host checks the shared map");
                s.check = v.clone();
                Ok(json!({"revision":s.revision,"check":s.check}))
            }
            (Method::Post, "/api/canvas/checkpoint") => {
                ensure!(is_host, "only the host checkpoints the shared map");
                let dir = crate::workspace::areas_dir().join("checkpoints");
                std::fs::create_dir_all(&dir)?;
                let filename = format!("{}-r{}-{}.json", s.area, s.revision, token());
                let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(dir.join(&filename))?;
                use std::io::Write;
                file.write_all(&serde_json::to_vec(&s.snapshot)?)?;
                file.sync_all()?;
                Ok(json!({"file":filename,"revision":s.revision,"label":v["label"]}))
            }
            (Method::Post, "/api/canvas/ack") => {
                ensure!(is_host, "only the host applies commands");
                acknowledge(s, &v)
            }
            (Method::Post, "/api/canvas/end") => {
                ensure!(is_host, "only the host ends a session");
                *live = None;
                Ok(json!({"ended":true}))
            }
            _ => anyhow::bail!("unknown canvas endpoint or method"),
        }
    })();
    Some(match result {
        Ok(v) => json_response(200, &v),
        Err(e) => refuse(409, &format!("{e:#}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundle_open_cannot_write_during_a_live_or_frozen_session() {
        let live = Mutex::new(Some(session()));
        let mut ran = false;
        let denied = with_area_file_open_in(&live, || ran = true);
        assert_eq!(denied.err().unwrap().status_code().0, 409);
        assert!(!ran);
        *live.lock().unwrap() = None;
        assert!(
            with_area_file_open_in(&live, || {
                assert!(live.try_lock().is_err(), "starting a live session must wait for the bundle open");
                ran = true;
            })
            .is_ok()
        );
        assert!(ran);
    }

    fn session() -> Session {
        create(json!({"snapshot":{"name":"test"},"name":"host"})).unwrap().0
    }
    #[test]
    fn shared_reference_reads_are_scoped_authenticated_and_read_only() {
        let root = std::env::temp_dir().join(format!("ls-shared-images-{}", token()));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let host_dir = root.join("host/areas");
        let guest_dir = root.join("guest/areas");
        for (dir, area, layer, bytes) in [
            (&host_dir, "test", Some("scan:A"), b"GIF89ahost".as_slice()),
            (&host_dir, "test", Some("other"), b"GIF89aunreferenced".as_slice()),
            (&host_dir, "other", Some("scan:A"), b"GIF89aotherarea".as_slice()),
            (&host_dir, "test", None, b"GIF89alegacy".as_slice()),
            (&guest_dir, "test", Some("scan:A"), b"GIF89aguest".as_slice()),
        ] {
            let file = super::super::underlay::asset_path(dir, area, layer).unwrap();
            crate::atomic::write(&file, bytes).unwrap();
        }
        let mut s = session();
        assert_eq!(s.host_areas, crate::workspace::areas_dir());
        s.host_areas = host_dir.clone();
        let host_token = s.host.clone();
        let guest_token = token();
        s.people.insert(
            guest_token.clone(),
            Contributor { id: token(), name: "guest".into(), seen: Instant::now(), presence: json!({}), kind: "human".into() },
        );
        let session_id = s.id.clone();
        let scan = json!({"id":"ref","layerId":"reference","source":{"kind":"underlay","name":"test","layer":"scan:A"}});
        let legacy = json!({"id":"legacy","layerId":"reference","source":{"kind":"underlay","name":"test"}});
        s.snapshot["authoringLayers"] = json!({
            "version":1,"layers":[{"id":"reference"}],"images":[scan.clone(),legacy]
        });
        let live = Mutex::new(Some(s));
        let req = ImageRequest { session: &session_id, token: &guest_token, area: "test", image: "ref", layer: "scan:A" };
        let read = |req: &ImageRequest<'_>| shared_image_reply(&live, &Method::Get, req);
        let answer = read(&req);
        assert_eq!(answer.status_code().0, 200);
        assert!(answer.headers().iter().any(|h| h.field.equiv("Cache-Control") && h.value.as_str() == "no-store"));
        assert!(answer.headers().iter().any(|h| h.field.equiv("Content-Type") && h.value.as_str() == "image/gif"));
        assert_eq!(answer.into_reader().into_inner(), b"GIF89ahost");
        let host = ImageRequest { token: &host_token, ..req };
        assert_eq!(read(&host).into_reader().into_inner(), b"GIF89ahost");
        let legacy = ImageRequest { image: "legacy", layer: "", ..req };
        assert_eq!(read(&legacy).into_reader().into_inner(), b"GIF89alegacy");
        for (wrong, status) in [
            (ImageRequest { token: "", ..req }, 403),
            (ImageRequest { token: "not-joined", ..req }, 403),
            (ImageRequest { session: "wrong", ..req }, 409),
            (ImageRequest { area: "other", ..req }, 409),
            (ImageRequest { image: "other", layer: "other", ..req }, 404),
            (ImageRequest { layer: "other", ..req }, 404),
            (ImageRequest { layer: "", ..req }, 404),
            (ImageRequest { image: "underlay", layer: "", ..req }, 404),
            (ImageRequest { area: "../other", ..req }, 400),
            (ImageRequest { image: "../other", ..req }, 400),
            (ImageRequest { layer: "../other", ..req }, 400),
        ] {
            assert_eq!(read(&wrong).status_code().0, status);
        }
        for method in [Method::Put, Method::Delete, Method::Post, Method::Head] {
            assert_eq!(shared_image_reply(&live, &method, &req).status_code().0, 405);
            assert_eq!(shared_image_reply(&live, &method, &host).status_code().0, 405);
        }
        assert_eq!(read(&req).into_reader().into_inner(), b"GIF89ahost");

        // Queueing does not authorize a new source; only the host's ack does.
        {
            let mut guard = live.lock().unwrap();
            let s = guard.as_mut().unwrap();
            enqueue(s, "guest", &json!({"op":"remove","command":{"type":"properties"}})).unwrap();
        }
        assert_eq!(read(&req).status_code().0, 200);
        {
            let mut guard = live.lock().unwrap();
            let s = guard.as_mut().unwrap();
            let mut snapshot = s.snapshot.clone();
            snapshot["authoringLayers"]["images"] = json!([]);
            acknowledge(s, &json!({"seq":1,"changed":true,"snapshot":snapshot})).unwrap();
        }
        assert_eq!(read(&req).status_code().0, 404);
        {
            let mut guard = live.lock().unwrap();
            let s = guard.as_mut().unwrap();
            enqueue(s, "host", &json!({"op":"undo","command":{"type":"undo"}})).unwrap();
            let mut snapshot = s.snapshot.clone();
            snapshot["authoringLayers"]["images"] = json!([scan.clone()]);
            acknowledge(s, &json!({"seq":2,"changed":true,"snapshot":snapshot})).unwrap();
        }
        assert_eq!(read(&req).into_reader().into_inner(), b"GIF89ahost");

        // A malformed or cross-area reference in even an acknowledged snapshot
        // is not a capability to another source file.
        for source in [
            json!({"kind":"underlay","name":"other","layer":"scan:A"}),
            json!({"kind":"underlay","name":"../other","layer":"scan:A"}),
            json!({"kind":"underlay","name":"test","layer":"../other"}),
            json!({"kind":"underlay","name":"test","layer":null}),
        ] {
            let mut bad = scan.clone();
            bad["source"] = source;
            live.lock().unwrap().as_mut().unwrap().snapshot["authoringLayers"]["images"] = json!([bad]);
            assert_eq!(read(&req).status_code().0, 404);
        }
        let mut scoped = scan.clone();
        scoped["areaId"] = json!("test");
        live.lock().unwrap().as_mut().unwrap().snapshot["authoringLayers"]["images"] = json!([scoped]);
        assert_eq!(read(&req).status_code().0, 404);
        live.lock().unwrap().as_mut().unwrap().snapshot["authoringLayers"]["images"] = json!([scan.clone(), scan.clone()]);
        assert_eq!(read(&req).status_code().0, 404);
        {
            let mut guard = live.lock().unwrap();
            let s = guard.as_mut().unwrap();
            s.snapshot["authoringLayers"]["images"] = json!([scan]);
            s.seen = Instant::now() - LEASE;
        }
        assert_eq!(read(&req).status_code().0, 409);
        assert_eq!(read(&host).status_code().0, 409); // an image read does not renew the lease
        *live.lock().unwrap() = None;
        assert_eq!(read(&req).status_code().0, 409);
    }

    #[test]
    fn shared_image_rechecks_authority_after_io_without_holding_session_lock() {
        let mut s = session();
        let session_id = s.id.clone();
        let host_token = s.host.clone();
        s.snapshot["authoringLayers"] = json!({
            "version":1,
            "layers":[{"id":"reference"}],
            "images":[{"id":"ref","layerId":"reference","source":{"kind":"underlay","name":"test","layer":"scan"}}]
        });
        let live = Mutex::new(Some(s));
        let req = ImageRequest { session: &session_id, token: &host_token, area: "test", image: "ref", layer: "scan" };
        let answer = shared_image_reply_with(&live, &Method::Get, &req, |target| {
            assert_eq!(target.area, "test");
            // Simulate a host map change during the read. try_lock proves that
            // the relay can advance while the reader owns its detached target.
            let mut guard = live.try_lock().expect("image I/O must not hold the session lock");
            let s = guard.as_mut().unwrap();
            enqueue(s, "host", &json!({"op":"open","command":{"type":"file","action":"open","name":"next"}})).unwrap();
            acknowledge(s, &json!({"seq":1,"changed":true,"snapshot":{"name":"next"},"patch":{"originals":[]}})).unwrap();
            Ok((b"GIF89aoldmap".to_vec(), "image/gif"))
        });
        assert_eq!(answer.status_code().0, 409);
        assert!(answer.headers().iter().any(|h| h.field.equiv("Cache-Control") && h.value.as_str() == "no-store"));
        assert!(!answer.into_reader().into_inner().windows(b"GIF89aoldmap".len()).any(|w| w == b"GIF89aoldmap"));
    }

    #[test]
    fn shared_file_open_keeps_chat_and_refuses_stale_map_inputs() {
        let mut s = session();
        enqueue(&mut s, "a", &json!({"op":"open","area":"test","command":{"type":"file","action":"open","name":"next"}})).unwrap();
        enqueue(&mut s, "a", &json!({"op":"old-edit","area":"test","command":{"type":"water","action":"set","x":1,"y":1,"level":3}}))
            .unwrap();
        acknowledge(&mut s, &json!({"seq":1,"changed":true,"snapshot":{"name":"next"},"patch":{"originals":[]}})).unwrap();
        assert_eq!(s.area, "next");
        assert_eq!(s.queue.front().unwrap()["area"], "test");
        assert!(enqueue(&mut s, "a", &json!({"op":"new-old-edit","area":"test","command":{"type":"undo"}})).is_err());
        acknowledge(&mut s, &json!({"seq":2,"changed":false,"error":"map changed"})).unwrap();
        assert_eq!(s.revision, 1);
    }
    #[test]
    fn group_commands_pass_through_authoritative_queue_and_snapshot() {
        let mut s = session();
        let groups = json!([{"id":"hall","name":"Hall","members":["object:1","thing:2"]}]);
        let create = json!({"op":"group-create","command":{"type":"group","action":"create","id":"hall"}});
        enqueue(&mut s, "agent", &create).unwrap();
        assert_eq!(s.queue.front().unwrap()["command"], create["command"]);
        acknowledge(&mut s, &json!({"seq":1,"changed":true,"snapshot":{"name":"test","groups":groups},"patch":{"groups":groups}})).unwrap();
        assert_eq!(s.snapshot["groups"], groups);
        let transform = json!({"op":"group-move","command":{"type":"group-transform","id":"hall","dx":1,"dy":2,"angle":1.0}});
        enqueue(&mut s, "agent", &transform).unwrap();
        assert_eq!(s.queue.front().unwrap()["command"], transform["command"]);
        acknowledge(&mut s, &json!({"seq":2,"changed":false,"error":"stale member"})).unwrap();
        assert_eq!(s.revision, 1);
        assert_eq!(s.snapshot["groups"], groups);
    }
    #[test]
    fn selection_pose_roundtrips_exactly_through_shared_relay() {
        // The same JSON Value parser used by route() reads both commands and
        // acknowledgements. Without float_roundtrip, the Z below becomes
        // -0.474491834640503, one representable f64 away from the GFF value.
        let pose = json!({
            "x":281.36969929299653_f64,
            "y":180.40512438118472_f64,
            "z":-0.47449183464050293_f64,
            "bearing":0.0_f64
        });
        let mut s = session();
        let input = json!({
            "op":"remove","area":"test","command":{"type":"remove","members":[
                {"identity":"original:wall","expected":pose}
            ]}
        });
        let wire: Value = serde_json::from_slice(&serde_json::to_vec(&input).unwrap()).unwrap();
        enqueue(&mut s, "a", &wire).unwrap();
        let expected = &s.queue.front().unwrap()["command"]["members"][0]["expected"];
        for field in ["x", "y", "z", "bearing"] {
            assert_eq!(expected[field].as_f64().unwrap().to_bits(), pose[field].as_f64().unwrap().to_bits(), "{field}");
        }
        let ack = json!({
            "seq":1,"changed":true,"snapshot":{"name":"test","originals":{"moved":{"wall":pose}}},
            "patch":{"originals":{"moved":{"wall":pose}}}
        });
        let wire: Value = serde_json::from_slice(&serde_json::to_vec(&ack).unwrap()).unwrap();
        acknowledge(&mut s, &wire).unwrap();
        for field in ["x", "y", "z", "bearing"] {
            let bits = pose[field].as_f64().unwrap().to_bits();
            assert_eq!(s.snapshot["originals"]["moved"]["wall"][field].as_f64().unwrap().to_bits(), bits, "{field}");
            assert_eq!(s.events.back().unwrap()["patch"]["originals"]["moved"]["wall"][field].as_f64().unwrap().to_bits(), bits, "{field}");
        }
    }
    #[test]
    fn ordering_and_duplicate_retry() {
        let mut s = session();
        let v = json!({"op":"one","command":{"type":"undo"}});
        assert_eq!(enqueue(&mut s, "a", &v).unwrap(), enqueue(&mut s, "a", &v).unwrap());
        enqueue(&mut s, "b", &v).unwrap();
        assert_eq!(s.queue.len(), 2);
        assert!(acknowledge(&mut s, &json!({"seq":2})).is_err());
        acknowledge(&mut s, &json!({"seq":1})).unwrap();
        acknowledge(&mut s, &json!({"seq":1})).unwrap();
        assert_eq!(s.cursor, 1);
        assert_eq!(s.queue.len(), 1);
    }
    #[test]
    fn snapshot_revision_and_failure_are_explicit() {
        let mut s = session();
        enqueue(&mut s, "a", &json!({"op":"one","command":{"type":"move"}})).unwrap();
        acknowledge(&mut s, &json!({"seq":1,"changed":true,"snapshot":{"name":"test","objects":[1]}})).unwrap();
        assert_eq!(s.revision, 1);
        assert_eq!(s.snapshot["objects"], json!([1]));
        s.seen = Instant::now() - LEASE;
        assert!(!alive(&s));
    }
    #[test]
    fn chat_attributes_deduplicates_without_editing_the_map() {
        let mut s = session();
        let who = s.people[&s.host].id.clone();
        let snapshot = s.snapshot.clone();
        let input = json!({"op":"hello","text":"  <img src=x onerror=alert(1)> 🗺️\nhello  ","name":"forged"});
        let first = chat(&mut s, &who, &input).unwrap();
        assert_eq!(first, chat(&mut s, &who, &input).unwrap());
        assert_eq!(first["message"]["name"], "host");
        assert_eq!(first["message"]["kind"], "human");
        assert_eq!(first["changed"], false);
        assert_eq!(s.chat.len(), 1);
        assert_eq!(s.snapshot, snapshot);
        assert_eq!((s.revision, s.next, s.cursor), (0, 0, 0));
        assert!(s.queue.is_empty());
    }
    #[test]
    fn chat_is_bounded_and_rejects_invalid_messages() {
        let mut s = session();
        let who = s.people[&s.host].id.clone();
        for text in ["".to_string(), "  ".to_string(), "a".repeat(1001), "bad\0text".to_string()] {
            assert!(chat(&mut s, &who, &json!({"op":"invalid","text":text})).is_err());
        }
        for n in 0..110 {
            chat(&mut s, &who, &json!({"op":n.to_string(),"text":"🌲".repeat(1000)})).unwrap();
        }
        assert_eq!(s.chat.len(), 100);
        assert_eq!(s.chat.front().unwrap()["id"], 11);
        assert_eq!(s.chat.back().unwrap()["id"], 110);
        assert!(chat(&mut s, "stranger", &json!({"op":"bad","text":"hello"})).is_err());
    }
    #[test]
    fn chat_history_is_for_joined_contributors_not_session_discovery() {
        let mut s = session();
        let who = s.people[&s.host].id.clone();
        chat(&mut s, &who, &json!({"op":"hello","text":"session conversation"})).unwrap();
        assert!(status(&s).get("chat").is_none());
        assert_eq!(s.chat.len(), 1);
    }
}
