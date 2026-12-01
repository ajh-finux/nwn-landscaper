// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! The ground the generator cuts: the heights (a painted terrain's, else the built-in test terrain and its LS_FLAT and
//! rugged variants), where nothing can walk, and each tile's height level.

use super::{SHALLOW, TILE, VOID_BELOW};
use crate::{heightmap, objects};

const CLIFF: f32 = 4.0;

/// The built-in test terrain's cliff height as f32 bits (0: as `LS_CLIFF` says): `sim-check` sets it for each oracle file, so
/// it rebuilds the area that file was recorded on.
pub(crate) static CLIFF_OVERRIDE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Whether the built-in test terrain is flat: 0 as `LS_FLAT` says, 1 flat, 2 not (`sim-check` sets it, as the cliff height).
pub(crate) static FLAT_OVERRIDE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The cliff height: the override, else LS_CLIFF if set (to re-create an
/// oracle corpus's area without editing the constant), else CLIFF.
fn cliff_height() -> f32 {
    let bits = CLIFF_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed);
    if bits != 0 {
        return f32::from_bits(bits);
    }
    static H: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *H.get_or_init(|| std::env::var("LS_CLIFF").ok().and_then(|v| v.parse().ok()).unwrap_or(CLIFF))
}
const CLIFF_WIDTH: f32 = 0.6;

/// Ground nothing can walk on besides slopes: LS_FLAT's strip, deep water (unless the area walks it), a cave's void, a chasm.
pub(crate) fn blocked(x: f32, y: f32) -> bool {
    flat_blocked(x, y)
        || (heightmap::deep_water(x, y, SHALLOW) && !heightmap::walks_deep_water())
        || objects::scene().is_some_and(|s| s.blocks(x, y))
        || in_void(x, y)
        || in_chasm(x, y)
}

/// How much a walkable top may rise over a stride beyond the slope limit (m): a stair's riser. More is a wall: a rock's lip,
/// a bridge's side. (Landscaper's choice, not the engine's: the engine walks any walkable face, however steep.)
const TOP_RISER: f32 = 0.3;

/// The walkmesh sample at (x, y), `step` metres from the next, where a walkable top ([`objects::Scene::top_at`]) covers some of
/// its cell: its height, whether it is a wall, and whether nothing but the top's own rules block it (the top covers its centre,
/// so the ground's water, chasm and the top's own footprint under it don't). The height is the mean over the cell of the higher
/// of the ground and the top, so stairs become a ramp. A wall: somewhere in its cell the surface rises more over a stride (half a sample) than the slope limit allows plus [`TOP_RISER`]. Worked out on
/// the area's own points, so the tiles either side of an edge agree. None: no top near.
pub(crate) fn on_top(x: f32, y: f32, step: f32) -> Option<(f32, bool, bool)> {
    let scene = objects::scene()?;
    if !scene.near_top(x, y, 0.5 * step) {
        return None;
    }
    top_sample(x, y, step, &walk_ground, &|x, y| scene.top_at(x, y).map(|t| t.0))
}

/// [`on_top`] over ground `ground` and tops `top` (the highest top's height at a point, if any).
fn top_sample(
    x: f32,
    y: f32,
    step: f32,
    ground: &dyn Fn(f32, f32) -> f32,
    top: &dyn Fn(f32, f32) -> Option<f32>,
) -> Option<(f32, bool, bool)> {
    let f = step / 4.0;
    // The cell's 5 by 5 points f apart, each the higher of ground and top. (Each point of a row lies in some stride of a cell's,
    // so a wall between two cells is found by one of them.)
    let mut z = [[0.0f32; 5]; 5];
    let mut any = false;
    for (j, row) in z.iter_mut().enumerate() {
        for (i, v) in row.iter_mut().enumerate() {
            let (px, py) = (x + (i as f32 - 2.0) * f, y + (j as f32 - 2.0) * f);
            let g = ground(px, py);
            *v = match top(px, py) {
                Some(t) if t > g => {
                    any = true;
                    t
                }
                _ => g,
            };
        }
    }
    if !any {
        return None;
    }
    let mean = z.iter().flatten().sum::<f32>() / 25.0;
    let rise = 2.0 * f * (1.0 - super::WALKABLE_NZ * super::WALKABLE_NZ).sqrt() / super::WALKABLE_NZ + TOP_RISER;
    let wall = (0..5).any(|a| (0..3).any(|b| (z[a][b + 2] - z[a][b]).abs() > rise || (z[b + 2][a] - z[b][a]).abs() > rise));
    Some((mean, wall, top(x, y).is_some_and(|t| t > ground(x, y))))
}

