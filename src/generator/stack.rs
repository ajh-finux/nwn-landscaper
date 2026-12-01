// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Stacked tiles for NWNX WalkLayers (plenarius/unified, `Plugins/WalkLayers`): a bridge's deck over lower ground, walked over and
//! under at once. The engine finds heights and plans paths in 2D, so the plugin swaps in a walkmesh of one layer by a creature's
//! height. The area places a tile with every layer (what clients draw and click on); the tileset also holds a tile for each layer,
//! never placed, each with its layer's walkmesh and its own path node; [`config`] says which, in `<area>.jui` in the hak.
//!
//! Only a tile with walkable ground well under the deck is stacked ([`Pressed`]): everywhere else the deck is pressed into the
//! ground, as where it rests on the rims, and those tiles are plain tiles with the deck in their walkmesh. The tiles not stacked
//! are worked out first ([`deck_view`]), beside each stacked tile's two layers at once, so their seams are walkable where either
//! layer's is; then each layer of the stacked tiles is fitted to them, its own side of a seam giving way where it has nothing
//! there. The floor layer is the area plan's tile. The deck layer is the ground with the deck pressed into it, so the deck and
//! the rims it rests on are one walkmesh, cut like any other tile.

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use super::plan::{Walk, area_plan, plan_digest, plan_rounds_with, sim_area_of, simulate_all, walkmesh_on};
use super::{MAT_NONWALK, TILE, WALKABLE_NZ, aabb_body, mdl, num, tile_level, tile_name, tiles_x, tiles_y, transition, walk_ground};
use crate::heightmap::{self, Bridge};

/// A deck this far (m) over the ground under it is a layer of its own; nearer, it rests on the ground.
const OVER: f32 = 0.5;
/// Less room (m) than this under a deck and creatures under it would stand in it: said in the export.
const HEADROOM: f32 = 2.5;
/// The deck's thickness (m), drawn.
const THICK: f32 = 0.4;
/// The deck's texture (the base game's planks) and walkmesh surface (surfacemat.2da: wood).
const PLANKS: &str = "tin01_plank";
const MAT_WOOD: u32 = 5;

/// The resource type of [`config`] in the hak, `<area>.jui`: the game has no JSON type, and nothing else opens a JUI by an area's
/// resref (the plugin's README, "Setup file").
pub(super) const CONFIG_TYPE: mg_core::ResType = mg_core::ResType::JUI;

/// The area's stacked tiles.
pub(crate) struct Layers {
    /// The stacked tiles (indices, rows from the south), in order.
    pub(crate) tiles: Vec<usize>,
    /// Each one's deck layer: walkmesh (the plan's, before surfaces) and path node.
    pub(crate) deck: Vec<(Walk, (char, u8))>,
    /// Each one's z between its layers, over its base: the floor layer below, the deck above.
    pub(crate) split: Vec<f32>,
    /// Whether the game's planner (the simulator) walks each bridge from end to end on the deck layer.
    pub(crate) crossed: Vec<bool>,
    /// Each one's placed tile's path node: joining every pair of exits either layer's joins ([`joined_node`]).
    pub(crate) placed: Vec<(char, u8)>,
}

/// The loaded area's bridges.
fn bridges() -> Vec<Bridge> {
    heightmap::current().map_or_else(Vec::new, |h| h.bridges.clone())
}

/// The highest deck over area point (x, y), if any.
fn deck_at(bridges: &[Bridge], x: f32, y: f32) -> Option<f32> {
    bridges.iter().filter_map(|b| b.deck_at(x, y)).reduce(f32::max)
}

/// Whether a creature stands on the ground at (x, y): no steeper than the walkmesh's slope limit (a cliff under a deck's end is not).
fn level(x: f32, y: f32) -> bool {
    let s = 0.3125;
    let g = walk_ground;
    let steep = ((g(x + s, y) - g(x - s, y)).abs()).max((g(x, y + s) - g(x, y - s)).abs()) / (2.0 * s);
    steep < (1.0 - WALKABLE_NZ * WALKABLE_NZ).sqrt() / WALKABLE_NZ
}

/// Points 0.3125 m apart over tile (tx, ty) (area metres), its edges included.
fn points(tx: usize, ty: usize) -> impl Iterator<Item = (f32, f32)> {
    let step = 0.3125;
    let n = (TILE / step).round() as usize;
    let (x0, y0) = (tx as f32 * TILE, ty as f32 * TILE);
    (0..=n).flat_map(move |j| (0..=n).map(move |i| (x0 + i as f32 * step, y0 + j as f32 * step)))
}

