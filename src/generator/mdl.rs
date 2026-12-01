// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! Writing ASCII models: a tile's grid of vertices and the trimesh and walkmesh nodes made from it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use super::{TILE, WALKABLE_NZ, Walk, ground_normal, height, render_point, tile_level, transition};
use crate::triplanar;

/// A grid of vertices over one tile, in the tile's own coordinates (centred: -5..5), and its triangles.
pub(super) struct Grid {
    /// The vertices, tile-centred (m).
    pub(super) verts: Vec<[f32; 3]>,
    /// The triangles, as indices into `verts`.
    pub(super) tris: Vec<[u32; 3]>,
}

/// Tile (`tx`, `ty`)'s ground as a regular grid of `step` metres, at the terrain's heights.
pub(super) fn grid(tx: usize, ty: usize, step: f32) -> Grid {
    let n = (TILE / step).round() as usize;
    let (ox, oy) = (tx as f32 * TILE, ty as f32 * TILE);
    let base = tile_level(tx, ty) as f32 * transition();
    let mut verts = Vec::with_capacity((n + 1) * (n + 1));
    for j in 0..=n {
        for i in 0..=n {
            let (p, _) = render_point(ox + i as f32 * step, oy + j as f32 * step, step);
            verts.push([p[0] - ox - TILE / 2.0, p[1] - oy - TILE / 2.0, p[2] - base]);
        }
    }
    let at = |i: usize, j: usize| (j * (n + 1) + i) as u32;
    let mut tris = Vec::with_capacity(n * n * 2);
    for j in 0..n {
        for i in 0..n {
            // Counter-clockwise seen from above. (An interior's upright wall folds some flat: those are left out.)
            for t in [[at(i, j), at(i + 1, j), at(i + 1, j + 1)], [at(i, j), at(i + 1, j + 1), at(i, j + 1)]] {
                if !flat_face(&verts, t) {
                    tris.push(t);
                }
            }
        }
    }
    Grid { verts, tris }
}

/// Whether triangle `t` of `v` has no area (its corners in a line).
pub(super) fn flat_face(v: &[[f32; 3]], t: [u32; 3]) -> bool {
    let (a, b, c) = (v[t[0] as usize], v[t[1] as usize], v[t[2] as usize]);
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
    n[0] * n[0] + n[1] * n[1] + n[2] * n[2] < 1e-8
}

/// The up part of triangle `t`'s unit normal: how flat it is (1 flat, 0 a wall), the test for walkable ground.
pub(super) fn normal_z(v: &[[f32; 3]], t: [u32; 3]) -> f32 {
    let (a, b, c) = (v[t[0] as usize], v[t[1] as usize], v[t[2] as usize]);
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
    n[2] / (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
}

/// A number as the ASCII model writes it (Moonglow's form, so models compile the same).
pub(super) fn num(f: f32) -> String {
    mg_mdl::ascii_write::num(f)
}

/// A trimesh node of the faces given, with only the vertices they use.
pub(super) fn trimesh(
    out: &mut String,
    name: &str,
    root: &str,
    bitmap: &str,
    g: &Grid,
    faces: &[[u32; 3]],
    uv: impl Fn([f32; 3]) -> [f32; 2],
) {
    trimesh_with(out, name, root, bitmap, "", g, faces, uv);
}

/// [`trimesh`] with more node properties (`props`, whole lines).
pub(super) fn trimesh_with(
    out: &mut String,
    name: &str,
    root: &str,
    bitmap: &str,
    props: &str,
    g: &Grid,
    faces: &[[u32; 3]],
    uv: impl Fn([f32; 3]) -> [f32; 2],
) {
    trimesh_full(out, name, root, bitmap, props, g, faces, &uv, None);
}

/// A mesh's colours: white, unless its properties give their own (a tinted water look).
fn lit(props: &str) -> &'static str {
    if props.contains("  diffuse ") { "" } else { "  ambient 1 1 1\n  diffuse 1 1 1\n" }
}