/// The walkmesh's ground at area point (x, y), samples `step` metres apart: its height and whether it is blocked. The ground's
/// ([`height`], [`blocked`]), or a walkable top's where one covers it ([`on_top`]).
pub(crate) fn walk_point(x: f32, y: f32, step: f32) -> (f32, bool) {
    match on_top(x, y, step) {
        Some((z, wall, true)) => (z, wall || in_void(x, y) || objects::scene().is_some_and(|s| s.blocks(x, y))),
        Some((z, wall, false)) => (z, wall || blocked(x, y)),
        None => (walk_ground(x, y), blocked(x, y)),
    }
}

/// The ground creatures walk on at (x, y): [`height`], or the swim surface where the area walks deep water at swimming depth
/// ([`heightmap::swim_height`]).
pub(crate) fn walk_ground(x: f32, y: f32) -> f32 {
    heightmap::swim_height(x, y).unwrap_or_else(|| height(x, y))
}

/// The walk surface (surfacemat.2da row) of a walkable top over the ground at (x, y), if one is.
pub(crate) fn top_surface(x: f32, y: f32) -> Option<u32> {
    let scene = objects::scene()?;
    scene.top_at(x, y).filter(|(t, _)| *t > walk_ground(x, y)).map(|(_, s)| s)
}

/// Whether (x, y) is in a chasm (see `heightmap::fit_chasm`): nothing walks there, however flat its floor.
pub(super) fn in_chasm(x: f32, y: f32) -> bool {
    heightmap::current().is_some_and(|h| h.in_chasm(x, y))
}

/// Whether (x, y) is a cave's void: rock at its roof (nothing walks there).
pub(super) fn in_void(x: f32, y: f32) -> bool {
    heightmap::current().filter(|h| h.underground).is_some_and(|h| h.roof_at(x, y).is_some_and(|r| h.at(x, y) >= r - VOID_BELOW))
}

/// LS_FLAT: the same layout with no height: the cliff becomes a strip of non-walkable ground (x 24..25, y 10..40), to tell height from
/// topology. The rugged variant: terraced fractal noise over 8 x 8 tiles (stress test).
pub(crate) static RUGGED_OVERRIDE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Whether the built-in test terrain is the rugged one: the override, else `LS_RUGGED`.
pub(super) fn rugged() -> bool {
    match RUGGED_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => std::env::var_os("LS_RUGGED").is_some(),
    }
}

/// Value noise in [0, 1) on a unit lattice, smoothly interpolated.
fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let hash = |i: i32, j: i32| -> f32 {
        let mut h = (i as u32).wrapping_mul(374761393) ^ (j as u32).wrapping_mul(668265263) ^ seed.wrapping_mul(2246822519);
        h = (h ^ (h >> 13)).wrapping_mul(1274126177);
        ((h ^ (h >> 16)) & 0xffffff) as f32 / 16777216.0
    };
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - ix as f32, y - iy as f32);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let a = hash(ix, iy) + (hash(ix + 1, iy) - hash(ix, iy)) * sx;
    let b = hash(ix, iy + 1) + (hash(ix + 1, iy + 1) - hash(ix, iy + 1)) * sx;
    a + (b - a) * sy
}

/// Terraced fractal noise: 3 m steps whose edges are cliffs where the noise is steep and ramps where it is gentle.
fn rugged_height(x: f32, y: f32) -> f32 {
    let mut n = 0.0;
    let (mut amp, mut freq) = (1.0, 1.0 / 22.0);
    for o in 0..4 {
        n += amp * value_noise(x * freq, y * freq, 7 + o);
        amp *= 0.5;
        freq *= 2.0;
    }
    let t = n / 1.875 * 12.0 / 3.0; // ~0..4 terraces of 3 m
    let level = t.floor();
    let f = t - level;
    3.0 * (level + smoothstep(0.82, 1.0, f))
}

/// Whether the built-in test terrain is flat: the override, else `LS_FLAT`.
pub(super) fn flat() -> bool {
    match FLAT_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => std::env::var_os("LS_FLAT").is_some(),
    }
}

