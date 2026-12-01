// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Invites on a team server: the owner of an area (or an admin) lets named team users edit it live in the owner's workspace
//! (docs/TEAM-SERVER.md "Invites", the records in `crate::invites`).
//!
//! An invitee's editor sends `in=<owner>` with every request it makes for the shared area. [`guest_request`] is the one place
//! such a request is checked, before any route sees it: it may reach only the area's live session and what the editor reads to
//! show that area (the area, its underlay, its import's pictures, originals and standing models, and those of the imports it
//! uses), each for an area an active invite names; and the game's own content, which it reads as the invitee themselves. Any
//! other route (another area, the area list, save, delete, export, check, publish, package, scripts, blueprints, uploads) is
//! refused, so is everything once the invite is revoked or has ended, and everything from someone never invited.
//!
//! - `GET /api/invites?area=&owner=`: the invites of an owner's areas (an admin: anyone's, or all).
//! - `POST /api/invites?area=&user=[&hours=][&owner=]`: invites `user` (renews an active invite).
//! - `POST /api/invites/revoke?area=&user=[&owner=]`: revokes, and removes them from the area's live session at once.
//! - `GET /api/invites/shared`: the invites that let me into someone's workspace ("Shared with me").
//! - `GET /api/invites/people`: the team users there are (those with a workspace), to pick from.

use anyhow::{Context, Result};
use tiny_http::Method;

use super::query::{Query, area_name_ok, percent_decode};
use super::{Answer, Ask, fail, json_response, refuse};
use crate::invites::Invite;
use crate::workspace::{Identity, clean_user, workspaces_dir};

/// Where an invitee's request runs, once [`guest_request`] has let it through.
#[derive(Debug, PartialEq)]
pub(super) enum Guest {
    /// In the owner's workspace (whose name this is): a route of the shared area.
    Owner(String),
    /// As the invitee in their own: a route that reads only the game's content, never a workspace's areas.
    Own,
}

/// What a request an invitee's editor sends would reach.
#[derive(Clone, Debug, PartialEq)]
enum Reach {
    /// The game's own content, the texture library, the editor's files: answered as the invitee themselves.
    Own,
    /// One area of the owner's: its live session, the area itself, its underlay.
    Area(String),
    /// What an import made, by the import's name: its picture, ground patches, originals and standing models. The shared area's
    /// own, or one its paint or objects use.
    Import(String),
}

/// The routes an invitee's editor reads as itself: none reads a workspace's areas (the game's content, the texture library,
/// skies, the particle pack, previews the review service bakes). Anything not here or in [`reach`] is refused.
const OWN_ROUTES: [&str; 16] = [
    "/api/me",
    "/api/things-meta",
    "/api/blueprints",
    "/api/blueprint-contents",
    "/api/blueprint-fields",
    "/api/blueprint-model",
    "/api/area-lists",
    "/api/placeables",
    "/api/placeable-groups",
    "/api/particles",
    "/api/door-appearances",
    "/api/skies",
    "/api/textures/packs",
    "/api/textures/starter",
    "/api/preview/item",
    "/api/preview/creature",
];
const OWN_PREFIXES: [&str; 5] = ["/api/model/", "/api/texture/", "/api/sky-picture/", "/api/preview-icon/", "/api/preview-file/"];

/// What `method path?query` would reach for an invitee, or None when an invite never reaches it.
fn reach(method: &Method, path: &str, query: &Query<'_>) -> Option<Reach> {
    // The live session takes the methods its own route answers (it refuses the others).
    if path == "/api/session" || path.starts_with("/api/session/") {
        return Some(Reach::Area(query.text("area")));
    }
    if *method != Method::Get && *method != Method::Head {
        return None;
    }
    if let Some(rest) = path.strip_prefix("/api/model/") {
        let name = percent_decode(rest).to_ascii_lowercase();
        if let Some(import) = name.strip_prefix(crate::paint::IMPORT) {
            return Some(Reach::Import(import.split(':').next().unwrap_or_default().to_string()));
        }
    }
    let picture = |p: &str| percent_decode(p).split('/').next().unwrap_or_default().to_string();
    Some(match path {
        "/api/area" | "/api/underlay" => Reach::Area(query.text("name")),
        "/api/originals" => Reach::Import(query.text("name")),
        p if p.starts_with("/api/import/") => Reach::Import(picture(&p["/api/import/".len()..])),
        p if p.starts_with("/api/import-file/") => Reach::Import(picture(&p["/api/import-file/".len()..])),
        p if OWN_ROUTES.contains(&p) || OWN_PREFIXES.iter().any(|x| p.starts_with(x)) => Reach::Own,
        // The editor's own files and the texture library (no `in` is needed for them, but one is harmless).
        p if !p.starts_with("/api/") => Reach::Own,
        _ => return None,
    })
}