/// Where the area's decks are layers of their own, and the ground the area plan has with the other decks pressed into it.
pub(crate) struct Pressed {
    bridges: Vec<Bridge>,
    /// By tile: stacked.
    stacked: Vec<bool>,
}

impl Pressed {
    /// The deck over (x, y) when it is over walkable ground more than [`OVER`] under it.
    fn over(&self, x: f32, y: f32) -> Option<f32> {
        deck_at(&self.bridges, x, y).filter(|&d| d - walk_ground(x, y) > OVER && level(x, y))
    }

    /// A stacked tile's floor layer at (x, y) (height, blocked; `step` apart): a deck where it is not [`Pressed::over`] the
    /// ground, else the ground's ([`super::terrain::walk_point`]).
    pub(super) fn point(&self, x: f32, y: f32, step: f32) -> (f32, bool) {
        match deck_at(&self.bridges, x, y) {
            Some(d) if self.over(x, y).is_none() => (d, false),
            _ => super::terrain::walk_point(x, y, step),
        }
    }
}

/// The loaded area's decks, None without any over walkable ground; worked out once a terrain.
pub(super) fn pressed() -> Option<Arc<Pressed>> {
    static CACHE: Mutex<Option<(u64, Option<Arc<Pressed>>)>> = Mutex::new(None);
    let serial = heightmap::current().map_or(0, |h| h.serial);
    let mut cache = CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((s, p)) = cache.as_ref()
        && *s == serial
    {
        return p.clone();
    }
    let bridges = bridges();
    let p = (!bridges.is_empty()).then(|| Pressed { stacked: Vec::new(), bridges }).and_then(|mut p| {
        let w = tiles_x();
        p.stacked = (0..w * tiles_y()).map(|i| points(i % w, i / w).any(|(x, y)| p.over(x, y).is_some())).collect();
        if let Some(i) = (0..p.stacked.len()).find(|&i| p.stacked[i] && crate::keep::kept(i % w, i / w).is_some()) {
            eprintln!("  bridge: tile ({}, {}) is an original tile kept as it was: no stacked tiles", i % w, i / w);
            return None;
        }
        p.stacked.contains(&true).then(|| Arc::new(p))
    });
    *cache = Some((serial, p.clone()));
    p
}

/// The area's layers worked out together (see the module comment).
pub(super) struct DeckView {
    pressed: Arc<Pressed>,
    /// The area plan's tiles held as given: the kept ones, and the tiles not stacked as they are with both layers beside them.
    held: Vec<Option<(Walk, char, u8)>>,
    /// The deck layer: every tile's walkmesh and path node, and each stacked tile's split (by tile).
    walks: Vec<Walk>,
    nodes: Vec<(char, u8)>,
    split: Vec<f32>,
}

impl DeckView {
    /// `kept` (the area plan's tiles held as given) with the tiles not stacked as they are beside both layers.
    pub(super) fn hold(&self, kept: &mut [Option<(Walk, char, u8)>]) {
        kept.clone_from_slice(&self.held);
    }
}

/// The area's tiles not stacked, and its deck layer (see the module comment), `kept` tiles as given; None without stacked tiles.
pub(super) fn deck_view(kept: &[Option<(Walk, char, u8)>]) -> Option<DeckView> {
    let pressed = pressed()?;
    let (bridges, stacked) = (&pressed.bridges, &pressed.stacked);
    let w = tiles_x();
    let point = |x: f32, y: f32, step: f32| deck_at(bridges, x, y).map_or_else(|| super::terrain::walk_point(x, y, step), |d| (d, false));
    let on_deck = |i: usize| walkmesh_on(i % w, i / w, &point);
    // First the tiles not stacked, beside each stacked tile's two layers in one (held, so only their side of a seam gives way):
    // a seam walkable on either layer stays walkable on theirs.
    let mut both = kept.to_vec();
    for i in (0..stacked.len()).filter(|&i| stacked[i] && kept[i].is_none()) {
        let floor = walkmesh_on(i % w, i / w, &|x, y, step| pressed.point(x, y, step));
        both[i] = Some((placed(&floor, &on_deck(i), i % w, i / w), 'A', 0));
    }
    let mut walks: Vec<Walk> = (0..stacked.len()).map(|i| both[i].as_ref().map_or_else(|| on_deck(i), |k| k.0.clone())).collect();
    let nodes = plan_rounds_with(&mut walks, &both);
    let held: Vec<_> =
        (0..stacked.len()).map(|i| if stacked[i] { kept[i].clone() } else { Some((walks[i].clone(), nodes[i].0, nodes[i].1)) }).collect();
    // Then the deck layer of the stacked tiles, fitted to them. (Nothing walkable of the floor layer: the ground under the split
    // is shut, the canyon floor beside the deck too.)
    let split: Vec<f32> = (0..stacked.len()).map(|i| if stacked[i] { split_of(&pressed, i % w, i / w) } else { 0.0 }).collect();
    let mut walks: Vec<Walk> =
        (0..stacked.len()).map(|i| held[i].as_ref().map_or_else(|| on_deck(i).shut_below(split[i]), |k| k.0.clone())).collect();
    let nodes = plan_rounds_with(&mut walks, &held);
    Some(DeckView { pressed, held, walks, nodes, split })
}

