// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! An area's export settings change what its export builds (src/export_settings.rs): no scenery past the edge leaves the edge
//! models out of the hak, the ground picture size sets the baked pictures' size, and the report says what each was. Ignored by
//! default, as it needs the game's files: `NWN_ROOT=<the game> cargo test --test export_settings -- --ignored`. It works in
//! scratch folders.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Server {
    child: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(root: &Path) -> Server {
    let game = std::env::var_os("NWN_ROOT").expect("NWN_ROOT: this test needs the game's files");
    std::fs::create_dir_all(root.join("web")).unwrap();
    std::fs::write(root.join("web/index.html"), "<!doctype html><title>t</title>").unwrap();
    for d in ["home/hak", "home/modules", "xdg"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let child = Command::new(env!("CARGO_BIN_EXE_landscaper"))
        .args(["serve", "--port", &port.to_string(), "--web"])
        .arg(root.join("web"))
        .env("NWN_ROOT", game)
        .env("NWN_HOME", root.join("home"))
        .env("XDG_DATA_HOME", root.join("xdg"))
        .env("HOME", root)
        .env_remove("LANDSCAPER_MODULE_REPO")
        .env_remove("LS_NO_EDGE")
        .env_remove("LS_BAKE")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let server = Server { child, port };
    let started = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(started.elapsed() < Duration::from_secs(300), "the server didn't start");
        std::thread::sleep(Duration::from_millis(200));
    }
    server
}

/// Exports area `name` (3 by 3 tiles, rolling, in stripes of two textures, so every tile mixes textures and, baked, bakes a
/// picture) with export settings `settings`: its report.
fn export(s: &Server, name: &str, settings: serde_json::Value) -> serde_json::Value {
    let tiles = 3;
    let n = tiles * 16 + 1;
    let mut body: Vec<u8> = (0..n * n).flat_map(|k| (((k % n) as f32 * 0.21).sin() * 2.0 + 4.0).to_le_bytes()).collect();
    body.extend((0..n * n).map(|k| u8::from((k % n) / 5 % 2 == 1)));
    body.extend(serde_json::json!({ "palette": ["grassMedium", "dirt"], "export": settings }).to_string().into_bytes());
    let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(900))).unwrap();
    let host = format!("127.0.0.1:{}", s.port);
    write!(
        c,
        "POST /api/export?name={name}&tiles={tiles} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nX-Landscaper: 1\r\n\
         Connection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )
    .unwrap();
    c.write_all(&body).unwrap();
    let mut out = String::new();
    c.read_to_string(&mut out).unwrap();
    let (head, json) = out.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 200"), "{head}\n{json}");
    serde_json::from_str(json).unwrap()
}

/// The hak's files: name and size.
fn hak(root: &Path, name: &str) -> Vec<(String, u32)> {
    let bytes = std::fs::read(root.join(format!("home/hak/{name}.hak"))).unwrap();
    let erf = mg_erf::Erf::read(&bytes).unwrap();
    erf.entries.iter().map(|e| (e.filename(), e.size)).collect()
}

#[test]
#[ignore = "needs the game's files: NWN_ROOT=<the game> cargo test --test export_settings -- --ignored"]
fn each_export_setting_changes_what_the_export_builds_and_the_report_says_so() {
    let root: PathBuf = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("export_settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let s = start(&root);
    // The defaults: blended ground, the edge's models and table.
    let plain = export(&s, "esplain", serde_json::json!({}));
    assert_eq!(
        plain["export_settings"],
        serde_json::json!({ "ground": "blended", "download": "standard", "edge": "built", "tiles": "keep", "picture": 512, "switches": [] })
    );
    let files = hak(&root, "esplain");
    assert!(files.iter().any(|(f, _)| f == "esplain_edge.2da"), "{files:?}");
    let biggest =
        |files: &[(String, u32)]| files.iter().filter(|(f, _)| f.to_ascii_lowercase().ends_with(".dds")).map(|f| f.1).max().unwrap();
    // Baked: 512 px pictures.
    let baked = export(&s, "es512", serde_json::json!({ "ground": "baked" }));
    assert_eq!(baked["export_settings"]["ground"], "baked");
    let at512 = biggest(&hak(&root, "es512"));
    // No scenery past the edge: no edge table, no edge models.
    let none = export(&s, "esnone", serde_json::json!({ "edge": "none" }));
    assert_eq!(none["export_settings"]["edge"], "none");
    let files = hak(&root, "esnone");
    assert!(!files.iter().any(|(f, _)| f.contains("_edge")), "{files:?}");
    // Pictures at 256 and 1024 px: a quarter and four times the bytes (DXT with its mipmaps).
    let small = export(&s, "es256", serde_json::json!({ "ground": "baked", "picture": 256 }));
    assert_eq!(small["export_settings"]["picture"], 256);
    let big = export(&s, "es1024", serde_json::json!({ "ground": "baked", "picture": 1024 }));
    assert_eq!(big["export_settings"]["picture"], 1024);
    let (at256, at1024) = (biggest(&hak(&root, "es256")), biggest(&hak(&root, "es1024")));
    assert!(at256 * 3 < at512 && at512 * 3 < at1024, "{at256} {at512} {at1024}");
    // The export says how long it took.
    assert!(plain["seconds"].as_f64().is_some_and(|t| t > 0.0), "{plain}");
    drop(s);
    let _ = std::fs::remove_dir_all(&root);
}