/// Why an invitee's request is refused: the answer's status, its words, the area it was about, and whether their invite has
/// lapsed (the editor then stops sharing and says so, rather than taking one change back).
#[derive(Debug, PartialEq)]
struct Refusal {
    status: u16,
    why: String,
    area: Option<String>,
    ended: bool,
}

fn refusal(status: u16, why: String, area: Option<&str>, ended: bool) -> Refusal {
    Refusal { status, why, area: area.map(str::to_string), ended }
}

/// The decision for one request of `user`'s in `owner`'s workspace that would reach `reach` (None: nothing an invite reaches):
/// `invites` are their invites from `owner` that are active now, `uses(area)` the imports area `area` uses, `stands(invite)`
/// whether the invite still stands against the assignments the area needs, and `lapsed(area)` why an invite of `area` no
/// longer counts, if it ever did. Nothing here reads a file, so every rule is tested as it is.
fn decide(
    owner: &str,
    reach: Option<Reach>,
    invites: &[Invite],
    uses: &dyn Fn(&str) -> Vec<String>,
    stands: &dyn Fn(&Invite) -> Result<(), String>,
    lapsed: &dyn Fn(&str) -> Option<String>,
) -> Result<Guest, Refusal> {
    let areas: Vec<&str> = invites.iter().map(|i| i.area.as_str()).collect();
    let Some(reach) = reach else {
        return Err(if areas.is_empty() {
            refusal(403, format!("you aren't invited to anything of {owner}'s"), None, false)
        } else {
            refusal(
                403,
                format!(
                    "refused: an invite lets you edit {owner}'s {} live, and reaches nothing else of {owner}'s (no other area, no \
                     export, check, publish, save or delete): nothing was changed",
                    areas.join(", ")
                ),
                None,
                false,
            )
        });
    };
    let invite = match &reach {
        Reach::Own => {
            return if areas.is_empty() {
                Err(refusal(403, format!("you aren't invited to anything of {owner}'s"), None, false))
            } else {
                Ok(Guest::Own)
            };
        }
        Reach::Area(a) => invites.iter().find(|i| i.area == *a),
        Reach::Import(n) => invites.iter().find(|i| i.area == *n).or_else(|| invites.iter().find(|i| uses(&i.area).iter().any(|u| u == n))),
    };
    let named = match &reach {
        Reach::Area(a) | Reach::Import(a) => a.as_str(),
        Reach::Own => "",
    };
    let Some(invite) = invite else {
        return Err(match (&reach, lapsed(named)) {
            (Reach::Area(_), Some(why)) if !why.starts_with("you aren't") => refusal(403, why, Some(named), true),
            _ => refusal(403, format!("you aren't invited to edit {owner}'s {named}"), Some(named), false),
        });
    };
    stands(invite).map_err(|why| refusal(403, why, Some(&invite.area), true))?;
    Ok(Guest::Owner(owner.to_string()))
}

/// Checks a request that names another user's workspace (`in=<owner>`): `Ok(None)` when it names none (or the sender's own),
/// `Ok(Some(..))` with where it runs when an invite lets it through, and otherwise the refusal to answer (logged). Called for
/// every request on a team server before any route; see the module's comment for what it lets through, and
/// docs/TEAM-SERVER.md "Invites" for why.
pub(super) fn guest_request(me: &Identity, method: &Method, path: &str, query: &Query<'_>) -> Result<Option<Guest>, Answer> {
    if !crate::workspace::team() {
        return Ok(None);
    }
    let Some(sent) = query.nonempty("in") else { return Ok(None) };
    let Some(owner) = clean_user(&sent) else { return Err(refuse(400, "in: not a user name")) };
    if owner == me.user {
        return Ok(None);
    }
    // (Who is acting, for the log lines below; answer_request sets it again.)
    crate::workspace::set_acting(&me.user, false);
    let invites = match crate::invites::active(&owner, &me.user) {
        Ok(i) => i,
        Err(e) => return Err(fail(500, &e)),
    };
    let reach = reach(method, path, query);
    let decided =
        decide(&owner, reach, &invites, &|area| uses(&owner, area), &|invite| stands(invite, &uses(&owner, &invite.area)), &|area| {
            crate::invites::lapsed(&owner, area, &me.user)
        });
    match decided {
        Ok(g) => Ok(Some(g)),
        Err(r) => {
            crate::audit::log_limited(
                &format!("{}|{owner}|{path}", me.user),
                "shared",
                r.area.as_deref(),
                false,
                &format!("in {owner}'s workspace: {method} {path}: {}", r.why),
            );
            let mut body = serde_json::json!({ "error": r.why });
            if r.ended {
                body["ended"] = true.into();
            }
            Err(json_response(r.status, &body))
        }
    }
}

