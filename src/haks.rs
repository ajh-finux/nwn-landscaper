// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! The module's haks as a builder sets them in the editor (Area, Module haks…) on their own machine: kept as `LANDSCAPER_HAKS`
//! in the settings file, so the Place and Scatter panels offer the haks' placeables and exports bake them without a variable.
//! `--haks` and the environment's `LANDSCAPER_HAKS` still win; a team server takes its review service's list and doesn't offer
//! this. A new list opens the game again ([`crate::models::reopen`]): no restart.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{Value, json};

/// Whether the builder may set the haks here: their own machine (no team server, no review service), with the game's files.
pub fn offered() -> bool {
    !crate::workspace::team() && crate::config::review_service().is_none() && crate::config::has_game()
}

/// The haks the editor reads the game with: `{ haks, missing, fixed, checkout, offered }`. `fixed` names what set them over the
/// editor's list (`--haks`, `LANDSCAPER_HAKS`), else null; `checkout` is true for `module` (the module checkout's list).
pub fn state() -> Value {
    let list = crate::models::editor_haks().list;
    json!({
        "missing": missing(&list),
        "haks": list,
        "fixed": crate::config::haks_fixed(),
        "checkout": crate::config::haks() == crate::config::Haks::Module,
        "offered": offered(),
    })
}

/// Keeps `haks` (first highest; none: the game's own) as the editor's list, and opens the game again with them.
pub fn set(haks: &[String]) -> Result<()> {
    anyhow::ensure!(offered(), "the haks are the team's here: the review service gives them");
    if let Some(by) = crate::config::haks_fixed() {
        anyhow::bail!("{by} sets the haks: leave it out to choose them in the editor");
    }
    let joined = value_of(haks)?;
    crate::config::save_settings(&[(crate::config::HAKS, (!joined.is_empty()).then_some(joined.as_str()))])?;
    crate::models::reopen();
    Ok(())
}

/// The setting's value for `haks`: their names joined by commas (a name may have a space in it, see
/// [`crate::config::haks_from`]). An error for a name that is no hak's file name or has a comma in it.
fn value_of(haks: &[String]) -> Result<String> {
    let mut names: Vec<&str> = Vec::new();
    for h in haks.iter().map(|h| h.trim()).filter(|h| !h.is_empty()) {
        let ok = mg_resman::is_file_name(h) && !h.contains(',');
        anyhow::ensure!(ok, "{h:?} isn't a hak's name (no folder, colon or comma in it)");
        names.push(h);
    }
    let joined = names.join(",");
    // (What the setting will read back: `.hak` dropped, a name twice kept once.)
    match crate::config::haks_from(Some(&joined)) {
        crate::config::Haks::List(list) => Ok(list.join(",")),
        crate::config::Haks::Unset => Ok(String::new()),
        crate::config::Haks::Module => anyhow::bail!("\"module\" isn't a hak's name here"),
    }
}

/// The haks of `list` not found where the game looks: the user folder's `hak/`, then the install's `data/hk/`.
pub fn missing(list: &[String]) -> Vec<String> {
    let (root, user) = crate::models::game_folders();
    let dirs: Vec<PathBuf> = user.map(|u| u.join("hak")).into_iter().chain(root.map(|r| r.join("data").join("hk"))).collect();
    missing_in(&dirs, list)
}

fn missing_in(dirs: &[PathBuf], list: &[String]) -> Vec<String> {
    let found = |h: &str| mg_resman::named_file(h, "hak").is_some_and(|f| dirs.iter().any(|d| d.join(&f).is_file()));
    list.iter().filter(|h| !found(h)).cloned().collect()
}

/// The modules whose hak lists the editor offers: `.mod` files in the user folder's `modules/` (`from: "modules"`) and the
/// builder's uploads (`from: "upload"`), by name.
pub fn modules() -> Vec<Value> {
    let user = crate::models::game_folders().1;
    let mut out: Vec<Value> = user
        .map(|u| mods_in(&u.join("modules")))
        .unwrap_or_default()
        .into_iter()
        .map(|f| json!({ "file": f, "from": "modules" }))
        .collect();
    out.extend(mods_in(&crate::upload::dir()).into_iter().map(|f| json!({ "file": f, "from": "upload" })));
    out
}