/// The deck layer of the plan last worked out, for [`layers`].
static VIEW: Mutex<Option<(Arc<(Vec<Walk>, Vec<(char, u8)>)>, Arc<DeckView>)>> = Mutex::new(None);

/// Keeps `plan`'s deck layer, for [`layers`].
pub(super) fn remember(plan: &Arc<(Vec<Walk>, Vec<(char, u8)>)>, view: Option<DeckView>) {
    *VIEW.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = view.map(|v| (plan.clone(), Arc::new(v)));
}

/// The area's stacked tiles, None without any; worked out once a plan.
pub(crate) fn layers() -> Option<Arc<Layers>> {
    type Plan = Arc<(Vec<Walk>, Vec<(char, u8)>)>;
    static CACHE: Mutex<Option<(Plan, Option<Arc<Layers>>)>> = Mutex::new(None);
    pressed()?;
    let plan = area_plan();
    let mut cache = CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((p, l)) = cache.as_ref()
        && Arc::ptr_eq(p, &plan)
    {
        return l.clone();
    }
    let view = VIEW.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().filter(|(p, _)| Arc::ptr_eq(p, &plan));
    let l = view.map(|(_, v)| Arc::new(plan_layers(&v, &plan.1)));
    *cache = Some((plan, l.clone()));
    l
}

/// [`layers`] of the deck layer given, `floor` the floor layer's path nodes (the area plan's).
fn plan_layers(v: &DeckView, floor: &[(char, u8)]) -> Layers {
    let tiles: Vec<usize> = (0..v.pressed.stacked.len()).filter(|&i| v.pressed.stacked[i]).collect();
    // From the ground 3 m beyond each end to 3 m beyond the other, as a creature on the deck layer plans it.
    let ends: Vec<_> = v
        .pressed
        .bridges
        .iter()
        .map(|b| {
            let (dx, dy) = (b.to[0] - b.from[0], b.to[1] - b.from[1]);
            let k = 3.0 / dx.hypot(dy);
            ((b.from[0] - dx * k, b.from[1] - dy * k), (b.to[0] + dx * k, b.to[1] + dy * k))
        })
        .collect();
    let routes = simulate_all(&sim_area_of(&v.walks, &v.nodes), plan_digest(&v.walks, &v.nodes), &ends, i64::MAX);
    let crossed = ends.iter().zip(&routes).map(|((_, to), r)| (r.end.0 - to.0).hypot(r.end.1 - to.1) < 1.5).collect();
    let deck = tiles.iter().map(|&i| (v.walks[i].clone(), v.nodes[i])).collect();
    let split = tiles.iter().map(|&i| v.split[i]).collect();
    let placed = tiles
        .iter()
        .map(|&i| {
            joined_node(floor[i], v.nodes[i]).unwrap_or_else(|| {
                eprintln!(
                    "  bridge: tile ({}, {}): no path node joins both layers' exits; clicks onto its deck from near by fail",
                    i % tiles_x(),
                    i / tiles_x()
                );
                floor[i]
            })
        })
        .collect();
    Layers { tiles, deck, split, crossed, placed }
}

