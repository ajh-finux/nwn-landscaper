// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! An area's underlay: a picture the editor lays under the ground to trace over (a battlemat, a scanned map), kept as
//! `areas/<name>.underlay` beside the working copy, so it is there on another computer and for an admin looking. Where it lies
//! (its place, size, turn, how see-through) is in the area's JSON; only the picture is here. Layered pictures use
//! areas/<name>.underlays/<encoded-id>.underlay. Native exports carry reference metadata, not the bytes.

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::Result;
use tiny_http::Method;

use super::areas::{area_exists, area_lock, guard_assignment};
use super::query::area_name_ok;
use super::{Answer, Ask, fail, json_response, read_body, refuse, response_header};
use crate::workspace::areas_dir;

/// Answers `/api/underlay`; `None` for any other request.
pub(super) fn route(cx: &mut Ask<'_>) -> Option<Answer> {
    if cx.path != "/api/underlay" {
        return None;
    }
    let name = cx.query.text("name");
    if !area_name_ok(&name) {
        return Some(refuse(400, &format!("bad area name {name:?}")));
    }
    if let Err(e) = guard_assignment(&name, &[]) {
        return Some(fail(403, &e));
    }
    let layer = cx.query.get("layer");
    let dir = areas_dir();
    let path = match asset_path(&dir, &name, layer.as_deref()) {
        Ok(path) => path,
        Err(e) => return Some(fail(400, &e)),
    };
    // Serialize picture changes with save/replace/delete of the owning area.
    let lock = area_lock(&dir.join(format!("{name}.json")));
    Some(match cx.method {
        Method::Get => {
            let _turn = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match crate::atomic::read(&path) {
                Ok(picture) => match kind(&picture) {
                    Some(mime) => tiny_http::Response::from_data(picture)
                        .with_header(response_header("Content-Type", mime))
                        .with_header(response_header("Cache-Control", "no-store")),
                    None => refuse(500, &format!("{name}'s underlay isn't a picture")),
                },
                Err(_) => refuse(404, &format!("{name} has no underlay")),
            }
        }
        Method::Put => {
            let body = match read_body(cx.req, super::body_max::UNDERLAY) {
                Ok(b) => b,
                Err(refused) => return Some(refused),
            };
            // Read the potentially slow upload before taking the per-area lock.
            let _turn = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            // The assignment may have ended during the upload.
            if let Err(e) = guard_assignment(&name, &[]) {
                return Some(fail(403, &e));
            }
            match save(&name, &path, &body) {
                Ok(()) => json_response(200, &serde_json::json!({ "saved": body.len() })),
                Err(e) if e.downcast_ref::<crate::quota::Full>().is_some() => fail(413, &e),
                Err(e) if e.downcast_ref::<NotPicture>().is_some() => fail(415, &e),
                Err(e) => fail(404, &e),
            }
        }
        Method::Delete => {
            let _turn = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Err(e) = std::fs::remove_file(&path)
                && layer.is_some()
                && e.kind() != std::io::ErrorKind::NotFound
            {
                return Some(fail(500, &e.into()));
            }
            crate::quota::forget();
            json_response(200, &serde_json::json!({ "removed": name }))
        }
        _ => refuse(405, "GET, PUT or DELETE"),
    })
}

/// The directory belongs to one area; the legacy image is deliberately outside it.
pub(super) fn layered_dir(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.underlays"))
}

