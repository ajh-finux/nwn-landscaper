// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! A tile's ground mesh with fewer triangles where the ground is plain.
//!
//! [`super::grid`] puts a vertex every 0.5 m: 441 vertices and 800 faces a tile, flat meadow or not. [`ground`] collapses vertices
//! into a neighbour (one edge at a time) while the drawn ground stays as it was, measured on the 0.25 m lattice of the grid's
//! vertices and edge middles: the height within [`HEIGHT`], the shading normal and the triplanar blend normal within [`ANGLE`]
//! ([`FINE_HEIGHT`] and [`FINE_ANGLE`] near water, where a centimetre moves the shoreline),
//! and each face's texture side and surface (the game's grass) those of the grid faces under it. Every vertex kept is a grid vertex
//! with its own height, normal and texture coordinates, and the texture coordinates are linear across the ground (a picture over the
//! tile's square, or a library texture from one side), so the texture lies where it did. The tile's border keeps every vertex, so
//! the neighbour's ground meets it without a crack, and so does any edge the ground shares with steep, void or cut faces.

use super::{Grid, TILE, WALKABLE_NZ, normal_z};

/// How far the simplified ground may stray up or down from the grid's (m): 2 cm, about a pixel at the game's default camera (about
/// 10 m off, a pixel about 2 cm across at 1080 lines). Objects and creatures stand on the walkmesh, not on this. Measured on the
/// snowy pass showcase: 85,798 ground triangles at 0.5 cm, 58,260 at 1 cm, 40,040 at 2 cm (140,008 unsimplified).
pub(super) const HEIGHT: f32 = 0.02;

/// How far the normals the game lights the ground with (and the triplanar blend's) may turn from the grid's: 3 degrees, about 5% of
/// a light's strength at most. With 2 cm, 3 degrees takes the showcases' rolling and steep tiles from 271 and 327 ground
/// triangles to 145 and 176 (1 cm and 1 degree), with no change seen in game stills (tile-bytes study, 2026-11-30).
pub(super) const ANGLE: f32 = 3.0;

/// [`HEIGHT`] and [`ANGLE`] on ground near water ([`Look::fine`]): the shoreline is where the ground crosses the water's level, so
/// on a gentle bank 2 cm of height moved it by a pixel all along the shore (lsvale).
pub(super) const FINE_HEIGHT: f32 = 0.01;
pub(super) const FINE_ANGLE: f32 = 1.0;

/// How far a simplified walkmesh may stray from the plan's (m): 2 cm, where creatures' feet stand. On the rugged test terrain the
/// server's routes moved with the triangulation at 3 cm (77 of 900 stuck against 71) but not at 2 cm (53); [`FINE_HEIGHT`] with
/// LS_FINE_MESHES.
pub(super) const WALK_HEIGHT: f32 = 0.02;

/// LS_FINE_MESHES: the tolerances before 2026-11-30 (ground 1 cm and 1 degree everywhere, walkmesh 1 cm with its border kept).
pub(super) fn fine_meshes() -> bool {
    std::env::var_os("LS_FINE_MESHES").is_some()
}

/// The ground's (height in m, angle in degrees) away from water and near it: LS_GROUND_HEIGHT and LS_GROUND_ANGLE (experiments)
/// set both.
fn tolerances() -> [(f32, f32); 2] {
    let read = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f32>().ok());
    let fine = (FINE_HEIGHT, FINE_ANGLE);
    let coarse = if fine_meshes() { fine } else { (HEIGHT, ANGLE) };
    match (read("LS_GROUND_HEIGHT"), read("LS_GROUND_ANGLE")) {
        (None, None) => [coarse, fine],
        (h, a) => {
            let t = (h.unwrap_or(coarse.0), a.unwrap_or(coarse.1));
            [t, t]
        }
    }
}