fn flat_blocked(x: f32, y: f32) -> bool {
    if heightmap::current().is_some() {
        return false;
    }
    flat() && (24.0..25.0).contains(&x) && y >= 10.0
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The terrain, in area coordinates (0..40 m each way, south-west origin): a hill in the north-west, and a 4 m plateau to the east
/// behind a cliff along x = 24, except for a ramp between y = 3 and y = 9.
pub(crate) fn height(x: f32, y: f32) -> f32 {
    if let Some(z) = heightmap::sample(x, y) {
        return z;
    }
    if rugged() {
        return rugged_height(x, y);
    }
    if flat() {
        return 0.0;
    }
    let hill = 2.5 * (-((x - 10.0).powi(2) + (y - 30.0).powi(2)) / 40.0).exp();
    let ramp = smoothstep(2.0, 4.0, y) * (1.0 - smoothstep(8.0, 10.0, y));
    let cliff = smoothstep(24.0, 24.0 + CLIFF_WIDTH, x);
    let slope = smoothstep(14.0, 26.0, x);
    let s = cliff + (slope - cliff) * ramp;
    hill * (1.0 - s) + cliff_height() * s
}

/// Where the tile model's vertex for area point (x, y) goes, vertices `step` metres apart, in the area, and the point whose height
/// and paint it takes: an interior's walls stand upright ([`heightmap::Heightmap::upright`]); elsewhere the point at its [`height`].
pub(super) fn render_point(x: f32, y: f32, step: f32) -> ([f32; 3], [f32; 2]) {
    heightmap::current().map_or_else(|| ([x, y, height(x, y)], [x, y]), |h| h.upright(x, y, step))
}

/// The ground's unit normal at area point (x, y): the painted terrain's ([`heightmap::Heightmap::normal`]), else
/// the built-in test terrain's slope over 0.625 m each way.
pub(crate) fn ground_normal(x: f32, y: f32) -> [f32; 3] {
    if let Some(h) = heightmap::current() {
        return h.normal(x, y);
    }
    let d = 0.625;
    let east = (height(x + d, y) - height(x - d, y)) / (2.0 * d);
    let north = (height(x, y + d) - height(x, y - d)) / (2.0 * d);
    let len = (east * east + north * north + 1.0).sqrt();
    [-east / len, -north / len, 1.0 / len]
}

/// The engine's height step between tile levels (the .set's Transition).
pub(super) const TRANSITION: f32 = 5.0;

/// The generated `.set`'s height step: [`TRANSITION`], or the original tileset's when an import keeps some of its tiles (they
/// stand at their own `Tile_Height` steps).
pub(crate) fn transition() -> f32 {
    crate::keep::plan().filter(|p| p.count() > 0).map_or(TRANSITION, |p| p.transition)
}

/// A tile's height level: its mean ground height in TRANSITION steps. The engine expects a tile's ground near Tile_Height *
/// Transition; pathing across tiles fails once ground strays ~2.5-4 m from it. A chasm's depths are left out of the mean (unless
/// the whole tile is chasm): a tile half chasm would otherwise sit 10 m under the ground creatures walk on.
pub(super) fn tile_level(tx: usize, ty: usize) -> i32 {
    if let Some(t) = crate::keep::kept(tx, ty) {
        return t.height;
    }
    if std::env::var_os("LS_NOLEVEL").is_some() {
        return 0;
    }
    let n = 10;
    let hm = heightmap::current().filter(|h| !h.rim.is_empty());
    let (mut sum, mut count, mut all) = (0.0, 0, 0.0);
    for j in 0..=n {
        for i in 0..=n {
            let (x, y) = (tx as f32 * TILE + i as f32, ty as f32 * TILE + j as f32);
            // (the walked ground: the engine's pathing wants the walkmesh near the tile's level, and a swimmer's is over the bed)
            let z = walk_ground(x, y);
            all += z;
            if !hm.as_ref().is_some_and(|h| h.in_chasm(x, y)) {
                sum += z;
                count += 1;
            }
        }
    }
    let mean = if count > 0 { sum / count as f32 } else { all / ((n + 1) * (n + 1)) as f32 };
    let level = (mean / transition()).round() as i32;
    // A rebuilt boundary tile that keeps the original border stands where the original did, which the border's models meet, when
    // that is within a step of its own ground.
    match crate::keep::border(tx, ty) {
        Some(t) if (mean / transition() - t.height as f32).abs() <= 1.0 => t.height,
        _ => level,
    }
}

#[cfg(test)]
mod top_tests {
    use super::top_sample;

    const STEP: f32 = 0.625;
    fn flat(_: f32, _: f32) -> f32 {
        0.0
    }

    /// The samples along y = 0 from x = -1.875 to 6.25 m: (height, wall) each, over flat ground and the top `top`.
    fn row(top: &dyn Fn(f32, f32) -> Option<f32>) -> Vec<(f32, bool)> {
        (-3..=10).map(|i| top_sample(i as f32 * STEP, 0.0, STEP, &flat, top).map_or((0.0, false), |(z, w, _)| (z, w))).collect()
    }

    /// Whether a creature walks the row from its first sample to its last: no wall, and no step steeper than the slope limit.
    fn walked(r: &[(f32, bool)]) -> bool {
        let max_rise = STEP * (1.0 - super::super::WALKABLE_NZ.powi(2)).sqrt() / super::super::WALKABLE_NZ;
        r.iter().all(|s| !s.1) && r.windows(2).all(|w| (w[1].0 - w[0].0).abs() <= max_rise)
    }

    #[test]
    fn stairs_and_a_ramp_join_the_ground_and_rise_as_a_ramp() {
        // 0.2 m risers on 0.3 m treads from x = 0 to 3 m, then a 2 m landing.
        let stairs = |x: f32, y: f32| (y.abs() < 2.0 && (0.0..5.0).contains(&x)).then(|| 0.2 * ((x.min(3.0) / 0.3).floor() + 1.0));
        let r = row(&stairs);
        // Up to the landing (x = 3.75 m); past it the landing's far side drops 2.2 m: a wall.
        assert!(walked(&r[..10]), "{r:?}");
        assert!(r[11].1);
        // On the landing, its height.
        assert!((r[9].0 - 2.2).abs() < 1e-3, "{r:?}");
        let ramp = |x: f32, y: f32| (y.abs() < 2.0 && (0.0..5.0).contains(&x)).then_some(0.5 * x);
        assert!(walked(&row(&ramp)[..10]));
    }

    #[test]
    fn a_rock_with_a_lip_is_walked_on_top_but_not_climbed() {
        let rock = |x: f32, y: f32| (y.abs() < 3.0 && (0.0..4.0).contains(&x)).then_some(1.0);
        let r = row(&rock);
        assert!(!walked(&r));
        // A wall at each lip, walkable ground on top between them.
        let walls: Vec<usize> = r.iter().enumerate().filter(|s| s.1.1).map(|s| s.0).collect();
        assert!(!walls.is_empty() && walls.iter().all(|&i| i <= 4 || i >= 8), "{walls:?}");
        assert!(r[5..8].iter().all(|s| (s.0 - 1.0).abs() < 1e-6 && !s.1), "{r:?}");
        // A half-metre lip is a step up, not a wall: under the riser and the slope over a stride.
        let low = |x: f32, y: f32| (y.abs() < 3.0 && (0.0..4.0).contains(&x)).then_some(0.5);
        assert!(row(&low).iter().all(|s| !s.1));
    }

    #[test]
    fn a_bridge_over_a_chasm_is_walked_at_its_deck_and_the_centre_says_so() {
        let chasm = |x: f32, _: f32| if (1.0..4.0).contains(&x) { -10.0 } else { 0.0 };
        let deck = |x: f32, y: f32| (y.abs() < 1.5 && (0.5..4.5).contains(&x)).then_some(0.1);
        let s = top_sample(2.5, 0.0, STEP, &chasm, &deck).unwrap();
        assert!((s.0 - 0.1).abs() < 1e-5 && !s.1 && s.2, "{s:?}");
        // Off the deck's side: the chasm's wall.
        assert!(top_sample(2.5, 1.5, STEP, &chasm, &deck).unwrap().1);
        // Its ends meet the ground within the riser: walked on.
        assert!(!top_sample(0.5, 0.0, STEP, &chasm, &deck).unwrap().1);
        // A top under the ground (a buried base) gives nothing.
        assert_eq!(top_sample(2.5, 0.0, STEP, &flat, &|_, _| Some(-0.2)), None);
    }
}
