// SPDX-FileCopyrightText: Copyright (C) 2026 Finux contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read-only projection of the workspace's existing area files. No journal,
//! import, publication or native-module discovery takes place here.
use super::{NO_COPY, guard_assignment, imports_in, list_areas, load_area};
use crate::serve::{Answer, json_response, refuse, response_header};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn workspace() -> String {
    crate::workspace::user().unwrap_or_else(|| "local".into())
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn file_digest(path: &std::path::Path) -> Option<String> {
    std::fs::read(path).ok().map(|b| digest(&b))
}

/// The recorded production resref takes precedence; uploaded modules record
/// their native resref separately, without claiming a production assignment.
fn native_area_resref(metadata: &Value) -> Option<&str> {
    metadata["area"].as_str().filter(|s| !s.is_empty()).or_else(|| metadata["upload"]["area"].as_str().filter(|s| !s.is_empty()))
}

/// Only retained resources are evidence. The original module revision and
/// in-game changes are not available from the import record.
fn native(name: &str) -> Value {
    let dir = crate::paint::import_dir(name);
    let record = std::fs::read(dir.join("source.json")).ok();
    let metadata: Value = record.as_deref().and_then(|b| serde_json::from_slice(b).ok()).unwrap_or_default();
    let are = file_digest(&dir.join("area.are"));
    let git = file_digest(&dir.join("area.git"));
    if record.is_none() && are.is_none() && git.is_none() {
        return Value::Null;
    }
    json!({
        "sourceTool": "landscaper-import",
        "areaResref": native_area_resref(&metadata),
        "importedAt": metadata["at"].as_u64(),
        "recordSha256": record.as_deref().map(digest),
        "areSha256": are, "gitSha256": git,
        "haksSha256": file_digest(&dir.join("haks.json")),
        "tlkSha256": file_digest(&dir.join("tlk.txt")),
        "moduleSha256": null,
    })
}

fn row(scope: &str, name: &str, bytes: &[u8], version: &str, doc: &Value, native: Value) -> Value {
    let created = doc["created"].as_str().filter(|s| !s.is_empty());
    let mut tags = Vec::new();
    let mut links = Vec::new();
    for t in doc["things"].as_array().into_iter().flatten() {
        let kind = t["kind"].as_str().unwrap_or("");
        if matches!(kind, "door" | "waypoint") {
            if let Some(tag) = t["tag"].as_str().filter(|s| !s.is_empty()) {
                tags.push(json!({"kind": kind, "tag": tag}));
            }
        }
        if matches!(kind, "door" | "trigger") {
            let flags = t["fields"]["LinkedToFlags"].as_u64();
            if let Some(tag) = t["fields"]["LinkedTo"].as_str().filter(|s| !s.is_empty()) {
                let destination = match flags {
                    Some(1) => "door",
                    Some(2) => "waypoint",
                    _ => continue,
                };
                links.push(json!({"kind": destination, "tag": tag, "fromTag": t["tag"]}));
            }
        }
    }
    for e in doc["entrances"].as_array().into_iter().flatten() {
        let tag = e["id"].as_u64().filter(|id| *id > 0).map(|id| format!("{name}_ent{id}"));
        if let Some(tag) = &tag {
            tags.push(json!({"kind": "door", "tag": tag}));
        }
        if let Some(link) = e["link"].as_str().filter(|s| !s.is_empty()) {
            links.push(json!({"kind": "door", "tag": link, "fromTag": tag}));
        }
    }
    let document = digest(bytes);
    // Include native provenance as well as the exact document served to Open.
    // Export-only documents have no working-copy token; their bytes still
    // have a meaningful fingerprint, unlike the literal token "none".
    let revision = digest(json!([scope, name, document, version, native]).to_string().as_bytes());
    json!({
        "id": json!([scope, name, created]).to_string(),
        "name": name, "created": created, "identityKind": if created.is_some() {"created"} else {"legacy-name"},
        "module": doc["module"].as_str().unwrap_or(name),
        "tiles": doc["tiles"], "tilesY": doc["tilesY"].as_u64().or(doc["tiles"].as_u64()),
        "kind": doc["kind"].as_str().unwrap_or("surface"),
        "layout": null,
        "sourceTool": "landscaper",
        "sourceKind": if version != NO_COPY {"saved-project"} else if doc["imported"].as_bool() == Some(true) {"import-projection"} else {"export-projection"},
        "documentSha256": document, "workingVersion": version, "revision": revision,
        "nativeSnapshot": native, "inGameReconciliation": "unknown",
        "tags": tags, "links": links,
    })
}

fn document(name: &str) -> Result<(Vec<u8>, String, Value)> {
    let (bytes, version) = load_area(name)?;
    let doc: Value = serde_json::from_slice(&bytes)?;
    ensure!(doc["name"].as_str() == Some(name), "area identity mismatch");
    ensure!(doc["heights"].is_string(), "area terrain unavailable");
    Ok((bytes, version, doc))
}

fn check_references(name: &str, doc: &Value) -> Result<()> {
    let palette = doc["palette"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>();
    guard_assignment(name, &imports_in(&palette, doc))
}

pub(super) fn list() -> Value {
    // Imports and exports write several related files. Read them in their
    // existing job order; saves replace the working JSON atomically.
    let _job = crate::serve::job();
    let scope = workspace();
    let mut areas = Vec::new();
    let mut unavailable = 0;
    for a in list_areas()["areas"].as_array().into_iter().flatten() {
        let Some(name) = a["name"].as_str() else { continue };
        if !super::area_name_ok(name) || guard_assignment(name, &[]).is_err() {
            continue;
        }
        let Ok((bytes, version, doc)) = document(name) else {
            unavailable += 1;
            continue;
        };
        if check_references(name, &doc).is_err() {
            continue;
        }
        areas.push(row(&scope, name, &bytes, &version, &doc, native(name)));
    }
    areas.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    json!({"schema": "landscaper-module-catalog/v1", "workspace": scope,
        "catalogToolVersion": env!("CARGO_PKG_VERSION"), "areas": areas, "unavailable": unavailable})
}

/// Recheck authorization, workspace and revision on the same bytes returned to
/// Open; a stale card must never silently open a replacement of that map.
pub(super) fn open(name: &str, scope: &str, revision: &str) -> Answer {
    if scope != workspace() || !super::area_name_ok(name) || guard_assignment(name, &[]).is_err() {
        return refuse(403, "catalog workspace or area is not allowed");
    }
    let _job = crate::serve::job();
    let Ok((bytes, version, doc)) = document(name) else {
        return refuse(404, "catalog area is unavailable; refresh overview");
    };
    if check_references(name, &doc).is_err() {
        return refuse(403, "catalog area is not allowed");
    }
    let current = row(scope, name, &bytes, &version, &doc, native(name));
    if current["revision"].as_str() != Some(revision) {
        return refuse(409, "catalog revision changed; refresh overview");
    }
    tiny_http::Response::from_data(bytes)
        .with_header(response_header("Content-Type", "application/json"))
        .with_header(response_header("X-Landscaper-Version", version.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_identity_from_production_and_uploaded_import_records() {
        for (record, expected) in [
            (json!({"area":"native_town"}), Some("native_town")),
            (json!({"area":"","upload":{"file":"example.mod","area":"example_area"}}), Some("example_area")),
            (json!({"area":"native_town","upload":{"area":"other"}}), Some("native_town")),
            (json!({"upload":{"area":"native_mine"}}), Some("native_mine")),
            (json!({"area":"","upload":{"file":"example.mod"}}), None),
            (json!({"area":"","upload":{"area":""}}), None),
            (json!({"area":null,"upload":{"area":42}}), None),
            (json!({}), None),
        ] {
            assert_eq!(native_area_resref(&record), expected, "{record}");
        }
    }

    #[test]
    fn identities_revisions_and_explicit_links() {
        let a = json!({"name":"town","created":"a1","module":"world","tiles":3,
            "things":[{"kind":"trigger","tag":"exit","fields":{"LinkedTo":"arrive","LinkedToFlags":2}},
                      {"kind":"door","tag":"unlinked","fields":{"LinkedTo":"not-active","LinkedToFlags":0}}],
            "entrances":[{"id":7,"link":"mine_ent2"}]});
        let b = json!({"name":"mine","created":"b1","module":"world","tiles":4,
            "things":[{"kind":"waypoint","tag":"arrive"}],"entrances":[{"id":2}]});
        let make = |scope, name, doc: &Value, ver, source| row(scope, name, doc.to_string().as_bytes(), ver, doc, source);
        let first = make("alice", "town", &a, "123", Value::Null);
        let second = make("alice", "mine", &b, NO_COPY, Value::Null);
        assert_ne!(first["id"], second["id"]);
        assert_eq!(first["links"].as_array().unwrap().len(), 2);
        assert_eq!(second["tags"][1]["tag"], "mine_ent2");
        assert!(first["layout"].is_null());
        assert_eq!(second["sourceKind"], "export-projection");
        assert_eq!(second["documentSha256"].as_str().unwrap().len(), 64);
        assert_eq!(first["inGameReconciliation"], "unknown");
        let mut changed = a.clone();
        changed["tiles"] = json!(4);
        let later = make("alice", "town", &changed, "456", Value::Null);
        assert_eq!(first["id"], later["id"]);
        assert_ne!(first["revision"], later["revision"]);
        changed["created"] = json!("a2");
        assert_ne!(first["id"], make("alice", "town", &changed, "456", Value::Null)["id"]);
        assert_ne!(first["id"], make("bob", "town", &a, "123", Value::Null)["id"]);
        assert_ne!(first["revision"], make("alice", "town", &a, "123", json!({"areSha256":"other"}))["revision"]);
    }
}