/// The imports `owner`'s area `area` uses (its paint and objects, `@import:<name>`), read from its working copy, else its
/// export's header. None when it has neither.
fn uses(owner: &str, area: &str) -> Vec<String> {
    #[derive(serde::Deserialize)]
    struct Uses {
        #[serde(default)]
        palette: Vec<serde_json::Value>,
        #[serde(default)]
        objects: serde_json::Value,
    }
    if !area_name_ok(area) {
        return Vec::new();
    }
    let root = workspaces_dir().join(owner);
    let file = [root.join(format!("areas/{area}.json")), root.join(format!("exports/{area}.json"))]
        .into_iter()
        .find_map(|p| crate::atomic::read(&p).ok());
    let Some(u) = file.and_then(|d| serde_json::from_slice::<Uses>(&d).ok()) else { return Vec::new() };
    let palette: Vec<String> = u.palette.iter().filter_map(|p| p.as_str().map(str::to_string)).collect();
    super::areas::imports_in(&palette, &serde_json::json!({ "objects": u.objects }))
}

/// Whether `invite` still stands against the assignments its area needs: built from an existing area of the module (its own
/// import, or one it uses), it stands while the owner's assignment of that area does, or when an admin invited them (an admin
/// may assign the area outright).
fn stands(invite: &Invite, uses: &[String]) -> Result<(), String> {
    if invite.by_admin {
        return Ok(());
    }
    match unassigned(&invite.owner, &invite.area, uses)? {
        Some(area) => Err(format!("{}'s assignment of {area} has ended, and with it your invite to edit {}", invite.owner, invite.area)),
        None => Ok(()),
    }
}

/// The existing area of the module that `owner`'s area `area` (using the imports `uses`) is built from and `owner` no longer
/// holds an assignment of, if any. Reads the owner's import notes, so it runs with the owner's workspace as this thread's.
fn unassigned(owner: &str, area: &str, uses: &[String]) -> Result<Option<String>, String> {
    let mine = crate::workspace::user();
    crate::workspace::set_user(Some(owner.to_string()));
    let r = (|| -> Result<Option<String>, String> {
        for n in std::iter::once(area).chain(uses.iter().map(String::as_str)) {
            if let Some(production) = crate::import::recorded(n).map_err(|e| format!("{e:#}"))?
                && !crate::assignments::allows(owner, &production).map_err(|e| format!("{e:#}"))?
            {
                return Ok(Some(production));
            }
        }
        Ok(None)
    })();
    crate::workspace::set_user(mine);
    r
}

