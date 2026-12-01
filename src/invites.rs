// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Who may edit which area of someone else's workspace, live, on a team server (docs/TEAM-SERVER.md "Invites").
//!
//! An invite is one row: the owner, one of their areas, the team user invited, who invited them (the owner, or an admin) and
//! when, when it ends (if it does), and when and by whom it was revoked. It is kept in `invites.json` beside
//! `assignments.json` and treated the same way: replaced atomically on every change, and a file that is there but doesn't parse
//! is an error everywhere (a team server doesn't start with one): read as empty, the next invite would write it back with one
//! row, and every revoke would be lost. What an invite lets its user do is decided in one place, `serve/invites.rs` `scope`.

use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::assignments::now;
use crate::paint;

/// One invite: `user` may edit `owner`'s area `area` in `owner`'s workspace, through its live session only.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Invite {
    /// Whose workspace (their sign-in name, lower case).
    pub owner: String,
    /// The area's name in it.
    pub area: String,
    /// Who is invited (their sign-in name, lower case).
    pub user: String,
    /// Who invited them: the owner, or an admin.
    pub by: String,
    /// Whether whoever invited them was an admin then: an admin's invite stands for the assignment the area may need
    /// (serve/invites.rs `scope`).
    #[serde(default)]
    pub by_admin: bool,
    /// When (Unix seconds).
    pub at: u64,
    /// When it ends (Unix seconds); None: when revoked.
    #[serde(default)]
    pub expires_at: Option<u64>,
    /// When it was revoked, and by whom; kept, so the history stays.
    #[serde(default)]
    pub revoked_at: Option<u64>,
    #[serde(default)]
    pub revoked_by: Option<String>,
}

impl Invite {
    /// Whether it still lets its user in at `t` (Unix seconds).
    pub fn active_at(&self, t: u64) -> bool {
        self.revoked_at.is_none() && self.expires_at.is_none_or(|e| t < e)
    }
}

/// The longest an invite may run: a year, in hours. Without an end it runs until revoked.
pub const MAX_HOURS: u64 = 8_760;

/// Serialises changes (the file is read, changed and written back whole).
static LOCK: Mutex<()> = Mutex::new(());

fn path() -> PathBuf {
    paint::data_dir().join("invites.json")
}

fn read() -> Result<Vec<Invite>> {
    crate::records::read(&path())
}

fn write(list: &[Invite]) -> Result<()> {
    crate::atomic::write(&path(), &serde_json::to_vec_pretty(list)?)
}

/// Whether `invites.json` reads (upstream team-server startup validation).
/// Finux defers the upstream invitation protocol; see docs/DESIGN-shared-editing.md.
#[expect(dead_code, reason = "upstream invitation startup validation is deliberately inactive in Finux")]
pub fn check() -> Result<()> {
    read().map(drop).with_context(|| path().display().to_string())
}

/// Every invite ever made (revoked and ended ones included), oldest first.
pub fn all() -> Result<Vec<Invite>> {
    let _g = LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    read()
}

/// The invites that let `user` into `owner`'s workspace now, one per area.
pub fn active(owner: &str, user: &str) -> Result<Vec<Invite>> {
    let t = now();
    Ok(all()?.into_iter().filter(|i| i.owner == owner && i.user == user && i.active_at(t)).collect())
}

/// The invites that let `user` into anyone's workspace now ("shared with me").
pub fn shared_with(user: &str) -> Result<Vec<Invite>> {
    let t = now();
    Ok(all()?.into_iter().filter(|i| i.user == user && i.active_at(t)).collect())
}

/// When an invite made at `t` for `hours` hours ends (None, or 0 hours: it doesn't).
fn expiry(t: u64, hours: Option<u64>) -> Result<Option<u64>> {
    let Some(h) = hours.filter(|h| *h > 0) else { return Ok(None) };
    anyhow::ensure!(h <= MAX_HOURS, "an invite runs 1 to {MAX_HOURS} hours, or with no end: not {h}");
    Ok(Some(t + h * 3_600))
}

