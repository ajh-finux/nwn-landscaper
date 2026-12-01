// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! The area's export settings, from the editor's Export dialog: what the export builds, apart from how the area looks.
//!
//! ```json
//! "export": { "ground": "blended", "download": "smaller", "edge": "none", "tiles": "rebuild", "picture": 1024, "trees": "placeables",
//!             "deep_water": "walkable" }
//! ```
//! Each key is optional; a missing one is the default: ground blended, the usual download, the scenery past the edge built, an
//! import's untouched tiles kept as the original tileset's own, each baked tile's ground picture 512 px a side, trees as
//! placeables, and deep water closed. An area saved before the dialog keeps its ground and download in `atmosphere` (`"ground": "blended"`,
//! `"download": "smaller"`), read when `export` doesn't say. A canvas's `export` applies to every piece (crate::cut). The debugging
//! switches LS_BLEND_GROUND, LS_RDO, LS_NO_EDGE, LS_REBUILD_ALL, LS_BAKE, LS_TREE_PLACEABLES and LS_WALK_DEEP_WATER override the area's choices; the
//! export's report says what each was.

use serde_json::{Value as Json, json};

use crate::atmosphere::Ground;

/// The ground picture size when the area doesn't choose one (pixels a side).
pub const PICTURE: u32 = 512;

/// One area's export settings, the switches' overrides applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// How tiles of several textures are drawn.
    pub ground: Ground,
    /// Baked pictures encoded so they compress better (crate::dds::dds_with).
    pub smaller_download: bool,
    /// The scenery past the area's edge is built (a cave has none whatever this says).
    pub edge: bool,
    /// An import shows its original tileset's own border past its kept edge tiles (`"edge": "original"`, an import's default)
    /// rather than the Landscaper's scenery (`"build"`). It needs an import that recorded its border (crate::keep::border).
    pub original_border: bool,
    /// An import's every tile rebuilt, the untouched ones too (crate::keep).
    pub rebuild_all: bool,
    /// Pixels a side of each baked tile's ground picture.
    pub picture: u32,
    /// The area's trees (crate::objects::is_tree) written as placeables, the game drawing their models, rather than copied into
    /// every tile they stand over; they still cast the baked shadows and block walking.
    pub tree_placeables: bool,
    /// Deep water walked ground for the Landscaper (walkmesh, path nodes, path check), still the game's deep-water surface, for
    /// modules that script swimming by surface and make surfacemat.2da's deep water walkable themselves.
    pub walk_deep_water: bool,
    /// The debugging switches that overrode the area's choices.
    pub switched: Vec<&'static str>,
}

impl Settings {
    /// The settings in an area's `export` and `atmosphere`, with the debugging switches set in this process.
    pub fn of(export: Option<&Json>, atmosphere: Option<&Json>) -> Settings {
        choose(export, atmosphere, &|k| std::env::var(k).ok())
    }

    /// What the export's report says of them.
    pub fn report(&self) -> Json {
        json!({
            "ground": self.ground.name(),
            "download": if self.smaller_download { "smaller" } else { "standard" },
            "edge": if self.edge { "built" } else { "none" },
            "border": if self.original_border { "original" } else { "rebuilt" },
            "tiles": if self.rebuild_all { "rebuild" } else { "keep" },
            "picture": self.picture,
            "trees": if self.tree_placeables { "placeables" } else { "baked" },
            "deep_water": if self.walk_deep_water { "walkable" } else { "blocked" },
            "switches": self.switched,
        })
    }
}

/// The area's choice of `key`: `export`'s, else (`old`) the one an area saved before the dialog kept in `atmosphere`.
fn word<'a>(export: Option<&'a Json>, atmosphere: Option<&'a Json>, key: &str, old: bool) -> Option<&'a str> {
    export.and_then(|e| e[key].as_str()).or_else(|| if old { atmosphere.and_then(|a| a[key].as_str()) } else { None })
}