/// Answers the invite routes; `None` for any other request.
pub(super) fn route(cx: &mut Ask<'_>) -> Option<Answer> {
    if cx.path != "/api/invites" && !cx.path.starts_with("/api/invites/") {
        return None;
    }
    if !crate::workspace::team() {
        return Some(refuse(404, "invites are for a team server: on your own machine, Share live works for your own browsers"));
    }
    let (me, query) = (cx.me.clone(), cx.query);
    Some(match (&cx.method, cx.path) {
        (Method::Get, "/api/invites") => match whose(&me, &query) {
            Err(e) => fail(403, &e),
            Ok(owner) => match crate::invites::all() {
                Ok(all) => {
                    let area = query.nonempty("area");
                    let t = crate::assignments::now();
                    // (An admin who names nobody sees everyone's.)
                    let everyone = me.admin && query.nonempty("owner").is_none();
                    let rows: Vec<serde_json::Value> = all
                        .into_iter()
                        .filter(|i| (everyone || i.owner == owner) && area.as_ref().is_none_or(|a| i.area == *a))
                        .map(|i| row(&i, t))
                        .collect();
                    json_response(200, &serde_json::json!({ "invites": rows }))
                }
                Err(e) => fail(500, &e),
            },
        },
        (Method::Post, "/api/invites") => {
            let (area, user) = (query.text("area"), query.text("user").to_ascii_lowercase());
            match invite_request(&me, &query) {
                Ok((owner, i)) => {
                    let until = i.expires_at.map_or("no end".into(), |e| format!("until {e}"));
                    crate::audit::log("invite", Some(&area), true, &format!("{user} to {owner}'s {area} ({until})"));
                    json_response(200, &row(&i, crate::assignments::now()))
                }
                Err(e) => {
                    crate::audit::log("invite", Some(&area), false, &format!("{user}: {e:#}"));
                    fail(if e.downcast_ref::<NotYours>().is_some() { 403 } else { 400 }, &e)
                }
            }
        }
        (Method::Post, "/api/invites/revoke") => {
            let (area, user) = (query.text("area"), query.text("user").to_ascii_lowercase());
            match revoke_request(&me, &query) {
                Ok((owner, ended, removed)) => {
                    crate::audit::log(
                        "uninvite",
                        Some(&area),
                        true,
                        &format!("{user} from {owner}'s {area}: {ended} ended, {removed} removed from its live session"),
                    );
                    json_response(200, &serde_json::json!({ "ended": ended, "removed": removed }))
                }
                Err(e) => {
                    crate::audit::log("uninvite", Some(&area), false, &format!("{user}: {e:#}"));
                    fail(if e.downcast_ref::<NotYours>().is_some() { 403 } else { 400 }, &e)
                }
            }
        }
        (Method::Get, "/api/invites/shared") => match crate::invites::shared_with(&me.user) {
            Ok(list) => {
                let t = crate::assignments::now();
                let rows: Vec<serde_json::Value> = list
                    .iter()
                    .filter(|i| area_there(&i.owner, &i.area))
                    .map(|i| {
                        let mut v = row(i, t);
                        v["live"] = super::session::live_in(&i.owner, &i.area).into();
                        v
                    })
                    .collect();
                json_response(200, &serde_json::json!({ "shared": rows }))
            }
            Err(e) => fail(500, &e),
        },
        // The names only: who uses this server, to invite (an admin's /api/users says more).
        (Method::Get, "/api/invites/people") => json_response(
            200,
            &serde_json::json!({
                "people": crate::workspace::list_users().into_iter().map(|u| u.0).filter(|u| *u != me.user).collect::<Vec<_>>(),
            }),
        ),
        _ => refuse(405, "not a route of invites"),
    })
}

/// One invite as the routes answer it.
fn row(i: &Invite, t: u64) -> serde_json::Value {
    let mut v = serde_json::to_value(i).unwrap_or_default();
    v["active"] = i.active_at(t).into();
    v
}

/// Someone who may not invite to, or revoke, an area of another's workspace (403).
#[derive(Debug)]
struct NotYours;

impl std::fmt::Display for NotYours {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("only the area's owner or an admin may invite to it or revoke an invite")
    }
}

impl std::error::Error for NotYours {}

/// Whose areas a request of the invite routes is about: `owner=`, which only an admin may set to anyone but themselves.
fn whose(me: &Identity, query: &Query<'_>) -> Result<String> {
    match query.nonempty("owner") {
        None => Ok(me.user.clone()),
        Some(o) => {
            let o = clean_user(&o).context("owner: not a user name")?;
            if o != me.user && !me.admin {
                return Err(NotYours.into());
            }
            Ok(o)
        }
    }
}

/// Whether `owner`'s workspace has a single area called `area` (a working copy, an export or an import; not a canvas, which
/// can't be shared live).
fn area_there(owner: &str, area: &str) -> bool {
    let root = workspaces_dir().join(owner);
    area_name_ok(area)
        && (root.join(format!("areas/{area}.json")).exists()
            || root.join(format!("exports/{area}.json")).exists()
            || root.join(format!("exports/{area}.import")).exists())
}

