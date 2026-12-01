// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! An area file as the editor saves it (nwn-landscaper-web's `Area.toJSON`) made into the request its Export sends
//! (`export.js` `areaRequest`, after `Area.fromJSON`), so `landscaper export` and `check` take the editor's files and the server's
//! own export route ([`crate::serve::export_saved`]) answers them. What the editor works out when it opens a file is worked out
//! here the same way, to the bit: the band round a surface area (`band.js`, its first fill when the file has none), the water,
//! the chasm's runs, the particles' heights. `scripts/check-editor-request.mjs` compares this with the editor's own request
//! for every showcase area.

use anyhow::{Context, Result, ensure};
use base64::Engine;
use serde_json::value::RawValue;
use serde_json::{Value, json};

/// Metres between samples (`area.js` SPACING).
const SPACING: f64 = 0.625;
/// Samples a tile.
const PER_TILE: usize = 16;
/// Water shallower than this is dry (`area.js` WET_DEPTH).
const WET_DEPTH: f64 = 0.15;
/// The band's samples beyond each side (`band.js` BAND).
const BAND: usize = 80;
/// Passes of the band's softening across its rings (`band.js` SOFTEN).
const SOFTEN: usize = 24;
/// How far along the edge the band is averaged, per sample out (`band.js` EASE).
const EASE: f64 = 0.5;
/// A saved band's heights are centimetres (`band.js` CM).
const CM: f64 = 100.0;
/// A texture id the editor gives an area saved without a palette (`area.js` DEFAULT_TEXTURE).
const DEFAULT_TEXTURE: &str = "grassMedium";

/// The editor's request: its query string and its body (heights, paint, then JSON), as `areaRequest` gives them.
pub(crate) struct Request {
    pub query: String,
    pub body: Vec<u8>,
}

/// Whether `j` is an area as the editor saves it (its heights inline, in base64) rather than the engine's header.
pub(crate) fn is_editor_area(j: &Value) -> bool {
    j["heights"].is_string() && j.get("spacing").is_none()
}

/// A water body (`{ i, j, level, bounds }`).
struct Body {
    i: f64,
    j: f64,
    level: f64,
    bounds: Option<[f64; 4]>,
}

/// The area as `Area.fromJSON` opens it: what its request is made of.
struct Area {
    nx: usize,
    ny: usize,
    heights: Vec<f32>,
    materials: Vec<u8>,
    blend: Vec<u16>,
    chasm: Option<Vec<u8>>,
    water: Vec<Body>,
}

/// The JSON of one value, kept as its text: a number the file holds goes to the engine as the editor sends it (serde_json's
/// own reading can be a bit off in the last place, and read twice it could drift).
type Raw = Box<RawValue>;
/// A JSON object, its values kept as their text, its keys in their order (as a JavaScript object keeps them, and this build's
/// serde_json too: the order reaches the export's header).
#[derive(Default)]
struct RawMap(Vec<(String, Raw)>);

impl RawMap {
    fn get(&self, key: &str) -> Option<&Raw> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// Sets `key` to `v`: where it is, else last (JavaScript's assignment).
    fn insert(&mut self, key: &str, v: Raw) {
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some((_, old)) => *old = v,
            None => self.0.push((key.to_string(), v)),
        }
    }

    fn remove(&mut self, key: &str) {
        self.0.retain(|(k, _)| k != key);
    }
}

impl<'de> serde::Deserialize<'de> for RawMap {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Visit;
        impl<'de> serde::de::Visitor<'de> for Visit {
            type Value = RawMap;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> std::result::Result<RawMap, A::Error> {
                let mut out = RawMap::default();
                while let Some((k, v)) = m.next_entry::<String, Raw>()? {
                    out.insert(&k, v);
                }
                Ok(out)
            }
        }
        d.deserialize_map(Visit)
    }
}

impl serde::Serialize for RawMap {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            m.serialize_entry(k, v)?;
        }
        m.end()
    }
}

/// JSON `text` with each number written as JavaScript's JSON.stringify writes it (`92.0` as `92`): the editor sends its area's
/// numbers so, having read them from the file, and the engine keeps them as they come.
fn js_numbers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if c == '"' {
            out.push(c);
            while let Some((_, c)) = chars.next() {
                out.push(c);
                match c {
                    '\\' => out.extend(chars.next().map(|(_, c)| c)),
                    '"' => break,
                    _ => {}
                }
            }
        } else if c == '-' || c.is_ascii_digit() {
            let mut end = at + c.len_utf8();
            while let Some((k, c)) = chars.peek().copied().filter(|(_, c)| c.is_ascii_digit() || "+-.eE".contains(*c)) {
                end = k + c.len_utf8();
                chars.next();
            }
            let token = &text[at..end];
            match token.parse::<f64>() {
                Ok(v) if v.is_finite() => out.push_str(&js_number_text(v)),
                _ => out.push_str(token),
            }
        } else if !c.is_ascii_whitespace() {
            out.push(c);
        }
    }
    out
}

/// `v` as JavaScript writes a number (Number::toString): its shortest digits, whole numbers under 1e21 without a fraction, an
/// exponent under 1e-6 and from 1e21 on.
fn js_number_text(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let split = |sci: String| {
        let (mantissa, exp) = sci.split_once('e').map(|(m, e)| (m.to_string(), e.to_string())).expect("{:e} has an exponent");
        (mantissa.chars().filter(char::is_ascii_digit).collect::<String>(), exp.parse::<i64>().expect("an exponent") + 1)
    };
    let (mut digits, mut n) = split(format!("{:e}", v.abs()));
    // A value halfway between the two shortest: JavaScript takes the even one, Rust the one above. (Its exact digits, 800 of
    // them, show a tie: the shortest's length of them, then 5 and nothing after.)
    let (exact, exact_n) = split(format!("{:.800e}", v.abs()));
    let k = digits.len();
    if exact_n == n && exact[k..].starts_with('5') && exact[k + 1..].bytes().all(|b| b == b'0') {
        let below = &exact[..k];
        if (below.as_bytes()[k - 1] - b'0').is_multiple_of(2) {
            digits = below.trim_end_matches('0').to_string();
        } else {
            // (one more in the last place, carried)
            let mut up: Vec<u8> = below.bytes().collect();
            let mut i = k;
            loop {
                if i == 0 {
                    up.insert(0, b'1');
                    n += 1;
                    break;
                }
                i -= 1;
                if up[i] == b'9' {
                    up[i] = b'0';
                } else {
                    up[i] += 1;
                    break;
                }
            }
            digits = String::from_utf8(up).expect("digits").trim_end_matches('0').to_string();
        }
        if digits.is_empty() {
            digits = "0".into();
        }
    }
    let (k, n) = (digits.len() as i64, n);
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat(-n as usize))
    } else {
        let rest = if k > 1 { format!(".{}", &digits[1..]) } else { String::new() };
        format!("{}{rest}e{}{}", &digits[..1], if n > 0 { "+" } else { "-" }, (n - 1).abs())
    };
    if v < 0.0 { format!("-{body}") } else { body }
}

