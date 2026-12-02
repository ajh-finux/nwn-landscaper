// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Report a problem on a team server: the editor's report goes to the team's reports hub privately, through the engine, which
//! holds the hub's key (the page never sees it). `LANDSCAPER_REPORTS_URL` is the hub's address, `LANDSCAPER_REPORTS_KEY` the key
//! it takes as `Authorization: Bearer`, and `LANDSCAPER_REPORTS_PAGE` (optional) where a report can be followed, with `{id}` for
//! its number. The hub takes `POST {url}/api/v1/reports` as Layonara's does (docs/TEAM-SERVER.md, "Reports").

use std::time::Duration;

use serde_json::{Value, json};

/// The setting with the hub's address.
pub const URL: &str = "LANDSCAPER_REPORTS_URL";
/// The setting with the hub's key.
pub const KEY: &str = "LANDSCAPER_REPORTS_KEY";
/// The setting with the page of a report, `{id}` standing for its number.
pub const PAGE: &str = "LANDSCAPER_REPORTS_PAGE";
/// The setting naming the proxy header that carries the signed-in account's id, sent as the reporter so the report shows
/// among theirs on the hub's site. Only for a header the proxy always sets itself (`X-authentik-uid`).
pub const ACCOUNT_HEADER: &str = "LANDSCAPER_ACCOUNT_HEADER";

/// What a report says it came through, and the hub's area for it.
pub const SOURCE: &str = "forge";
const AREA: &str = "landscaper";

/// The longest request body taken (bytes): the text and the context below, with room for JSON's escapes.
pub const MAX_BODY: usize = 64 * 1024;
const MAX_TITLE: usize = 200;
/// The editor's own limit on the text (problem.js `MAX_TEXT`).
const MAX_TEXT: usize = 8000;
const MAX_FIELD: usize = 120;
const MAX_ERRORS: usize = 10;
const MAX_ERROR: usize = 300;
const MAX_ACCOUNT: usize = 200;
const TIMEOUT: Duration = Duration::from_secs(15);

/// The hub's address (no trailing `/`) and key, if both are set.
pub fn config() -> Option<(String, String)> {
    config_from(&crate::config::setting)
}

fn config_from(get: &dyn Fn(&str) -> Option<String>) -> Option<(String, String)> {
    let set = |k: &str| get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    Some((set(URL)?.trim_end_matches('/').to_string(), set(KEY)?))
}

/// What a report needs that it lacks, said as the editor shows it.
pub const NOT_SET_UP: &str =
    "Reports aren't set up on this server yet (LANDSCAPER_REPORTS_URL and LANDSCAPER_REPORTS_KEY): tell your team in its usual place.";

/// `s` with control characters other than new lines and tabs taken out, trimmed, and at most `max` characters.
fn clean(s: &str, max: usize) -> String {
    let s: String = s.replace("\r\n", "\n").chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\t').collect();
    s.trim().chars().take(max).collect()
}

fn one_line(v: &Value, max: usize) -> Option<String> {
    v.as_str().map(|s| clean(&s.replace(['\n', '\t'], " "), max)).filter(|s| !s.is_empty())
}

/// The hub's report from the editor's `body` (`{ title, text, context: { editor, platform, browser, errors, area_name } }`), with
/// every field capped, the engine's version its own, and `user` (the signed-in name) in the private context. `account`: the
/// reporter's account id from the proxy. An error says what is wrong with `body`.
pub fn hub_report(body: &[u8], user: &str, account: Option<&str>) -> Result<Value, String> {
    let v: Value = serde_json::from_slice(body).map_err(|_| "the report isn't JSON".to_string())?;
    let title = one_line(&v["title"], MAX_TITLE).ok_or("give the report a title")?;
    let text = v["text"].as_str().map_or_default(|t| clean(t, MAX_TEXT));
    let c = &v["context"];
    let mut context = serde_json::Map::new();
    for key in ["editor", "platform", "browser", "area_name"] {
        if let Some(s) = one_line(&c[key], MAX_FIELD) {
            context.insert(key.into(), s.into());
        }
    }
    context.insert("engine".into(), crate::version::text().into());
    let errors: Vec<String> =
        c["errors"].as_array().into_iter().flatten().filter_map(|e| one_line(e, MAX_ERROR)).take(MAX_ERRORS).collect();
    if !errors.is_empty() {
        context.insert("errors".into(), errors.into());
    }
    context.insert("user".into(), user.into());
    Ok(json!({
        "type": "bug",
        "area": AREA,
        "title": title,
        "text": text,
        "source": SOURCE,
        "reporter_account": account.and_then(account_id),
        "private_context": context,
    }))
}