/// A trimesh of the triangles listed (three corners each, with their own texture coordinates), as copied from another model.
/// `normals`, one a corner, when the model gave them: written as the mesh's normals, so it shades as the model does. Without, each
/// face keeps its own flat normal (smoothing group 0). Corners at the same place with the same texture coordinates (and normal)
/// are one vertex. `uvs1`, one a corner, when given: second texture coordinates (a baked object's shade, [`super::object_shade`]).
pub(super) fn trimesh_listed(
    out: &mut String,
    name: &str,
    root: &str,
    bitmap: &str,
    props: &str,
    verts: &[[f32; 3]],
    uvs: &[[f32; 2]],
    normals: Option<&[[f32; 3]]>,
    uvs1: Option<&[[f32; 2]]>,
) {
    let normals = normals.filter(|n| n.len() == verts.len());
    let uvs1 = uvs1.filter(|u| u.len() == verts.len());
    let (corners, vertex) = merged(verts, uvs, normals, uvs1);
    let faces: Vec<[u32; 3]> = corners.as_chunks::<3>().0.to_vec();
    let pick = |list: &[[f32; 3]]| vertex.iter().map(|&k| list[k]).collect::<Vec<_>>();
    let pick2 = |list: &[[f32; 2]]| vertex.iter().map(|&k| list[k]).collect::<Vec<_>>();
    let (v, t) = (pick(verts), pick2(uvs));
    let t1 = uvs1.map(pick2);
    if let Some(n) = normals {
        write_node(out, name, root, bitmap, props, &v, Some(&pick(n)), &t, t1.as_deref(), None, &faces, &faces, &[]);
        return;
    }
    let _ = writeln!(
        out,
        "node trimesh {name}\n  parent {root}\n{}  specular 0 0 0\n  shininess 1\n  shadow 0\n{props}  bitmap {bitmap}",
        lit(props)
    );
    let _ = writeln!(out, "  verts {}", v.len());
    for p in &v {
        let _ = writeln!(out, "    {} {} {}", num(p[0]), num(p[1]), num(p[2]));
    }
    let _ = writeln!(out, "  tverts {}", t.len());
    for t in &t {
        let _ = writeln!(out, "    {} {} 0", num(t[0]), num(t[1]));
    }
    if let Some(t1) = &t1 {
        let _ = writeln!(out, "  tverts1 {}", t1.len());
        for t in t1 {
            let _ = writeln!(out, "    {} {} 0", num(t[0]), num(t[1]));
        }
    }
    let _ = writeln!(out, "  faces {}", faces.len());
    for [a, b, c] in faces {
        let _ = writeln!(out, "    {a} {b} {c} 0 {a} {b} {c} 0");
    }
    let _ = writeln!(out, "endnode");
}

/// A corner as the compiler compares vertices: place, texture coordinates (both sets), normal.
type Corner = ([u32; 3], [u32; 4], [u32; 3]);

/// Corner `k` of `verts`, `uvs`, `normals` and `uvs1` as the compiler compares vertices: exactly, -0 as 0.
fn corner(verts: &[[f32; 3]], uvs: &[[f32; 2]], normals: Option<&[[f32; 3]]>, uvs1: Option<&[[f32; 2]]>, k: usize) -> Corner {
    let bits = |x: f32| if x == 0.0 { 0 } else { x.to_bits() };
    let [s, t] = uvs1.map_or([0; 2], |u| u[k].map(bits));
    let [u, v] = uvs[k].map(bits);
    (verts[k].map(bits), [u, v, s, t], normals.map_or([0; 3], |n| n[k].map(bits)))
}

/// The corners `verts`, `uvs`, `normals` and `uvs1` (one each a corner) as vertices: each corner's vertex, and the corner each
/// vertex is first listed at. Equal as the compiler compares them ([`corner`]).
fn merged(verts: &[[f32; 3]], uvs: &[[f32; 2]], normals: Option<&[[f32; 3]]>, uvs1: Option<&[[f32; 2]]>) -> (Vec<u32>, Vec<usize>) {
    let mut index: HashMap<Corner, u32> = HashMap::with_capacity(verts.len());
    let mut first = Vec::new();
    let corners = (0..verts.len())
        .map(|k| {
            *index.entry(corner(verts, uvs, normals, uvs1, k)).or_insert_with(|| {
                first.push(k);
                first.len() as u32 - 1
            })
        })
        .collect();
    (corners, first)
}

/// The most vertices one node of baked objects gets. A compiled mesh counts its vertices in 16 bits (nwn-mdl-spec binary.md), and
/// the game may clone each once for its tangent's handedness (engine/behaviour.md E10): half, to be safe.
pub(super) const NODE_VERTICES: usize = 32_000;

