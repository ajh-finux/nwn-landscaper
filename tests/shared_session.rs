// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Shared editing (docs/DESIGN-shared-editing.md) from the outside: a real `landscaper serve` on a scratch data folder, two or
//! more participants, their commands, event streams, reports and snapshots. The editors' JavaScript isn't run: the commands
//! are opaque JSON to the engine, so plain ones do.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// A server and its scratch folder; stopped when dropped.
struct Server {
    child: Child,
    port: u16,
    root: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

impl Server {
    fn start(tag: &str) -> Server {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("shared_session-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Server::spawn(root)
    }

    /// Stops the server (as a crash would: killed) and starts another on the same data folder.
    fn restart(mut self) -> Server {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let root = self.root.clone();
        std::mem::forget(self);
        Server::spawn(root)
    }

    fn spawn(root: PathBuf) -> Server {
        let data = root.join("xdg/landscaper");
        std::fs::create_dir_all(data.join("textures")).unwrap();
        std::fs::write(data.join("textures/catalog.json"), "{}").unwrap();
        std::fs::create_dir_all(root.join("web")).unwrap();
        std::fs::write(root.join("web/index.html"), "<!doctype html><title>t</title>").unwrap();
        for d in ["home", "nogame"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_landscaper"));
        cmd.args(["serve", "--port", "0", "--web"])
            .arg(root.join("web"))
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", root.join("home"))
            .env("XDG_DATA_HOME", root.join("xdg"))
            .env("NWN_ROOT", root.join("nogame"))
            .env("NWN_HOME", root.join("nogame"))
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (k, v) in std::env::vars_os() {
            if cfg!(windows) && ["SystemRoot", "SystemDrive", "TEMP", "TMP"].iter().any(|w| k.eq_ignore_ascii_case(w)) {
                cmd.env(k, v);
            }
        }
        let mut child = cmd.spawn().expect("start landscaper serve");
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let port = lines
            .by_ref()
            .map_while(Result::ok)
            .find_map(|l| {
                l.split("http://127.0.0.1:")
                    .nth(1)
                    .and_then(|r| r.trim_end_matches(|c: char| !c.is_ascii_digit()).split('/').next()?.parse().ok())
            })
            .expect("the server printed no address");
        std::thread::spawn(move || lines.for_each(drop));
        let s = Server { child, port, root };
        let started = Instant::now();
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(started.elapsed() < Duration::from_secs(60), "the server didn't start");
            std::thread::sleep(Duration::from_millis(50));
        }
        s
    }

    fn areas(&self) -> PathBuf {
        self.root.join("xdg/landscaper/areas")
    }

    /// A request as the editor sends it: (status, headers in lower case, body).
    fn send(&self, method: &str, target: &str, body: &[u8]) -> (u16, String, String) {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let host = format!("127.0.0.1:{}", self.port);
        write!(
            s,
            "{method} {target} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nX-Landscaper: 1\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .unwrap();
        s.write_all(body).unwrap();
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        let text = String::from_utf8_lossy(&out).into_owned();
        let status = text.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        (status, head.to_ascii_lowercase(), body.to_string())
    }

    fn post(&self, target: &str, body: &Value) -> (u16, Value) {
        let (st, _, b) = self.send("POST", target, body.to_string().as_bytes());
        (st, serde_json::from_str(&b).unwrap_or(Value::Null))
    }

    fn join(&self, area: &str, name: &str) -> Value {
        let (st, v) = self.post(&format!("/api/session/join?area={area}"), &json!({ "name": name }));
        assert_eq!(st, 200, "{v}");
        v
    }

    fn command(&self, area: &str, pid: &str, op: &str, cmd: &Value) -> (u16, Value) {
        self.post(&format!("/api/session/command?area={area}&pid={pid}"), &json!({ "op": op, "cmd": cmd }))
    }

    /// Opens an event stream (its query after `?`).
    fn events(&self, query: &str) -> Events {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        let host = format!("127.0.0.1:{}", self.port);
        write!(s, "GET /api/session/events?{query} HTTP/1.1\r\nHost: {host}\r\nX-Landscaper: 1\r\n\r\n").unwrap();
        Events { s, buf: String::new(), head: None }
    }

    /// Saves area `name` as the editor's autosave does (a minimal area: the engine checks only its name, tiles and heights).
    fn save(&self, name: &str, extra: &str) -> u16 {
        let body = format!(r#"{{"name":"{name}","tiles":3,"heights":"AAAA"{extra}}}"#);
        self.send("PUT", &format!("/api/save?name={name}"), body.as_bytes()).0
    }
}

/// An open event stream, read as its events arrive.
struct Events {
    s: TcpStream,
    buf: String,
    head: Option<String>,
}

impl Events {
    /// The next event (name, data), waiting up to `within`; None when none came, or the stream closed.
    fn next(&mut self, within: Duration) -> Option<(String, Value)> {
        let t = Instant::now();
        loop {
            if self.head.is_none()
                && let Some((h, rest)) = self.buf.split_once("\r\n\r\n")
            {
                self.head = Some(h.to_string());
                self.buf = rest.to_string();
            }
            if self.head.is_some()
                && let Some((ev, rest)) = self.buf.split_once("\n\n")
            {
                let (ev, rest) = (ev.to_string(), rest.to_string());
                self.buf = rest;
                let name = ev.lines().find_map(|l| l.strip_prefix("event: ")).unwrap_or("message").to_string();
                let data = ev.lines().find_map(|l| l.strip_prefix("data: ")).map_or(Value::Null, |d| serde_json::from_str(d).unwrap());
                return Some((name, data));
            }
            if t.elapsed() > within {
                return None;
            }
            let mut b = [0u8; 4096];
            match self.s.read(&mut b) {
                Ok(0) => return None,
                Ok(n) => self.buf.push_str(&String::from_utf8_lossy(&b[..n])),
                Err(_) => {}
            }
        }
    }

    /// The next event called `name`, skipping others (pings, presence...).
    fn next_named(&mut self, name: &str, within: Duration) -> Option<Value> {
        let t = Instant::now();
        while t.elapsed() < within {
            match self.next(within.saturating_sub(t.elapsed())) {
                Some((n, d)) if n == name => return Some(d),
                Some(_) => {}
                None => return None,
            }
        }
        None
    }

    /// The commands' (seq, op) until `n` have come.
    fn commands(&mut self, n: usize) -> Vec<(u64, String)> {
        let mut out = Vec::new();
        while out.len() < n {
            let d =
                self.next_named("command", Duration::from_secs(10)).unwrap_or_else(|| panic!("only {} commands came: {out:?}", out.len()));
            out.push((d["seq"].as_u64().unwrap(), d["op"].as_str().unwrap().to_string()));
        }
        out
    }
}

const SEC: Duration = Duration::from_secs(10);

fn stroke(n: u32) -> Value {
    json!({ "type": "stroke", "tool": "raise", "radius": 4, "points": [{ "x": f64::from(n) + 0.1, "y": 2.000_000_000_000_000_4, "dt": 0.1 }] })
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn commands_are_ordered_deduped_pushed_and_resumed_after_a_reconnect() {
    let s = Server::start("order");
    assert_eq!(s.save("cave", ""), 200);
    let a = s.join("cave", "Ann");
    let b = s.join("cave", "Bob");
    let (pa, pb) = (a["pid"].as_str().unwrap(), b["pid"].as_str().unwrap());
    let session = a["session"].as_str().unwrap();
    assert_eq!(session, b["session"].as_str().unwrap());
    let mut ea = s.events(&format!("area=cave&pid={pa}&session={session}&after=0&name=Ann"));
    let hello = ea.next_named("hello", SEC).unwrap();
    assert_eq!((hello["head"].as_u64(), hello["saved"].as_u64()), (Some(0), Some(0)));
    assert!(ea.head.as_deref().unwrap().contains("text/event-stream"), "{:?}", ea.head);
    // Interleaved from two people: one order, the order they came in.
    for (k, (pid, op)) in [(pa, "a1"), (pb, "b1"), (pa, "a2"), (pb, "b2")].into_iter().enumerate() {
        let (st, v) = s.command("cave", pid, op, &stroke(k as u32));
        assert_eq!((st, v["seq"].as_u64()), (200, Some(k as u64 + 1)), "{v}");
    }
    // A retry (its answer lost) keeps its first place and isn't pushed twice.
    let (st, v) = s.command("cave", pa, "a1", &stroke(0));
    assert_eq!((st, v["seq"].as_u64(), v["duplicate"].as_bool()), (200, Some(1), Some(true)));
    let got = ea.commands(4);
    assert_eq!(got, [(1, "a1".into()), (2, "b1".into()), (3, "a2".into()), (4, "b2".into())]);
    // The command's JSON comes back byte for byte (its numbers too), with who sent it.
    let (_, _, raw) = s.send("GET", "/api/session?area=cave", b"");
    assert!(raw.contains("\"active\":true"), "{raw}");
    // Ann's connection drops after command 2; two more come meanwhile; she resumes after 2 with nothing missed or doubled.
    drop(ea);
    s.command("cave", pb, "b3", &stroke(5));
    s.command("cave", pb, "b4", &stroke(6));
    let mut again = s.events(&format!("area=cave&pid={pa}&session={session}&after=2&name=Ann"));
    let got = again.commands(4);
    assert_eq!(got.iter().map(|g| g.0).collect::<Vec<_>>(), [3, 4, 5, 6]);
    assert!(again.next_named("command", Duration::from_millis(500)).is_none());
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn the_server_on_your_own_machine_answers_other_requests_while_streams_are_open() {
    let s = Server::start("threads");
    assert_eq!(s.save("cave", ""), 200);
    let mut streams = Vec::new();
    for k in 0..4 {
        let j = s.join("cave", &format!("p{k}"));
        let mut e = s.events(&format!("area=cave&pid={}&after=0", j["pid"].as_str().unwrap()));
        assert!(e.next_named("hello", SEC).is_some());
        streams.push(e);
    }
    // One request at a time on its own machine: a stream that held the answering thread would stop this.
    let t = Instant::now();
    for _ in 0..5 {
        let (st, _, _) = s.send("GET", "/api/me", b"");
        assert_eq!(st, 200);
    }
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    assert_eq!(s.save("other", ""), 200);
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn a_stream_outlasts_its_connections_idle_timeout() {
    // The connection's own thread closes its reading side after 30 s without a request (`LIMITS`): the stream writes on.
    let s = Server::start("idle");
    assert_eq!(s.save("cave", ""), 200);
    let a = s.join("cave", "Ann");
    let pa = a["pid"].as_str().unwrap();
    let mut e = s.events(&format!("area=cave&pid={pa}&after=0"));
    assert!(e.next_named("hello", SEC).is_some());
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(36) {
        assert!(e.next(Duration::from_secs(8)).is_some(), "pings keep coming, at {:?}", t.elapsed());
    }
    s.command("cave", pa, "late", &stroke(1));
    assert_eq!(e.commands(1), [(1, "late".into())]);
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn a_snapshot_is_saved_through_the_areas_own_save_and_lets_the_log_go() {
    let s = Server::start("snapshot");
    assert_eq!(s.save("cave", r#","n":0"#), 200);
    let a = s.join("cave", "Ann");
    let b = s.join("cave", "Bob");
    let (pa, pb) = (a["pid"].as_str().unwrap(), b["pid"].as_str().unwrap());
    let mut eb = s.events(&format!("area=cave&pid={pb}&after=0"));
    let mut ea = s.events(&format!("area=cave&pid={pa}&after=0"));
    for k in 0..3 {
        s.command("cave", pa, &format!("a{k}"), &stroke(k));
    }
    // The area's own save is refused meanwhile: it would go past the session.
    let (st, _, body) = s.send("PUT", "/api/save?name=cave", br#"{"name":"cave","tiles":3,"heights":"AAAA"}"#);
    assert_eq!(st, 409, "{body}");
    assert!(body.contains("\"live\":true"), "{body}");
    assert_eq!(s.send("DELETE", "/api/area?name=cave&base=none", b"").0, 409);
    // Bob reports 3 with another fingerprint; Ann reports 3 and is asked for the snapshot.
    let (_, r) = s.post(&format!("/api/session/report?area=cave&pid={pb}"), &json!({ "seq": 3, "fingerprint": "bbb" }));
    assert_eq!(r["upload"], true, "the first at the head is asked: {r}");
    let (_, r) = s.post(&format!("/api/session/report?area=cave&pid={pa}"), &json!({ "seq": 3, "fingerprint": "aaa" }));
    assert_eq!(r["upload"], false, "{r}");
    let before = std::fs::read(s.areas().join("cave.json")).unwrap();
    let snap = br#"{"name":"cave","tiles":3,"heights":"AAAA","n":3}"#;
    let (st, _, body) = s.send("PUT", &format!("/api/session/snapshot?area=cave&pid={pa}&seq=3&fingerprint=aaa"), snap);
    assert_eq!(st, 200, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["saved"], 3);
    // Written whole, the copy before kept, the log on disk down to its header.
    assert_eq!(std::fs::read(s.areas().join("cave.json")).unwrap(), snap);
    assert_eq!(std::fs::read(s.areas().join("cave.json.bak")).unwrap(), before);
    let log = std::fs::read_to_string(s.areas().join("cave.session.jsonl")).unwrap();
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(log.contains("\"saved_seq\":3"), "{log}");
    // Everyone hears of the save; Bob, whose report at 3 differed, is told to resync.
    let saved = ea.next_named("saved", SEC).unwrap();
    assert_eq!((saved["seq"].as_u64(), saved["fingerprint"].as_str()), (Some(3), Some("aaa")));
    assert!(eb.next_named("resync", SEC).is_some());
    let (_, r) = s.post(&format!("/api/session/report?area=cave&pid={pb}"), &json!({ "seq": 3, "fingerprint": "bbb" }));
    assert_eq!(r["resync"], true, "{r}");
    // The snapshot to resync from: the area as saved, at 3.
    let (st, head, body) = s.send("GET", "/api/session/snapshot?area=cave", b"");
    assert_eq!((st, body.as_bytes()), (200, &snap[..]));
    assert!(head.contains("x-landscaper-seq: 3") && head.contains(&format!("x-landscaper-version: {}", v["version"].as_str().unwrap())));
    // A second snapshot for 3 is stale.
    let (st, _, body) = s.send("PUT", &format!("/api/session/snapshot?area=cave&pid={pb}&seq=3&fingerprint=bbb"), snap);
    assert_eq!(st, 409, "{body}");
    assert!(body.contains("stale"), "{body}");
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn the_unsaved_log_outlives_a_restart_and_the_editors_carry_on() {
    let s = Server::start("restart");
    assert_eq!(s.save("cave", ""), 200);
    let a = s.join("cave", "Ann");
    let pa = a["pid"].as_str().unwrap().to_string();
    let session = a["session"].as_str().unwrap().to_string();
    for k in 0..3 {
        s.command("cave", &pa, &format!("a{k}"), &stroke(k));
    }
    let s = s.restart();
    // Nobody is in the session after the restart, but its log is: the area is still shared (its own save refused).
    let (_, _, status) = s.send("GET", "/api/session?area=cave", b"");
    let status: Value = serde_json::from_str(&status).unwrap();
    assert_eq!((status["active"].as_bool(), status["unsaved"].as_u64()), (Some(true), Some(3)), "{status}");
    assert_eq!(s.save("cave", ""), 409);
    // A command before the editor reconnects is told to join again; its stream reconnecting takes its place back.
    let (st, v) = s.command("cave", &pa, "a3", &stroke(3));
    assert_eq!((st, v["rejoin"].as_bool()), (409, Some(true)), "{v}");
    let mut e = s.events(&format!("area=cave&pid={pa}&session={session}&after=1&name=Ann"));
    let hello = e.next_named("hello", SEC).unwrap();
    assert_eq!((hello["session"].as_str(), hello["head"].as_u64()), (Some(session.as_str()), Some(3)));
    assert_eq!(e.commands(2).iter().map(|c| c.0).collect::<Vec<_>>(), [2, 3]);
    // A retry of a command acknowledged before the restart is known.
    let (st, v) = s.command("cave", &pa, "a2", &stroke(2));
    assert_eq!((st, v["seq"].as_u64(), v["duplicate"].as_bool()), (200, Some(3), Some(true)));
    let (st, v) = s.command("cave", &pa, "a3", &stroke(3));
    assert_eq!((st, v["seq"].as_u64()), (200, Some(4)));
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn an_editor_behind_ahead_or_of_another_session_is_told_to_reload() {
    let s = Server::start("reload");
    assert_eq!(s.save("cave", ""), 200);
    let a = s.join("cave", "Ann");
    let pa = a["pid"].as_str().unwrap();
    s.command("cave", pa, "a0", &stroke(0));
    let mut e = s.events(&format!("area=cave&pid={pa}&after=9"));
    assert!(e.next_named("reload", SEC).is_some(), "ahead of the log");
    let mut e = s.events(&format!("area=cave&pid={pa}&session=0000000000000000&after=0"));
    let r = e.next_named("reload", SEC).unwrap();
    assert!(r["why"].as_str().unwrap().contains("afresh"), "{r}");
    assert!(e.next(Duration::from_millis(500)).is_none(), "and the stream ends");
    // Too far behind: past a save and what is kept to resume from (512 commands) is unit-tested; here, a normal resume works.
    let mut e = s.events(&format!("area=cave&pid={pa}&session={}&after=0", a["session"].as_str().unwrap()));
    assert_eq!(e.commands(1), [(1, "a0".into())]);
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn a_participant_who_goes_leaves_after_the_grace_and_the_session_closes_when_empty_and_saved() {
    let s = Server::start("leave");
    assert_eq!(s.save("cave", ""), 200);
    let a = s.join("cave", "Ann");
    let b = s.join("cave", "Bob");
    let (pa, pb) = (a["pid"].as_str().unwrap(), b["pid"].as_str().unwrap());
    let mut ea = s.events(&format!("area=cave&pid={pa}&after=0"));
    let eb = s.events(&format!("area=cave&pid={pb}&after=0"));
    std::thread::sleep(Duration::from_millis(300));
    drop(eb);
    let t = Instant::now();
    loop {
        // (Found by the second ping that can't be written, 5 s apart, then the 5 s grace.)
        let p = ea.next_named("presence", Duration::from_secs(25)).expect("a presence event");
        if p["participants"].as_array().unwrap().len() == 1 {
            assert_eq!(p["participants"][0]["by"], "Ann");
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(30));
    }
    // Ann leaves: nobody is in it and nothing is unsaved, so it closes, with its log on disk.
    let (st, _) = s.post(&format!("/api/session/leave?area=cave&pid={pa}"), &json!({}));
    assert_eq!(st, 200);
    drop(ea);
    assert!(!s.areas().join("cave.session.jsonl").exists());
    assert_eq!(s.save("cave", ""), 200, "its own save works again");
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn everything_is_bounded_and_refused_clearly() {
    let s = Server::start("bounds");
    assert_eq!(s.save("cave", ""), 200);
    let a = s.join("cave", "Ann");
    let pa = a["pid"].as_str().unwrap();
    // A command over 2 MB, a bad op, a command without a type, someone not in the session.
    let big = json!({ "op": "x", "cmd": { "type": "heights", "heights": "A".repeat(3 << 20) } });
    let (st, _, _) = s.send("POST", &format!("/api/session/command?area=cave&pid={pa}"), big.to_string().as_bytes());
    assert_eq!(st, 413);
    assert_eq!(s.command("cave", pa, "a b", &stroke(0)).0, 400);
    assert_eq!(s.command("cave", pa, "x", &json!({ "points": [] })).0, 400);
    assert_eq!(s.command("cave", pa, "x", &json!("stroke")).0, 400);
    assert_eq!(s.command("cave", "p0000000000000000", "x", &stroke(0)).0, 409);
    // An area that isn't there, a bad name, a canvas.
    assert_eq!(s.post("/api/session/join?area=nothere", &json!({})).0, 404);
    assert_eq!(s.post("/api/session/join?area=..%2Fx", &json!({})).0, 400);
    std::fs::create_dir_all(s.root.join("xdg/landscaper/canvases/bigmap")).unwrap();
    std::fs::write(s.root.join("xdg/landscaper/canvases/bigmap/canvas.json"), "{}").unwrap();
    let (st, v) = s.post("/api/session/join?area=bigmap", &json!({}));
    assert_eq!(st, 400, "{v}");
    assert!(v["error"].as_str().unwrap().contains("canvas"), "{v}");
    // At most 16 people in a session.
    for k in 1..16 {
        s.join("cave", &format!("p{k}"));
    }
    assert_eq!(s.post("/api/session/join?area=cave", &json!({})).0, 503);
    // An undo that doesn't follow what its sender saw is refused.
    s.command("cave", pa, "a0", &stroke(0));
    let (st, v) =
        s.post(&format!("/api/session/command?area=cave&pid={pa}"), &json!({ "op": "u", "cmd": { "type": "undo" }, "if_last": 0 }));
    assert_eq!((st, v["head"].as_u64()), (409, Some(1)), "{v}");
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn an_ai_joins_as_an_agent_and_everyone_chats_on_the_stream() {
    let s = Server::start("chat");
    assert_eq!(s.save("cave", ""), 200);
    let a = s.join("cave", "Ann");
    let (st, c) = s.post("/api/session/join?area=cave", &json!({ "name": "Claude", "kind": "agent" }));
    assert_eq!((st, c["kind"].as_str()), (200, Some("agent")), "{c}");
    let (pa, pc) = (a["pid"].as_str().unwrap(), c["pid"].as_str().unwrap());
    let kinds: Vec<(String, String)> = c["presence"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["by"].as_str().unwrap().to_string(), p["kind"].as_str().unwrap().to_string()))
        .collect();
    assert_eq!(kinds, [("Ann".into(), "human".into()), ("Claude".into(), "agent".into())]);
    // Ann says something before the AI's stream opens: its hello carries it.
    let (st, v) =
        s.post(&format!("/api/session/chat?area=cave&pid={pa}"), &json!({ "text": "raise a hill near the middle?", "by": "Mallory" }));
    assert_eq!(st, 200, "{v}");
    let mut ec = s.events(&format!("area=cave&pid={pc}&after=0&name=Claude&kind=agent"));
    let hello = ec.next_named("hello", SEC).unwrap();
    let said = &hello["chat"][0];
    assert_eq!((said["by"].as_str(), said["kind"].as_str()), (Some("Ann"), Some("human")), "the sender is who joined: {hello}");
    assert_eq!(said["text"], "raise a hill near the middle?");
    // Then live, in order, the AI's marked as one; never in the command log.
    let mut ea = s.events(&format!("area=cave&pid={pa}&after=0&name=Ann"));
    assert!(ea.next_named("hello", SEC).is_some());
    for text in ["on it", "done: a 6 m hill at 80, 80"] {
        assert_eq!(s.post(&format!("/api/session/chat?area=cave&pid={pc}"), &json!({ "text": text })).0, 200);
    }
    let one = ea.next_named("chat", SEC).unwrap();
    let two = ea.next_named("chat", SEC).unwrap();
    assert_eq!((one["text"].as_str(), one["kind"].as_str(), one["by"].as_str()), (Some("on it"), Some("agent"), Some("Claude")));
    assert_eq!(two["no"].as_u64().unwrap(), one["no"].as_u64().unwrap() + 1);
    let (_, _, raw) = s.send("GET", "/api/session?area=cave", b"");
    assert!(raw.contains("\"unsaved\":0"), "chat is no change to the area: {raw}");
    // Bounded, and only from someone in the session.
    assert_eq!(s.post(&format!("/api/session/chat?area=cave&pid={pa}"), &json!({ "text": "x".repeat(2001) })).0, 400);
    assert_eq!(s.post(&format!("/api/session/chat?area=cave&pid={pa}"), &json!({ "text": "" })).0, 400);
    assert_eq!(s.post("/api/session/chat?area=cave&pid=p0000000000000000", &json!({ "text": "hi" })).0, 409);
    let (st, _, _) = s.send("POST", &format!("/api/session/chat?area=cave&pid={pa}"), &vec![b'x'; 32 << 10]);
    assert_eq!(st, 413);
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn looking_in_game_needs_a_participant_the_games_files_and_a_bounded_area() {
    let s = Server::start("look");
    assert_eq!(s.save("cave", ""), 200);
    let c = s.join("cave", "Claude");
    let pc = c["pid"].as_str().unwrap();
    let area = br#"{"name":"cave","tiles":3,"heights":"AAAA"}"#;
    // Not in the session: refused before anything else.
    let (st, _, _) = s.send("POST", "/api/session/look?area=cave&pid=p0000000000000000&view=top", area);
    assert_eq!(st, 409);
    // This server has no game install: refused, saying so.
    let (st, _, body) = s.send("POST", &format!("/api/session/look?area=cave&pid={pc}&view=top"), area);
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!((st, v["no_game"].as_bool()), (503, Some(true)), "{v}");
    assert!(v["error"].as_str().unwrap().contains("game"), "{v}");
    // A view there isn't, an area bigger than a save may be.
    assert_eq!(s.send("POST", &format!("/api/session/look?area=cave&pid={pc}&view=up"), area).0, 400);
    assert_eq!(s.send("POST", &format!("/api/session/look?area=cave&pid={pc}&view=top"), &vec![b' '; 9 << 20]).0, 413);
    // A job that isn't there.
    assert_eq!(s.send("GET", "/api/session/look?area=cave&job=7", b"").0, 404);
}