/// The layout joining every pair of exits `a`'s or `b`'s joins, with the fewest other joins, then the fewest other exits. Clients
/// plan clicks on the placed tile's path node alone, which knows nothing of layers (the plugin's README, "Building the tiles").
pub(super) fn joined_node(a: (char, u8), b: (char, u8)) -> Option<(char, u8)> {
    use std::collections::{HashMap, HashSet};
    let layouts = crate::pathnode::layouts();
    let key = |p: crate::pathnode::Pt| ((p.0 * 100.0).round() as i32, (p.1 * 100.0).round() as i32);
    // The exits joined, as groups merged where they share one.
    let mut joined: Vec<HashSet<(i32, i32)>> = Vec::new();
    for l in layouts.iter().filter(|l| [a, b].contains(&(l.letter, l.orientation))) {
        for n in &l.nodes {
            let mut group: HashSet<_> = n.iter().map(|&p| key(p)).collect();
            let (meet, apart): (Vec<_>, Vec<_>) = joined.into_iter().partition(|g| !g.is_disjoint(&group));
            group.extend(meet.into_iter().flatten());
            joined = apart;
            joined.push(group);
        }
    }
    let need: usize = joined.iter().map(HashSet::len).sum();
    layouts
        .iter()
        .filter_map(|l| {
            let node: HashMap<_, usize> = l.nodes.iter().enumerate().flat_map(|(k, n)| n.iter().map(move |&p| (key(p), k))).collect();
            let mut used = HashSet::new();
            for g in &joined {
                let of: HashSet<_> = g.iter().map(|p| node.get(p)).collect();
                if of.len() != 1 || of.contains(&None) {
                    return None;
                }
                used.extend(of);
            }
            Some(((joined.len() - used.len(), node.len() - need), (l.letter, l.orientation)))
        })
        .min_by_key(|(score, _)| *score)
        .map(|(_, n)| n)
}

/// The z between stacked tile (tx, ty)'s layers, over its base: halfway between the highest ground a creature stands on under its
/// deck and the deck's lowest over it.
fn split_of(p: &Pressed, tx: usize, ty: usize) -> f32 {
    let base = tile_level(tx, ty) as f32 * transition();
    let (mut floor, mut deck, mut cramped) = (f32::MIN, f32::MAX, false);
    for (x, y) in points(tx, ty) {
        if let Some(d) = p.over(x, y) {
            let g = walk_ground(x, y);
            floor = floor.max(g);
            deck = deck.min(d);
            cramped |= d - g < HEADROOM;
        }
    }
    if cramped {
        eprintln!("  bridge over tile ({tx}, {ty}): less than {HEADROOM} m under the deck in places");
    }
    (floor + deck) / 2.0 - base
}

/// Face `f` of tile (tx, ty)'s walkmesh `w`: its middle (area x, y; z over the tile's base) and whether it lies on a deck.
fn on_deck(bridges: &[Bridge], w: &Walk, f: [u32; 3], tx: usize, ty: usize) -> ([f32; 3], bool) {
    let base = tile_level(tx, ty) as f32 * transition();
    let (ox, oy) = (tx as f32 * TILE + TILE / 2.0, ty as f32 * TILE + TILE / 2.0);
    let c = f.map(|v| w.verts[v as usize]);
    let (x, y, z) =
        ((c[0][0] + c[1][0] + c[2][0]) / 3.0 + ox, (c[0][1] + c[1][1] + c[2][1]) / 3.0 + oy, (c[0][2] + c[1][2] + c[2][2]) / 3.0);
    ([x, y, z], deck_at(bridges, x, y).is_some_and(|d| (d - base - z).abs() < 0.25))
}

/// Tile (tx, ty)'s walkmesh with its surfaces (`surfaced` before): the walkable faces on a deck wood.
pub(super) fn wooden(mut w: Walk, tx: usize, ty: usize) -> Walk {
    let bridges = bridges();
    if bridges.is_empty() {
        return w;
    }
    let on: Vec<bool> = w.faces.iter().map(|(f, _)| on_deck(&bridges, &w, *f, tx, ty).1).collect();
    for ((_, m), on) in w.faces.iter_mut().zip(on) {
        if on && *m != MAT_NONWALK {
            *m = MAT_WOOD;
        }
    }
    w
}