/// Invites `user=` to `area=` of the owner's ([`whose`]), for `hours=` if given.
fn invite_request(me: &Identity, query: &Query<'_>) -> Result<(String, Invite)> {
    let owner = whose(me, query)?;
    let area = query.text("area");
    anyhow::ensure!(area_name_ok(&area), "which area? (1-9 lower case letters, digits or _)");
    let user = clean_user(&query.text("user")).context("whom? (a team user's sign-in name)")?;
    anyhow::ensure!(user != owner, "{user} owns {area}: they need no invite");
    anyhow::ensure!(
        !workspaces_dir().join(&owner).join("canvases").join(&area).exists(),
        "{area} is a canvas, which can't be shared live: only a single area can"
    );
    anyhow::ensure!(area_there(&owner, &area), "{owner} has no area called {area}");
    // (A `hours` that isn't a whole number is refused: read as no end, it would give the area for good.)
    let hours = query
        .nonempty("hours")
        .map(|h| h.trim().parse::<u64>().with_context(|| format!("hours: {h:?} isn't a whole number of hours")))
        .transpose()?;
    // The owner can't invite to more than they hold: an area built from an existing one needs their assignment of it.
    if !me.admin
        && let Some(production) = unassigned(&owner, &area, &uses(&owner, &area)).map_err(anyhow::Error::msg)?
    {
        anyhow::bail!("{area} is built from {production}, which isn't assigned to you (any more): ask an admin");
    }
    let i = crate::invites::grant(&owner, &area, &user, &me.user, me.admin, hours)?;
    Ok((owner, i))
}

/// Revokes `user=`'s invite to `area=` of the owner's ([`whose`]) and removes them from the area's live session. Returns the
/// owner, how many invites it ended and how many of the user's editors it removed.
fn revoke_request(me: &Identity, query: &Query<'_>) -> Result<(String, usize, usize)> {
    let owner = whose(me, query)?;
    let area = query.text("area");
    anyhow::ensure!(area_name_ok(&area), "which area?");
    let user = clean_user(&query.text("user")).context("whom?")?;
    let ended = crate::invites::revoke(&owner, &area, Some(&user), &me.user)?;
    let why = format!("{} revoked your invite to edit {owner}'s {area}", me.user);
    let removed = super::session::remove_user(&owner, &area, &user, &why);
    Ok((owner, ended, removed))
}