/// What [`ground`] reads of the tile besides its grid.
pub(super) struct Look<'a> {
    /// The grid's vertices a side less one, and their spacing (m).
    pub(super) cells: usize,
    pub(super) step: f32,
    /// The shading normal at a vertex (tile coordinates, as the grid has them).
    pub(super) normal: &'a dyn Fn([f32; 3]) -> [f32; 3],
    /// The triplanar blend normal at a vertex, when the ground is drawn triplanar.
    pub(super) blend: Option<&'a dyn Fn([f32; 3]) -> [f32; 3]>,
    /// What a face is drawn as besides its shape: its texture side and its surface. A merged face must match every face under it.
    pub(super) key: &'a dyn Fn([[f32; 3]; 3]) -> u32,
    /// Whether a point of the ground (tile coordinates) keeps [`FINE_HEIGHT`] and [`FINE_ANGLE`]: near water.
    pub(super) fine: Option<&'a dyn Fn([f32; 3]) -> bool>,
}

/// The faces `faces` of `g` (the tile's walkable ground) with as few triangles as keep its look.
pub(super) fn ground(g: &Grid, faces: &[[u32; 3]], look: &Look<'_>) -> Vec<[u32; 3]> {
    let n = look.cells;
    let side = n + 1;
    let lattice = 2 * n + 1;
    let half = look.step / 2.0;
    let at = |i: usize, j: usize| j * side + i;
    // A grid vertex on its own spot (an interior's wall moves some, split.rs adds others).
    let regular: Vec<bool> = (0..side * side)
        .map(|v| {
            let (i, j) = (v % side, v / side);
            let p = g.verts.get(v).copied().unwrap_or([f32::NAN; 3]);
            (p[0] - (i as f32 * look.step - TILE / 2.0)).abs() < 1e-4 && (p[1] - (j as f32 * look.step - TILE / 2.0)).abs() < 1e-4
        })
        .collect();
    if !regular.iter().any(|&r| r) {
        return faces.to_vec();
    }
    // The grid's look on the lattice: height, normal and blend at each vertex, and halfway along each edge as the grid draws it.
    let unit = |v: [f32; 3]| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-12);
        v.map(|c| c / l)
    };
    let vert_normal: Vec<[f32; 3]> =
        (0..side * side).map(|v| if regular[v] { (look.normal)(g.verts[v]) } else { [0.0, 0.0, 1.0] }).collect();
    let vert_blend: Option<Vec<[f32; 3]>> =
        look.blend.map(|b| (0..side * side).map(|v| if regular[v] { b(g.verts[v]) } else { [0.0, 0.0, 1.0] }).collect());
    let mut lat_z = vec![0f32; lattice * lattice];
    let mut lat_n = vec![[0f32; 3]; lattice * lattice];
    let mut lat_b = vec![[0f32; 3]; lattice * lattice];
    let mut lat_fine = vec![false; lattice * lattice];
    for b in 0..lattice {
        for a in 0..lattice {
            // The one or two grid vertices this lattice point lies between (a cell's middle: on its diagonal, as grid() cuts it).
            let (i0, j0) = (a / 2, b / 2);
            let (i1, j1) = (i0 + a % 2, j0 + b % 2);
            let (p, q) = (at(i0, j0), at(i1, j1));
            let k = b * lattice + a;
            lat_z[k] = (g.verts[p][2] + g.verts[q][2]) / 2.0;
            let mix = |x: [f32; 3], y: [f32; 3]| unit([x[0] + y[0], x[1] + y[1], x[2] + y[2]]);
            lat_n[k] = mix(vert_normal[p], vert_normal[q]);
            if let Some(bl) = &vert_blend {
                lat_b[k] = mix(bl[p], bl[q]);
            }
            if let Some(fine) = look.fine {
                lat_fine[k] = fine([a as f32 * half - TILE / 2.0, b as f32 * half - TILE / 2.0, lat_z[k]]);
            }
        }
    }
    // Each grid face's key, by cell and half (0: south-east of the diagonal, 1: north-west), as grid() makes them.
    let cell_tris = |i: usize, j: usize| [[at(i, j), at(i + 1, j), at(i + 1, j + 1)], [at(i, j), at(i + 1, j + 1), at(i, j + 1)]];
    let fine_key: Vec<[u32; 2]> = (0..n * n)
        .map(|c| {
            let (i, j) = (c % n, c / n);
            cell_tris(i, j).map(|t| if t.iter().all(|&v| regular[v]) { (look.key)(t.map(|v| g.verts[v])) } else { u32::MAX })
        })
        .collect();
    // (height, 1 - cos angle) away from water and near it.
    let limits = tolerances().map(|(h, a)| (h, 1.0 - a.to_radians().cos()));

    let mut tris: Vec<[u32; 3]> = faces.to_vec();
    let mut alive = vec![true; tris.len()];
    let mut of_vertex: Vec<Vec<usize>> = vec![Vec::new(); g.verts.len()];
    for (f, t) in tris.iter().enumerate() {
        for &v in t {
            of_vertex[v as usize].push(f);
        }
    }
    let xy = |v: u32| [g.verts[v as usize][0], g.verts[v as usize][1]];
    let lattice_of = |x: f32| (x + TILE / 2.0) / half;

    // Whether triangle t (grid vertices only) draws as the grid does under it: 0 if not, else how close to the limits it comes.
    let check = |t: [u32; 3]| -> Option<f32> {
        let p = t.map(xy);
        let area2 = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        if area2 < 1e-3 {
            return None;
        }
        let corners = t.map(|v| g.verts[v as usize]);
        if normal_z(&corners, [0, 1, 2]) < WALKABLE_NZ {
            return None;
        }
        let key = (look.key)(corners);
        let bary = |x: f32, y: f32| {
            let l1 = ((p[1][1] - p[2][1]) * (x - p[2][0]) + (p[2][0] - p[1][0]) * (y - p[2][1])) / area2;
            let l2 = ((p[2][1] - p[0][1]) * (x - p[2][0]) + (p[0][0] - p[2][0]) * (y - p[2][1])) / area2;
            [l1, l2, 1.0 - l1 - l2]
        };
        let inside = |l: [f32; 3], eps: f32| l.iter().all(|&c| c >= -eps);
        let (lo_x, hi_x) = (p.iter().map(|q| q[0]).fold(f32::MAX, f32::min), p.iter().map(|q| q[0]).fold(f32::MIN, f32::max));
        let (lo_y, hi_y) = (p.iter().map(|q| q[1]).fold(f32::MAX, f32::min), p.iter().map(|q| q[1]).fold(f32::MIN, f32::max));
        let range = |lo: f32, hi: f32| {
            let a = lattice_of(lo).floor().max(0.0) as usize;
            let b = (lattice_of(hi).ceil() as usize).min(lattice - 1);
            a..=b
        };
        let mut worst = 0f32;
        for b in range(lo_y, hi_y) {
            for a in range(lo_x, hi_x) {
                let (x, y) = (a as f32 * half - TILE / 2.0, b as f32 * half - TILE / 2.0);
                let l = bary(x, y);
                if !inside(l, 1e-4) {
                    continue;
                }
                let k = b * lattice + a;
                let (height, turn_max) = limits[usize::from(lat_fine[k])];
                let z = l[0] * corners[0][2] + l[1] * corners[1][2] + l[2] * corners[2][2];
                worst = worst.max((z - lat_z[k]).abs() / height);
                if worst > 1.0 {
                    return None;
                }
                let mix = |list: &[[f32; 3]]| {
                    let s = t.map(|v| list[v as usize]);
                    unit([0, 1, 2].map(|c| l[0] * s[0][c] + l[1] * s[1][c] + l[2] * s[2][c]))
                };
                let dot = |u: [f32; 3], w: [f32; 3]| u[0] * w[0] + u[1] * w[1] + u[2] * w[2];
                let turn = |d: f32| (1.0 - d.min(1.0)) / turn_max;
                worst = worst.max(turn(dot(mix(&vert_normal), lat_n[k])));
                if let Some(bl) = &vert_blend {
                    worst = worst.max(turn(dot(mix(bl), lat_b[k])));
                }
                if worst > 1.0 {
                    return None;
                }
            }
        }
        // Every grid face under it (its middle or a corner inside) drawn with the same texture side and surface.
        let cells = |lo: f32, hi: f32| {
            let a = ((lo + TILE / 2.0) / look.step).floor().max(0.0) as usize;
            let b = (((hi + TILE / 2.0) / look.step).ceil() as usize).min(n);
            a..b
        };
        for j in cells(lo_y, hi_y) {
            for i in cells(lo_x, hi_x) {
                for (h, ft) in cell_tris(i, j).iter().enumerate() {
                    let q = ft.map(|v| g.verts[v]);
                    let mid = bary((q[0][0] + q[1][0] + q[2][0]) / 3.0, (q[0][1] + q[1][1] + q[2][1]) / 3.0);
                    let under = inside(mid, 1e-4) || q.iter().any(|c| bary(c[0], c[1]).iter().all(|&l| l > 1e-4));
                    if under && fine_key[j * n + i][h] != key {
                        return None;
                    }
                }
            }
        }
        Some(worst)
    };

    // Rounds of collapses until none is left: each vertex inside the plain ground into the neighbour that keeps the look best.
    loop {
        let mut changed = false;
        for j in 1..n {
            for i in 1..n {
                let v = at(i, j) as u32;
                if !regular[v as usize] {
                    continue;
                }
                let mine: Vec<usize> = of_vertex[v as usize].iter().copied().filter(|&f| alive[f]).collect();
                // Its faces' far edges, counter-clockwise: they must close a ring of grid vertices.
                let edges: Vec<(u32, u32)> = mine
                    .iter()
                    .map(|&f| {
                        let t = tris[f];
                        let k = t.iter().position(|&x| x == v).unwrap();
                        (t[(k + 1) % 3], t[(k + 2) % 3])
                    })
                    .collect();
                let ring: Vec<u32> = edges.iter().map(|e| e.0).collect();
                let closed = edges.iter().all(|e| edges.iter().filter(|o| o.0 == e.1).count() == 1)
                    && ring.iter().all(|&u| (u as usize) < side * side && regular[u as usize]);
                if mine.len() < 3 || !closed {
                    continue;
                }
                let mut best: Option<(f32, u32)> = None;
                for &u in &ring {
                    let mut worst = 0f32;
                    let ok = edges.iter().filter(|e| e.0 != u && e.1 != u).all(|&(a, b)| match check([u, a, b]) {
                        Some(w) => {
                            worst = worst.max(w);
                            true
                        }
                        None => false,
                    });
                    if ok && best.is_none_or(|(w, _)| worst < w) {
                        best = Some((worst, u));
                    }
                }
                let Some((_, u)) = best else { continue };
                for &f in &mine {
                    if tris[f].contains(&u) {
                        alive[f] = false;
                    } else {
                        for x in &mut tris[f] {
                            if *x == v {
                                *x = u;
                            }
                        }
                        of_vertex[u as usize].push(f);
                    }
                }
                of_vertex[v as usize].clear();
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    tris.into_iter().zip(alive).filter(|(_, a)| *a).map(|(t, _)| t).collect()
}

/// A tile's walkmesh (tile-centred `verts`, `faces` with their surfacemat.2da rows) with fewer faces where it is plain. The same
/// collapses as [`ground`], checked against the walkmesh as the plan made it: heights within [`WALK_HEIGHT`] of it everywhere (at
/// its vertices and where its edges cross the new faces' sides, where the gap between two such meshes is largest), and a vertex
/// moves only from among faces of one surface, so every boundary between surfaces (walk sounds, water, not walkable) stays where
/// it was. A border vertex moves only along its side and the corners stay: the game crosses tiles by position, not by shared
/// vertices, and both tiles keep each walkability boundary on their edge (seams.rs makes them agree). Kept vertices keep their
/// index order.
pub(super) fn walkmesh(verts: &[[f32; 3]], faces: &[([u32; 3], u32)]) -> (Vec<[f32; 3]>, Vec<([u32; 3], u32)>) {
    let fine = fine_meshes();
    let limit = if fine { FINE_HEIGHT } else { WALK_HEIGHT };
    let on_border = |p: [f32; 3]| p[0].abs() >= TILE / 2.0 - 1e-4 || p[1].abs() >= TILE / 2.0 - 1e-4;
    let corner = |p: [f32; 3]| p[0].abs() >= TILE / 2.0 - 1e-4 && p[1].abs() >= TILE / 2.0 - 1e-4;
    let same_side = |p: [f32; 3], q: [f32; 3]| {
        (p[0].abs() >= TILE / 2.0 - 1e-4 && (q[0] - p[0]).abs() < 1e-4) || (p[1].abs() >= TILE / 2.0 - 1e-4 && (q[1] - p[1]).abs() < 1e-4)
    };
    let mut lines: Vec<(u32, u32)> =
        faces.iter().flat_map(|(t, _)| [0, 1, 2].map(|k| (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3])))).collect();
    lines.sort_unstable();
    lines.dedup();
    let cross = |a: [f32; 3], b: [f32; 3], c: [f32; 3]| (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
    // How close triangle t comes to the limit (None: past it, flipped or too thin), `sign` the way its faces turn.
    let check = |t: [u32; 3], sign: f32| -> Option<f32> {
        let p = t.map(|v| verts[v as usize]);
        let area2 = cross(p[0], p[1], p[2]) * sign;
        if area2 < 1e-3 {
            return None;
        }
        let z_at = |x: f32, y: f32| -> ([f32; 3], f32) {
            let q = [x, y, 0.0];
            let l = [cross(q, p[1], p[2]), cross(p[0], q, p[2]), cross(p[0], p[1], q)].map(|c| c * sign / area2);
            (l, l[0] * p[0][2] + l[1] * p[1][2] + l[2] * p[2][2])
        };
        let lo = [0, 1].map(|c| p.iter().map(|q| q[c]).fold(f32::MAX, f32::min) - 1e-4);
        let hi = [0, 1].map(|c| p.iter().map(|q| q[c]).fold(f32::MIN, f32::max) + 1e-4);
        let near = |q: [f32; 3]| q[0] >= lo[0] && q[0] <= hi[0] && q[1] >= lo[1] && q[1] <= hi[1];
        let mut worst = 0f32;
        for q in verts.iter().filter(|q| near(**q)) {
            let (l, z) = z_at(q[0], q[1]);
            if l.iter().all(|&c| c >= -1e-5) {
                worst = worst.max((z - q[2]).abs() / limit);
            }
        }
        for &(a, b) in &lines {
            let (a, b) = (verts[a as usize], verts[b as usize]);
            if a[0].max(b[0]) < lo[0] || a[0].min(b[0]) > hi[0] || a[1].max(b[1]) < lo[1] || a[1].min(b[1]) > hi[1] {
                continue;
            }
            for k in 0..3 {
                let (s0, s1) = (p[k], p[(k + 1) % 3]);
                let d = (s1[0] - s0[0]) * (b[1] - a[1]) - (s1[1] - s0[1]) * (b[0] - a[0]);
                if d.abs() < 1e-9 {
                    continue;
                }
                let s = ((a[0] - s0[0]) * (b[1] - a[1]) - (a[1] - s0[1]) * (b[0] - a[0])) / d;
                let r = ((a[0] - s0[0]) * (s1[1] - s0[1]) - (a[1] - s0[1]) * (s1[0] - s0[0])) / d;
                if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&r) {
                    let gap = (s0[2] + s * (s1[2] - s0[2])) - (a[2] + r * (b[2] - a[2]));
                    worst = worst.max(gap.abs() / limit);
                }
            }
        }
        (worst <= 1.0).then_some(worst)
    };

    let mut tris: Vec<([u32; 3], u32)> = faces.to_vec();
    let mut alive = vec![true; tris.len()];
    let mut of_vertex: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];
    for (f, (t, _)) in tris.iter().enumerate() {
        for &v in t {
            of_vertex[v as usize].push(f);
        }
    }
    loop {
        let mut changed = false;
        for v in 0..verts.len() as u32 {
            let p = verts[v as usize];
            let border = on_border(p);
            if border && (fine || corner(p)) {
                continue;
            }
            let mine: Vec<usize> = of_vertex[v as usize].iter().copied().filter(|&f| alive[f]).collect();
            let Some(&first) = mine.first() else { continue };
            let surface = tris[first].1;
            if (!border && mine.len() < 3) || mine.iter().any(|&f| tris[f].1 != surface) {
                continue;
            }
            let edges: Vec<(u32, u32)> = mine
                .iter()
                .map(|&f| {
                    let t = tris[f].0;
                    let k = t.iter().position(|&x| x == v).unwrap();
                    (t[(k + 1) % 3], t[(k + 2) % 3])
                })
                .collect();
            // Inside: a closed ring, into any of it. On the border: an open fan from one neighbour on the side to the other.
            let targets: Vec<u32> = if border {
                let starts: Vec<u32> = edges.iter().filter(|e| !edges.iter().any(|o| o.1 == e.0)).map(|e| e.0).collect();
                let ends: Vec<u32> = edges.iter().filter(|e| !edges.iter().any(|o| o.0 == e.1)).map(|e| e.1).collect();
                match (&starts[..], &ends[..]) {
                    (&[a], &[b]) if same_side(p, verts[a as usize]) && same_side(p, verts[b as usize]) => vec![a, b],
                    _ => continue,
                }
            } else if edges.iter().all(|e| edges.iter().filter(|o| o.0 == e.1).count() == 1) {
                edges.iter().map(|e| e.0).collect()
            } else {
                continue;
            };
            let sign = cross(p, verts[edges[0].0 as usize], verts[edges[0].1 as usize]).signum();
            let mut best: Option<(f32, u32)> = None;
            for u in targets {
                let mut worst = 0f32;
                let ok = edges.iter().filter(|e| e.0 != u && e.1 != u).all(|&(a, b)| match check([u, a, b], sign) {
                    Some(w) => {
                        worst = worst.max(w);
                        true
                    }
                    None => false,
                });
                if ok && best.is_none_or(|(w, _)| worst < w) {
                    best = Some((worst, u));
                }
            }
            let Some((_, u)) = best else { continue };
            for &f in &mine {
                if tris[f].0.contains(&u) {
                    alive[f] = false;
                } else {
                    for x in &mut tris[f].0 {
                        if *x == v {
                            *x = u;
                        }
                    }
                    of_vertex[u as usize].push(f);
                }
            }
            of_vertex[v as usize].clear();
            changed = true;
        }
        if !changed {
            break;
        }
    }
    let tris: Vec<([u32; 3], u32)> = tris.into_iter().zip(alive).filter(|(_, a)| *a).map(|(t, _)| t).collect();
    let mut index = vec![u32::MAX; verts.len()];
    for (t, _) in &tris {
        for &v in t {
            index[v as usize] = 0;
        }
    }
    let mut kept = Vec::new();
    for (v, i) in index.iter_mut().enumerate() {
        if *i == 0 {
            *i = kept.len() as u32;
            kept.push(verts[v]);
        }
    }
    (kept, tris.into_iter().map(|(t, m)| (t.map(|v| index[v as usize]), m)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tile's grid as grid() makes it, at heights `h` (tile coordinates).
    fn grid_of(n: usize, step: f32, h: impl Fn(f32, f32) -> f32) -> Grid {
        let mut verts = Vec::new();
        for j in 0..=n {
            for i in 0..=n {
                let (x, y) = (i as f32 * step - TILE / 2.0, j as f32 * step - TILE / 2.0);
                verts.push([x, y, h(x, y)]);
            }
        }
        let at = |i: usize, j: usize| (j * (n + 1) + i) as u32;
        let tris = (0..n * n)
            .flat_map(|c| {
                let (i, j) = (c % n, c / n);
                [[at(i, j), at(i + 1, j), at(i + 1, j + 1)], [at(i, j), at(i + 1, j + 1), at(i, j + 1)]]
            })
            .collect();
        Grid { verts, tris }
    }

    fn look<'a>(key: &'a dyn Fn([[f32; 3]; 3]) -> u32) -> Look<'a> {
        Look { cells: 20, step: 0.5, normal: &|_| [0.0, 0.0, 1.0], blend: None, key, fine: None }
    }

    /// The largest height gap between the grid and the simplified ground at the grid's vertices.
    fn worst_gap(g: &Grid, out: &[[u32; 3]]) -> f32 {
        g.verts.iter().map(|v| (out.iter().find_map(|&t| height_in(g, t, v[0], v[1])).expect("covered") - v[2]).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn flat_ground_keeps_only_its_border() {
        let g = grid_of(20, 0.5, |_, _| 1.0);
        let out = ground(&g, &g.tris, &look(&|_| 0));
        // 80 border vertices and none inside: 78 triangles fill the square.
        assert_eq!(out.len(), 78);
        let area: f32 = out.iter().map(|t| area_xy(&g, *t)).sum();
        assert!((area - 100.0).abs() < 1e-3, "{area}");
    }

    #[test]
    fn a_bump_keeps_its_vertices() {
        let bump = |x: f32, y: f32| 0.3 * (-(x * x + y * y) / 2.0).exp();
        let g = grid_of(20, 0.5, bump);
        let out = ground(&g, &g.tris, &look(&|_| 0));
        assert!(out.len() > 78 && out.len() < 800, "{}", out.len());
        // Every grid vertex still lies within HEIGHT of the simplified ground.
        for v in &g.verts {
            let z = out.iter().find_map(|&t| height_in(&g, t, v[0], v[1])).expect("covered");
            assert!((z - v[2]).abs() <= HEIGHT + 1e-5, "{v:?}: {z}");
        }
    }

    #[test]
    fn ground_near_water_keeps_the_finer_tolerance() {
        // A gentle bank: 2 cm would move where it meets the water.
        let bank = |x: f32, y: f32| 0.04 * x + 0.02 * (x * 1.3).sin() + 0.015 * (y * 0.9).cos();
        let g = grid_of(20, 0.5, bank);
        let coarse = ground(&g, &g.tris, &look(&|_| 0));
        let wet = |_: [f32; 3]| true;
        let fine = ground(&g, &g.tris, &Look { fine: Some(&wet), ..look(&|_| 0) });
        assert!(fine.len() > coarse.len(), "{} near water, {} away", fine.len(), coarse.len());
        assert!(worst_gap(&g, &fine) <= FINE_HEIGHT + 1e-5);
        assert!(worst_gap(&g, &coarse) <= HEIGHT + 1e-5);
    }

    #[test]
    fn faces_of_another_surface_stay_apart() {
        let g = grid_of(20, 0.5, |_, _| 0.0);
        // West half grass, east half stone.
        let key = |t: [[f32; 3]; 3]| u32::from((t[0][0] + t[1][0] + t[2][0]) / 3.0 > 0.0);
        let out = ground(&g, &g.tris, &look(&key));
        for t in &out {
            let c = t.map(|v| g.verts[v as usize]);
            assert!(c.iter().all(|p| p[0] <= 1e-4) || c.iter().all(|p| p[0] >= -1e-4), "{c:?} crosses x = 0");
        }
    }

    /// A walkmesh over a 17 by 17 sample grid (0.625 m apart) at heights `h`, each face's surface `mat` of its middle.
    fn walk_of(h: impl Fn(f32, f32) -> f32, mat: impl Fn(f32, f32) -> u32) -> (Vec<[f32; 3]>, Vec<([u32; 3], u32)>) {
        let g = grid_of(16, 0.625, h);
        let faces = g
            .tris
            .iter()
            .map(|&t| {
                let c = t.map(|v| g.verts[v as usize]);
                (t, mat((c[0][0] + c[1][0] + c[2][0]) / 3.0, (c[0][1] + c[1][1] + c[2][1]) / 3.0))
            })
            .collect();
        (g.verts, faces)
    }

    fn border(verts: &[[f32; 3]]) -> Vec<[i32; 3]> {
        let mut out: Vec<[i32; 3]> =
            verts.iter().filter(|p| p[0].abs() >= 4.999 || p[1].abs() >= 4.999).map(|p| p.map(|c| (c * 1000.0).round() as i32)).collect();
        out.sort_unstable();
        out
    }

    /// The walkmesh's height at (x, y), if it covers it.
    fn walk_height(verts: &[[f32; 3]], faces: &[([u32; 3], u32)], x: f32, y: f32) -> Option<(f32, u32)> {
        let g = Grid { verts: verts.to_vec(), tris: Vec::new() };
        faces.iter().find_map(|&(t, m)| height_in(&g, t, x, y).map(|z| (z, m)))
    }

    #[test]
    fn a_flat_walkmesh_keeps_only_its_corners() {
        let (verts, faces) = walk_of(|_, _| 0.25, |_, _| 3);
        let (v, f) = walkmesh(&verts, &faces);
        // Its border thinned along each side too: two triangles fill the square, every one still turning the same way.
        assert_eq!((v.len(), f.len()), (4, 2));
        let g = Grid { verts: v.clone(), tris: Vec::new() };
        let area: f32 = f.iter().map(|(t, _)| area_xy(&g, *t)).sum();
        assert!((area - 100.0).abs() < 1e-3, "{area}");
        assert!(f.iter().all(|(t, _)| area_xy(&g, *t) > 0.0));
    }

    #[test]
    fn a_walkmesh_stays_within_its_tolerance_and_on_its_border() {
        let bump = |x: f32, y: f32| 0.6 * (-(x * x + y * y) / 3.0).exp() + 0.05 * x + 0.1 * (y * 0.7).sin();
        let (verts, faces) = walk_of(bump, |_, _| 3);
        let (v, f) = walkmesh(&verts, &faces);
        assert!(f.len() > 2 && f.len() < faces.len(), "{}", f.len());
        // The border kept only some of its vertices, each where the plan had one, the corners among them.
        let (now, was) = (border(&v), border(&verts));
        assert!(now.len() < was.len() && now.iter().all(|p| was.contains(p)), "{} of {}", now.len(), was.len());
        assert!(now.iter().filter(|p| p[0].abs() == 5000 && p[1].abs() == 5000).count() == 4);
        // At every sample, and between samples (the border included), within WALK_HEIGHT of the plan's walkmesh.
        for j in 0..=64 {
            for i in 0..=64 {
                let (x, y) = (i as f32 * 0.15625 - 5.0, j as f32 * 0.15625 - 5.0);
                let (was, _) = walk_height(&verts, &faces, x, y).expect("covered before");
                let (now, _) = walk_height(&v, &f, x, y).expect("covered after");
                assert!((now - was).abs() <= WALK_HEIGHT + 1e-5, "({x}, {y}): {now} for {was}");
            }
        }
    }

    #[test]
    fn surfaces_keep_their_boundaries() {
        // Grass with a pond of water and a strip that isn't walkable: each point has the surface it had.
        let mat = |x: f32, y: f32| {
            if x * x + y * y < 4.0 {
                6
            } else if y > 3.0 {
                7
            } else {
                3
            }
        };
        let (verts, faces) = walk_of(|_, _| 0.0, mat);
        let (v, f) = walkmesh(&verts, &faces);
        assert!(f.len() < faces.len() / 2, "{}", f.len());
        // Where the strip meets grass on the tile's east and west edges, both tiles keep a vertex.
        for x in [-5000, 5000] {
            assert!(border(&v).contains(&[x, 3125, 0]), "{x}");
        }
        for j in 0..64 {
            for i in 0..64 {
                let (x, y) = (i as f32 * 0.15625 - 4.99, j as f32 * 0.15625 - 4.97);
                let (_, was) = walk_height(&verts, &faces, x, y).expect("covered before");
                let (_, now) = walk_height(&v, &f, x, y).expect("covered after");
                assert_eq!(now, was, "({x}, {y})");
            }
        }
    }

    fn area_xy(g: &Grid, t: [u32; 3]) -> f32 {
        let p = t.map(|v| g.verts[v as usize]);
        ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1])) / 2.0
    }

    fn height_in(g: &Grid, t: [u32; 3], x: f32, y: f32) -> Option<f32> {
        let p = t.map(|v| g.verts[v as usize]);
        let d = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        let l1 = ((p[1][1] - p[2][1]) * (x - p[2][0]) + (p[2][0] - p[1][0]) * (y - p[2][1])) / d;
        let l2 = ((p[2][1] - p[0][1]) * (x - p[2][0]) + (p[0][0] - p[2][0]) * (y - p[2][1])) / d;
        let l3 = 1.0 - l1 - l2;
        (l1 >= -1e-4 && l2 >= -1e-4 && l3 >= -1e-4).then(|| l1 * p[0][2] + l2 * p[1][2] + l3 * p[2][2])
    }
}