/// How a baked object's mesh draws: what it shares a node with other objects' meshes by. (Its model's other node properties don't
/// reach the bake: nwn-bake keeps a mesh's texture and transparency, and models.rs its glow and normals.)
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Look {
    pub(super) texture: String,
    pub(super) hint: u32,
    /// A crown over the cut ([`super::tile`]'s `fade_cut`): `tilefade 1`, hidden when it hides the player.
    pub(super) fade: bool,
    /// Its self-illumination colour's bits; zero: none.
    pub(super) glow: [u32; 3],
    /// With the model's normals (else each face its own).
    pub(super) smooth: bool,
}

impl Look {
    pub(super) fn new(texture: &str, hint: u32, fade: bool, glow: Option<&[f32; 3]>, smooth: bool) -> Self {
        let glow = glow.filter(|c| c.iter().any(|&x| x > 0.0)).map_or([0; 3], |c| c.map(f32::to_bits));
        Look { texture: texture.to_string(), hint, fade, glow, smooth }
    }

    /// Its node properties, before the bitmap.
    pub(super) fn props(&self) -> String {
        let mut props = if self.hint != 0 { format!("  transparencyhint {}\n", self.hint) } else { String::new() };
        if self.fade {
            props.push_str("  tilefade 1\n");
        }
        // (a glowing mesh keeps its glow: crystals, mushrooms, embers)
        if self.glow != [0; 3] {
            let c = self.glow.map(f32::from_bits);
            let _ = writeln!(props, "  selfillumcolor {} {} {}", num(c[0]), num(c[1]), num(c[2]));
        }
        props
    }
}

/// Triangles of one [`Look`]: three corners each, with their texture coordinates and (when smooth) normals.
#[derive(Default)]
pub(super) struct Batch {
    pub(super) verts: Vec<[f32; 3]>,
    pub(super) uvs: Vec<[f32; 2]>,
    pub(super) normals: Vec<[f32; 3]>,
    /// Each corner's shade ([`super::object_shade`]); empty: none, drawn by the game's own shader.
    pub(super) shade: Vec<f32>,
}

impl Batch {
    pub(super) fn append(&mut self, mut other: Batch) {
        self.verts.append(&mut other.verts);
        self.uvs.append(&mut other.uvs);
        self.normals.append(&mut other.normals);
        self.shade.append(&mut other.shade);
    }
}

/// A tile's baked objects, gathered into one node a [`Look`]: the game draws each node at least once, so a forest of ferns of 20
/// meshes each is thousands of draws a tile written as they come. `LS_SCATTER_NODES` keeps each object's each mesh its own node,
/// as before, to compare.
pub(super) struct Batches {
    apart: bool,
    map: BTreeMap<(Option<(usize, usize)>, Look), Batch>,
}

impl Batches {
    pub(super) fn new() -> Self {
        Self::apart(std::env::var_os("LS_SCATTER_NODES").is_some())
    }

    /// One node a look (`apart`: a look an object's mesh).
    pub(super) fn apart(apart: bool) -> Self {
        Batches { apart, map: BTreeMap::new() }
    }

    /// Where mesh `group` of object `object` goes, drawn as `look`.
    pub(super) fn get(&mut self, object: usize, group: usize, look: Look) -> &mut Batch {
        self.map.entry((self.apart.then_some((object, group)), look)).or_default()
    }

    /// Writes them as trimeshes `{prefix}{n}` under `root`, `n` counting on from `node`, each at most [`NODE_VERTICES`] vertices,
    /// with `extra` properties for each look.
    pub(super) fn write(self, out: &mut String, prefix: &str, node: &mut usize, root: &str, extra: impl Fn(&Look) -> String) {
        for ((_, look), b) in self.map {
            if b.verts.is_empty() {
                continue;
            }
            let props = look.props() + &extra(&look);
            let normals = look.smooth.then_some(&b.normals[..]);
            let uvs1: Option<Vec<[f32; 2]>> = (!b.shade.is_empty() && b.shade.len() == b.verts.len())
                .then(|| b.shade.iter().map(|&v| super::object_shade::uv(v)).collect());
            for r in node_ranges(&b.verts, &b.uvs, normals, uvs1.as_deref()) {
                let n = normals.map(|n| &n[r.clone()]);
                let u1 = uvs1.as_ref().map(|u| &u[r.clone()]);
                trimesh_listed(out, &format!("{prefix}{node}"), root, &look.texture, &props, &b.verts[r.clone()], &b.uvs[r], n, u1);
                *node += 1;
            }
        }
    }
}