/// Ends every invite of area `name` of this request's workspace, and removes the invitees from its live session: the area was
/// deleted, or another area took its name, and an invite is to the area, not to whatever has its name next.
pub(super) fn end_area(name: &str) {
    let Some(owner) = crate::workspace::user().filter(|_| crate::workspace::team()) else { return };
    let ended: Vec<String> = crate::invites::all()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| i.owner == owner && i.area == name && i.active_at(crate::assignments::now()))
        .map(|i| i.user)
        .collect();
    if ended.is_empty() {
        return;
    }
    if let Err(e) = crate::invites::revoke(&owner, name, None, &crate::workspace::acting_user()) {
        eprintln!("ending the invites of {owner}'s {name}: {e:#}");
        return;
    }
    for u in &ended {
        super::session::remove_user(&owner, name, u, &format!("{owner}'s {name} was deleted or replaced: your invite to it ended"));
    }
    crate::audit::log("uninvite", Some(name), true, &format!("{} ({name} deleted or replaced)", ended.join(", ")));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invite(area: &str) -> Invite {
        Invite {
            owner: "alice".into(),
            area: area.into(),
            user: "bob".into(),
            by: "alice".into(),
            by_admin: false,
            at: 1,
            expires_at: None,
            revoked_at: None,
            revoked_by: None,
        }
    }

    fn get(path_query: &str) -> Option<Reach> {
        let (path, query) = path_query.split_once('?').unwrap_or((path_query, ""));
        reach(&Method::Get, path, &Query::new(query))
    }

    fn post(path_query: &str) -> Option<Reach> {
        let (path, query) = path_query.split_once('?').unwrap_or((path_query, ""));
        reach(&Method::Post, path, &Query::new(query))
    }

    /// The decision for bob, invited to alice's `town` (which uses the import `bay1`), on `r`.
    fn bob(r: Option<Reach>) -> Result<Guest, Refusal> {
        let uses = |a: &str| if a == "town" { vec!["town".to_string(), "bay1".to_string()] } else { Vec::new() };
        decide("alice", r, &[invite("town")], &uses, &|_| Ok(()), &|_| None)
    }

    #[test]
    fn an_invitee_reaches_the_areas_session_and_what_the_editor_reads_of_it() {
        for r in [
            get("/api/session?area=town"),
            post("/api/session/join?area=town"),
            post("/api/session/command?area=town&pid=p1"),
            post("/api/session/report?area=town&pid=p1"),
            reach(&Method::Put, "/api/session/snapshot", &Query::new("area=town&pid=p1&seq=2")),
            get("/api/session/events?area=town&pid=p1"),
            get("/api/area?name=town"),
            get("/api/underlay?name=town"),
            get("/api/originals?name=town"),
            get("/api/import/town"),
            get("/api/import/bay1"),
            get("/api/import-file/bay1/decal_x.png"),
            get("/api/model/@import:bay1:0302_0"),
            get("/api/model/%40import%3Abay1%3A0302_0"),
        ] {
            assert_eq!(bob(r.clone()), Ok(Guest::Owner("alice".into())), "{r:?}");
        }
        for r in [
            get("/api/me"),
            get("/api/texture/tdm01_grass"),
            get("/api/model/plc_boulder"),
            get("/api/blueprints?kind=creature"),
            get("/js/app.js"),
        ] {
            assert_eq!(bob(r.clone()), Ok(Guest::Own), "{r:?} is answered as bob, in bob's workspace");
        }
    }

    #[test]
    fn an_invitee_is_refused_every_other_route_of_the_owners_workspace() {
        let forbidden = [
            get("/api/areas"),
            post("/api/save?name=town"),
            reach(&Method::Put, "/api/save", &Query::new("name=town")),
            reach(&Method::Delete, "/api/area", &Query::new("name=town")),
            post("/api/export/job?name=town"),
            post("/api/check?name=town"),
            post("/api/publish?name=town"),
            post("/api/package?name=town"),
            get("/api/package-download?name=town"),
            post("/api/version?name=town"),
            post("/api/reimport?name=town"),
            post("/api/import?area=x&name=y"),
            post("/api/pick-texture?name=town&x=1&y=1"),
            reach(&Method::Put, "/api/underlay", &Query::new("name=town")),
            reach(&Method::Delete, "/api/underlay", &Query::new("name=town")),
            get("/api/scripts"),
            get("/api/script?name=x"),
            post("/api/script-save?name=x"),
            get("/api/new-blueprint?ext=utc&resref=x"),
            post("/api/new-blueprint-edit"),
            get("/api/uploads"),
            post("/api/upload?file=x.mod"),
            get("/api/canvases"),
            get("/api/canvas?name=town"),
            get("/api/links?module=x"),
            get("/api/doors?module=x"),
            get("/api/waypoints?area=x"),
            get("/api/invites"),
            post("/api/invites?area=town&user=carol"),
            get("/api/users"),
            get("/api/audit"),
            post("/api/view-as?user=alice"),
            get("/api/dev-trial"),
            post("/api/textures/packs/install?id=x"),
            get("/api/haks"),
        ];
        for r in forbidden {
            let e = bob(r.clone()).unwrap_err();
            assert_eq!((e.status, e.ended), (403, false), "{r:?}");
            assert!(e.why.starts_with("refused: an invite lets you edit alice's town live"), "{r:?}: {}", e.why);
        }
        // Another area of alice's, or an import town doesn't use.
        for r in
            [get("/api/session?area=other"), post("/api/session/join?area=other"), get("/api/area?name=other"), get("/api/import/bay2")]
        {
            let e = bob(r.clone()).unwrap_err();
            assert_eq!(e.status, 403, "{r:?}");
            assert!(e.why.contains("aren't invited"), "{r:?}: {}", e.why);
        }
    }

    #[test]
    fn someone_never_invited_is_refused_everything() {
        let none = |r: Option<Reach>| decide("alice", r, &[], &|_| Vec::new(), &|_| Ok(()), &|_| None);
        for r in [
            get("/api/session?area=town"),
            post("/api/session/join?area=town"),
            get("/api/area?name=town"),
            get("/api/me"),
            get("/api/import/town"),
            get("/api/areas"),
        ] {
            let e = none(r.clone()).unwrap_err();
            assert_eq!((e.status, e.ended), (403, false), "{r:?}");
            assert!(e.why.contains("aren't invited"), "{r:?}: {}", e.why);
        }
    }

    #[test]
    fn a_lapsed_invite_says_so_and_an_ended_assignment_ends_it() {
        let lapsed = |_: &str| Some("alice revoked your invite to edit alice's town".to_string());
        let e = decide("alice", get("/api/session/join?area=town"), &[], &|_| Vec::new(), &|_| Ok(()), &lapsed).unwrap_err();
        assert_eq!((e.status, e.ended, e.why.as_str()), (403, true, "alice revoked your invite to edit alice's town"));
        let ended = |_: &Invite| Err("alice's assignment of bay has ended, and with it your invite to edit town".to_string());
        let e = decide("alice", get("/api/import/bay1"), &[invite("town")], &|_| vec!["bay1".into()], &ended, &|_| None).unwrap_err();
        assert_eq!((e.status, e.ended), (403, true));
        assert!(e.why.contains("assignment of bay has ended"), "{}", e.why);
    }
}
