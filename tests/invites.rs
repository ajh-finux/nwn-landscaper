// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Invites on a team server (docs/TEAM-SERVER.md "Invites") from the outside: a real `landscaper serve --team` on a scratch data
//! folder, with the sign-in proxy's headers sent by hand. alice owns the areas, bob is invited, carol never is, root is an admin.
//!
//! - An invitee reaches the area's live session and what the editor reads of it, and is refused every other route of the owner's
//!   workspace; someone never invited is refused everything about the area.
//! - Revoking, or an invite running out, takes the invitee out of a live session at once and refuses their next command.
//! - Invites outlive a restart; a damaged `invites.json` stops the server and is never written over.
//! - An area built from an existing one: an invite stands while the owner's assignment does, or when an admin made it.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const ENV: [(&str, &str); 4] =
    [("LANDSCAPER_AUTH", "headers"), ("LANDSCAPER_ALLOWED_GROUPS", "*"), ("LANDSCAPER_ADMIN_USERS", "root"), ("LANDSCAPER_INSECURE", "1")];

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

fn command(root: &Path) -> Command {
    let data = root.join("xdg/landscaper");
    std::fs::create_dir_all(data.join("textures")).unwrap();
    std::fs::write(data.join("textures/catalog.json"), "{}").unwrap();
    std::fs::create_dir_all(root.join("web")).unwrap();
    std::fs::write(root.join("web/index.html"), "<!doctype html><title>t</title>").unwrap();
    for d in ["home", "nogame"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_landscaper"));
    cmd.args(["serve", "--team", "--port", "0", "--web"])
        .arg(root.join("web"))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", root.join("home"))
        .env("XDG_DATA_HOME", root.join("xdg"))
        .env("NWN_ROOT", root.join("nogame"))
        .env("NWN_HOME", root.join("nogame"))
        .envs(ENV)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in std::env::vars_os() {
        if cfg!(windows) && ["SystemRoot", "SystemDrive", "TEMP", "TMP"].iter().any(|w| k.eq_ignore_ascii_case(w)) {
            cmd.env(k, v);
        }
    }
    cmd
}

impl Server {
    fn start(tag: &str) -> Server {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("invites-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Server::spawn(root)
    }

    fn restart(mut self) -> Server {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let root = self.root.clone();
        std::mem::forget(self);
        Server::spawn(root)
    }

    fn spawn(root: PathBuf) -> Server {
        let mut child = command(&root).spawn().expect("start landscaper serve");
        let err = child.stderr.take().unwrap();
        std::thread::spawn(move || BufReader::new(err).lines().for_each(drop));
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        // ("Landscaper team server on 127.0.0.1:41234 (...)")
        let port = lines
            .by_ref()
            .map_while(Result::ok)
            .filter(|l| l.starts_with("Landscaper team server on "))
            .find_map(|l| l.split_whitespace().nth(4).and_then(|w| w.rsplit_once(':')).and_then(|(_, p)| p.parse().ok()))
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

    fn data(&self) -> PathBuf {
        self.root.join("xdg/landscaper")
    }

    /// A request from `user`, as the sign-in proxy passes it: (status, headers in lower case, body).
    fn send(&self, user: &str, method: &str, target: &str, body: &[u8]) -> (u16, String, String) {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let name = format!("{}{} B", user[..1].to_ascii_uppercase(), &user[1..]);
        write!(
            s,
            "{method} {target} HTTP/1.1\r\nHost: landscaper.test\r\nX-Landscaper: 1\r\nX-Forwarded-User: {user}\r\n\
             X-Forwarded-Preferred-Username: {name}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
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

    fn json(&self, user: &str, method: &str, target: &str, body: &Value) -> (u16, Value) {
        let (st, _, b) = self.send(user, method, target, body.to_string().as_bytes());
        (st, serde_json::from_str(&b).unwrap_or(Value::Null))
    }

    /// Saves `user`'s area `name` (a minimal area: the engine checks only its name, tiles and heights).
    fn save(&self, user: &str, name: &str) {
        let body = format!(r#"{{"name":"{name}","tiles":3,"heights":"AAAA"}}"#);
        let (st, _, b) = self.send(user, "PUT", &format!("/api/save?name={name}&new=1"), body.as_bytes());
        assert_eq!(st, 200, "{b}");
    }

    fn invite(&self, by: &str, query: &str) -> (u16, Value) {
        self.json(by, "POST", &format!("/api/invites?{query}"), &Value::Null)
    }

    fn join(&self, user: &str, query: &str) -> (u16, Value) {
        self.json(user, "POST", &format!("/api/session/join?{query}"), &json!({ "name": "ignored on a team server" }))
    }

    fn events(&self, user: &str, query: &str) -> Events {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        write!(
            s,
            "GET /api/session/events?{query} HTTP/1.1\r\nHost: landscaper.test\r\nX-Landscaper: 1\r\nX-Forwarded-User: {user}\r\n\r\n"
        )
        .unwrap();
        Events { s, buf: String::new(), head: None, closed: false }
    }

    fn audit(&self) -> Vec<Value> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(self.data().join("audit")).into_iter().flatten().flatten() {
            for l in std::fs::read_to_string(e.path()).unwrap().lines() {
                out.push(serde_json::from_str(l).unwrap());
            }
        }
        out
    }
}

struct Events {
    s: TcpStream,
    buf: String,
    head: Option<String>,
    closed: bool,
}

impl Events {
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
            if self.closed || t.elapsed() > within {
                return None;
            }
            let mut b = [0u8; 4096];
            match self.s.read(&mut b) {
                Ok(0) => self.closed = true,
                Ok(n) => self.buf.push_str(&String::from_utf8_lossy(&b[..n])),
                Err(_) => {}
            }
        }
    }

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
}

const SEC: Duration = Duration::from_secs(10);

fn stroke(n: u32) -> Value {
    json!({ "type": "stroke", "tool": "raise", "radius": 4, "points": [{ "x": f64::from(n), "y": 2.0, "dt": 0.1 }] })
}

fn cmd(s: &Server, user: &str, area: &str, query: &str, pid: &str, op: &str) -> (u16, Value) {
    s.json(user, "POST", &format!("/api/session/command?area={area}&pid={pid}{query}"), &json!({ "op": op, "cmd": stroke(1) }))
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn an_invitee_edits_the_area_live_and_reaches_nothing_else_of_the_owners() {
    let s = Server::start("reach");
    s.save("alice", "town");
    s.save("alice", "other");
    let town = s.data().join("workspaces/alice/areas/town.json");
    let before = std::fs::read(&town).unwrap();

    // Before any invite: bob and carol get nothing of alice's.
    for who in ["bob", "carol"] {
        assert_eq!(s.join(who, "area=town&in=alice").0, 403);
        assert_eq!(s.send(who, "GET", "/api/area?name=town&in=alice", b"").0, 403);
    }
    // Only the owner (or an admin) invites, and only to an area there is.
    assert_eq!(s.invite("bob", "area=town&user=carol&owner=alice").0, 403);
    assert_eq!(s.invite("alice", "area=nope&user=bob").0, 400);
    assert_eq!(s.invite("alice", "area=town&user=alice").0, 400);
    assert_eq!(s.invite("alice", "area=town&user=bob&hours=soon").0, 400);
    let (st, v) = s.invite("alice", "area=town&user=bob&hours=2");
    assert_eq!(st, 200, "{v}");
    assert!(v["active"].as_bool().unwrap() && v["expires_at"].as_u64().is_some(), "{v}");

    // Shared with bob, and with nobody else; alice's list has it.
    let (_, shared) = s.json("bob", "GET", "/api/invites/shared", &Value::Null);
    assert_eq!(shared["shared"][0]["owner"], "alice", "{shared}");
    assert_eq!(shared["shared"][0]["area"], "town");
    assert_eq!(s.json("carol", "GET", "/api/invites/shared", &Value::Null).1["shared"], json!([]));
    assert_eq!(s.json("alice", "GET", "/api/invites?area=town", &Value::Null).1["invites"][0]["user"], "bob");
    assert_eq!(s.json("bob", "GET", "/api/invites?owner=alice", &Value::Null).0, 403, "bob can't list alice's invites");
    let (_, people) = s.json("bob", "GET", "/api/invites/people", &Value::Null);
    assert!(people["people"].as_array().unwrap().iter().any(|p| p == "alice"), "{people}");

    // bob joins alice's session, as himself (his sign-in name), and alice joins the same one.
    let (st, jb) = s.join("bob", "area=town&in=alice");
    assert_eq!(st, 200, "{jb}");
    assert_eq!(jb["by"], "Bob B", "a participant's name is their sign-in name");
    let (st, ja) = s.join("alice", "area=town");
    assert_eq!(st, 200, "{ja}");
    assert_eq!(ja["session"], jb["session"], "one session: alice's");
    let names: Vec<&str> = ja["presence"]["participants"].as_array().unwrap().iter().map(|p| p["by"].as_str().unwrap()).collect();
    assert_eq!(names, ["Bob B", "Alice B"]);
    let (pa, pb) = (ja["pid"].as_str().unwrap(), jb["pid"].as_str().unwrap());
    assert_eq!(cmd(&s, "bob", "town", "&in=alice", pb, "b1").0, 200);
    assert_eq!(cmd(&s, "alice", "town", "", pa, "a1").0, 200);
    // bob's own pid used without `in` names his own workspace, which has no such session.
    assert_eq!(cmd(&s, "bob", "town", "", pb, "b2").0, 409);
    // What the editor reads of the area, and the game's content as himself.
    assert_eq!(s.send("bob", "GET", "/api/area?name=town&in=alice", b"").0, 200);
    assert_eq!(s.send("bob", "GET", "/api/session/snapshot?area=town&in=alice", b"").0, 200);
    let (st, _, me) = s.send("bob", "GET", "/api/me?in=alice", b"");
    assert!(st == 200 && me.contains(r#""user":"bob""#), "{me}");

    // Every other route of alice's workspace is refused, and changes nothing.
    let forbidden: [(&str, &str); 26] = [
        ("GET", "/api/areas"),
        ("PUT", "/api/save?name=town"),
        ("DELETE", "/api/area?name=town&base=none"),
        ("POST", "/api/export/job?name=town&tiles=3"),
        ("POST", "/api/check?name=town"),
        ("POST", "/api/publish?name=town"),
        ("POST", "/api/package?name=town"),
        ("GET", "/api/package-download?name=town"),
        ("POST", "/api/version?name=town"),
        ("POST", "/api/reimport?name=town"),
        ("POST", "/api/import?upload=x.mod&area=a&name=b"),
        ("POST", "/api/pick-texture?name=town&x=1&y=1"),
        ("PUT", "/api/underlay?name=town"),
        ("GET", "/api/scripts"),
        ("POST", "/api/script-save?name=x"),
        ("GET", "/api/new-blueprint?ext=utc&resref=x"),
        ("GET", "/api/uploads"),
        ("POST", "/api/upload?file=x.mod"),
        ("GET", "/api/canvases"),
        ("GET", "/api/links?module=town"),
        ("GET", "/api/area?name=other"),
        ("POST", "/api/session/join?area=other"),
        ("GET", "/api/session?area=other"),
        ("GET", "/api/invites"),
        ("POST", "/api/invites?area=town&user=carol"),
        ("POST", "/api/invites/revoke?area=town&user=bob"),
    ];
    for (method, target) in forbidden {
        let sep = if target.contains('?') { '&' } else { '?' };
        let (st, _, b) = s.send("bob", method, &format!("{target}{sep}in=alice"), br#"{"name":"town","tiles":3,"heights":"AAAA"}"#);
        assert_eq!(st, 403, "{method} {target}: {b}");
        assert!(b.contains("error"), "{b}");
    }
    assert_eq!(std::fs::read(&town).unwrap(), before, "nothing reached town.json but the session");
    assert!(!s.data().join("workspaces/bob/exports").exists(), "nothing landed in bob's own workspace either");

    // carol, never invited: refused everything about town, and has none of her own.
    for (method, target) in [
        ("GET", "/api/session?area=town&in=alice"),
        ("POST", "/api/session/join?area=town&in=alice"),
        ("GET", "/api/session/snapshot?area=town&in=alice"),
        ("GET", "/api/area?name=town&in=alice"),
        ("GET", "/api/import/town?in=alice"),
        ("GET", "/api/me?in=alice"),
        ("POST", &format!("/api/session/command?area=town&pid={pb}&in=alice")),
    ] {
        let (st, _, b) = s.send("carol", method, target, b"{}");
        assert_eq!(st, 403, "{method} {target}: {b}");
        assert!(b.contains("aren't invited"), "{b}");
    }
    assert_eq!(s.send("carol", "GET", "/api/area?name=town", b"").0, 404, "her own workspace has no town");

    // The log has the invite, the joins and the refusals.
    let log = s.audit();
    let has = |action: &str, ok: bool| log.iter().any(|e| e["action"] == action && e["ok"] == ok);
    assert!(has("invite", true) && has("invite", false) && has("join", true) && has("shared", false), "{log:?}");
    let refusal = log.iter().find(|e| e["action"] == "shared" && e["user"] == "carol").expect("carol's refusal");
    assert!(refusal["detail"].as_str().unwrap().contains("alice's workspace"), "{refusal}");
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn revoking_takes_the_invitee_out_of_the_live_session_at_once() {
    let s = Server::start("revoke");
    s.save("alice", "town");
    assert_eq!(s.invite("alice", "area=town&user=bob").0, 200);
    let (_, ja) = s.join("alice", "area=town");
    let (_, jb) = s.join("bob", "area=town&in=alice");
    let (pa, pb, session) = (ja["pid"].as_str().unwrap(), jb["pid"].as_str().unwrap(), ja["session"].as_str().unwrap());
    let mut ea = s.events("alice", &format!("area=town&pid={pa}&session={session}&after=0"));
    let mut eb = s.events("bob", &format!("area=town&pid={pb}&session={session}&after=0&in=alice"));
    assert!(ea.next_named("hello", SEC).is_some() && eb.next_named("hello", SEC).is_some());
    let (st, v) = s.json("alice", "POST", "/api/invites/revoke?area=town&user=bob", &Value::Null);
    assert_eq!((st, v["ended"].as_u64(), v["removed"].as_u64()), (200, Some(1), Some(1)), "{v}");
    let why = eb.next_named("removed", Duration::from_secs(3)).expect("bob is told at once");
    assert!(why["why"].as_str().unwrap().contains("revoked your invite"), "{why}");
    // The stream is over: not even a ping comes after (its connection closes at tiny_http's idle timeout, as any stream's end).
    assert_eq!(eb.next(Duration::from_secs(7)).map(|e| e.0), None, "nothing more on bob's stream");
    // alice sees him go; his next command is refused, and says his invite lapsed.
    let p = ea.next_named("presence", SEC).unwrap();
    assert_eq!(p["participants"].as_array().unwrap().len(), 1, "{p}");
    let (st, v) = cmd(&s, "bob", "town", "&in=alice", pb, "b1");
    assert_eq!((st, v["ended"].as_bool()), (403, Some(true)), "{v}");
    assert!(v["error"].as_str().unwrap().contains("revoked"), "{v}");
    assert_eq!(s.join("bob", "area=town&in=alice").0, 403);
    assert_eq!(s.json("bob", "GET", "/api/invites/shared", &Value::Null).1["shared"], json!([]));
    assert!(s.audit().iter().any(|e| e["action"] == "uninvite" && e["ok"] == true));
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn an_invite_that_runs_out_mid_session_lets_the_invitee_go_within_a_ping() {
    let s = Server::start("expiry");
    s.save("alice", "town");
    assert_eq!(s.invite("alice", "area=town&user=bob&hours=1").0, 200);
    let (_, jb) = s.join("bob", "area=town&in=alice");
    let (pb, session) = (jb["pid"].as_str().unwrap(), jb["session"].as_str().unwrap());
    let mut eb = s.events("bob", &format!("area=town&pid={pb}&session={session}&after=0&in=alice"));
    assert!(eb.next_named("hello", SEC).is_some());
    // The hour is up in two seconds (a hand edit, as a clock would get there).
    let file = s.data().join("invites.json");
    let mut list: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    list[0]["expires_at"] = (now + 2).into();
    // (Written whole and renamed into place, as the server writes it: one read mid-write would find the file empty.)
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(&list).unwrap()).unwrap();
    std::fs::rename(&tmp, &file).unwrap();
    let t = Instant::now();
    let why = eb.next_named("removed", Duration::from_secs(15)).expect("bob is let go");
    assert!(t.elapsed() < Duration::from_secs(9), "within a ping after it ended: {:?}", t.elapsed());
    assert!(why["why"].as_str().unwrap().contains("has ended"), "{why}");
    let (st, v) = cmd(&s, "bob", "town", "&in=alice", pb, "b1");
    assert_eq!((st, v["ended"].as_bool()), (403, Some(true)), "{v}");
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn invites_outlive_a_restart_and_a_damaged_file_stops_the_server() {
    let s = Server::start("restart");
    s.save("alice", "town");
    assert_eq!(s.invite("alice", "area=town&user=bob").0, 200);
    let s = s.restart();
    assert_eq!(s.join("bob", "area=town&in=alice").0, 200, "the invite is still there");
    let file = s.data().join("invites.json");
    std::fs::write(&file, b"[{\"owner\":").unwrap();
    let root = s.root.clone();
    let mut s = s;
    let _ = s.child.kill();
    let _ = s.child.wait();
    std::mem::forget(s);
    let out = command(&root).output().unwrap();
    assert!(!out.status.success(), "a damaged invites.json stops the server");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("invites.json"), "{err}");
    assert_eq!(std::fs::read(&file).unwrap(), b"[{\"owner\":", "never written over");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn an_area_built_from_an_existing_one_needs_the_owners_assignment_or_an_admins_invite() {
    let s = Server::start("assigned");
    s.save("alice", "chs");
    // alice's chs is her import of the module's `chess`.
    let import = s.data().join("workspaces/alice/exports/chs.import");
    std::fs::create_dir_all(&import).unwrap();
    std::fs::write(import.join("source.json"), r#"{"area":"chess"}"#).unwrap();
    let assignments = s.data().join("assignments.json");
    let assign = |revoked: Option<u64>| {
        let rows = json!([{ "user": "alice", "area": "chess", "granted_by": "root", "granted_at": 1, "revoked_at": revoked }]);
        std::fs::write(&assignments, rows.to_string()).unwrap();
    };
    let (st, v) = s.invite("alice", "area=chs&user=bob");
    assert_eq!(st, 400, "no assignment of chess, so nothing to invite to: {v}");
    assign(None);
    assert_eq!(s.invite("alice", "area=chs&user=bob").0, 200);
    assert_eq!(s.join("bob", "area=chs&in=alice").0, 200);
    assert_eq!(s.send("bob", "GET", "/api/originals?name=chs&in=alice", b"").0, 200);
    // alice's assignment ends: so does what bob may do there.
    assign(Some(2));
    let (st, v) = s.json("bob", "GET", "/api/session?area=chs&in=alice", &Value::Null);
    assert_eq!((st, v["ended"].as_bool()), (403, Some(true)), "{v}");
    assert!(v["error"].as_str().unwrap().contains("assignment of chess has ended"), "{v}");
    // An admin's invite stands for the assignment (an admin may assign the area outright), from a read-only view too.
    let (st, _, b) = s.send("root", "POST", "/api/view-as?user=alice", b"");
    assert_eq!(st, 200, "{b}");
    let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    write!(
        c,
        "POST /api/invites?area=chs&user=carol&owner=alice HTTP/1.1\r\nHost: landscaper.test\r\nX-Landscaper: 1\r\n\
         X-Forwarded-User: root\r\nCookie: ls_as=alice\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    )
    .unwrap();
    let mut out = String::new();
    let _ = c.read_to_string(&mut out);
    assert!(out.starts_with("HTTP/1.1 200"), "{out}");
    assert_eq!(s.join("carol", "area=chs&in=alice").0, 200, "the admin's invite needs no assignment of alice's");
    assert_eq!(s.join("bob", "area=chs&in=alice").0, 403, "alice's own invite still needs hers");
}

#[test]
#[ignore = "upstream replay/invite protocol deliberately inactive in Finux; see docs/DESIGN-shared-editing.md"]
fn deleting_the_area_ends_its_invites() {
    let s = Server::start("delete");
    s.save("alice", "town");
    assert_eq!(s.invite("alice", "area=town&user=bob").0, 200);
    // (The version the editor holds: the one on disk.)
    let (_, head, _) = s.send("alice", "GET", "/api/area?name=town", b"");
    let version = head.lines().find_map(|l| l.strip_prefix("x-landscaper-version: ")).unwrap().trim().to_string();
    let (st, _, b) = s.send("alice", "DELETE", &format!("/api/area?name=town&base={version}"), b"");
    assert_eq!(st, 200, "{b}");
    assert_eq!(s.json("bob", "GET", "/api/invites/shared", &Value::Null).1["shared"], json!([]));
    // A new town is another area: the old invite doesn't reach it.
    s.save("alice", "town");
    assert_eq!(s.join("bob", "area=town&in=alice").0, 403);
}