/// The corners of `verts` (three a triangle) in runs of whole triangles of at most [`NODE_VERTICES`] vertices each.
fn node_ranges(
    verts: &[[f32; 3]],
    uvs: &[[f32; 2]],
    normals: Option<&[[f32; 3]]>,
    uvs1: Option<&[[f32; 2]]>,
) -> Vec<std::ops::Range<usize>> {
    let normals = normals.filter(|n| n.len() == verts.len());
    let uvs1 = uvs1.filter(|u| u.len() == verts.len());
    let (mut out, mut start, mut seen) = (Vec::new(), 0, HashSet::new());
    for t in 0..verts.len() / 3 {
        if seen.len() + 3 > NODE_VERTICES {
            out.push(start..3 * t);
            start = 3 * t;
            seen.clear();
        }
        for k in 3 * t..3 * t + 3 {
            seen.insert(corner(verts, uvs, normals, uvs1, k));
        }
    }
    out.push(start..verts.len() / 3 * 3);
    out
}

/// [`trimesh_with`] with second texture coordinates (`tverts1`), if given.
pub(super) fn trimesh_full(
    out: &mut String,
    name: &str,
    root: &str,
    bitmap: &str,
    props: &str,
    g: &Grid,
    faces: &[[u32; 3]],
    uv: &dyn Fn([f32; 3]) -> [f32; 2],
    uv1: Option<&dyn Fn([f32; 3]) -> [f32; 2]>,
) {
    if faces.is_empty() {
        return;
    }
    let (verts, local) = used(g, faces);
    let tverts: Vec<[f32; 2]> = verts.iter().map(|v| uv(*v)).collect();
    let tverts1 = uv1.map(|f| verts.iter().map(|v| f(*v)).collect::<Vec<_>>());
    write_node(out, name, root, bitmap, props, &verts, None, &tverts, tverts1.as_deref(), None, &local, &local, &[]);
}

/// How a tile's ground mesh takes its texture coordinates ([`terrain_mesh`]).
pub(super) enum Mapping<'a> {
    /// From each vertex (tile-centred, as [`Grid`] has it): a picture over the tile's square.
    Vertex(&'a dyn Fn([f32; 3]) -> [f32; 2]),
    /// A repeating library texture, box mapped: each face from the side it faces most ([`triplanar::box_projection`]), so no
    /// face is stretched more than 1.6 times whichever way it faces. The game's shader blends the three sides over this (`ls_tp_fs`,
    /// through the mesh's material); these coordinates are what a viewer without it draws (Moonglow, nwn-bake). How the texture
    /// repeats ([`crate::paint::Repeat`]): the coordinates take its metres; the material, both.
    Boxed(crate::paint::Repeat),
}