/// The heights over tile (tx, ty)'s base of `w`'s walkable faces over tile point (x, y) (tile-centred).
fn walkable_at(w: &Walk, x: f32, y: f32) -> impl Iterator<Item = f32> + '_ {
    w.faces.iter().filter(|(_, m)| *m != MAT_NONWALK).filter_map(move |(f, _)| {
        let [a, b, c] = f.map(|v| w.verts[v as usize]);
        let d = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
        let l1 = ((b[1] - c[1]) * (x - c[0]) + (c[0] - b[0]) * (y - c[1])) / d;
        let l2 = ((c[1] - a[1]) * (x - c[0]) + (a[0] - c[0]) * (y - c[1])) / d;
        let l3 = 1.0 - l1 - l2;
        (d != 0.0 && l1 >= -1e-4 && l2 >= -1e-4 && l3 >= -1e-4).then(|| l1 * a[2] + l2 * b[2] + l3 * c[2])
    })
}

/// Room (m) a click's line along a deck needs clear of non-walkable faces: from this under the deck to [`CLEAR_ABOVE`] over it.
const CLEAR_BELOW: f32 = 0.1;
const CLEAR_ABOVE: f32 = 2.1;

/// The placed tile's walkmesh, the one clients click on, built to the plugin's README ("Building the tiles"): the deck layer's
/// faces on the deck where the floor layer has none walkable, first (the client takes the first walkable face under a point);
/// then the floor layer's, but for its non-walkable faces in a creature's way on the deck (a cliff under its end); welded where
/// they meet, the client following shared edges only. The floor layer tile keeps those faces: the server walks the layer tiles.
pub(super) fn placed(floor: &Walk, deck: &Walk, tx: usize, ty: usize) -> Walk {
    let bridges = bridges();
    let (ox, oy) = (tx as f32 * TILE + TILE / 2.0, ty as f32 * TILE + TILE / 2.0);
    let corners = |w: &Walk, f: [u32; 3]| f.map(|v| w.verts[v as usize]);
    let top: Vec<([u32; 3], u32)> = deck
        .faces
        .iter()
        .filter(|(f, _)| {
            let (c, on) = on_deck(&bridges, deck, *f, tx, ty);
            on && !walkable_at(floor, c[0] - ox, c[1] - oy).any(|z| (z - c[2]).abs() < 0.25)
        })
        .copied()
        .collect();
    let walked: Vec<[[f32; 3]; 3]> = top.iter().filter(|(_, m)| *m != MAT_NONWALK).map(|(f, _)| corners(deck, *f)).collect();
    let in_way = |t: [[f32; 3]; 3]| {
        let (lo, hi) = t.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])));
        walked.iter().any(|d| {
            let (dlo, dhi) = d.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])));
            hi > dlo - CLEAR_BELOW && lo < dhi + CLEAR_ABOVE && overlap(d, &t)
        })
    };
    let low = floor.faces.iter().filter(|(f, m)| *m != MAT_NONWALK || !in_way(corners(floor, *f)));
    // One vertex a point, so the deck and the ground share theirs where they meet.
    let (mut verts, mut at) = (Vec::new(), std::collections::HashMap::new());
    let mut index = |p: [f32; 3]| {
        *at.entry(p.map(|c| (c * 1000.0).round() as i64)).or_insert_with(|| {
            verts.push(p);
            verts.len() as u32 - 1
        })
    };
    let whole = |(f, _): &([u32; 3], u32)| f[0] != f[1] && f[1] != f[2] && f[2] != f[0];
    let mut faces: Vec<([u32; 3], u32)> = top.iter().map(|(f, m)| (f.map(|v| index(deck.verts[v as usize])), *m)).filter(whole).collect();
    let decked = faces.len();
    faces.extend(low.map(|(f, m)| (f.map(|v| index(floor.verts[v as usize])), *m)).filter(whole));
    let faces = weld(&verts, faces, decked);
    let used: std::collections::HashSet<u32> = faces.iter().flat_map(|(f, _)| *f).collect();
    // (No vertex left only to a dropped face.)
    let keep: Vec<u32> = (0..verts.len() as u32).filter(|v| used.contains(v)).collect();
    let mut new = vec![0; verts.len()];
    for (k, &v) in keep.iter().enumerate() {
        new[v as usize] = k as u32;
    }
    Walk::new(keep.iter().map(|&v| verts[v as usize]).collect(), faces.into_iter().map(|(f, m)| (f.map(|v| new[v as usize]), m)).collect())
}