/// Encode exact ASCII bytes in lowercase base32, without padding. Even on a
/// case-insensitive filesystem distinct IDs map to distinct names; 128 input
/// bytes produce at most 205 characters (well under the 255-byte filename limit).
fn image_filename(id: &str) -> String {
    const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut out = String::new();
    let mut bits = 0;
    let mut buf = 0u16;
    for b in id.bytes() {
        buf = (buf << 8) | u16::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buf >> bits) & 31) as usize] as char);
        }
        buf &= (1 << bits) - 1;
    }
    if bits != 0 {
        out.push(ALPHABET[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out.push_str(".underlay");
    out
}

pub(super) fn asset_path(dir: &Path, name: &str, layer: Option<&str>) -> Result<PathBuf> {
    anyhow::ensure!(area_name_ok(name), "bad area name");
    match layer {
        None => Ok(dir.join(format!("{name}.underlay"))),
        Some(id) => {
            anyhow::ensure!(crate::editor_area::layer_token(id), "bad underlay layer id");
            Ok(layered_dir(dir, name).join(image_filename(id)))
        }
    }
}

/// Read only an already-authorized reference in the captured host's area directory.
/// Keep the ordinary area lock, not the live-session lock, during filesystem I/O.
/// The server never creates symlinks through its underlay API; also refuse existing
/// links below the captured directory rather than following one into another area.
pub(super) fn read_shared_picture(dir: &Path, name: &str, layer: Option<&str>) -> Result<(Vec<u8>, &'static str)> {
    asset_path(dir, name, layer)?;
    let lock = area_lock(&dir.join(format!("{name}.json")));
    let _turn = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    read_picture_locked(dir, name, layer)
}

/// The same bounded read for a caller that already holds the owning area's
/// lock (the area-file writer snapshots the area and its picture together).
pub(super) fn read_picture_locked(dir: &Path, name: &str, layer: Option<&str>) -> Result<(Vec<u8>, &'static str)> {
    let path = asset_path(dir, name, layer)?;
    let root = std::fs::canonicalize(dir)?;
    let expected = asset_path(&root, name, layer)?;
    anyhow::ensure!(std::fs::canonicalize(&path)? == expected, "reference path is not in its expected location");
    // Refuse special files before opening, and bound reads even if a local file
    // exceeds the ordinary upload limit or changes size during the read.
    anyhow::ensure!(std::fs::metadata(&expected)?.is_file(), "reference is not a regular file");
    let max = super::body_max::UNDERLAY;
    let mut picture = Vec::new();
    crate::atomic::open(&expected)?.take(max as u64 + 1).read_to_end(&mut picture)?;
    anyhow::ensure!(picture.len() <= max, "reference exceeds the image limit");
    let mime = kind(&picture).ok_or_else(|| anyhow::anyhow!("reference is not a supported picture"))?;
    Ok((picture, mime))
}

/// A body that isn't one of the pictures a browser draws ([`kind`]), answered 415.
#[derive(Debug)]
struct NotPicture;

impl std::fmt::Display for NotPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "that isn't a PNG, JPEG, WebP, GIF or BMP picture")
    }
}

impl std::error::Error for NotPicture {}

/// The media type of picture `bytes`, from its first bytes: PNG, JPEG, WebP, GIF or BMP; `None` for anything else. It is
/// answered as that type, never as what the upload claimed, so a page or a script can't be stored and served as one.
pub(super) fn kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"BM") && bytes.len() >= 26 {
        Some("image/bmp")
    } else {
        None
    }
}