/// A trimesh of the ground faces `faces` of `g`, a tile's grid whose (0, 0, 0) is area point `origin`: the ground's own normals
/// ([`ground_normal`]), so light and the triplanar blend run on smoothly across meshes and tiles where the game's smoothing stops
/// at each mesh's edge; texture coordinates by `mapping`; second ones (`tverts1`) from each vertex by `uv1`, if given; each face's
/// material (the game grows its grass on faces of a grass surface) from `surfaces`, else 0.
pub(super) fn terrain_mesh(
    out: &mut String,
    name: &str,
    root: &str,
    bitmap: &str,
    props: &str,
    g: &Grid,
    faces: &[[u32; 3]],
    origin: [f32; 3],
    mapping: Mapping<'_>,
    uv1: Option<&dyn Fn([f32; 3]) -> [f32; 2]>,
    surfaces: &[u32],
) {
    if faces.is_empty() {
        return;
    }
    let (verts, local) = used(g, faces);
    let area = |v: [f32; 3]| [v[0] + origin[0], v[1] + origin[1], v[2] + origin[2]];
    let normals: Vec<[f32; 3]> = verts.iter().map(|v| ground_normal(v[0] + origin[0], v[1] + origin[1])).collect();
    // Texture vertices: one a vertex, or (box mapped) one a vertex and side, each face's corners on its own side's.
    let mut tvert_of: Vec<u32> = Vec::new();
    let (tverts, tfaces) = match mapping {
        Mapping::Vertex(uv) => {
            tvert_of = (0..verts.len() as u32).collect();
            (verts.iter().map(|v| uv(*v)).collect(), local.clone())
        }
        Mapping::Boxed(repeat) => {
            let mut index: HashMap<(u32, usize), u32> = HashMap::new();
            let mut tverts = Vec::new();
            let tfaces = local
                .iter()
                .map(|f| {
                    let axis = triplanar::box_projection(face_normal(f.map(|v| verts[v as usize])));
                    f.map(|v| {
                        *index.entry((v, axis)).or_insert_with(|| {
                            tverts.push(triplanar::uv(axis, area(verts[v as usize]), repeat.metres));
                            tvert_of.push(v);
                            (tverts.len() - 1) as u32
                        })
                    })
                })
                .collect();
            (tverts, tfaces)
        }
    };
    let tverts1 = uv1.map(|f| tvert_of.iter().map(|&v| f(verts[v as usize])).collect::<Vec<_>>());
    // A library texture's blend normal ([`triplanar::blend_normal`]) in the third coordinates, for the shader: walkable ground
    // takes the gentler slope at each vertex, a steep face the steeper, so neither takes the other's projection at the crease.
    let tverts2 = matches!(mapping, Mapping::Boxed(_)).then(|| {
        let mut nz = vec![(0.0f32, 0u32); verts.len()];
        for f in &local {
            let n = face_normal(f.map(|v| verts[v as usize]));
            let z = n[2].abs() / (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
            for &v in f {
                nz[v as usize].0 += z;
                nz[v as usize].1 += 1;
            }
        }
        let blend: Vec<[f32; 2]> = verts
            .iter()
            .zip(&nz)
            .map(|(v, (z, k))| {
                let a = area(*v);
                let n = triplanar::blend_normal(height, a[0], a[1], BLEND_STEP, z / ((*k).max(1) as f32) < WALKABLE_NZ);
                blend_uv(n)
            })
            .collect();
        tvert_of.iter().map(|&v| blend[v as usize]).collect::<Vec<_>>()
    });
    write_node(
        out,
        name,
        root,
        bitmap,
        props,
        &verts,
        Some(&normals),
        &tverts,
        tverts1.as_deref(),
        tverts2.as_deref(),
        &local,
        &tfaces,
        surfaces,
    );
}

/// Walkable ground's triplanar blend normal at area point `a`, as [`terrain_mesh`] gives a ground mesh's vertices.
pub(super) fn ground_blend(a: [f32; 3]) -> [f32; 3] {
    triplanar::blend_normal(height, a[0], a[1], BLEND_STEP, false)
}

/// How far each way the blend normal's slopes reach (m): a heightmap sample's spacing.
const BLEND_STEP: f32 = 0.625;

/// A blend normal as the third texture coordinates: its x and y, each plus 2, so a mesh without them (read as 0) is told apart
/// and the shader falls back to the vertex normal there. Its z is the rest of the unit length (the blend weighs by size only).
pub(super) fn blend_uv(n: [f32; 3]) -> [f32; 2] {
    [n[0] + 2.0, n[1] + 2.0]
}

/// The vertices of `g` that `faces` use, and the faces renumbered to them.
fn used(g: &Grid, faces: &[[u32; 3]]) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
    let mut remap = HashMap::new();
    let mut verts = Vec::new();
    let local = faces
        .iter()
        .map(|f| {
            f.map(|v| {
                *remap.entry(v).or_insert_with(|| {
                    verts.push(g.verts[v as usize]);
                    (verts.len() - 1) as u32
                })
            })
        })
        .collect();
    (verts, local)
}

/// A triangle's normal (not unit), counter-clockwise.
pub(super) fn face_normal([a, b, c]: [[f32; 3]; 3]) -> [f32; 3] {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]]
}