/// `faces` (the first `decked` on the deck, the others the ground) split where a walkable vertex of one part lies inside an edge of
/// the other's, so the two meet edge to edge.
fn weld(verts: &[[f32; 3]], mut faces: Vec<([u32; 3], u32)>, mut decked: usize) -> Vec<([u32; 3], u32)> {
    let mut of = [std::collections::HashSet::new(), std::collections::HashSet::new()];
    for (k, (f, m)) in faces.iter().enumerate() {
        if *m != MAT_NONWALK {
            of[usize::from(k >= decked)].extend(f.iter().copied());
        }
    }
    let inside = |a: [f32; 3], b: [f32; 3], p: [f32; 3]| {
        let d: [f32; 3] = std::array::from_fn(|i| b[i] - a[i]);
        let len2 = d.iter().map(|c| c * c).sum::<f32>();
        let t = (0..3).map(|i| (p[i] - a[i]) * d[i]).sum::<f32>() / len2;
        let off = (0..3).map(|i| (a[i] + d[i] * t - p[i]).powi(2)).sum::<f32>().sqrt();
        len2 > 0.0 && t * len2.sqrt() > 1e-3 && (1.0 - t) * len2.sqrt() > 1e-3 && off < 1e-3
    };
    let mut k = 0;
    while k < faces.len() {
        let (f, m) = faces[k];
        let other = &of[usize::from(k < decked)];
        let split = (0..3).find_map(|e| {
            let (a, b) = (f[e], f[(e + 1) % 3]);
            other.iter().find(|&&v| inside(verts[a as usize], verts[b as usize], verts[v as usize])).map(|&v| (e, v))
        });
        match split {
            Some((e, v)) => {
                let (a, b, c) = (f[e], f[(e + 1) % 3], f[(e + 2) % 3]);
                faces[k] = ([a, v, c], m);
                faces.insert(k + 1, ([v, b, c], m));
                if k < decked {
                    decked += 1;
                }
            }
            None => k += 1,
        }
    }
    faces
}

/// Whether triangles `a` and `b` overlap seen from above, more than touching (separating axes).
fn overlap(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3]) -> bool {
    let axes = (0..3).flat_map(|k| [(a, k), (b, k)]).map(|(t, k)| {
        let (p, q) = (t[k], t[(k + 1) % 3]);
        [q[1] - p[1], p[0] - q[0]]
    });
    for n in axes {
        let span = |t: &[[f32; 3]; 3]| {
            t.iter().map(|p| p[0] * n[0] + p[1] * n[1]).fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)))
        };
        let ((a_lo, a_hi), (b_lo, b_hi)) = (span(a), span(b));
        let eps = 1e-3 * n[0].hypot(n[1]);
        if a_hi <= b_lo + eps || b_hi <= a_lo + eps {
            return false;
        }
    }
    true
}

/// A variant tile's model: its walkmesh alone (it is never drawn).
pub(super) fn variant_model(name: &str, w: &Walk) -> String {
    let mut s = format!(
        "newmodel {name}\nsetsupermodel {name} NULL\nclassification tile\nsetanimationscale 1\n\
         beginmodelgeom {name}\nnode dummy {name}\n  parent NULL\nendnode\n\
         node aabb {name}_wg\n  parent {name}\n  ambient 0.2 0.2 0.2\n  diffuse 0.8 0.8 0.8\n  specular 0 0 0\n  shininess 1\n  render 0\n"
    );
    aabb_body(&mut s, w);
    let _ = writeln!(s, "endnode\nendmodelgeom {name}\ndonemodel {name}");
    s
}

/// Stacked tile (tx, ty)'s layer tiles' models: `f` the floor, `d` the deck.
pub(super) fn variant_name(tx: usize, ty: usize, deck: bool) -> String {
    format!("{}{}", tile_name(tx, ty), if deck { 'd' } else { 'f' })
}

/// The tileset ids of stacked tile `k`'s layer tiles (floor, deck): after the area's own.
pub(super) fn variant_ids(k: usize) -> [usize; 2] {
    let n = tiles_x() * tiles_y();
    [n + 2 * k, n + 2 * k + 1]
}

/// The WalkLayers configuration of the area (`Plugins/WalkLayers/README.md`).
pub(super) fn config(l: &Layers) -> serde_json::Value {
    let tiles: Vec<serde_json::Value> = l
        .tiles
        .iter()
        .zip(&l.split)
        .enumerate()
        .map(|(k, (&i, &split))| {
            let [floor, deck] = variant_ids(k);
            let split = (split * 1000.0).round() / 1000.0;
            serde_json::json!({
                "x": i % tiles_x(), "y": i / tiles_x(),
                "layers": [{ "tile": floor, "max": split }, { "tile": deck, "min": split }],
            })
        })
        .collect();
    serde_json::json!({ "version": 1, "tiles": tiles })
}

