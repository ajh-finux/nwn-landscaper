// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! The editor's haks on a builder's own machine ([`crate::haks`]):
//!
//! - `GET /api/haks`: `{ haks, missing, fixed, checkout, offered }`; `POST /api/haks` with `{"haks": [...]}` keeps a new list
//!   (first highest) and answers the same, or `{"error"}` with 409 where it can't be set here, 400 for a bad name.
//! - `GET /api/haks/modules`: `{ modules: [{ file, from }] }`, the `.mod` files in the user folder's `modules/` and the uploads.
//! - `GET /api/haks/module?file=&from=`: that module's `{ file, haks, missing }`.
//!
//! A team server doesn't know them: its review service gives the haks.

use tiny_http::Method;

use super::{Answer, Ask, fail, json_response, read_body, refuse};

/// Answers the hak routes; `None` for any other request, and on a team server.
pub(super) fn route(cx: &mut Ask<'_>) -> Option<Answer> {
    if !cx.path.starts_with("/api/haks") || crate::workspace::team() {
        return None;
    }
    Some(match (&cx.method, cx.path) {
        (Method::Get, "/api/haks") => json_response(200, &crate::haks::state()),
        (Method::Post, "/api/haks") => {
            let body = match read_body(cx.req, 64 * 1024) {
                Ok(b) => b,
                Err(refused) => return Some(refused),
            };
            let Some(list) = list_of(&body) else { return Some(refuse(400, "send {\"haks\": [names, first highest]}")) };
            match crate::haks::set(&list) {
                Ok(()) => {
                    crate::audit::log("haks", None, true, &list.join(", "));
                    json_response(200, &crate::haks::state())
                }
                Err(e) if !crate::haks::offered() || crate::config::haks_fixed().is_some() => fail(409, &e),
                Err(e) => fail(400, &e),
            }
        }
        (Method::Get, "/api/haks/modules") => json_response(200, &serde_json::json!({ "modules": crate::haks::modules() })),
        (Method::Get, "/api/haks/module") => match crate::haks::of_module(&cx.query.text("file"), &cx.query.text("from")) {
            Ok(v) => json_response(200, &v),
            Err(e) => fail(404, &e),
        },
        _ => refuse(405, "GET or POST /api/haks; GET /api/haks/modules, /api/haks/module"),
    })
}

/// The names of `{"haks": [...]}`; None for anything else.
fn list_of(body: &[u8]) -> Option<Vec<String>> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    v["haks"].as_array()?.iter().map(|h| h.as_str().map(str::to_string)).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_list_is_an_array_of_names() {
        assert_eq!(super::list_of(br#"{"haks":["a","My Cacti"]}"#), Some(vec!["a".to_string(), "My Cacti".to_string()]));
        assert_eq!(super::list_of(br#"{"haks":[]}"#), Some(Vec::new()));
        assert_eq!(super::list_of(br#"{"haks":"a,b"}"#), None);
        assert_eq!(super::list_of(br#"{"haks":[1]}"#), None);
        assert_eq!(super::list_of(b"nope"), None);
    }
}