/// The `.mod` files in `dir`, by name, sorted.
fn mods_in(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|n| Path::new(n).extension().is_some_and(|e| e.eq_ignore_ascii_case("mod")))
        .collect();
    out.sort_by_key(|n| n.to_lowercase());
    out
}

/// The hak list (`Mod_HakList`, first highest) of module `file` from `from` ([`modules`]), and those of it not found.
pub fn of_module(file: &str, from: &str) -> Result<Value> {
    let dir = match from {
        "modules" => crate::models::game_folders().1.context("no user folder: set NWN_HOME, or give it with --user")?.join("modules"),
        "upload" => crate::upload::dir(),
        _ => anyhow::bail!("from: modules or upload"),
    };
    // (Only a name the folder lists: never a path.)
    anyhow::ensure!(mods_in(&dir).iter().any(|n| n == file), "no module {file:?} in {}", dir.display());
    let haks = haks_of(&dir.join(file))?;
    Ok(json!({ "file": file, "missing": missing(&haks), "haks": haks }))
}

/// A `.mod` file's hak list, first highest.
fn haks_of(path: &Path) -> Result<Vec<String>> {
    let module = mg_module::Module::open(path).with_context(|| format!("opening {}", path.display()))?;
    let info = module.info().with_context(|| format!("reading {}'s module.ifo", path.display()))?;
    Ok(mg_module::haks_of(&info.root))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_string()).collect()
    }

    /// The list is kept as the setting reads it back: in order, `.hak` dropped, a name twice once, spaces kept.
    #[test]
    fn the_list_is_kept_as_the_setting_reads_it() {
        assert_eq!(super::value_of(&names(&["b_plc", "a_tex.hak", " ", "b_plc", "My Cacti"])).unwrap(), "b_plc,a_tex,My Cacti");
        assert_eq!(super::value_of(&[]).unwrap(), "");
        assert!(super::value_of(&names(&["../x"])).is_err());
        assert!(super::value_of(&names(&["a,b"])).is_err());
        assert!(super::value_of(&names(&["module"])).is_err());
    }

    /// A hak is found in the user folder's `hak/` or the install's `data/hk/`, as the game looks; the rest are said by name.
    #[test]
    fn missing_haks_are_those_in_neither_folder() {
        let tmp = std::env::temp_dir().join(format!("ls-haks-{}", std::process::id()));
        let (user, stock) = (tmp.join("hak"), tmp.join("hk"));
        std::fs::create_dir_all(&user).unwrap();
        std::fs::create_dir_all(&stock).unwrap();
        std::fs::write(user.join("mine.hak"), b"").unwrap();
        std::fs::write(stock.join("stock.hak"), b"").unwrap();
        let dirs: Vec<PathBuf> = vec![user, stock];
        assert_eq!(super::missing_in(&dirs, &names(&["mine", "gone", "stock", "../mine"])), names(&["gone", "../mine"]));
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    /// A module's list comes from its module.ifo, in order; the folder lists `.mod` files only.
    #[test]
    fn a_modules_hak_list_is_read_in_order() {
        let tmp = std::env::temp_dir().join(format!("ls-haks-mod-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let path = tmp.join("My Module.mod");
        let mut module = mg_module::Module::new();
        let mut info = mg_gff::Gff::new(*b"IFO ");
        info.root.set("Mod_HakList", mg_module::attach::hak_list(&info.root, &names(&["top", "My Cacti", "bottom"])));
        module.set_info(&info).unwrap();
        std::fs::write(&path, module.to_archive_bytes().unwrap()).unwrap();
        std::fs::write(tmp.join("notes.txt"), b"").unwrap();
        assert_eq!(super::mods_in(&tmp), names(&["My Module.mod"]));
        assert_eq!(super::haks_of(&path).unwrap(), names(&["top", "My Cacti", "bottom"]));
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