/// The decks over tile (tx, ty), drawn: a plank slab, cut at the tile's edges. `origin`: the tile's (0, 0, 0) in the area.
pub(super) fn deck_nodes(name: &str, tx: usize, ty: usize, origin: [f32; 3]) -> String {
    let mut s = String::new();
    let (x0, y0) = (tx as f32 * TILE, ty as f32 * TILE);
    for (k, b) in bridges().iter().enumerate() {
        let poly = clip(b.outline().to_vec(), [x0, y0, x0 + TILE, y0 + TILE]);
        if poly.len() < 3 {
            continue;
        }
        let g = slab(&poly, [x0, y0, x0 + TILE, y0 + TILE], origin);
        mdl::trimesh(&mut s, &format!("{name}_br{k}"), name, PLANKS, &g, &g.tris, |v| [(v[0] + origin[0]) / 2.0, (v[1] + origin[1]) / 2.0]);
    }
    s
}

/// `poly` (x, y, z; z flat or sloping evenly) cut to the rectangle `[x0, y0, x1, y1]` (Sutherland-Hodgman).
fn clip(mut poly: Vec<[f32; 3]>, r: [f32; 4]) -> Vec<[f32; 3]> {
    // Each side: which coordinate, the limit, and whether inside is below it.
    for (axis, limit, below) in [(0, r[0], false), (0, r[2], true), (1, r[1], false), (1, r[3], true)] {
        let inside = |p: &[f32; 3]| if below { p[axis] <= limit } else { p[axis] >= limit };
        let mut out = Vec::new();
        for k in 0..poly.len() {
            let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
            if inside(&a) {
                out.push(a);
            }
            if inside(&a) != inside(&b) {
                let t = (limit - a[axis]) / (b[axis] - a[axis]);
                out.push(std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t));
            }
        }
        poly = out;
        if poly.is_empty() {
            break;
        }
    }
    poly
}

/// A slab under the convex outline `poly` (area metres): its top, bottom, and sides where it is not cut by the tile's edge `r`;
/// tile-centred about `origin`.
fn slab(poly: &[[f32; 3]], r: [f32; 4], origin: [f32; 3]) -> mdl::Grid {
    let local = |p: [f32; 3], dz: f32| [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2] + dz];
    let mut g = mdl::Grid { verts: Vec::new(), tris: Vec::new() };
    let tri = |g: &mut mdl::Grid, t: [[f32; 3]; 3], up: [f32; 3]| {
        let n = super::face_normal(t);
        let t = if n[0] * up[0] + n[1] * up[1] + n[2] * up[2] < 0.0 { [t[0], t[2], t[1]] } else { t };
        let k = g.verts.len() as u32;
        g.verts.extend(t);
        g.tris.push([k, k + 1, k + 2]);
    };
    // (3 cm over the walkmesh, so the ground it rests on does not show through.)
    let (top, bottom): (Vec<_>, Vec<_>) = poly.iter().map(|&p| (local(p, 0.03), local(p, 0.03 - THICK))).unzip();
    for k in 1..poly.len() - 1 {
        tri(&mut g, [top[0], top[k], top[k + 1]], [0.0, 0.0, 1.0]);
        tri(&mut g, [bottom[0], bottom[k], bottom[k + 1]], [0.0, 0.0, -1.0]);
    }
    let centre = poly.iter().fold([0.0f32; 2], |c, p| [c[0] + p[0] / poly.len() as f32, c[1] + p[1] / poly.len() as f32]);
    let on_edge = |a: [f32; 3], b: [f32; 3]| {
        (0..2).any(|c| (a[c] - r[c]).abs() < 1e-3 && (b[c] - r[c]).abs() < 1e-3)
            || (0..2).any(|c| (a[c] - r[c + 2]).abs() < 1e-3 && (b[c] - r[c + 2]).abs() < 1e-3)
    };
    for k in 0..poly.len() {
        let j = (k + 1) % poly.len();
        if on_edge(poly[k], poly[j]) {
            continue;
        }
        let mid = [(poly[k][0] + poly[j][0]) / 2.0 - centre[0], (poly[k][1] + poly[j][1]) / 2.0 - centre[1], 0.0];
        tri(&mut g, [top[k], top[j], bottom[j]], mid);
        tri(&mut g, [top[k], bottom[j], bottom[k]], mid);
    }
    g
}