/// Writes a trimesh node: `faces` index `verts` (and `normals`, if given), `tfaces` the texture vertices (`tverts`, and `tverts1` and
/// `tverts2` alike, if given), `materials` each face's material (0 past its end).
pub(super) fn write_node(
    out: &mut String,
    name: &str,
    root: &str,
    bitmap: &str,
    props: &str,
    verts: &[[f32; 3]],
    normals: Option<&[[f32; 3]]>,
    tverts: &[[f32; 2]],
    tverts1: Option<&[[f32; 2]]>,
    tverts2: Option<&[[f32; 2]]>,
    faces: &[[u32; 3]],
    tfaces: &[[u32; 3]],
    materials: &[u32],
) {
    let _ = writeln!(
        out,
        "node trimesh {name}\n  parent {root}\n{}  specular 0 0 0\n  shininess 1\n  shadow 0\n{props}  bitmap {bitmap}",
        lit(props)
    );
    let _ = writeln!(out, "  verts {}", verts.len());
    for v in verts {
        let _ = writeln!(out, "    {} {} {}", num(v[0]), num(v[1]), num(v[2]));
    }
    if let Some(normals) = normals {
        let _ = writeln!(out, "  normals {}", normals.len());
        for n in normals {
            let _ = writeln!(out, "    {} {} {}", num(n[0]), num(n[1]), num(n[2]));
        }
    }
    let _ = writeln!(out, "  tverts {}", tverts.len());
    for t in tverts {
        let _ = writeln!(out, "    {} {} 0", num(t[0]), num(t[1]));
    }
    // The game loads a mesh only when its UV set count reaches its last set, and the compiler counts the sets written: a tverts2
    // without a tverts1 (a box-mapped mesh with no shadow map) crashes the client loading the tile. The first set stands in; with
    // no texture7 the shaders never read it.
    let tverts1 = tverts1.or(tverts2.map(|_| tverts));
    for (key, list) in [("tverts1", tverts1), ("tverts2", tverts2)] {
        if let Some(list) = list {
            let _ = writeln!(out, "  {key} {}", list.len());
            for t in list {
                let _ = writeln!(out, "    {} {} 0", num(t[0]), num(t[1]));
            }
        }
    }
    let _ = writeln!(out, "  faces {}", faces.len());
    for (k, (f, t)) in faces.iter().zip(tfaces).enumerate() {
        let m = materials.get(k).copied().unwrap_or(0);
        let _ = writeln!(out, "    {} {} {} 1 {} {} {} {m}", f[0], f[1], f[2], t[0], t[1], t[2]);
    }
    let _ = writeln!(out, "endnode");
}