/// `sent` as an account id: one token of printable ASCII, else none.
fn account_id(sent: &str) -> Option<String> {
    let s = sent.trim();
    (!s.is_empty() && s.len() <= MAX_ACCOUNT && s.bytes().all(|b| b.is_ascii_graphic())).then(|| s.to_string())
}

/// A report the hub took: its number and where to follow it.
#[derive(Debug, PartialEq)]
pub struct Sent {
    pub id: u64,
    pub url: Option<String>,
}

/// Why the hub didn't take a report: the status the engine answers with and what to say.
#[derive(Debug, PartialEq)]
pub struct Failed {
    pub status: u16,
    pub why: String,
}

fn failed(status: u16, why: impl Into<String>) -> Failed {
    Failed { status, why: why.into() }
}

/// Sends `report` to the hub at `url` with `key`; `page` is [`PAGE`].
pub fn send(url: &str, key: &str, page: Option<&str>, report: &Value) -> Result<Sent, Failed> {
    let r = ureq::post(&format!("{url}/api/v1/reports")).set("Authorization", &format!("Bearer {key}")).timeout(TIMEOUT).send_json(report);
    let answer = match r {
        Ok(r) => r.into_json::<Value>().map_err(|_| failed(502, "the reports hub's answer wasn't readable: try again later"))?,
        Err(ureq::Error::Status(code @ (401 | 403), _)) => {
            return Err(failed(
                502,
                format!("the reports hub refused this server's key ({code}): an admin must check LANDSCAPER_REPORTS_KEY"),
            ));
        }
        Err(ureq::Error::Status(code, r)) => {
            // (The hub's own words for what a person can fix: its 4xx `detail`s, as www shows them. Not a 422's, which list fields.)
            let detail = r.into_json::<Value>().ok().and_then(|v| one_line(&v["detail"], 300));
            return Err(match detail {
                Some(d) if code < 500 && code != 422 => failed(if code == 429 { 429 } else { 502 }, d),
                _ => failed(502, format!("the reports hub refused the report ({code}): try again later")),
            });
        }
        Err(ureq::Error::Transport(_)) => return Err(failed(502, "the reports hub did not answer: try again in a moment")),
    };
    let id = answer["id"].as_u64().ok_or_else(|| failed(502, "the reports hub's answer had no report number"))?;
    let url = page.map(str::trim).filter(|p| p.contains("{id}")).map(|p| p.replace("{id}", &id.to_string()));
    Ok(Sent { id, url })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn needs_both_settings() {
        let get = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| (*v).to_string())
        };
        assert_eq!(config_from(&get(&[(URL, "http://hub/"), (KEY, "k")])), Some(("http://hub".into(), "k".into())));
        assert_eq!(config_from(&get(&[(URL, "http://hub")])), None);
        assert_eq!(config_from(&get(&[(URL, " "), (KEY, "k")])), None);
    }

    #[test]
    fn a_report_is_capped_and_carries_the_engines_version_and_the_user() {
        let long = "x".repeat(20_000);
        let errors: Vec<String> = (0..30).map(|i| format!("Error {i}: {}", "e".repeat(500))).collect();
        let body = json!({
            "title": format!("Paint\nbreaks\u{7}{long}"),
            "text": format!("What happened:\r\n{long}"),
            "context": { "editor": "0.10.1", "engine": "9.9.9 (said by the page)", "platform": "Linux, Chrome", "browser": 5,
                         "errors": errors, "area_name": "town", "extra": "dropped" },
            "reporter_account": "someone-else",
        });
        let r = hub_report(&serde_json::to_vec(&body).unwrap(), "alice", Some("ab12")).unwrap();
        assert_eq!((r["type"].as_str(), r["area"].as_str(), r["source"].as_str()), (Some("bug"), Some("landscaper"), Some("forge")));
        assert!(r["title"].as_str().unwrap().starts_with("Paint breaks"));
        assert_eq!(r["title"].as_str().unwrap().chars().count(), MAX_TITLE);
        assert_eq!(r["text"].as_str().unwrap().chars().count(), MAX_TEXT);
        assert!(!r["text"].as_str().unwrap().contains('\r'));
        assert_eq!(r["reporter_account"], "ab12");
        let c = &r["private_context"];
        assert_eq!(c["engine"], crate::version::text());
        assert_eq!((c["editor"].as_str(), c["user"].as_str(), c["area_name"].as_str()), (Some("0.10.1"), Some("alice"), Some("town")));
        assert!(c.get("browser").is_none() && c.get("extra").is_none());
        let errors = c["errors"].as_array().unwrap();
        assert_eq!(errors.len(), MAX_ERRORS);
        assert!(errors.iter().all(|e| e.as_str().unwrap().chars().count() == MAX_ERROR));
    }

    #[test]
    fn a_report_needs_a_title_and_a_clean_account() {
        assert_eq!(hub_report(br#"{"title":"  ","text":"t"}"#, "a", None), Err("give the report a title".into()));
        assert!(hub_report(b"not json", "a", None).is_err());
        let r = hub_report(br#"{"title":"t"}"#, "a", Some("has space")).unwrap();
        assert!(r["reporter_account"].is_null() && r["text"] == "");
        assert!(hub_report(br#"{"title":"t"}"#, "a", Some(&"a".repeat(201))).unwrap()["reporter_account"].is_null());
    }

    /// A stand-in hub on a free port that answers one request with `status` and `body`, and hands back what it was sent:
    /// (path, Authorization header, body).
    fn hub(status: u16, body: &'static str) -> (String, mpsc::Receiver<(String, String, Value)>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.server_addr().to_ip().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut req = server.recv().unwrap();
            let auth = req.headers().iter().find(|h| h.field.equiv("Authorization")).map_or_default(|h| h.value.to_string());
            let mut sent = String::new();
            req.as_reader().read_to_string(&mut sent).unwrap();
            tx.send((req.url().to_string(), auth, serde_json::from_str(&sent).unwrap_or(Value::Null))).unwrap();
            let _ = req.respond(tiny_http::Response::from_string(body).with_status_code(status));
        });
        (url, rx)
    }

    #[test]
    fn sends_to_the_hub_with_its_key_and_links_the_page() {
        let (url, rx) = hub(200, r#"{"id": 42, "title": "t"}"#);
        let report = hub_report(br#"{"title":"t","text":"x"}"#, "alice", None).unwrap();
        let sent = send(&url, "the-key", Some("https://www.example.org/feedback/{id}"), &report).unwrap();
        assert_eq!(sent, Sent { id: 42, url: Some("https://www.example.org/feedback/42".into()) });
        let (path, auth, body) = rx.recv().unwrap();
        assert_eq!((path.as_str(), auth.as_str()), ("/api/v1/reports", "Bearer the-key"));
        assert_eq!(body, report);
        // Without a page, or with one that has no `{id}`: the number alone.
        let (url, _rx) = hub(200, r#"{"id": 7}"#);
        assert_eq!(send(&url, "k", Some("https://x/"), &report).unwrap(), Sent { id: 7, url: None });
    }

    #[test]
    fn says_why_the_hub_refused() {
        let report = hub_report(br#"{"title":"t"}"#, "a", None).unwrap();
        let (url, _rx) = hub(429, r#"{"detail":"You have filed a lot of reports in the last hour."}"#);
        assert_eq!(send(&url, "k", None, &report), Err(failed(429, "You have filed a lot of reports in the last hour.")));
        let (url, _rx) = hub(400, r#"{"detail":"Unknown area: 'landscaper'."}"#);
        assert_eq!(send(&url, "k", None, &report), Err(failed(502, "Unknown area: 'landscaper'.")));
        let (url, _rx) = hub(401, r#"{"detail":"Invalid API key"}"#);
        let e = send(&url, "k", None, &report).unwrap_err();
        assert!(e.status == 502 && e.why.contains("LANDSCAPER_REPORTS_KEY") && !e.why.contains("Bearer"));
        let (url, _rx) = hub(500, "oops");
        assert_eq!(send(&url, "k", None, &report).unwrap_err().why, "the reports hub refused the report (500): try again later");
        let (url, _rx) = hub(422, r#"{"detail":[{"loc":["body","title"]}]}"#);
        assert_eq!(send(&url, "k", None, &report).unwrap_err().why, "the reports hub refused the report (422): try again later");
        // Nothing listening.
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert_eq!(
            send(&format!("http://{free}"), "k", None, &report).unwrap_err().why,
            "the reports hub did not answer: try again in a moment"
        );
    }
}