/// The heights a stacked tile's layers are told apart by, printed (for the export's log).
pub(super) fn describe(l: &Layers) -> String {
    let w = tiles_x();
    let tiles: Vec<String> = l.tiles.iter().zip(&l.split).map(|(&i, s)| format!("({}, {}) at {}", i % w, i / w, num(*s))).collect();
    let crossed: Vec<String> = l
        .crossed
        .iter()
        .enumerate()
        .map(|(k, c)| format!("bridge {k} {}", if *c { "crossed" } else { "NOT crossed on its deck" }))
        .collect();
    format!("stacked tiles (WalkLayers): {}; {}", tiles.join(", "), crossed.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bridge() -> Bridge {
        Bridge { from: [16.0, 25.0], to: [44.0, 25.0], width: 4.0, z: [8.0, 8.0] }
    }

    #[test]
    fn a_deck_is_over_its_outline_only() {
        let b = bridge();
        assert_eq!(b.deck_at(30.0, 25.0), Some(8.0));
        assert_eq!(b.deck_at(30.0, 26.9), Some(8.0));
        assert_eq!(b.deck_at(30.0, 27.1), None);
        assert_eq!(b.deck_at(15.0, 25.0), None);
        let sloped = Bridge { z: [8.0, 4.0], ..bridge() };
        assert!((sloped.deck_at(30.0, 25.0).unwrap() - 6.0).abs() < 1e-4);
    }

    #[test]
    fn the_placed_path_node_joins_both_layers_exits() {
        // The canyon floor south-north-east (I2) and the deck west-east (L3): one node for all four sides, none left out.
        assert_eq!(joined_node(('I', 2), ('L', 3)), Some(('A', 0)));
        // A layer alone keeps its own.
        assert_eq!(joined_node(('I', 2), ('I', 2)), Some(('I', 2)));
    }

    #[test]
    fn a_deck_edge_passing_a_ground_vertex_is_split_there() {
        // Deck face 0 has its edge (0,0)-(2,0); ground face 1 meets it at (1,0) only.
        let verts = [[0.0, 0.0, 1.0], [2.0, 0.0, 1.0], [1.0, 1.0, 1.0], [1.0, 0.0, 1.0], [1.0, -1.0, 1.0], [0.0, 0.0, 1.0]];
        let faces = weld(&verts, vec![([0, 1, 2], 5), ([5, 4, 3], 3)], 1);
        assert_eq!(faces, [([0, 3, 2], 5), ([3, 1, 2], 5), ([5, 4, 3], 3)]);
    }

    #[test]
    fn triangles_touching_at_an_edge_do_not_overlap() {
        let a = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        assert!(!overlap(&a, &[[1.0, 0.0, 5.0], [0.0, 1.0, 5.0], [1.0, 1.0, 5.0]]));
        assert!(overlap(&a, &[[0.2, 0.2, 5.0], [2.0, 0.2, 5.0], [0.2, 2.0, 5.0]]));
    }

    #[test]
    fn a_deck_cut_at_a_tile_keeps_its_slope_and_sides_off_the_cut() {
        let b = Bridge { z: [8.0, 4.0], ..bridge() };
        let poly = clip(b.outline().to_vec(), [20.0, 20.0, 30.0, 30.0]);
        assert_eq!(poly.len(), 4);
        for p in &poly {
            assert!((20.0..=30.0).contains(&p[0]) && (23.0..=27.0).contains(&p[1]));
            assert!((p[2] - b.deck_at(p[0].clamp(16.01, 43.99), 25.0).unwrap()).abs() < 1e-3, "{p:?}");
        }
        // Top and bottom 2 triangles each, the two long sides 2 each; the cut ends none.
        let g = slab(&poly, [20.0, 20.0, 30.0, 30.0], [25.0, 25.0, 0.0]);
        assert_eq!(g.tris.len(), 8);
        let up = g.tris.iter().filter(|t| super::super::face_normal(t.map(|v| g.verts[v as usize]))[2] > 0.9).count();
        assert_eq!(up, 2, "the top faces up");
    }
}