/// `text` as JSON kept as text.
fn raw(text: &str) -> Raw {
    RawValue::from_string(text.to_string()).expect("JSON")
}

/// The bodies of water `list` with an id each, as `Area.giveWaterIds` gives one to a body saved without: the next after the
/// highest, in the list's order. Each body's text stays as it was but for the id added at its end.
fn water_ids(list: Raw) -> Raw {
    let Ok(bodies) = serde_json::from_str::<Vec<Raw>>(list.get()) else { return list };
    let id_of = |b: &Raw| serde_json::from_str::<Value>(b.get()).ok().and_then(|v| v["id"].as_i64());
    if bodies.iter().all(|b| id_of(b).is_some()) {
        return list;
    }
    let mut top = bodies.iter().filter_map(id_of).max().unwrap_or(0).max(0);
    let texts: Vec<String> = bodies
        .iter()
        .map(|b| match id_of(b) {
            Some(_) => b.get().to_string(),
            None => {
                top += 1;
                let t = b.get().trim_end();
                let open = t.trim_end_matches('}').trim_end();
                format!("{open}{}\"id\":{top}}}", if open.ends_with('{') { "" } else { "," })
            }
        })
        .collect();
    raw(&format!("[{}]", texts.join(",")))
}

/// `v` written as JSON kept as text.
fn raw_of(v: &impl serde::Serialize) -> Raw {
    serde_json::value::to_raw_value(v).expect("JSON")
}

/// The number `v` holds, read exactly (Rust's own reading rounds correctly, as JavaScript's does).
fn exact(v: Option<&Raw>) -> Option<f64> {
    v?.get().trim().parse().ok()
}

/// `v`'s objects (an array of them), each kept as text; none when it isn't one.
fn objects_of(v: Option<&Raw>) -> Option<Vec<RawMap>> {
    serde_json::from_str(v?.get()).ok()
}

/// Stable ASCII token shared with the authoring model (also used for image asset IDs).
pub(crate) fn layer_token(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'))
}