/// Keeps `picture` as area `name`'s underlay, written whole or not at all. The area must be saved first (its working copy, an
/// export or an import): an underlay of no area would be a file nothing removes.
fn save(name: &str, path: &Path, picture: &[u8]) -> Result<()> {
    if kind(picture).is_none() {
        return Err(NotPicture.into());
    }
    anyhow::ensure!(area_exists(name), "there is no area called {name}: save it first");
    std::fs::create_dir_all(path.parent().expect("underlay parent"))?;
    let before = std::fs::metadata(path).map_or(0, |m| m.len());
    crate::quota::room(name, (picture.len() as u64).saturating_sub(before))?;
    crate::atomic::write(path, picture)?;
    crate::quota::wrote((picture.len() as u64).saturating_sub(before));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_paths_are_bounded_distinct_and_never_interpret_tokens_as_paths() {
        let dir = Path::new("areas");
        let legacy = asset_path(dir, "test", None).unwrap();
        assert_eq!(legacy, dir.join("test.underlay"));
        let mut seen = std::collections::HashSet::new();
        for id in ["a", "A", "a.b", "a:b", "a-b", "a_b", ".", "..", &"x".repeat(128)] {
            let p = asset_path(dir, "test", Some(id)).unwrap();
            assert_eq!(p.parent(), Some(layered_dir(dir, "test").as_path()));
            assert_ne!(p, legacy);
            assert!(p.file_name().unwrap().len() <= 255);
            assert!(seen.insert(p));
        }
        for bad in ["", "../x", "a/b", "a\\b", "%2f", "a b", "é", &"x".repeat(129)] {
            assert!(asset_path(dir, "test", Some(bad)).is_err(), "{bad}");
        }
        assert!(asset_path(dir, "../x", Some("a")).is_err());
        assert_ne!(asset_path(dir, "test", Some("a")).unwrap(), asset_path(dir, "other", Some("a")).unwrap());
    }

    #[test]
    fn separate_picture_files_do_not_replace_or_delete_each_other() {
        let root = std::env::temp_dir().join(format!("ls-underlay-layers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(layered_dir(&root, "test")).unwrap();
        let legacy = asset_path(&root, "test", None).unwrap();
        let a = asset_path(&root, "test", Some("scan:A")).unwrap();
        let b = asset_path(&root, "test", Some("scan:a")).unwrap();
        for (p, bytes) in [(&legacy, &b"GIF89aold"[..]), (&a, &b"GIF89afirst"[..]), (&b, &b"GIF89asecond"[..])] {
            crate::atomic::write(p, bytes).unwrap();
            assert_eq!(crate::atomic::read(p).unwrap(), bytes);
        }
        crate::atomic::write(&a, b"GIF89aupdated").unwrap();
        std::fs::remove_file(&a).unwrap();
        assert!(!a.exists());
        assert_eq!(crate::atomic::read(&legacy).unwrap(), b"GIF89aold");
        assert_eq!(crate::atomic::read(&b).unwrap(), b"GIF89asecond");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn underlay_uses_the_existing_header_and_read_only_gate_and_upload_limit() {
        use super::super::{Gate, body_max, read_body_from, read_only_allows};
        let gate = Gate::new(8765, false, None);
        let path = "/api/underlay";
        for method in [Method::Get, Method::Put, Method::Delete] {
            let header = |name: &str| (name == "Host").then(|| "localhost:8765".to_string());
            assert!(gate.refuse(&method, path, &header).unwrap().contains("X-Landscaper"));
            let header = |name: &str| match name {
                "Host" => Some("localhost:8765".to_string()),
                "X-Landscaper" => Some("1".to_string()),
                _ => None,
            };
            assert!(gate.refuse(&method, path, &header).is_none());
            assert_eq!(read_only_allows(&method, path), method == Method::Get);
        }
        let mut body = std::io::empty();
        assert!(read_body_from(Some(body_max::UNDERLAY + 1), &mut body, body_max::UNDERLAY).is_err());
        // Magic rejection is before area existence or disk writes.
        let path = Path::new("no-write.invalid");
        assert!(save("test", path, b"<html>").unwrap_err().downcast_ref::<NotPicture>().is_some());
        // The decoded query, not just the raw URL, is checked before path formation.
        let q = super::super::query::Query::new("layer=..%2fother");
        assert!(asset_path(Path::new("areas"), "test", q.get("layer").as_deref()).is_err());
    }

    #[test]
    fn shared_picture_reads_are_bounded_and_refuse_non_images() {
        let root = std::env::temp_dir().join(format!("ls-shared-picture-{:032x}", fastrand::u128(..)));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let dir = root.join("areas");
        let path = asset_path(&dir, "test", Some("scan")).unwrap();
        crate::atomic::write(&path, b"GIF89aimage").unwrap();
        assert_eq!(read_shared_picture(&dir, "test", Some("scan")).unwrap(), (b"GIF89aimage".to_vec(), "image/gif"));
        assert!(read_shared_picture(&dir, "test", Some("missing")).is_err());
        assert!(read_shared_picture(&dir, "../test", Some("scan")).is_err());
        assert!(read_shared_picture(&dir, "test", Some("../scan")).is_err());
        crate::atomic::write(&path, b"<html>").unwrap();
        assert!(read_shared_picture(&dir, "test", Some("scan")).is_err());
        // A sparse file beyond the upload bound must not yield image bytes.
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(super::super::body_max::UNDERLAY as u64 + 1).unwrap();
        drop(file);
        assert!(read_shared_picture(&dir, "test", Some("scan")).is_err());
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(read_shared_picture(&dir, "test", Some("scan")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn shared_picture_reads_refuse_links_to_unrelated_files_and_directories() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("ls-shared-links-{:032x}", fastrand::u128(..)));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let dir = root.join("host/areas");
        let other = root.join("guest/areas");
        let real = asset_path(&other, "test", Some("scan")).unwrap();
        crate::atomic::write(&real, b"GIF89aunrelated").unwrap();
        let path = asset_path(&dir, "test", Some("scan")).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        symlink(&real, &path).unwrap();
        assert!(read_shared_picture(&dir, "test", Some("scan")).is_err());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(path.parent().unwrap()).unwrap();
        symlink(real.parent().unwrap(), path.parent().unwrap()).unwrap();
        assert!(read_shared_picture(&dir, "test", Some("scan")).is_err());
    }

    #[test]
    fn pictures_are_told_by_their_first_bytes() {
        assert_eq!(kind(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(kind(b"\xff\xd8\xff\xe0...."), Some("image/jpeg"));
        assert_eq!(kind(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(kind(b"GIF89a.."), Some("image/gif"));
        assert_eq!(kind(&[b"BM".as_slice(), &[0; 30]].concat()), Some("image/bmp"));
        for not in [&b"<html><script>"[..], b"%PDF-1.7", b"", b"BM", b"RIFF\0\0\0\0WAVE"] {
            assert_eq!(kind(not), None, "{not:?}");
        }
    }
}