/// [`Settings::of`] with the switches read from `env`.
fn choose(export: Option<&Json>, atmosphere: Option<&Json>, env: &dyn Fn(&str) -> Option<String>) -> Settings {
    let export = export.filter(|e| e.is_object());
    let mut switched = Vec::new();
    // A `1` or `0` switch: Some(on) when set to one of them.
    let mut flag = |name: &'static str| {
        let v = match env(name).as_deref() {
            Some("1") => Some(true),
            Some("0") => Some(false),
            _ => None,
        };
        if v.is_some() {
            switched.push(name);
        }
        v
    };
    let ground = match flag("LS_BLEND_GROUND") {
        Some(true) => Ground::Blended,
        Some(false) => Ground::Baked,
        None if word(export, atmosphere, "ground", true) == Some("baked") => Ground::Baked,
        None => Ground::Blended,
    };
    let smaller_download = flag("LS_RDO").unwrap_or_else(|| word(export, atmosphere, "download", true) == Some("smaller"));
    let tree_placeables = flag("LS_TREE_PLACEABLES").unwrap_or_else(|| word(export, atmosphere, "trees", false) != Some("baked"));
    let walk_deep_water = flag("LS_WALK_DEEP_WATER").unwrap_or_else(|| word(export, atmosphere, "deep_water", false) == Some("walkable"));
    let mut set = |name: &'static str| {
        let on = env(name).is_some();
        if on {
            switched.push(name);
        }
        on
    };
    let edge_word = word(export, atmosphere, "edge", false);
    let edge = !set("LS_NO_EDGE") && edge_word != Some("none");
    let original_border = !matches!(edge_word, Some("build" | "built"));
    let rebuild_all = set("LS_REBUILD_ALL") || word(export, atmosphere, "tiles", false) == Some("rebuild");
    let picture = match env("LS_BAKE").and_then(|v| v.parse::<u32>().ok()).filter(|v| v.is_power_of_two()) {
        Some(px) => {
            switched.push("LS_BAKE");
            px
        }
        None => export
            .and_then(|e| e["picture"].as_u64())
            .and_then(|px| u32::try_from(px).ok())
            .filter(|px| px.is_power_of_two() && (128..=2048).contains(px))
            .unwrap_or(PICTURE),
    };
    Settings { ground, smaller_download, edge, original_border, rebuild_all, picture, tree_placeables, walk_deep_water, switched }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn an_area_without_settings_blends_its_ground() {
        let s = choose(None, None, &none);
        assert_eq!(
            s,
            Settings {
                ground: Ground::Blended,
                smaller_download: false,
                edge: true,
                original_border: true,
                rebuild_all: false,
                picture: 512,
                tree_placeables: true,
                walk_deep_water: false,
                switched: vec![]
            }
        );
        assert_eq!(
            s.report(),
            json!({
                "ground": "blended", "download": "standard", "edge": "built", "border": "original", "tiles": "keep", "picture": 512,
                "trees": "placeables", "deep_water": "blocked", "switches": []
            })
        );
    }

    #[test]
    fn each_setting_is_read_from_the_area() {
        let e = json!({ "ground": "blended", "download": "smaller", "edge": "none", "tiles": "rebuild", "picture": 1024, "trees": "placeables" });
        let s = choose(Some(&e), None, &none);
        assert_eq!((s.ground, s.smaller_download, s.edge, s.rebuild_all, s.picture), (Ground::Blended, true, false, true, 1024));
        assert!(s.tree_placeables);
        assert_eq!(s.report()["trees"], "placeables");
        assert_eq!(s.report()["edge"], "none");
        assert_eq!(s.report()["tiles"], "rebuild");
        // Only the words turn them on; a size that isn't a power of two from 128 to 2048 is the default.
        let e = json!({ "ground": true, "download": 1, "edge": false, "tiles": "all", "picture": 700, "trees": true });
        assert_eq!(choose(Some(&e), None, &none), choose(None, None, &none));
        assert!(!choose(Some(&json!({ "trees": "baked" })), None, &none).tree_placeables);
        assert_eq!(choose(Some(&json!({ "picture": 4096 })), None, &none).picture, 512);
        assert_eq!(choose(Some(&json!({ "picture": 256 })), None, &none).picture, 256);
        let s = choose(Some(&json!({ "deep_water": "walkable" })), None, &none);
        assert!(s.walk_deep_water);
        assert_eq!(s.report()["deep_water"], "walkable");
        assert!(!choose(Some(&json!({ "deep_water": true })), None, &none).walk_deep_water);
    }

    #[test]
    fn an_import_keeps_its_original_border_unless_the_edge_scenery_is_rebuilt() {
        assert!(choose(None, None, &none).original_border);
        assert!(choose(Some(&json!({ "edge": "original" })), None, &none).original_border);
        let s = choose(Some(&json!({ "edge": "build" })), None, &none);
        assert!(s.edge && !s.original_border);
        assert_eq!(s.report()["border"], "rebuilt");
        assert!(!choose(Some(&json!({ "edge": "none" })), None, &none).edge);
    }

    #[test]
    fn an_area_saved_before_the_dialog_keeps_its_ground_and_download() {
        let a = json!({ "ground": "blended", "download": "smaller", "edge": "none", "tiles": "rebuild" });
        let s = choose(None, Some(&a), &none);
        assert_eq!((s.ground, s.smaller_download), (Ground::Blended, true));
        // (the new settings were never in atmosphere)
        assert!(s.edge && !s.rebuild_all);
        // The dialog's choice wins over the old one.
        let e = json!({ "ground": "baked", "download": "standard" });
        let s = choose(Some(&e), Some(&a), &none);
        assert_eq!((s.ground, s.smaller_download), (Ground::Baked, false));
    }

    #[test]
    fn the_debugging_switches_override_the_area() {
        let e = json!({ "ground": "baked", "download": "smaller", "edge": "built", "tiles": "keep", "picture": 1024 });
        let env = |k: &str| match k {
            "LS_BLEND_GROUND" => Some("1".to_string()),
            "LS_RDO" => Some("0".to_string()),
            "LS_NO_EDGE" | "LS_REBUILD_ALL" => Some(String::new()),
            "LS_BAKE" => Some("256".to_string()),
            "LS_TREE_PLACEABLES" | "LS_WALK_DEEP_WATER" => Some("1".to_string()),
            _ => None,
        };
        let s = choose(Some(&e), None, &env);
        assert_eq!((s.ground, s.smaller_download, s.edge, s.rebuild_all, s.picture), (Ground::Blended, false, false, true, 256));
        assert!(s.tree_placeables && s.walk_deep_water);
        assert_eq!(
            s.switched,
            ["LS_BLEND_GROUND", "LS_RDO", "LS_TREE_PLACEABLES", "LS_WALK_DEEP_WATER", "LS_NO_EDGE", "LS_REBUILD_ALL", "LS_BAKE"]
        );
        // A switch set to something it doesn't take leaves the area's choice.
        let odd = |k: &str| (k == "LS_BLEND_GROUND" || k == "LS_BAKE").then(|| "yes".to_string());
        let s = choose(Some(&e), None, &odd);
        assert_eq!((s.ground, s.picture), (Ground::Baked, 1024));
        assert!(s.switched.is_empty());
    }
}