/// Writes the walkmesh `w`'s vertices and faces into an aabb node, as the game's walkmesh reads them.
pub(super) fn aabb_body(out: &mut String, w: &Walk) {
    let _ = writeln!(out, "  verts {}", w.verts.len());
    for v in &w.verts {
        let _ = writeln!(out, "    {} {} {}", num(v[0]), num(v[1]), num(v[2]));
    }
    let _ = writeln!(out, "  faces {}", w.faces.len());
    for (f, m) in &w.faces {
        let _ = writeln!(out, "    {} {} {} 1 0 0 0 {m}", f[0], f[1], f[2]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines of `node`'s list `key` (`tverts`, `faces`...), split into words.
    fn list(node: &str, key: &str) -> Vec<Vec<String>> {
        let mut lines = node.lines().skip_while(|l| l.split_whitespace().next() != Some(key));
        let n: usize = lines.next().and_then(|l| l.split_whitespace().nth(1)).and_then(|n| n.parse().ok()).unwrap_or(0);
        lines.take(n).map(|l| l.split_whitespace().map(str::to_string).collect()).collect()
    }

    #[test]
    fn box_mapping_gives_each_face_its_own_side_and_splits_the_vertices_between_them() {
        // Two walls meeting at an edge: one facing along x, one along y. Their two shared vertices take a texture vertex each side.
        let g = Grid { verts: vec![[0.0, 0.0, 0.0], [0.0, 4.0, 0.0], [0.0, 0.0, 4.0], [4.0, 0.0, 0.0]], tris: vec![[0, 1, 2], [0, 2, 3]] };
        let mut s = String::new();
        let origin = [10.0, 20.0, 5.0];
        terrain_mesh(
            &mut s,
            "t",
            "r",
            "ls_rock",
            "",
            &g,
            &g.tris,
            origin,
            Mapping::Boxed(crate::paint::Repeat::PLAIN),
            Some(&|v: [f32; 3]| [v[0], v[1]]),
            &[],
        );
        assert_eq!(list(&s, "verts").len(), 4);
        assert_eq!(list(&s, "normals").len(), 4, "the ground's own normals, one a vertex");
        let tverts = list(&s, "tverts");
        assert_eq!(tverts.len(), 6);
        assert_eq!(list(&s, "tverts1").len(), 6, "the second coordinates follow the first's vertices");
        let faces = list(&s, "faces");
        let uv = |f: usize, c: usize| -> [f32; 2] {
            let t: usize = faces[f][4 + c].parse().unwrap();
            [tverts[t][0].parse().unwrap(), tverts[t][1].parse().unwrap()]
        };
        // The wall facing x runs on along y and up (area y 20..24, z 5..9: 5..6 and 1.25..2.25 repeats).
        assert_eq!([uv(0, 0), uv(0, 1), uv(0, 2)], [[5.0, 1.25], [6.0, 1.25], [5.0, 2.25]]);
        // The wall facing y along x and up.
        assert_eq!([uv(1, 0), uv(1, 1), uv(1, 2)], [[2.5, 1.25], [2.5, 2.25], [3.5, 1.25]]);
    }

    #[test]
    fn a_vertex_mapping_keeps_one_texture_vertex_a_vertex() {
        let g = Grid { verts: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 3.0]], tris: vec![[0, 1, 2]] };
        let mut s = String::new();
        terrain_mesh(&mut s, "t", "r", "pic", "", &g, &g.tris, [0.0; 3], Mapping::Vertex(&|v| [v[0], v[1]]), None, &[]);
        assert_eq!(list(&s, "tverts").len(), 3);
        assert!(list(&s, "tverts1").is_empty());
        assert_eq!(list(&s, "faces")[0], ["0", "1", "2", "1", "0", "1", "2", "0"]);
    }

    #[test]
    fn listed_corners_merge_into_vertices_and_draw_the_same_mesh() {
        // A quad's two triangles bent along their shared edge, then a third at that edge with its own texture coordinates.
        let verts = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.5],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 0.5],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
            [-1.0, 0.5, 1.0],
            [-0.0, 1.0, 0.0],
        ];
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.5, 0.5], [0.0, 1.0], [0.0, 1.0]];
        let model =
            |node: &str| format!("newmodel m\nbeginmodelgeom m\nnode dummy m\n  parent NULL\nendnode\n{node}endmodelgeom m\ndonemodel m\n");
        let mut node = String::new();
        trimesh_listed(&mut node, "o", "m", "tex", "", &verts, &uvs, None, None);
        // (Two corners share both place and texture coordinates with an earlier one; -0 is 0.)
        assert_eq!((list(&node, "verts").len(), list(&node, "tverts").len(), list(&node, "faces").len()), (6, 6, 3));
        // As it was written before: a vertex a corner, smoothing group 1.
        let mut old = String::from("node trimesh o\n  parent m\n  ambient 1 1 1\n  diffuse 1 1 1\n  specular 0 0 0\n  shininess 1\n");
        old += "  shadow 0\n  bitmap tex\n  verts 9\n";
        for v in verts {
            old += &format!("    {} {} {}\n", num(v[0]), num(v[1]), num(v[2]));
        }
        old += "  tverts 9\n";
        for t in uvs {
            old += &format!("    {} {} 0\n", num(t[0]), num(t[1]));
        }
        old += "  faces 3\n";
        for k in 0..3 {
            let (a, b, c) = (3 * k, 3 * k + 1, 3 * k + 2);
            old += &format!("    {a} {b} {c} 1 {a} {b} {c} 0\n");
        }
        old += "endnode\n";
        // What is drawn is the same: places, normals, tangents, texture coordinates and corners. (The face records' neighbours and
        // the bounding sphere's centre come from the text's vertex numbers, as the game's compiler has them, so the bytes differ.)
        let drawn = |node: &str| {
            let compiled = mg_mdl::compile::compile(model(node).as_bytes(), &Default::default()).unwrap().binary;
            let m = mg_mdl::Model::read(&compiled).unwrap();
            let mesh = m.nodes.iter().find_map(mg_mdl::Node::mesh).unwrap().clone();
            (mesh.vertices, mesh.normals, mesh.tangents, mesh.uvs, mesh.faces)
        };
        assert_eq!(drawn(&node), drawn(&old), "the same mesh drawn");
        // Smoothing group 1 on shared vertices would have smoothed the bend.
        let smoothed: String = node
            .lines()
            .map(|l| match l.split_whitespace().collect::<Vec<_>>()[..] {
                [a, b, c, "0", ta, tb, tc, m] => format!("    {a} {b} {c} 1 {ta} {tb} {tc} {m}\n"),
                _ => format!("{l}\n"),
            })
            .collect();
        assert_ne!(drawn(&smoothed).1, drawn(&old).1, "the test can tell smoothing apart");
    }

    #[test]
    fn a_box_mapped_mesh_without_shadow_coordinates_counts_every_uv_set_the_game_reads() {
        // A rock drawn from three sides in an export without shadows (#174's kept tiles' default): its blend normals are UV set 2.
        let g = Grid { verts: vec![[0.0, 0.0, 0.0], [0.0, 4.0, 0.0], [0.0, 0.0, 4.0], [4.0, 0.0, 0.0]], tris: vec![[0, 1, 2], [0, 2, 3]] };
        let mut node = String::new();
        terrain_mesh(
            &mut node,
            "r_rck0",
            "r",
            "ttr01_dirt01",
            "",
            &g,
            &g.tris,
            [0.0; 3],
            Mapping::Boxed(crate::paint::Repeat::PLAIN),
            None,
            &[],
        );
        let model = format!("newmodel r\nbeginmodelgeom r\nnode dummy r\n  parent NULL\nendnode\n{node}endmodelgeom r\ndonemodel r\n");
        let bin = mg_mdl::compile::compile(model.as_bytes(), &Default::default()).unwrap().binary;
        // The mesh header (MDL spec MDL-BIN-043): the node's name at +32, its mesh header at +112, UV set count at +450, the sets'
        // offsets at +452. The client crashed loading set 2 with a count of 2.
        let node = bin.windows(7).position(|w| w == b"r_rck0\0").unwrap() - 32;
        let mesh = node + 112;
        let count = usize::from(u16::from_le_bytes([bin[mesh + 450], bin[mesh + 451]]));
        let slots: Vec<bool> =
            (0..4).map(|i| u32::from_le_bytes(bin[mesh + 452 + 4 * i..mesh + 456 + 4 * i].try_into().unwrap()) != u32::MAX).collect();
        assert!(slots[2], "the blend normals are written");
        assert_eq!(count, slots.iter().rposition(|&s| s).unwrap() + 1, "count {count}, sets {slots:?}");
        assert!(slots[..count].iter().all(|&s| s), "no gap below the count: {slots:?}");
    }

    #[test]
    fn listed_corners_with_normals_keep_them_and_merge_only_where_they_match() {
        // Two triangles of a bent quad sharing an edge: smooth along it (the same normal at both ends), apart elsewhere.
        let verts = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.5], [0.0, 0.0, 0.0], [1.0, 1.0, 0.5], [0.0, 1.0, 0.0]];
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let shared = [0.0, -h * 0.6, 0.8];
        let mut normals = [shared, [0.6, 0.0, 0.8], [0.0, 0.0, 1.0], shared, [0.0, 0.0, 1.0], [-0.6, 0.0, 0.8]];
        let mut node = String::new();
        trimesh_listed(&mut node, "o", "m", "tex", "", &verts, &uvs, Some(&normals), None);
        assert_eq!((list(&node, "verts").len(), list(&node, "normals").len(), list(&node, "faces").len()), (4, 4, 2));
        // The compiled mesh has the normals given, a vertex each.
        let model = format!("newmodel m\nbeginmodelgeom m\nnode dummy m\n  parent NULL\nendnode\n{node}endmodelgeom m\ndonemodel m\n");
        let compiled = mg_mdl::compile::compile(model.as_bytes(), &Default::default()).unwrap().binary;
        let m = mg_mdl::Model::read(&compiled).unwrap();
        let mesh = m.nodes.iter().find_map(mg_mdl::Node::mesh).unwrap();
        assert_eq!(mesh.vertices.len(), 4);
        for (v, n) in mesh.vertices.iter().zip(&mesh.normals) {
            let k = verts.iter().position(|p| p == v).unwrap();
            assert!((0..3).all(|i| (n[i] - normals[k][i]).abs() < 1e-5), "{v:?}: {n:?} against {:?}", normals[k]);
        }
        // A corner at the same place with another normal is a vertex of its own: a hard edge stays hard.
        normals[3] = [0.0, 0.0, 1.0];
        let mut node = String::new();
        trimesh_listed(&mut node, "o", "m", "tex", "", &verts, &uvs, Some(&normals), None);
        assert_eq!(list(&node, "verts").len(), 5);
    }
}