/// Invites `user` to `owner`'s area `area` (for `hours` hours if given). An active invite of the same three is renewed instead
/// of adding another row.
pub fn grant(owner: &str, area: &str, user: &str, by: &str, by_admin: bool, hours: Option<u64>) -> Result<Invite> {
    let _g = LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut list = read()?;
    let t = now();
    let expires_at = expiry(t, hours)?;
    if let Some(i) = list.iter_mut().find(|i| i.owner == owner && i.area == area && i.user == user && i.active_at(t)) {
        i.expires_at = expires_at;
        i.by_admin |= by_admin;
        let out = i.clone();
        write(&list)?;
        return Ok(out);
    }
    let i = Invite {
        owner: owner.into(),
        area: area.into(),
        user: user.into(),
        by: by.into(),
        by_admin,
        at: t,
        expires_at,
        revoked_at: None,
        revoked_by: None,
    };
    list.push(i.clone());
    write(&list)?;
    Ok(i)
}

/// Revokes the active invites of `owner`'s area `area`: `user`'s, or everyone's when None (the area was deleted, or another
/// area took its name). How many it ended.
pub fn revoke(owner: &str, area: &str, user: Option<&str>, by: &str) -> Result<usize> {
    let _g = LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut list = read()?;
    let t = now();
    let mut n = 0;
    for i in list.iter_mut().filter(|i| i.owner == owner && i.area == area && user.is_none_or(|u| i.user == u) && i.active_at(t)) {
        i.revoked_at = Some(t);
        i.revoked_by = Some(by.into());
        n += 1;
    }
    if n > 0 {
        write(&list)?;
    }
    Ok(n)
}

/// Why `user` is no longer invited to `owner`'s area `area`, or None while they are: what a live session tells them as it
/// lets them go. A file that doesn't read lets nobody in.
pub fn lapsed(owner: &str, area: &str, user: &str) -> Option<String> {
    let list = match all() {
        Ok(l) => l,
        Err(e) => return Some(format!("{e:#}")),
    };
    let t = now();
    let mine: Vec<&Invite> = list.iter().filter(|i| i.owner == owner && i.area == area && i.user == user).collect();
    if mine.iter().any(|i| i.active_at(t)) {
        return None;
    }
    Some(match mine.last() {
        Some(i) if i.revoked_at.is_some() => {
            format!("{} revoked your invite to edit {owner}'s {area}", i.revoked_by.as_deref().unwrap_or(owner))
        }
        Some(_) => format!("your invite to edit {owner}'s {area} has ended"),
        None => format!("you aren't invited to edit {owner}'s {area}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(expires: Option<u64>, revoked: Option<u64>) -> Invite {
        Invite {
            owner: "a".into(),
            area: "town".into(),
            user: "b".into(),
            by: "a".into(),
            by_admin: false,
            at: 100,
            expires_at: expires,
            revoked_at: revoked,
            revoked_by: None,
        }
    }

    #[test]
    fn an_invite_counts_until_it_ends_or_is_revoked() {
        assert!(row(None, None).active_at(1_000_000));
        assert!(row(Some(500), None).active_at(499));
        assert!(!row(Some(500), None).active_at(500));
        assert!(!row(None, Some(200)).active_at(300));
    }

    #[test]
    fn an_invites_hours_are_bounded() {
        let t = 1_795_023_409;
        assert_eq!(expiry(t, None).unwrap(), None);
        assert_eq!(expiry(t, Some(0)).unwrap(), None);
        assert_eq!(expiry(t, Some(2)).unwrap(), Some(t + 7_200));
        assert_eq!(expiry(t, Some(MAX_HOURS)).unwrap(), Some(t + MAX_HOURS * 3_600));
        for h in [MAX_HOURS + 1, u64::MAX] {
            assert!(expiry(t, Some(h)).is_err(), "{h}");
        }
    }

    #[test]
    fn an_older_file_without_the_later_fields_still_reads() {
        let v: Vec<Invite> = serde_json::from_str(r#"[{"owner":"a","area":"town","user":"b","by":"a","at":1}]"#).unwrap();
        assert!(v[0].active_at(2) && !v[0].by_admin);
    }
}