/// Bound and validate the additive envelope without normalising it or inspecting lazy entity arrays.
/// Entity ownership/geometry is the editor's responsibility; native export only carries metadata.
pub(crate) fn validate_authoring_layers(value: Option<&Value>) -> Result<()> {
    use std::collections::HashSet;
    let Some(v) = value else { return Ok(()) };
    ensure!(v.is_object() && v["version"].as_f64() == Some(1.0), "authoringLayers: unsupported or missing version");
    // Limit aggregate size, not just the number of entries (properties and extensions are open JSON).
    ensure!(serde_json::to_vec(v)?.len() <= 8 * 1024 * 1024, "authoringLayers: exceeds 8 MiB");
    let layers = v["layers"].as_array().context("authoringLayers.layers must be an array")?;
    let assignments = v["assignments"].as_array().context("authoringLayers.assignments must be an array")?;
    let images = v["images"].as_array().context("authoringLayers.images must be an array")?;
    ensure!(layers.len() <= 1024 && assignments.len() <= 250_000 && images.len() <= 4096, "authoringLayers: too many records");
    ensure!(v["extensions"].is_object(), "authoringLayers.extensions must be an object");
    fn bounded(v: &Value, depth: usize, count: &mut usize) -> Result<()> {
        *count += 1;
        ensure!(*count <= 2_000_000 && depth <= 32, "authoringLayers: JSON exceeds limit");
        match v {
            Value::String(s) => ensure!(s.encode_utf16().count() <= 65536, "authoringLayers: string too long"),
            Value::Array(a) => {
                for child in a {
                    bounded(child, depth + 1, count)?;
                }
            }
            Value::Object(o) => {
                for (k, child) in o {
                    ensure!(
                        k.encode_utf16().count() <= 1024 && !matches!(k.as_str(), "__proto__" | "constructor" | "prototype"),
                        "authoringLayers: unsafe key"
                    );
                    bounded(child, depth + 1, count)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    bounded(v, 0, &mut 0)?;
    let token = |v: &Value| v.as_str().is_some_and(layer_token);
    let finite = |v: &Value| v.as_f64().is_some_and(f64::is_finite);
    let area = |v: &Value| v.as_str().is_some_and(|s| !s.is_empty() && s.encode_utf16().count() <= 1024);
    let safe_integer = |v: &Value| v.as_f64().is_some_and(|n| n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0);
    let entity_id = |v: &Value| area(v) || safe_integer(v);
    let mut ids = HashSet::new();
    for l in layers {
        ensure!(l.is_object() && token(&l["id"]) && token(&l["kind"]), "authoringLayers: invalid layer id/kind");
        ensure!(ids.insert(l["id"].as_str().unwrap()), "authoringLayers: duplicate layer id");
        ensure!(
            l["name"].as_str().is_some_and(|s| !s.trim().is_empty() && s.encode_utf16().count() <= 256),
            "authoringLayers: invalid layer name"
        );
        ensure!(safe_integer(&l["order"]), "authoringLayers: invalid order");
        ensure!(
            ["visible", "locked", "enabled"].iter().all(|k| l[*k].is_boolean())
                && l["opacity"].as_f64().is_some_and(|n| (0.0..=1.0).contains(&n))
                && l["properties"].is_object()
                && l["properties"].get("weight").is_none_or(|v| v.as_f64().is_some_and(|n| (0.0..=1.0).contains(&n))),
            "authoringLayers: invalid layer properties"
        );
    }
    ensure!(["base", "roads", "water", "objects"].iter().all(|id| ids.contains(id)), "authoringLayers: missing default layer");
    let mut seen = HashSet::new();
    for a in assignments {
        let collection = a["collection"].as_str().unwrap_or_default();
        ensure!(
            matches!(collection, "paintCurves" | "objects" | "things" | "originals" | "routes")
                && entity_id(&a["id"])
                && a.get("areaId").is_none_or(area)
                && a["layerId"].as_str().is_some_and(|id| ids.contains(id)),
            "authoringLayers: invalid assignment"
        );
        // JSON encoding keeps numeric and string IDs distinct, including delimiters inside strings.
        let id = a["id"].as_f64().map_or_else(|| a["id"].clone(), |n| json!(n as i64));
        ensure!(seen.insert(serde_json::to_string(&json!([collection, id, a["areaId"]]))?), "authoringLayers: duplicate assignment");
    }
    seen.clear();
    for i in images {
        let source = &i["source"];
        ensure!(
            token(&i["id"]) && i.get("areaId").is_none_or(area) && i["layerId"].as_str().is_some_and(|id| ids.contains(id)),
            "authoringLayers: invalid image identity"
        );
        ensure!(seen.insert(serde_json::to_string(&json!([i["id"], i["areaId"]]))?), "authoringLayers: duplicate image");
        ensure!(
            source["kind"] == "underlay"
                && source["name"].as_str().is_some_and(|s| !s.is_empty()
                    && s.len() <= 9
                    && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'))
                && source.get("layer").is_none_or(token),
            "authoringLayers: invalid image source"
        );
        ensure!(
            ["x", "y", "w", "h", "angle"].iter().all(|k| finite(&i[*k]))
                && i["w"].as_f64().is_some_and(|n| n > 0.0)
                && i["h"].as_f64().is_some_and(|n| n > 0.0),
            "authoringLayers: invalid image transform"
        );
    }
    Ok(())
}

/// The editor's request for `text`, an area file as the editor saves it.
pub(crate) fn request(text: &str) -> Result<Request> {
    let o: Value = serde_json::from_str(text).context("the area file isn't JSON")?;
    let r: RawMap = serde_json::from_str(text).context("the area file isn't a JSON object")?;
    validate_authoring_layers(o.get("authoringLayers"))?;
    let b64 = base64::engine::general_purpose::STANDARD;
    let name = o["name"].as_str().context("the area file has no name")?;
    let tiles = o["tiles"].as_u64().context("the area file has no tiles")? as usize;
    let tiles_y = o["tilesY"].as_u64().map_or(tiles, |t| t as usize);
    ensure!((3..=32).contains(&tiles) && (3..=32).contains(&tiles_y), "an area is 3 to 32 tiles each way, not {tiles} by {tiles_y}");
    let (nx, ny) = (tiles * PER_TILE + 1, tiles_y * PER_TILE + 1);
    let n = nx * ny;
    let bytes = b64.decode(o["heights"].as_str().unwrap_or_default()).context("heights: not base64")?;
    ensure!(bytes.len() == n * 4, "heights: {} bytes for {tiles} by {tiles_y} tiles, not {}", bytes.len(), n * 4);
    let heights: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let materials = match o["materials"].as_str().filter(|m| !m.is_empty()) {
        Some(m) => b64.decode(m).context("materials: not base64")?,
        None => vec![0; n],
    };
    ensure!(materials.len() == n, "materials: {} samples, not {n}", materials.len());
    let palette = match o["palette"] {
        Value::Null => raw_of(&[DEFAULT_TEXTURE]),
        _ => r.get("palette").cloned().unwrap_or_else(|| raw("null")),
    };
    let palette_len = o["palette"].as_array().map_or(1, Vec::len);
    let blend = blend_from_save(&o["blend"], n, palette_len).unwrap_or_else(|| vec![0; n]);
    let chasm = o["chasm"].as_str().filter(|c| !c.is_empty()).and_then(|c| b64.decode(c).ok()).filter(|c| c.len() == n);
    ensure!(
        truthy(&o["atmosphere"]),
        "the area file has no atmosphere (the editor gives one to an area it opens): open it in the editor and save it once"
    );
    let lights = Some(&o["lights"])
        .filter(|l| valid_lights(l, tiles * tiles_y))
        .filter(|l| l.as_array().into_iter().flatten().any(|p| p[0].as_u64().unwrap_or(0) > 0 || p[1].as_u64().unwrap_or(0) > 0));
    let kind = o["kind"].as_str().filter(|k| !k.is_empty()).unwrap_or("surface");
    let enclosed = kind == "underground" || kind == "interior";
    let module = o["module"].as_str().filter(|m| !m.is_empty()).unwrap_or(name);
    let water: Vec<Body> =
        if truthy(&o["water"]) { objects_of(r.get("water")).into_iter().flatten().filter_map(|b| body_of(&b)).collect() } else { vec![] };

    let area = Area { nx, ny, heights, materials, blend, chasm, water };
    // The band and whether it is still its first fill (`Band.shaped`).
    let band = (!enclosed).then(|| {
        let saved = Band::from_json(&o["band"], r.get("band"), &area, palette_len);
        // (A band saved whole as the first fill left it, before the fill was eased or after, is the fill: nobody shaped it.)
        let saved = saved.filter(|b| !(b.legacy && b.same(&Band::extruded(&area), &area)));
        match saved {
            Some(b) => {
                let filled = o["band"]["filled"] == true || (b.legacy && b.same(&Band::fill(&area), &area));
                (b, filled)
            }
            None => (Band::fill(&area), true),
        }
    });
    // An import's band nobody shaped, with nothing standing on it, stays out unless the edge scenery is rebuilt
    // (`exportsettings.js` bandSent).
    let import = |id: &Value| id.as_str().is_some_and(|m| m.starts_with("@import:"));
    let objects = o["objects"].as_array().map_or(&[][..], Vec::as_slice);
    let imported = o["palette"].as_array().is_some_and(|p| p.iter().any(import)) || objects.iter().any(|x| import(&x["model"]));
    let (w, h) = ((tiles * PER_TILE) as f64 * SPACING, (tiles_y * PER_TILE) as f64 * SPACING);
    let on_band = objects.iter().any(|x| {
        let (ox, oy) = (x["x"].as_f64().unwrap_or(0.0), x["y"].as_f64().unwrap_or(0.0));
        ox < 0.0 || oy < 0.0 || ox > w || oy > h
    });
    // (Rebuilding the edge scenery of an import builds it on the band: its edge tiles are rebuilt to draw it.)
    let rebuild_edge = matches!(o["export"]["edge"].as_str(), Some("build" | "built"));
    let band = band.and_then(|(b, filled)| (!imported || !filled || on_band || rebuild_edge).then_some(b));

    let mut extra = RawMap::default();
    extra.insert("palette", palette);
    extra.insert("water", if truthy(&o["water"]) { r.get("water").cloned().map_or_else(|| raw("[]"), water_ids) } else { raw("[]") });
    extra.insert("chasm", raw_of(&area.chasm_runs()));
    let lights = lights.map(|l| l.as_array().into_iter().flatten().map(|p| json!([p[0], p[1]])).collect::<Vec<_>>());
    extra.insert("lights", raw_of(&lights));
    extra.insert("entrances", entrances(&o["entrances"], r.get("entrances")));
    extra.insert("atmosphere", r.get("atmosphere").cloned().unwrap_or_else(|| raw("null")));
    extra.insert(
        "objects",
        raw_of(&objects_of(r.get("objects")).unwrap_or_default().into_iter().map(with_object_defaults).collect::<Vec<_>>()),
    );
    extra.insert("things", raw_of(&things_for_export(objects_of(r.get("things")).unwrap_or_default())));
    extra.insert("settings", if truthy(&o["settings"]) { r.get("settings").cloned().unwrap_or_else(|| raw("null")) } else { raw("null") });
    extra.insert("originals", originals(&o["originals"], r.get("originals")));
    // The bake uses the filtered things above; reopening an editor export needs the unfiltered editor records and stable ids.
    // Keep this metadata as JSON, without translating curve anchors, paint runs or group member identities into the halo grid.
    for key in ["groups", "paintCurves", "nextObjectId", "nextThingId", "created", "authoringLayers"] {
        if let Some(v) = r.get(key).filter(|v| v.get().trim() != "null") {
            extra.insert(key, v.clone());
        }
    }
    if let Some(v) = r.get("editorThings").filter(|v| v.get().trim() != "null").or_else(|| r.get("things")) {
        extra.insert("editorThings", v.clone());
    }
    // The particles stand on the ground or the water as they are now (ambience.js ambienceForExport).
    let ambience = o["ambience"].as_array().filter(|a| valid_ambience(a)).and_then(|_| objects_of(r.get("ambience"))).unwrap_or_default();
    let water_level = area.water_level();
    let ambience: Vec<RawMap> = ambience
        .into_iter()
        .map(|mut p| {
            let at = area.surface_at(&water_level, exact(p.get("x")).unwrap_or(0.0), exact(p.get("y")).unwrap_or(0.0));
            p.insert("z", raw_of(&(js_round(at * 100.0) / 100.0)));
            p
        })
        .collect();
    extra.insert("ambience", if ambience.is_empty() { raw("null") } else { raw_of(&ambience) });
    // Bridges (WalkLayers), as saved: no editor tool makes them yet.
    if o["bridges"].is_array()
        && let Some(b) = r.get("bridges")
    {
        extra.insert("bridges", b.clone());
    }
    // The export settings as saved; none when never chosen (crate::export_settings reads an older area's from its atmosphere).
    if o["export"].is_object()
        && let Some(e) = r.get("export")
    {
        extra.insert("export", e.clone());
    }

    let (heights, paint, blend) = match &band {
        Some(b) => {
            let mut b = b.clone();
            b.sync(&area);
            (b.heights, b.materials, b.blend)
        }
        None => (area.heights.clone(), area.materials.clone(), area.blend.clone()),
    };
    if let Some(b) = blend_for_save(&blend) {
        extra.insert("blend", raw_of(&b));
    }
    let mut body = Vec::with_capacity(heights.len() * 5);
    for h in &heights {
        body.extend_from_slice(&h.to_le_bytes());
    }
    body.extend_from_slice(&paint);
    body.extend_from_slice(js_numbers(&serde_json::to_string(&extra)?).as_bytes());

    // (numbers as the file writes them, as the editor's query has them)
    let number = |k: &str| r.get(k).filter(|v| exact(Some(v)).is_some()).map(|v| v.get().trim().to_string());
    let mut query = vec![("name", name.to_string()), ("tiles", tiles.to_string()), ("tilesY", tiles_y.to_string())];
    // (An import's file sets none: `Area.fromJSON` leaves it unset, and the editor sends none.)
    match number("shadow") {
        Some(v) => query.push(("shadow", v)),
        None if imported => {}
        None => query.push(("shadow", "0.6".into())),
    }
    if let Some(b) = &band {
        query.push(("halo", b.n.to_string()));
    }
    if enclosed {
        query.push(("kind", kind.to_string()));
        if let Some(roof) = number("roof") {
            query.push(("roof", roof));
        }
        if let Some(c) = number("clearance").filter(|_| o["clearance"].as_f64().is_some_and(|c| c > 0.0)) {
            query.push(("clearance", c));
        }
    }
    query.push(("module", module.to_string()));
    let query = query.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&");
    Ok(Request { query, body })
}

/// The entrances `v` (`raw` as text), each with its id (`Area.giveEntranceIds`).
fn entrances(v: &Value, raw_v: Option<&Raw>) -> Raw {
    if !truthy(v) {
        return raw("[]");
    }
    let Some(mut list) = objects_of(raw_v) else { return raw_v.cloned().unwrap_or_else(|| raw("[]")) };
    let id = |e: &RawMap| exact(e.get("id")).filter(|x| x.fract() == 0.0 && *x > 0.0).map(|x| x as i64);
    let mut used: std::collections::BTreeSet<i64> = list.iter().filter_map(id).collect();
    let mut top = used.iter().max().copied().unwrap_or(0).max(0);
    for (k, e) in list.iter_mut().enumerate() {
        if id(e).is_some() {
            continue;
        }
        let place = k as i64 + 1;
        let new = if used.contains(&place) {
            top += 1;
            top
        } else {
            place
        };
        e.insert("id", raw_of(&new));
        used.insert(new);
        top = top.max(new);
    }
    raw_of(&list)
}

/// `Area.fromJSON`'s originals: what an imported area's objects became, each list there.
fn originals(v: &Value, raw_v: Option<&Raw>) -> Raw {
    let given = raw_v.filter(|_| truthy(v)).and_then(|r| serde_json::from_str::<RawMap>(r.get()).ok()).unwrap_or_default();
    let or = |k: &str, d: &str| given.get(k).filter(|v| v.get().trim() != "null").cloned().unwrap_or_else(|| raw(d));
    raw_of(&RawMap(vec![
        ("removed".into(), or("removed", "[]")),
        ("moved".into(), or("moved", "{}")),
        ("edited".into(), or("edited", "{}")),
    ]))
}

/// `v` percent-encoded for a query string.
fn encode(v: &str) -> String {
    v.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Whether `v` is true in JavaScript's sense.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// JavaScript's `Math.round`: halves go up.
fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// Whether `v` is a JSON number that is a whole number (`Number.isInteger`).
fn integer(v: &Value) -> Option<i64> {
    v.as_f64().filter(|x| x.fract() == 0.0).map(|x| x as i64)
}

/// Water body `b` (its numbers read exactly: a sample is under water by a hair's breadth too).
fn body_of(b: &RawMap) -> Option<Body> {
    let bounds = b.get("bounds").and_then(|v| serde_json::from_str::<Vec<Raw>>(v.get()).ok()).and_then(|v| {
        let v: Vec<f64> = v.iter().filter_map(|x| exact(Some(x))).collect();
        (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])
    });
    Some(Body { i: exact(b.get("i"))?, j: exact(b.get("j"))?, level: exact(b.get("level"))?, bounds })
}

/// `blend.js` blendFromSave: the layer saved as `v` for `n` samples of a palette of `palette` entries; none when it doesn't fit.
fn blend_from_save(v: &Value, n: usize, palette: usize) -> Option<Vec<u16>> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(v.as_str().filter(|s| !s.is_empty())?).ok()?;
    (bytes.len() == 2 * n).then(|| {
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| if (p[0] as usize) < palette && p[1] > 0 { u16::from(p[0]) | u16::from(p[1]) << 8 } else { 0 })
            .collect()
    })
}

/// `blend.js` blendForSave: the layer's bytes in base64, none when no sample has a weight.
fn blend_for_save(blend: &[u16]) -> Option<String> {
    blend.iter().any(|v| *v >= 256).then(|| {
        let bytes: Vec<u8> = blend.iter().flat_map(|v| if *v < 256 { [0, 0] } else { v.to_le_bytes() }).collect();
        base64::engine::general_purpose::STANDARD.encode(bytes)
    })
}

/// `area.js` validLights: a whole area's tile lights, `tiles` pairs of lightcolor.2da rows.
fn valid_lights(v: &Value, tiles: usize) -> bool {
    let row = |c: &Value| integer(c).is_some_and(|c| (0..=crate::heightmap::MAX_LIGHT as i64).contains(&c));
    v.as_array()
        .is_some_and(|a| a.len() == tiles && a.iter().all(|p| p.as_array().is_some_and(|p| p.len() == 2 && row(&p[0]) && row(&p[1]))))
}

/// `area.js` validAmbience: each placement a kind and a point.
fn valid_ambience(a: &[Value]) -> bool {
    a.iter().all(|p| p["kind"].as_str().is_some_and(|k| !k.is_empty()) && ["x", "y", "z"].iter().all(|k| p[*k].is_number()))
}

/// Object `x` with the fields a save leaves out at their defaults (`area.js` OBJECT_DEFAULTS).
fn with_object_defaults(x: RawMap) -> RawMap {
    let mut o =
        RawMap([("bearing", "0"), ("scale", "1"), ("solid", "true"), ("baked", "true")].map(|(k, v)| (k.to_string(), raw(v))).into());
    for (k, v) in x.0 {
        o.insert(&k, v);
    }
    o
}

/// `things.js` thingsForExport: without their labels, unnamed variables and empty fields.
fn things_for_export(things: Vec<RawMap>) -> Vec<RawMap> {
    things
        .into_iter()
        .map(|mut t| {
            t.remove("label");
            let vars: Vec<Raw> = t
                .get("vars")
                .and_then(|v| serde_json::from_str::<Vec<Raw>>(v.get()).ok())
                .unwrap_or_default()
                .into_iter()
                .filter(|v| serde_json::from_str::<Value>(v.get()).is_ok_and(|v| v["name"].as_str().is_some_and(|n| !n.trim().is_empty())))
                .collect();
            t.insert("vars", raw_of(&vars));
            let keep = t.get("fields").and_then(|f| serde_json::from_str::<Value>(f.get()).ok()).is_some_and(|f| match f {
                Value::Object(m) => !m.is_empty(),
                Value::Array(a) => !a.is_empty(),
                Value::String(s) => !s.is_empty(),
                _ => false,
            });
            if !keep {
                t.remove("fields");
            }
            t
        })
        .collect()
}

/// `area.js` dryShallows: `surface` with the samples under less than WET_DEPTH dry.
fn dry_shallows(surface: &[f32], heights: &[f32]) -> Vec<f32> {
    surface.iter().zip(heights).map(|(s, h)| if (f64::from(*s) - f64::from(*h)) < WET_DEPTH { f32::NAN } else { *s }).collect()
}

impl Area {
    /// `Area.flood`: body `b`'s samples.
    fn flood(&self, b: &Body) -> Vec<u8> {
        let (n, rows) = (self.nx, self.ny);
        let mut wet = vec![0u8; n * rows];
        if b.i < 0.0 || b.j < 0.0 || b.i >= n as f64 || b.j >= rows as f64 {
            return wet;
        }
        let [i0, j0, i1, j1] = b.bounds.unwrap_or([0.0, 0.0, (n - 1) as f64, (rows - 1) as f64]);
        let mut stack = vec![b.j as usize * n + b.i as usize];
        while let Some(k) = stack.pop() {
            let (x, y) = (k % n, k / n);
            let (xf, yf) = (x as f64, y as f64);
            if wet[k] != 0
                || f64::from(self.heights[k]) >= b.level
                || xf < i0
                || xf > i1
                || yf < j0
                || yf > j1
                || self.chasm.as_ref().is_some_and(|c| c[k] != 0)
            {
                continue;
            }
            wet[k] = 1;
            if x > 0 {
                stack.push(k - 1);
            }
            if x + 1 < n {
                stack.push(k + 1);
            }
            if y > 0 {
                stack.push(k - n);
            }
            if y + 1 < rows {
                stack.push(k + n);
            }
        }
        wet
    }

    /// `Area.floodWater`'s waterLevel: each sample's water (NaN: dry).
    fn water_level(&self) -> Vec<f32> {
        let mut surface = vec![f32::NAN; self.nx * self.ny];
        for b in &self.water {
            let wet = self.flood(b);
            for (k, s) in surface.iter_mut().enumerate() {
                // (none yet, or a lower one: `!(s >= level)` in the editor, NaN included)
                if wet[k] != 0 && (s.is_nan() || f64::from(*s) < b.level) {
                    *s = b.level as f32;
                }
            }
        }
        dry_shallows(&surface, &self.heights)
    }

    /// `Area.heightAt`: bilinear, clamped.
    fn height_at(&self, x: f64, y: f64) -> f64 {
        let n = self.nx;
        let fx = (x / SPACING).max(0.0).min((n - 1) as f64);
        let fy = (y / SPACING).max(0.0).min((self.ny - 1) as f64);
        let i = (fx.floor() as usize).min(n - 2);
        let j = (fy.floor() as usize).min(self.ny - 2);
        let (tx, ty) = (fx - i as f64, fy - j as f64);
        let h = |k: usize| f64::from(self.heights[k]);
        let a = h(j * n + i) + (h(j * n + i + 1) - h(j * n + i)) * tx;
        let b = h((j + 1) * n + i) + (h((j + 1) * n + i + 1) - h((j + 1) * n + i)) * tx;
        a + (b - a) * ty
    }

    /// `ambience.js` surfaceAt: the water's surface where there is water, else the ground.
    fn surface_at(&self, water_level: &[f32], x: f64, y: f64) -> f64 {
        let i = js_round(x / SPACING).max(0.0).min((self.nx - 1) as f64) as usize;
        let j = js_round(y / SPACING).max(0.0).min((self.ny - 1) as f64) as usize;
        let level = water_level[j * self.nx + i];
        let ground = self.height_at(x, y);
        if level.is_nan() { ground } else { f64::from(level).max(ground) }
    }

    /// `Area.chasmRuns`: the chasm as `[first, count]` runs; null with none.
    fn chasm_runs(&self) -> Value {
        let Some(c) = self.chasm.as_ref().filter(|c| c.contains(&1)) else { return Value::Null };
        let mut runs = Vec::new();
        let mut k = 0;
        while k < c.len() {
            if c[k] == 0 {
                k += 1;
                continue;
            }
            let first = k;
            while k + 1 < c.len() && c[k + 1] != 0 {
                k += 1;
            }
            runs.push(json!([first, k - first + 1]));
            k += 1;
        }
        runs.into()
    }
}

/// A saved band's `base`, read exactly.
fn base_of(o: Option<&Raw>) -> Option<f64> {
    exact(serde_json::from_str::<RawMap>(o?.get()).ok()?.get("base"))
}

/// `band.js` Band: the ground round a surface area, its grids the area's with `n` samples more on each side.
#[derive(Clone)]
struct Band {
    n: usize,
    nx: usize,
    ny: usize,
    heights: Vec<f32>,
    materials: Vec<u8>,
    blend: Vec<u16>,
    /// Read from a save of every bit (before saves left an untouched band out).
    legacy: bool,
}

impl Band {
    fn new(area: &Area, n: usize) -> Band {
        let (nx, ny) = (area.nx + 2 * n, area.ny + 2 * n);
        Band { n, nx, ny, heights: vec![0.0; nx * ny], materials: vec![0; nx * ny], blend: vec![0; nx * ny], legacy: false }
    }

    /// `Band.fill`: the area's edge carried out, then eased.
    fn fill(area: &Area) -> Band {
        let mut b = Band::extruded(area);
        b.ease(area);
        b
    }

    /// `Band.extruded`: each sample the area's nearest.
    fn extruded(area: &Area) -> Band {
        let mut b = Band::new(area, BAND);
        let n = b.n;
        for j in 0..b.ny {
            let aj = j.saturating_sub(n).min(area.ny - 1);
            for i in 0..b.nx {
                let ai = i.saturating_sub(n).min(area.nx - 1);
                let k = aj * area.nx + ai;
                b.heights[j * b.nx + i] = area.heights[k];
                b.materials[j * b.nx + i] = area.materials[k];
                b.blend[j * b.nx + i] = area.blend[k];
            }
        }
        b
    }

    fn in_area(&self, i: usize, j: usize, area: &Area) -> bool {
        i >= self.n && j >= self.n && i < self.n + area.nx && j < self.n + area.ny
    }

    /// `Band.same`: the same samples past `area`'s edge as `other`.
    fn same(&self, other: &Band, area: &Area) -> bool {
        if other.nx != self.nx || other.ny != self.ny {
            return false;
        }
        (0..self.ny).all(|j| {
            (0..self.nx).all(|i| {
                let k = j * self.nx + i;
                self.in_area(i, j, area)
                    || (self.heights[k] == other.heights[k] && self.materials[k] == other.materials[k] && self.blend[k] == other.blend[k])
            })
        })
    }

    /// `Band.sync`: the area's grids into the middle.
    fn sync(&mut self, area: &Area) {
        let (n, nx) = (self.n, self.nx);
        for j in 0..area.ny {
            let (from, to) = (j * area.nx, (j + n) * nx + n);
            self.heights[to..to + area.nx].copy_from_slice(&area.heights[from..from + area.nx]);
            self.materials[to..to + area.nx].copy_from_slice(&area.materials[from..from + area.nx]);
            self.blend[to..to + area.nx].copy_from_slice(&area.blend[from..from + area.nx]);
        }
    }

    /// `Band.floodWater`'s surfaceLevel: whether each sample is under the area's water (shallows included).
    fn wet(&self, area: &Area) -> Vec<bool> {
        let (n, nx, ny) = (self.n as i64, self.nx as i64, self.ny as i64);
        let h = &self.heights;
        let mut level = vec![false; h.len()];
        let mut wet = vec![false; h.len()];
        for b in &area.water {
            wet.fill(false);
            let [i0, j0, i1, j1] = b.bounds.map_or([0.0, 0.0, (nx - 1) as f64, (ny - 1) as f64], |v| v.map(|v| v + n as f64));
            let mut stack = vec![(b.j as i64 + n) * nx + b.i as i64 + n];
            while let Some(k) = stack.pop() {
                let (x, y) = (k % nx, k / nx);
                let (ai, aj) = (x - n, y - n);
                let chasm = ai >= 0
                    && aj >= 0
                    && ai < area.nx as i64
                    && aj < area.ny as i64
                    && area.chasm.as_ref().is_some_and(|c| c[(aj * area.nx as i64 + ai) as usize] != 0);
                if k < 0
                    || k >= h.len() as i64
                    || wet[k as usize]
                    || f64::from(h[k as usize]) >= b.level
                    || (x as f64) < i0
                    || (x as f64) > i1
                    || (y as f64) < j0
                    || (y as f64) > j1
                    || chasm
                {
                    continue;
                }
                wet[k as usize] = true;
                level[k as usize] = true;
                if x > 0 {
                    stack.push(k - 1);
                }
                if x + 1 < nx {
                    stack.push(k + 1);
                }
                if y > 0 {
                    stack.push(k - nx);
                }
                if y + 1 < ny {
                    stack.push(k + nx);
                }
            }
        }
        level
    }

    /// `Band.ease`: each ring round the area averaged along itself, then softened across the rings; water beds kept.
    fn ease(&mut self, area: &Area) {
        let (n, nx, ny) = (self.n, self.nx, self.ny);
        let (ax, ay) = (area.nx, area.ny);
        self.sync(area);
        let wet = self.wet(area);
        let bed = self.heights.clone();
        let h = &mut self.heights;
        for t in 1..=n {
            let (i0, j0, i1, j1) = (n - t, n - t, n + ax - 1 + t, n + ay - 1 + t);
            let mut ring = Vec::with_capacity(2 * (i1 - i0 + j1 - j0));
            ring.extend((i0..i1).map(|i| j0 * nx + i));
            ring.extend((j0..j1).map(|j| j * nx + i1));
            ring.extend((i0 + 1..=i1).rev().map(|i| j1 * nx + i));
            ring.extend((j0 + 1..=j1).rev().map(|j| j * nx + i0));
            let len = ring.len() as i64;
            let r = ((len - 1) / 2).min((EASE * (t as f64 - 0.5)).floor() as i64);
            if r <= 0 {
                continue;
            }
            let was: Vec<f64> = ring.iter().map(|k| f64::from(h[*k])).collect();
            let weight = ((r + 1) * (r + 1)) as f64;
            for s in 0..len {
                let mut sum = 0.0;
                for k in -r..=r {
                    sum += (r + 1 - k.abs()) as f64 * was[(s + k).rem_euclid(len) as usize];
                }
                h[ring[s as usize]] = (sum / weight) as f32;
            }
        }
        let ring = |i: usize, j: usize| -> i64 {
            let (i, j, n) = (i as i64, j as i64, n as i64);
            (n - i).max(i - (n + ax as i64 - 1)).max(n - j).max(j - (n + ay as i64 - 1))
        };
        for _ in 0..SOFTEN {
            let was = h.clone();
            for j in 0..ny {
                for i in 0..nx {
                    let t = ring(i, j);
                    if t <= 0 {
                        continue;
                    }
                    let mut sum = 0.0;
                    for dj in -1i64..=1 {
                        for di in -1i64..=1 {
                            if di != 0 || dj != 0 {
                                let y = (j as i64 + dj).clamp(0, ny as i64 - 1) as usize;
                                let x = (i as i64 + di).clamp(0, nx as i64 - 1) as usize;
                                sum += f64::from(was[y * nx + x]);
                            }
                        }
                    }
                    let k = j * nx + i;
                    let w = f64::from(was[k]);
                    h[k] = (w + (((t - 2).max(0) as f64 / 10.0).min(1.0) * 0.8) * (sum / 8.0 - w)) as f32;
                }
            }
        }
        for (k, w) in wet.iter().enumerate() {
            if *w {
                h[k] = h[k].min(bed[k]);
            }
        }
    }

    /// `Band.fromJSON`: the band saved as `o` round `area`; none when it doesn't fit.
    fn from_json(o: &Value, raw_o: Option<&Raw>, area: &Area, palette: usize) -> Option<Band> {
        let b64 = base64::engine::general_purpose::STANDARD;
        let n = integer(&o["n"]).filter(|n| *n > 0)? as usize;
        let mut b = Band::new(area, n);
        if let (Some(cm), Some(own), Some(base)) = (o["cm"].as_str(), o["own"].as_str(), base_of(raw_o)) {
            let (bytes, materials) = (b64.decode(cm).ok()?, b64.decode(own).ok()?);
            let count = b.nx * b.ny - area.nx * area.ny;
            if bytes.len() != 2 * count || materials.len() != count {
                return None;
            }
            let blend = blend_from_save(&o["blend"], count, palette);
            let mut x = 0;
            for j in 0..b.ny {
                for i in 0..b.nx {
                    if b.in_area(i, j, area) {
                        continue;
                    }
                    let k = j * b.nx + i;
                    let cm = i16::from_le_bytes([bytes[2 * x], bytes[2 * x + 1]]);
                    b.heights[k] = (base + f64::from(cm) / CM) as f32;
                    if let Some(bl) = &blend {
                        b.blend[k] = bl[x];
                    }
                    b.materials[k] = materials[x];
                    x += 1;
                }
            }
            return Some(b);
        }
        let heights = b64.decode(o["heights"].as_str()?).ok()?;
        let materials = o["materials"].as_str().and_then(|m| b64.decode(m).ok());
        let count = b.nx * b.ny;
        if heights.len() != 4 * count || materials.as_ref().is_some_and(|m| m.len() != count) {
            return None;
        }
        b.heights = heights.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        if let Some(m) = materials {
            b.materials = m;
        }
        if let Some(bl) = blend_from_save(&o["blend"], count, palette) {
            b.blend = bl;
        }
        b.legacy = true;
        Some(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat 3 by 3 tile area as the editor saves it, with `extra` fields.
    fn saved(extra: Value) -> Value {
        let n = 49 * 49;
        let heights: Vec<u8> = (0..n).flat_map(|k| ((k % 49) as f32 * 0.1).to_le_bytes()).collect();
        let mut o = json!({
            "name": "t", "tiles": 3, "tilesY": 3, "module": "mod1",
            "heights": base64::engine::general_purpose::STANDARD.encode(heights),
            "materials": base64::engine::general_purpose::STANDARD.encode(vec![0u8; n]),
            "palette": ["grassMedium"], "atmosphere": { "preset": "day" }, "shadow": 0.5,
            "objects": [{ "id": 1, "model": "m", "x": 1.0, "y": 2.0, "z": 0.0 }], "ambience": [{ "kind": "mist", "x": 5.0, "y": 0.0, "z": 9 }],
            "things": [{ "id": 1, "kind": "waypoint", "label": "x", "vars": [{ "name": " " }, { "name": "a" }], "fields": {} }],
        });
        for (k, v) in extra.as_object().into_iter().flatten() {
            o[k] = v.clone();
        }
        o
    }

    fn split(r: &Request, samples: usize) -> (&[u8], &[u8], Value) {
        let (h, rest) = r.body.split_at(samples * 4);
        let (m, j) = rest.split_at(samples);
        (h, m, serde_json::from_slice(j).unwrap())
    }

    #[test]
    fn an_editor_area_becomes_its_export_request() {
        let o = saved(json!({}));
        assert!(is_editor_area(&o));
        let r = request(&o.to_string()).unwrap();
        // A surface area: its band round it, 80 samples a side.
        assert_eq!(r.query, "name=t&tiles=3&tilesY=3&shadow=0.5&halo=80&module=mod1");
        let w = 49 + 160;
        let (h, m, j) = split(&r, w * w);
        assert_eq!(m.len(), w * w);
        // The area in the band's middle; the band's first fill carries its edge out (row 0 is 0 high at its west end).
        let at = |i: usize, j: usize| f32::from_le_bytes(h[4 * (j * w + i)..4 * (j * w + i) + 4].try_into().unwrap());
        assert_eq!(at(80 + 10, 80 + 3), 1.0);
        assert!(at(0, 100).abs() < 1.0 && at(w - 1, 100) > 4.0);
        assert_eq!(j["objects"][0]["scale"], 1);
        assert_eq!(j["objects"][0]["baked"], true);
        // (x 5 m: sample 8 of its row, 0.8 high)
        assert_eq!(j["ambience"][0]["z"], 0.8);
        assert_eq!(j["things"][0]["vars"], json!([{ "name": "a" }]));
        assert!(j["things"][0].get("label").is_none() && j["things"][0].get("fields").is_none());
        assert_eq!(j["chasm"], Value::Null);
        assert_eq!(j["lights"], Value::Null);
        assert!(j.get("export").is_none(), "no export settings chosen: none sent, as the editor sends none");
    }

    #[test]
    fn water_saved_without_ids_gets_them_as_the_editor_gives_them() {
        let ids = |w: &str| -> Vec<Value> {
            let v: Value = serde_json::from_str(water_ids(raw(w)).get()).unwrap();
            v.as_array().unwrap().iter().map(|b| b["id"].clone()).collect()
        };
        assert_eq!(ids(r#"[{"i":1,"j":2,"level":3.5},{"i":4,"j":5,"level":1}]"#), [json!(1), json!(2)]);
        assert_eq!(ids(r#"[{"i":1,"j":2,"level":3,"id":4},{"i":4,"j":5,"level":1}]"#), [json!(4), json!(5)], "past the highest");
        assert_eq!(water_ids(raw(r#"[{"id":2,"level":1.10}]"#)).get(), r#"[{"id":2,"level":1.10}]"#, "with ids: byte for byte");
        assert_eq!(water_ids(raw(r#"[{"level":1.10}]"#)).get(), r#"[{"level":1.10,"id":1}]"#);
    }

    #[test]
    fn an_areas_export_settings_go_as_saved() {
        let e = json!({ "ground": "blended", "download": "standard", "edge": "none", "tiles": "keep", "picture": 1024 });
        let r = request(&saved(json!({ "export": e })).to_string()).unwrap();
        let w = 49 + 160;
        assert_eq!(split(&r, w * w).2["export"], e);
    }

    #[test]
    fn an_imports_band_goes_only_when_shaped_or_stood_on_and_its_shadow_only_when_set() {
        let b64 = base64::engine::general_purpose::STANDARD;
        let import = |extra: Value| {
            let mut o = saved(json!({ "palette": ["@import:t"], "shadow": null }));
            for (k, v) in extra.as_object().into_iter().flatten() {
                o[k] = v.clone();
            }
            request(&o.to_string()).unwrap()
        };
        // Untouched: the area alone, as the import recorded it (keep.rs), and no shadow strength.
        let r = import(json!({}));
        assert_eq!(r.query, "name=t&tiles=3&tilesY=3&module=mod1");
        assert_eq!(split(&r, 49 * 49).0.len(), 49 * 49 * 4);
        // A band someone shaped (saved whole, flat at 0: neither fill), or something standing past the edge: the band goes.
        let w = 49 + 160;
        let shaped = json!({ "n": 80, "heights": b64.encode(vec![0u8; w * w * 4]), "materials": b64.encode(vec![0u8; w * w]) });
        assert_eq!(import(json!({ "band": shaped })).query, "name=t&tiles=3&tilesY=3&halo=80&module=mod1");
        let mut filled = shaped.clone();
        filled["filled"] = true.into();
        assert_eq!(import(json!({ "band": filled })).query, "name=t&tiles=3&tilesY=3&module=mod1", "still its fill");
        let tree = json!([{ "id": 1, "model": "m", "x": -3.0, "y": 2.0, "z": 0.0 }]);
        assert_eq!(import(json!({ "objects": tree })).query, "name=t&tiles=3&tilesY=3&halo=80&module=mod1");
        // The edge scenery rebuilt: the band goes, untouched, for the tiles along the edge to draw it.
        let rebuilt = import(json!({ "export": { "edge": "build" } }));
        assert_eq!(rebuilt.query, "name=t&tiles=3&tilesY=3&halo=80&module=mod1");
        assert_eq!(import(json!({ "export": { "edge": "original" } })).query, "name=t&tiles=3&tilesY=3&module=mod1");
        // Not an import: the band goes untouched, and the default strength.
        let r = request(&saved(json!({ "shadow": null })).to_string()).unwrap();
        assert_eq!(r.query, "name=t&tiles=3&tilesY=3&shadow=0.6&halo=80&module=mod1");
    }

    #[test]
    fn authoring_envelope_is_metadata_only_and_rejects_bad_input() {
        let mut layers = json!({
            "version": 1,
            "layers": [{"id":"design","name":"Cliff","kind":"vector","order":0,"visible":true,
                "locked":false,"opacity":0.5,"enabled":false,"properties":{"height":4}}],
            "assignments": [{"collection":"paintCurves","id":1,"layerId":"design"},
                {"collection":"paintCurves","id":"1","layerId":"design"}],
            "images": [{"id":"scan:A","layerId":"design","source":{"kind":"underlay","name":"t","layer":"scan:A"},
                "x":1,"y":2,"w":3,"h":4,"angle":0.25}],
            "extensions": {"vendor":{"keep":true}}
        });
        for (id, kind) in [("base", "terrain"), ("roads", "vector"), ("water", "vector"), ("objects", "objects")] {
            layers["layers"].as_array_mut().unwrap().push(json!({"id":id,"name":id,"kind":kind,"order":0,
                "visible":true,"locked":false,"opacity":1,"enabled":true,"properties":{}}));
        }
        let old = saved(json!({"kind":"interior"}));
        let mut new = old.clone();
        new["authoringLayers"] = layers.clone();
        new["paintCurves"] = json!([{"id":1,"featureKind":"cliff","authoringOnly":true,
            "anchors":[{"x":2,"y":4}]}]);
        let a = request(&old.to_string()).unwrap();
        let b = request(&new.to_string()).unwrap();
        let (ah, am, aj) = split(&a, 49 * 49);
        let (bh, bm, bj) = split(&b, 49 * 49);
        assert_eq!(ah, bh);
        assert_eq!(am, bm);
        assert!(aj.get("authoringLayers").is_none());
        assert_eq!(bj["authoringLayers"], layers);
        assert_eq!(bj["paintCurves"], new["paintCurves"]);
        for (key, invalid) in [
            ("version", json!(2)),
            ("layers", json!({})),
            ("assignments", json!([{"collection":"things","id":4,"layerId":"missing"}])),
            ("images", json!([{"id":"bad/../","layerId":"design"}])),
            ("extensions", json!({"oversize":"x".repeat(8 * 1024 * 1024)})),
        ] {
            let mut bad = layers.clone();
            bad[key] = invalid;
            assert!(validate_authoring_layers(Some(&bad)).is_err(), "{key}");
        }
        let mut bad = layers.clone();
        bad["images"][0]["w"] = json!(0);
        assert!(validate_authoring_layers(Some(&bad)).is_err());
        bad = layers.clone();
        bad["assignments"][1]["id"] = json!(1);
        assert!(validate_authoring_layers(Some(&bad)).is_err());
    }

    #[test]
    fn editor_metadata_and_blend_survive_the_cli_halo_request() {
        let mut blend = vec![0u8; 49 * 49 * 2];
        let k = 2 * (12 * 49 + 10);
        blend[k..k + 2].copy_from_slice(&[1, 127]);
        let o = saved(json!({
            "palette": ["grassMedium", "floorCobble"],
            "blend": base64::engine::general_purpose::STANDARD.encode(blend),
            "groups": [{"id":"group-a","members":["object:1","thing:1","original:WaypointList:0:return"]}],
            "paintCurves": [{"id":"road-a","anchors":[{"x":2,"y":4}],"runs":[[7,3,0]]}],
            "nextObjectId": 12, "nextThingId": 13, "created": "test-created",
            "originals": {"removed":["WaypointList:1:old"],"moved":{"WaypointList:0:return":{"x":3}},"edited":{}}
        }));
        let r = request(&o.to_string()).unwrap();
        let w = 49 + 160;
        let (_, _, j) = split(&r, w * w);
        for key in ["groups", "paintCurves", "nextObjectId", "nextThingId", "created", "originals"] {
            assert_eq!(j[key], o[key], "{key}");
        }
        assert_eq!(j["editorThings"], o["things"]);
        assert!(j["things"][0].get("label").is_none());
        let bytes = base64::engine::general_purpose::STANDARD.decode(j["blend"].as_str().unwrap()).unwrap();
        let at = 2 * ((80 + 12) * w + 80 + 10);
        assert_eq!(&bytes[at..at + 2], &[1, 127]);
        assert_eq!(j["ambience"][0]["z"], 0.8);
    }

    #[test]
    fn a_cave_has_no_band_and_says_its_roof() {
        let o =
            saved(json!({ "kind": "underground", "roof": 6, "clearance": 0, "chasm": base64::engine::general_purpose::STANDARD.encode({
            let mut c = vec![0u8; 49 * 49]; c[50] = 1; c[51] = 1; c
        }) }));
        let r = request(&o.to_string()).unwrap();
        assert_eq!(r.query, "name=t&tiles=3&tilesY=3&shadow=0.5&kind=underground&roof=6&module=mod1");
        let (_, _, j) = split(&r, 49 * 49);
        assert_eq!(j["chasm"], json!([[50, 2]]));
    }

    #[test]
    fn numbers_are_written_as_javascript_writes_them() {
        for (v, js) in [
            (92.0, "92"),
            (-0.5, "-0.5"),
            (14.100933777020439, "14.100933777020439"),
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (1.5e-7, "1.5e-7"),
            (0.000001, "0.000001"),
            (-2.7203676593638306, "-2.7203676593638306"),
            (70.158_843_994_140_63, "70.15884399414062"),
            (0.5, "0.5"),
            (5e-324, "5e-324"),
            (1.7976931348623157e308, "1.7976931348623157e+308"),
        ] {
            assert_eq!(js_number_text(v), js, "{v}");
        }
        assert_eq!(js_numbers(r#"{ "a": [92.0, -1E2], "b\\\"92.0": "92.0" }"#), r#"{"a":[92,-100],"b\\\"92.0":"92.0"}"#);
    }

    #[test]
    fn the_engines_own_header_is_not_an_editor_area() {
        assert!(!is_editor_area(&json!({ "name": "t", "tiles": 3, "spacing": 0.625, "data": "t.f32" })));
        assert!(request(&saved(json!({ "atmosphere": null })).to_string()).is_err());
    }
}
