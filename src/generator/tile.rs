// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

//! A tile's files: its model, its walkmesh with the game's surfaces, its water, and the tileset's .set file.

use std::fmt::Write as _;

use mg_mdl::{Face, Mesh};

use super::{
    ENTRANCE_DARK, Grid, MAT_DEEP_WATER, MAT_GRASS, MAT_NONWALK, MAT_WATER, Mapping, Painter, RENDER_STEP, SHALLOW, TILE, VOID_BELOW,
    WALKABLE_NZ, WATER_METRES, Walk, aabb_body, baked_name, edge, entrance, entrance_rock, face_normal, grid, ground_blend, ground_normal,
    height, minimap_name, mtr_name, normal_z, num, render_point, shadow_name, split, terrain_mesh, tile_level, tile_mtr, tile_name,
    tiles_x, tiles_y, tileset_name, transition, trimesh, trimesh_full, trimesh_with,
};
use super::{mdl, object_shade, overhang, simplify};
use crate::{ambience, heightmap, objects, paint, shared, triplanar};

/// How high a tile's two main lights hang over its highest ground (m), as the stock tiles' do over theirs.
const LIGHT_HEIGHT: f32 = 5.0;

/// A baked model taller than this (m) fades as the stock rural tiles' trees do: what stands higher than this over its base (the
/// crown) goes into a `tilefade 1` node, cut flat at that height, and the rest (the trunk) into a solid one. The game fades the
/// crown out about the player, and the toolsets' Fade Geometry hides it so the ground under a canopy can be worked on. Smaller
/// models (a bush, a boulder) stay solid.
const FADE_HEIGHT: f32 = 4.0;

/// Ground within this far across (m) of a water surface, and within [`NEAR_WATER_HEIGHT`] (m) of its level, keeps the finer
/// simplify tolerances: the shoreline is where ground meets the water's level, and on a gentle bank a centimetre moves it.
const NEAR_WATER: f32 = 2.0;
const NEAR_WATER_HEIGHT: f32 = 0.5;

/// The height at which a baked model whose bounding box spans heights `min_z` to `max_z` is cut into its solid part and its fading
/// part; `None`: it stays solid.
fn fade_cut(min_z: f32, max_z: f32) -> Option<f32> {
    (max_z - min_z > FADE_HEIGHT).then_some(min_z + FADE_HEIGHT)
}

/// Tile (tx, ty)'s model; `mtrs` gets the materials of its shadowed meshes (when shadows are on: `shadow`). `ambience`: the
/// particle placements baked into it, and the pack they come from. `overhang`: the edge scenery a boundary tile draws over the
/// halo. `shaded`: the baked textures whose objects are shaded as the ground under them ([`object_shade`]).
pub(super) fn tile_model(
    name: &str,
    tx: usize,
    ty: usize,
    w: &Walk,
    painter: Option<&Painter>,
    shadow: bool,
    mtrs: &mut Vec<(String, String)>,
    ambience: Option<(&[ambience::Baked], &ambience::Pack)>,
    overhang: Option<&overhang::Overhang>,
    shaded: Option<&object_shade::Materials>,
) -> String {
    let (ox, oy) = (tx as f32 * TILE + TILE / 2.0, ty as f32 * TILE + TILE / 2.0);
    let base = tile_level(tx, ty) as f32 * transition();
    let mut g = grid(tx, ty, RENDER_STEP);
    let hm = heightmap::current();
    // A chasm: how far each vertex is under its rim. Its floor is black (with the void); its walls fade to black going down.
    let chasm = heightmap::current().filter(|h| !h.rim.is_empty());
    let depth = |v: [f32; 3]| chasm.as_ref().map_or(0.0, |h| h.chasm_fall(v[0] + ox, v[1] + oy));
    let mut parts: [Vec<[u32; 3]>; 4] = Default::default();
    for &t in &g.tris {
        parts[part(hm.as_deref(), t.map(|v| g.verts[v as usize]), [ox, oy, base]) as usize].push(t);
    }
    // Steep ground where its paint changes: cut so each piece has one texture, and each steep face's texture (split.rs).
    let mut rock_paint = None;
    if let Some(h) = hm.as_deref().filter(|h| painter.is_some() && h.painted()) {
        let mut levels = std::collections::HashMap::new();
        for (x, y) in (tx.saturating_sub(1)..=tx + 1).flat_map(|x| (ty.saturating_sub(1)..=ty + 1).map(move |y| (x, y))) {
            levels.insert((x, y), if (x, y) == (tx, ty) { base } else { tile_level(x, y) as f32 * transition() });
        }
        let level = |x: usize, y: usize| levels.get(&(x, y)).copied().unwrap_or_else(|| tile_level(x, y) as f32 * transition());
        let centre = |t: usize| t as f32 * TILE + TILE / 2.0;
        let area = split::Area {
            step: RENDER_STEP,
            tile: TILE,
            tiles: (tiles_x(), tiles_y()),
            spacing: h.spacing,
            material: &|i, j| h.material(i, j),
            point: &|x, y| render_point(x, y, RENDER_STEP),
            base: &level,
            steep: &|x, y, f| part(Some(h), f, [centre(x), centre(y), level(x, y)]) == Part::Rock,
        };
        rock_paint = Some(split::split(&mut g, (tx, ty), &mut parts, Part::Rock as usize, &area));
    }
    let [ground, rock, void, walls] = parts;
    let mut s = format!(
        "newmodel {name}\nsetsupermodel {name} NULL\nclassification tile\nsetanimationscale 1\n\
         beginmodelgeom {name}\nnode dummy {name}\n  parent NULL\nendnode\n"
    );
    // The main lights hang LIGHT_HEIGHT over the tile's highest ground, as a stock tile's over its fairly level ground: over the
    // tile's base, a cliff tile's hung against its wall and lit a hot spot on the rock that slid about as the camera moved (the
    // client lights a tile with the lights nearest the camera). In a cave, over the base, under the roof.
    let top = if hm.as_deref().is_some_and(|h| h.underground) { 0.0 } else { g.verts.iter().fold(0.0f32, |top, v| top.max(v[2])) };
    let z = num(top + LIGHT_HEIGHT);
    for l in ["ml1", "ml2"] {
        let _ = writeln!(
            s,
            "node light {name}{l}\n  parent {name}\n  ambientonly 0\n  shadow 0\n  isdynamic 0\n  affectdynamic 1\n  lightpriority 5\n  \
             fadingLight 1\n  flareradius 0\n  position 0 0 {z}\n  radius 14\n  multiplier 1\n  color 0 0 0\nendnode"
        );
    }
    // Particles: under the tile's `<name>a` dummy, keyed in its animations (`ambience`). Before the meshes, so the nodes the
    // animations list are the model's first (`ambience::tile_animations`).
    if let Some((baked, pack)) = ambience {
        s.push_str(&ambience::tile_nodes(name, baked, pack));
    }
    // The tile's (0, 0, 0) in the area, for texture coordinates from area coordinates, so textures run on across tiles.
    let origin = [ox, oy, base];
    // Ground and steep meshes, each with its own material when drawn triplanar (a library texture) or shadowed, and then the tile's
    // square as second texture coordinates.
    let shadow_map = shadow_name(tx, ty);
    let square = |v: [f32; 3]| [(v[0] + TILE / 2.0) / TILE, (v[1] + TILE / 2.0) / TILE];
    // The shadow map's coordinates (tverts1): the tile's square, as the colour's. Checked in game 2026-10-20 with
    // LS_SHADOW_DEBUG=half: each tile's dark south half lay south of a pillar standing on a tile corner.
    let shadow_uv = square;
    // A baked picture's: the square inside its margin (painter.rs, `BAKE_MARGIN`).
    let on_picture = |v: [f32; 3]| super::painter::picture_uv(square(v));
    // With the game's grass on, each walkable face's surface as its material: the client grows grass on the grass ones.
    let grass = grass().is_some();
    let surface = |c: [[f32; 3]; 3]| -> u32 {
        let (x, y) = ((c[0][0] + c[1][0] + c[2][0]) / 3.0 + ox, (c[0][1] + c[1][1] + c[2][1]) / 3.0 + oy);
        if hm.as_ref().is_some_and(|h| h.water_at(x, y).is_some()) {
            MAT_WATER
        } else {
            painter.map_or(MAT_GRASS, |p| p.textures[p.nearest(x, y) as usize].surface)
        }
    };
    let surfaces = |faces: &[[u32; 3]]| -> Vec<u32> {
        if !grass {
            return Vec::new();
        }
        faces.iter().map(|f| surface(f.map(|v| g.verts[v as usize]))).collect()
    };
    // The ground with fewer faces where it is plain (simplify.rs; LS_FULL_GROUND: the whole grid, to compare).
    let ground = if std::env::var_os("LS_FULL_GROUND").is_some() {
        ground
    } else {
        // (drawn triplanar: a library texture alone on the tile, as the match below picks it)
        let boxed = painter.is_some_and(|p| (!p.baked(tx, ty) && p.tile_materials(tx, ty).len() == 1) || p.blend_paints(tx, ty).is_some());
        let area = |v: [f32; 3]| [v[0] + ox, v[1] + oy, v[2] + base];
        let key = |c: [[f32; 3]; 3]| {
            let side = if boxed { triplanar::box_projection(face_normal(c)) as u32 } else { 0 };
            let surface = if grass { surface(c) } else { 0 };
            (side << 16) | surface
        };
        let normal = |v: [f32; 3]| ground_normal(v[0] + ox, v[1] + oy);
        // Near water: a water surface within NEAR_WATER m across and the ground within NEAR_WATER_HEIGHT of its level.
        let near_water = hm.as_ref().filter(|h| !h.water.is_empty()).map(|h| {
            let r = (NEAR_WATER / h.spacing).ceil() as i64;
            move |v: [f32; 3]| {
                let p = area(v);
                let (ci, cj) = ((p[0] / h.spacing).round() as i64, (p[1] / h.spacing).round() as i64);
                (cj - r..=cj + r)
                    .any(|j| (ci - r..=ci + r).any(|i| h.surface_level(i, j).is_some_and(|l| (p[2] - l).abs() <= NEAR_WATER_HEIGHT)))
            }
        });
        let blend = |v: [f32; 3]| ground_blend(area(v));
        let look = simplify::Look {
            cells: (TILE / RENDER_STEP).round() as usize,
            step: RENDER_STEP,
            normal: &normal,
            blend: if boxed { Some(&blend) } else { None },
            key: &key,
            fine: near_water.as_ref().map(|f| f as &dyn Fn([f32; 3]) -> bool),
        };
        simplify::ground(&g, &ground, &look)
    };
    // Blended ground: the ground's paints and material, drawn by the blend shader from score maps (painter.rs).
    let blend = painter.and_then(|p| {
        let paints = p.blend_paints(tx, ty)?;
        let maps: Vec<String> =
            (0..paints.len().div_ceil(super::painter::BLEND_PER_MAP)).map(|k| super::painter::score_map_name(tx, ty, k)).collect();
        let text = super::painter::blend_mtr(p, tx, ty, &paints, &maps, shadow.then_some(shadow_map.as_str()));
        Some((paints, text))
    });
    let mut lit = |s: &mut String, node: String, bitmap: &str, faces: &[[u32; 3]], mapping: Mapping<'_>, ground: bool| {
        if faces.is_empty() {
            return;
        }
        let triplanar = match mapping {
            Mapping::Boxed(repeat) => Some(repeat),
            Mapping::Vertex(_) => None,
        };
        let props = if shadow || triplanar.is_some() {
            let mat = mtr_name(name, mtrs.len());
            let text = match (&blend, ground) {
                (Some((_, text)), true) => text.clone(),
                _ => tile_mtr(bitmap, shadow.then_some(shadow_map.as_str()), triplanar),
            };
            mtrs.push((mat.clone(), text));
            format!("  materialname {mat}\n")
        } else {
            String::new()
        };
        let surfaces = if ground { surfaces(faces) } else { Vec::new() };
        terrain_mesh(s, &node, name, bitmap, &props, &g, faces, origin, mapping, shadow.then_some(&shadow_uv), &surfaces);
    };
    match painter {
        None => {
            lit(
                &mut s,
                format!("{name}_gnd"),
                "ttr01_grass02",
                &ground,
                Mapping::Vertex(&|v| [(v[0] + ox) / 5.0, (v[1] + oy) / 5.0]),
                true,
            );
            lit(&mut s, format!("{name}_rck"), "ttr01_rock00", &rock, Mapping::Boxed(paint::Repeat::PLAIN), false);
        }
        Some(p) => {
            match p.tile_materials(tx, ty).as_slice() {
                // Blended ground: box mapped in its most painted texture (what viewers without the shader draw), blended by the shader.
                _ if blend.is_some() => {
                    let m = p.nearest(ox, oy);
                    let m = if blend.as_ref().is_some_and(|(paints, _)| paints.contains(&m)) {
                        m
                    } else {
                        blend.as_ref().map_or(m, |b| b.0[0])
                    };
                    let bitmap = paint::resref(&p.hm.palette[m as usize]);
                    lit(&mut s, format!("{name}_gnd"), &bitmap, &ground, Mapping::Boxed(p.repeat(m)), true);
                }
                // An import's picture: baked like several textures.
                _ if p.baked(tx, ty) => {
                    lit(&mut s, format!("{name}_gnd"), &baked_name(tx, ty), &ground, Mapping::Vertex(&on_picture), true);
                }
                // One texture: the library's, repeating, drawn from three sides.
                [m] => {
                    let bitmap = paint::resref(&p.hm.palette[*m as usize]);
                    lit(&mut s, format!("{name}_gnd"), &bitmap, &ground, Mapping::Boxed(p.repeat(*m)), true);
                }
                // Several: the tile's own baked texture over its square (baked from three sides, as the one-texture tiles draw it).
                _ => lit(&mut s, format!("{name}_gnd"), &baked_name(tx, ty), &ground, Mapping::Vertex(&on_picture), true),
            }
            // Steep faces: each one's texture from split.rs, else the texture painted nearest the face's middle.
            let mut by_material: std::collections::BTreeMap<u8, Vec<[u32; 3]>> = Default::default();
            for (k, &t) in rock.iter().enumerate() {
                let m = rock_paint.as_ref().and_then(|r| r.get(k).copied()).unwrap_or_else(|| {
                    let c = t.map(|v| g.verts[v as usize]);
                    p.nearest((c[0][0] + c[1][0] + c[2][0]) / 3.0 + ox, (c[0][1] + c[1][1] + c[2][1]) / 3.0 + oy)
                });
                by_material.entry(m).or_default().push(t);
            }
            for (k, (m, faces)) in by_material.iter().enumerate() {
                if p.imported(*m) {
                    // The tileset's own cliff texture there, else the picture. (The original walls, in the tile's object, stand in
                    // front: the grid's slope fills what they don't cover.)
                    let Some(tiles) = p.textures[*m as usize].tiles.as_ref() else { continue };
                    match tiles.cliffs.get(ty * tiles.width + tx).cloned().flatten() {
                        Some(cliff) => lit(&mut s, format!("{name}_rck{k}"), &cliff, faces, Mapping::Boxed(paint::Repeat::PLAIN), false),
                        None => lit(&mut s, format!("{name}_rck{k}"), &baked_name(tx, ty), faces, Mapping::Vertex(&on_picture), false),
                    }
                } else {
                    lit(
                        &mut s,
                        format!("{name}_rck{k}"),
                        &paint::resref(&p.hm.palette[*m as usize]),
                        faces,
                        Mapping::Boxed(p.repeat(*m)),
                        false,
                    );
                }
            }
        }
    }
    if !void.is_empty() {
        trimesh(&mut s, &format!("{name}_void"), name, ENTRANCE_DARK, &g, &void, |v| [v[0], v[1]]);
    }
    // A chasm's walls: one mesh in the texture painted nearest most of them (one material more a tile at most: an MTR's resref
    // is the tile's plus `m` and a number, and 16 characters is all a resref has), darkened by the fade in place of the shadow map
    // (a wall is a line seen from above, where the shadow map lies) by how far under the rim each vertex is.
    if !walls.is_empty() {
        let mut count: std::collections::BTreeMap<u8, usize> = Default::default();
        for &t in &walls {
            let c = t.map(|v| g.verts[v as usize]);
            let (cx, cy) = ((c[0][0] + c[1][0] + c[2][0]) / 3.0 + ox, (c[0][1] + c[1][1] + c[2][1]) / 3.0 + oy);
            *count.entry(painter.map_or(0, |p| p.nearest(cx, cy))).or_default() += 1;
        }
        let m = count.iter().max_by_key(|(_, n)| **n).map_or(0, |(m, _)| *m);
        // (an import's ground: its tileset's cliff texture there, as its steep faces take, else the tile's picture)
        let bitmap = match painter {
            Some(p) if p.imported(m) => p.textures[m as usize]
                .tiles
                .as_ref()
                .and_then(|t| t.cliffs.get(ty * t.width + tx).cloned().flatten())
                .unwrap_or_else(|| baked_name(tx, ty)),
            Some(p) => paint::resref(&p.hm.palette[m as usize]),
            None => "ttr01_rock00".to_string(),
        };
        let fade = |v: [f32; 3]| [shared::chasm_fade_u(depth(v) / heightmap::CHASM_DEPTH), 0.5];
        // (a tile's own picture lies over its square; a texture, from three sides like the steep faces)
        let picture = bitmap == baked_name(tx, ty);
        let mat = mtr_name(name, mtrs.len());
        let repeat = painter.filter(|p| !p.imported(m)).map_or(paint::Repeat::PLAIN, |p| p.repeat(m));
        mtrs.push((mat.clone(), tile_mtr(&bitmap, Some(shared::CHASM_FADE), (!picture).then_some(repeat))));
        let mapping = if picture { Mapping::Vertex(&on_picture) } else { Mapping::Boxed(repeat) };
        terrain_mesh(
            &mut s,
            &format!("{name}_cw"),
            name,
            &bitmap,
            &format!("  materialname {mat}\n"),
            &g,
            &walls,
            origin,
            mapping,
            Some(&fade),
            &[],
        );
    }
    // Entrances whose mouth is in this tile: the roof's top in the hill's paint, its rock (underside and lip; shadowed, so dark
    // inside), the dark back.
    if let Some(hm) = heightmap::current() {
        for (k, e) in hm.entrances.iter().enumerate().filter(|(_, e)| e.tile() == (tx, ty)) {
            let sc = entrance::scenery(e, &height);
            let grid = |tris: &[[[f32; 3]; 3]]| Grid {
                verts: tris.iter().flatten().map(|v| [v[0] - ox, v[1] - oy, v[2] - base]).collect(),
                tris: (0..tris.len() as u32).map(|t| [3 * t, 3 * t + 1, 3 * t + 2]).collect(),
            };
            // (each texture at its own size a repeat, as the ground round it draws it)
            let (hill, rock, hill_m, rock_m) = match painter {
                Some(p) => {
                    let (bx, by) = e.at(e.depth + 2.0, 0.0);
                    let h = p.nearest(bx, by);
                    let r = e
                        .rock
                        .as_deref()
                        .and_then(|r| p.hm.palette.iter().position(|id| id == r))
                        .map_or_else(|| entrance_rock(p), |i| i as u8);
                    (paint::resref(&p.hm.palette[h as usize]), paint::resref(&p.hm.palette[r as usize]), p.metres(h), p.metres(r))
                }
                None => ("ttr01_grass02".to_string(), "ttr01_rock00".to_string(), paint::TEXTURE_METRES, paint::TEXTURE_METRES),
            };
            let flat = |v: [f32; 3]| [(v[0] + ox) / hill_m, (v[1] + oy) / hill_m];
            // Tilted with height, so the underside and the upright lip both take the texture unstretched enough.
            let tilted = |v: [f32; 3]| {
                let (x, y, z) = (v[0] + ox, v[1] + oy, v[2] + base);
                [(x + 0.6 * z) / rock_m, (y - 0.4 * z) / rock_m]
            };
            let top = grid(&sc.top);
            // In a cave the roof's top is in the void: black like it.
            let hill = if hm.underground { ENTRANCE_DARK.to_string() } else { hill };
            trimesh_with(&mut s, &format!("{name}_e{k}top"), name, &hill, "", &top, &top.tris, flat);
            let rk = grid(&sc.rock);
            if shadow {
                let mat = mtr_name(name, mtrs.len());
                mtrs.push((mat.clone(), tile_mtr(&rock, Some(&shadow_map), None)));
                trimesh_full(
                    &mut s,
                    &format!("{name}_e{k}rock"),
                    name,
                    &rock,
                    &format!("  materialname {mat}\n"),
                    &rk,
                    &rk.tris,
                    &tilted,
                    Some(&shadow_uv),
                );
            } else {
                trimesh_full(&mut s, &format!("{name}_e{k}rock"), name, &rock, "", &rk, &rk.tris, &tilted, None);
            }
            let back = grid(&sc.back);
            trimesh_with(&mut s, &format!("{name}_e{k}dark"), name, ENTRANCE_DARK, "", &back, &back.tris, |v| [v[0], v[1]]);
        }
    }
    // Baked objects: their triangles in this tile, one node a look.
    if let Some(scene) = objects::scene() {
        let (x0, y0) = (tx as f32 * TILE, ty as f32 * TILE);
        let inside = scene
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| !o.halo && o.max[0] > x0 && o.min[0] < x0 + TILE && o.max[1] > y0 && o.min[1] < y0 + TILE)
            // (What an original tile kept as it was stands on: its own model draws it.)
            .filter(|(i, _)| !kept_owner(*i));
        // Each vertex's shade, once (a vertex on the tile's edge is worked out by both tiles, alike: no seam).
        let strength = super::painter::shadow_strength();
        let terrain = heightmap::current();
        let ground = |x: f32, y: f32| terrain.as_ref().map_or_else(|| height(x, y), |t| t.at(x, y));
        let sun = !terrain.as_ref().is_some_and(|h| h.underground);
        let seen = std::cell::RefCell::new(std::collections::HashMap::<(usize, [u32; 3]), f32>::new());
        let at = |i: usize, p: [f32; 3]| {
            *seen.borrow_mut().entry((i, p.map(f32::to_bits))).or_insert_with(|| {
                crate::shade::object_vertex(scene.occluders(), p, i, strength, sun, &ground) * entrance::darkness(p[0], p[1])
            })
        };
        let shading = shaded.map(|m| (m, &at as &dyn Fn(usize, [f32; 3]) -> f32));
        baked_nodes(&mut s, name, inside, [x0, y0], [ox, oy, base], mdl::Batches::new(), shading);
    }
    if let Some(water) = water_surface(tx, ty) {
        let (wtex, wprops) = super::water_mesh();
        trimesh_with(&mut s, &format!("{name}_wat"), name, &wtex, &wprops, &water, &water.tris, |v| {
            [(v[0] + ox) / WATER_METRES, (v[1] + oy) / WATER_METRES]
        });
    }
    // The halo's ground and trees beyond the area's edge, meeting this tile's outline.
    if let Some(o) = overhang {
        s.push_str(&o.nodes(name, tx, ty, &g, origin));
    }
    // A bridge's deck over it (stack.rs).
    s.push_str(&super::stack::deck_nodes(name, tx, ty, origin));
    let _ = writeln!(
        s,
        "node aabb {name}_wg\n  parent {name}\n  ambient 0.2 0.2 0.2\n  diffuse 0.8 0.8 0.8\n  specular 0 0 0\n  shininess 1\n  render 0"
    );
    aabb_body(&mut s, w);
    let _ = writeln!(s, "endnode\nendmodelgeom {name}");
    if let Some((baked, pack)) = ambience {
        let animations = ambience::tile_animations(name, &s, baked, pack);
        s.push_str(&animations);
    }
    let _ = writeln!(s, "donemodel {name}");
    s
}

/// Whether baked object `i` came from an original tile the export keeps (an import's `@import:<name>:<xx><yy>...`).
fn kept_owner(i: usize) -> bool {
    let Some(hm) = heightmap::current() else { return false };
    let Some(key) = hm.objects.get(i).and_then(|o| o.model.strip_prefix(paint::IMPORT)).and_then(|r| r.split_once(':')).map(|(_, k)| k)
    else {
        return false;
    };
    let (Some(tx), Some(ty)) = (key.get(0..2).and_then(|v| v.parse().ok()), key.get(2..4).and_then(|v| v.parse().ok())) else {
        return false;
    };
    crate::keep::kept(tx, ty).is_some()
}

/// The baked ones of `list` (by their index in the scene) clipped to the tile whose low corner is `corner`, written as
/// `{name}_o{n}` nodes, moved by `origin`, gathered by `batches`. A tall model's crown, cut flat over its trunk, fades. `shading`:
/// the textures shaded ([`object_shade`]) and the shade at a point of object `i`, its place in the area.
fn baked_nodes<'a>(
    s: &mut String,
    name: &str,
    list: impl Iterator<Item = (usize, &'a objects::Placed)>,
    [x0, y0]: [f32; 2],
    [ox, oy, base]: [f32; 3],
    mut batches: mdl::Batches,
    shading: Option<(&object_shade::Materials, &dyn Fn(usize, [f32; 3]) -> f32)>,
) {
    let (x1, y1) = (x0 + TILE, y0 + TILE);
    for (i, o) in list.filter(|(_, o)| o.baked && !o.placeable) {
        let cut = fade_cut(o.min[2], o.max[2]);
        let smooth = !o.normals.is_empty();
        for (k, (texture, first, count, hint)) in o.groups.iter().enumerate() {
            let shade = shading.filter(|(m, _)| m.of(texture).is_some()).map(|(_, at)| at);
            // The solid part, then the part that fades.
            let mut parts: [mdl::Batch; 2] = Default::default();
            for t in *first..first + count {
                let tri = [o.positions[3 * t], o.positions[3 * t + 1], o.positions[3 * t + 2]];
                let uv = [o.uvs[3 * t], o.uvs[3 * t + 1], o.uvs[3 * t + 2]];
                let nrm = if smooth { [o.normals[3 * t], o.normals[3 * t + 1], o.normals[3 * t + 2]] } else { [[0.0; 3]; 3] };
                let piece = (tri, uv, nrm);
                let (below, above) = cut.map_or_else(|| (vec![piece], Vec::new()), |z| objects::split_at_height(piece, z));
                for (part, pieces) in parts.iter_mut().zip([below, above]) {
                    for piece in pieces {
                        for (p, u, n) in objects::clip(piece, x0, x1, y0, y1) {
                            if let Some(at) = shade {
                                part.shade.extend(p.map(|v| at(i, v)));
                            }
                            part.verts.extend(p.map(|v| [v[0] - ox, v[1] - oy, v[2] - base]));
                            part.uvs.extend(u);
                            if smooth {
                                part.normals.extend(n);
                            }
                        }
                    }
                }
            }
            for (fade, part) in [false, true].into_iter().zip(parts) {
                if !part.verts.is_empty() {
                    batches.get(i, k, mdl::Look::new(texture, *hint, fade, o.glow.get(k), smooth)).append(part);
                }
            }
        }
    }
    batches.write(s, &format!("{name}_o"), &mut 0, name, |look| {
        shading.and_then(|(m, _)| m.of(&look.texture)).map_or_else(String::new, |m| format!("  materialname {m}\n"))
    });
}

/// What a face of a tile's ground is drawn as.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Walkable: the tile's texture.
    Ground,
    /// Too steep to walk: a library texture, the paint's nearest.
    Rock,
    /// A cave's rock top at its roof, or a chasm's floor: black.
    Void,
    /// A chasm's wall, fading to black going down.
    Wall,
}

/// What face `t` (a tile's own coordinates; `origin` is the tile's middle and base in the area) is drawn as, in the terrain `hm`.
fn part(hm: Option<&heightmap::Heightmap>, t: [[f32; 3]; 3], origin: [f32; 3]) -> Part {
    let [ox, oy, base] = origin;
    // (A vertex is void when it is at its ceiling: the roof's own height, or the one that follows the floor.)
    let cave = hm.filter(|h| h.underground && h.roof.is_some());
    let in_void = cave.is_some_and(|h| t.iter().all(|&[x, y, z]| h.roof_at(x + ox, y + oy).is_some_and(|r| z + base >= r - VOID_BELOW)));
    let chasm = hm.filter(|h| !h.rim.is_empty());
    let deep = t.map(|v| chasm.map_or(0.0, |h| h.chasm_depth(v[0] + ox, v[1] + oy)));
    let on_floor = chasm.is_some() && deep.iter().all(|&d| d >= heightmap::CHASM_DEPTH - 0.01);
    if in_void || on_floor {
        Part::Void
    } else if deep.iter().any(|&d| d > heightmap::CHASM_BELOW) {
        Part::Wall
    } else if normal_z(&t, [0, 1, 2]) >= WALKABLE_NZ {
        Part::Ground
    } else {
        Part::Rock
    }
}

/// Tile `name`'s walkmesh `w` as the text of a `.wok`.
pub(super) fn tile_wok(name: &str, w: &Walk) -> String {
    let mesh = Mesh {
        vertices: w.verts.clone(),
        faces: w.faces.iter().map(|(v, m)| Face { vertices: *v, material: *m }).collect(),
        ..Default::default()
    };
    let tree = mg_mdl::compile::aabb_tree(&mesh);
    let mut s = format!(
        "#MAXWALKMESH  ASCII\nbeginwalkmeshgeom {name}\nnode aabb {name}_wg\n  parent {name}\n  position 0 0 0\n  orientation 0 0 0 0\n"
    );
    aabb_body(&mut s, w);
    for (i, e) in tree.iter().enumerate() {
        let lead = if i == 0 { "  aabb" } else { "      " };
        let _ = writeln!(
            s,
            "{lead} {} {} {} {} {} {} {}",
            num(e.min[0]),
            num(e.min[1]),
            num(e.min[2]),
            num(e.max[0]),
            num(e.max[1]),
            num(e.max[2]),
            e.face
        );
    }
    let _ = writeln!(s, "endnode\nendwalkmeshgeom {name}");
    s
}

/// The engine's .set parser overflows a buffer on LF-only text: BioWare's text resources are CRLF.
pub(super) fn crlf(s: &str) -> Vec<u8> {
    s.replace('\n', "\r\n").into_bytes()
}

/// Tile models: `<name>_<xx><yy>` (up to 14 characters). The water over tile (tx, ty), in its own coordinates: a flat quad at the
/// water's level over each 0.625 m cell with a corner under water, the shallows too, so it runs on under the bank and the ground
/// hides it beyond the shore: the shore is where they meet, not the cells' edges.
fn water_surface(tx: usize, ty: usize) -> Option<Grid> {
    let hm = heightmap::current().filter(|h| !h.water.is_empty())?;
    water_cells(&hm, tx, ty, tile_level(tx, ty) as f32 * transition())
}

/// [`water_surface`] over `hm`, for a tile whose ground is `base` metres up.
fn water_cells(hm: &heightmap::Heightmap, tx: usize, ty: usize, base: f32) -> Option<Grid> {
    let k = (TILE / hm.spacing).round() as i64;
    let (mut verts, mut tris) = (Vec::new(), Vec::new());
    for cj in 0..k {
        for ci in 0..k {
            let (i, j) = (tx as i64 * k + ci, ty as i64 * k + cj);
            let level =
                [(0, 0), (1, 0), (0, 1), (1, 1)].iter().filter_map(|(di, dj)| hm.surface_level(i + di, j + dj)).fold(f32::NAN, f32::max);
            if level.is_nan() {
                continue;
            }
            let at = verts.len() as u32;
            let (x0, y0) = (ci as f32 * hm.spacing - TILE / 2.0, cj as f32 * hm.spacing - TILE / 2.0);
            let z = level - base;
            verts.extend([[x0, y0, z], [x0 + hm.spacing, y0, z], [x0 + hm.spacing, y0 + hm.spacing, z], [x0, y0 + hm.spacing, z]]);
            tris.extend([[at, at + 1, at + 2], [at, at + 2, at + 3]]);
        }
    }
    (!tris.is_empty()).then_some(Grid { verts, tris })
}

/// The walkmesh `w` of tile (tx, ty) with the surfaces the game gets: deep water where blocked ground is under water, the area's
/// deep-water surface where it walks deep water (crate::export_settings::Settings::deep_water_surface), wading water where walkable ground is, else the painted texture's (grass unpainted).
pub(super) fn surfaced(w: &Walk, tx: usize, ty: usize, painter: Option<&Painter>) -> Walk {
    let (ox, oy) = (tx as f32 * TILE + TILE / 2.0, ty as f32 * TILE + TILE / 2.0);
    let hm = heightmap::current();
    let walk_deep = heightmap::walks_deep_water();
    let walked_row = hm.as_ref().map_or(MAT_DEEP_WATER, |h| h.export_settings().deep_water_surface);
    let swim = hm.as_ref().is_some_and(|h| h.deep_water() == crate::export_settings::DeepWater::Swim);
    let base = tile_level(tx, ty) as f32 * transition();
    let mut out = w.clone();
    for (f, m) in &mut out.faces {
        let c = f.map(|v| w.verts[v as usize]);
        let (x, y) = ((c[0][0] + c[1][0] + c[2][0]) / 3.0 + ox, (c[0][1] + c[1][1] + c[2][1]) / 3.0 + oy);
        // A walkable top's walked faces take its surface, over water too (a bridge); its walls stay non-walkable, not deep water.
        if let Some(top) = super::terrain::top_surface(x, y) {
            *m = if *m == MAT_NONWALK { MAT_NONWALK } else { top };
            continue;
        }
        let wet = hm.as_ref().is_some_and(|h| h.water_at(x, y).is_some());
        *m = match (*m == MAT_NONWALK, wet) {
            (true, true) => MAT_DEEP_WATER,
            (true, false) => MAT_NONWALK,
            // (walked deep water keeps a surface of its own, so a module's swimming tells it from the shallows)
            (false, true) if walk_deep && heightmap::deep_water(x, y, SHALLOW) && (!swim || swum(hm.as_deref(), &c, x, y, base)) => {
                walked_row
            }
            (false, true) => MAT_WATER,
            (false, false) => painter.map_or(MAT_GRASS, |p| p.textures[p.nearest(x, y) as usize].surface),
        };
    }
    out
}

/// How near full swim depth a face must lie to take the deep-water surface at swim depth (m). A swim script switches on that
/// surface, and a swimmer on the slope up to the shore, shallower than this, would stick out of the water or lie on it.
const SWIM_SURFACE_SLACK: f32 = 0.1;

/// Whether a walkmesh face (corners `c` over the tile's `base`, middle at area (x, y)) lies at swim depth: its highest corner at
/// least [`heightmap::SWIM_DEPTH`] less [`SWIM_SURFACE_SLACK`] under the water.
fn swum(hm: Option<&heightmap::Heightmap>, c: &[[f32; 3]; 3], x: f32, y: f32, base: f32) -> bool {
    let top = c.iter().map(|v| v[2]).fold(f32::MIN, f32::max) + base;
    hm.and_then(|h| h.water_at(x, y)).is_some_and(|l| l - top >= heightmap::SWIM_DEPTH - SWIM_SURFACE_SLACK - 1e-3)
}

/// The game's grass over the area's grass-surfaced ground: the `.set`'s [GRASS] numbers.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Grass {
    /// The grass texture (the game's `grass`, a stock tileset's `trm02_grass3d`...).
    texture: String,
    /// How thick it grows (the rural tileset's 5).
    density: f32,
    /// How tall (m; the rural tileset's 1.2).
    height: f32,
    /// Its ambient and diffuse colours, 0 to 1.
    ambient: [f32; 3],
    diffuse: [f32; 3],
}

/// The area's grass: its `atmosphere`'s `grass` (`{ "on": true, "density": 5, "height": 0.9, "texture": "grass",
/// "ambient": "#80994c", "diffuse": "#80994c" }`, all but `on` optional). Off unless turned on, so an area exported again keeps
/// its look; never in a cave or an interior.
pub(super) fn grass() -> Option<Grass> {
    let hm = heightmap::current()?;
    grass_of(hm.underground, hm.atmosphere.as_ref().map(|a| &a["grass"]))
}

fn grass_of(underground: bool, g: Option<&serde_json::Value>) -> Option<Grass> {
    let g = g?;
    if underground || g["on"].as_bool() != Some(true) {
        return None;
    }
    let number = |k: &str, d: f32, max: f32| g[k].as_f64().map_or(d, |v| (v as f32).clamp(0.0, max));
    let colour = |k: &str| {
        let rgb = g[k].as_str().and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok()).unwrap_or(0x80_99_4c);
        [(rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF].map(|c| c as f32 / 255.0)
    };
    let texture = g["texture"].as_str().filter(|t| !t.is_empty() && t.len() <= 16).unwrap_or("grass").to_ascii_lowercase();
    Some(Grass {
        texture,
        density: number("density", 5.0, 20.0),
        height: number("height", 0.9, 4.0),
        ambient: colour("ambient"),
        diffuse: colour("diffuse"),
    })
}

/// The `.set`'s [GRASS] section for `g` (none: `Grass=0`).
fn grass_section(g: Option<&Grass>) -> String {
    let Some(g) = g else { return "[GRASS]\nGrass=0\n\n".to_string() };
    let [ar, ag, ab] = g.ambient;
    let [dr, dg, db] = g.diffuse;
    format!(
        "[GRASS]\nGrass=1\nGrassTextureName={}\nDensity={:.3}\nHeight={:.3}\nAmbientRed={ar:.3}\nAmbientGreen={ag:.3}\n\
         AmbientBlue={ab:.3}\nDiffuseRed={dr:.3}\nDiffuseGreen={dg:.3}\nDiffuseBlue={db:.3}\n\n",
        g.texture, g.density, g.height
    )
}

/// The generated tileset's `.set`, each tile with its path node letter and orientation (`nodes`, in tile order).
/// `layers`: the stacked tiles' layer tiles (stack.rs), each its area tile, model and path node, listed after the area's own.
pub(super) fn set_file(nodes: &[(char, u8)], layers: &[(usize, String, (char, u8))]) -> String {
    // An import keeping original tiles: their tileset's height step, reflections and grass (unless the area sets its own grass).
    let keep = crate::keep::plan().filter(|p| p.count() > 0);
    let own_grass = heightmap::current().and_then(|h| h.atmosphere.as_ref().map(|a| a.get("grass").is_some_and(|g| !g.is_null())));
    let grass = match &keep {
        Some(k) if own_grass != Some(true) && !k.grass.is_empty() => k.grass.clone(),
        _ => grass_section(grass().as_ref()),
    };
    let mut s = format!(
        "[GENERAL]\nName={}\nType=SET\nVersion=V1.0\nInterior=0\nHasHeightTransition=1\nEnvMap={}\n\
         Transition={}\nDisplayName=-1\nUnlocalizedName=Landscaper\nBorder=Ground\nDefault=Ground\nFloor=Ground\n\n\
         {grass}",
        tileset_name().to_uppercase(),
        keep.as_ref().map_or("ttr01__ref01", |k| k.env_map.as_str()),
        num(transition()),
    );
    // Each tile's corners and edges as the area sees them: the Landscaper's own keys for the edge scenery (see edge.rs), or the
    // original tile's, whose border the game draws past it (edge::border).
    let (w, h) = (tiles_x(), tiles_y());
    let keys: Vec<([String; 4], [String; 4])> = (0..h)
        .flat_map(|ty| (0..w).map(move |tx| (tx, ty)))
        .map(|(tx, ty)| match edge::border(tx, ty) {
            Some(t) => area_keys(&t),
            None => {
                let (e, c) = edge::tile_entries(tx, ty);
                (c.map(str::to_string), e)
            }
        })
        .collect();
    // Ground, and the area corners' own terrains and the boundary edges' own crossers, which only key the edge scenery, and the
    // original border's.
    let mut terrains: Vec<String> = std::iter::once("Ground".to_string()).chain(edge::CORNERS.map(str::to_string)).collect();
    let mut crossers: Vec<String> = Vec::new();
    for (c, e) in &keys {
        for t in c {
            if !t.is_empty() && !terrains.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                terrains.push(t.clone());
            }
        }
        for x in e {
            if !x.is_empty() && !crossers.iter().any(|y| y.eq_ignore_ascii_case(x)) {
                crossers.push(x.clone());
            }
        }
    }
    let _ = write!(s, "[TERRAIN TYPES]\nCount={}\n\n", terrains.len());
    for (k, c) in terrains.iter().enumerate() {
        let _ = write!(s, "[TERRAIN{k}]\nName={c}\nStrRef=63635\n\n");
    }
    let _ = write!(s, "[CROSSER TYPES]\nCount={}\n\n", crossers.len());
    for (k, c) in crossers.iter().enumerate() {
        let _ = write!(s, "[CROSSER{k}]\nName={c}\nStrRef=-1\n\n");
    }
    let n = tiles_x() * tiles_y();
    let _ = write!(s, "[PRIMARY RULES]\nCount=0\n\n[SECONDARY RULES]\nCount=0\n\n[TILES]\nCount={}\n\n", n + layers.len());
    let ids = (0..n).map(|i| (i, i, None)).chain(layers.iter().enumerate().map(|(k, (i, model, node))| (n + k, *i, Some((model, *node)))));
    for (id, i, layer) in ids {
        let (tx, ty) = (i % tiles_x(), i / tiles_x());
        let ([tl, tr, bl, br], [top, right, bottom, left]) = &keys[i];
        if let Some(t) = keep.as_ref().and_then(|k| k.tiles.get(i)).and_then(Option::as_ref) {
            s.push_str(&kept_entry(i, t, [tl, tr, bl, br], [top, right, bottom, left]));
            continue;
        }
        let (model, node) = match layer {
            Some((model, node)) => (model.clone(), node),
            None if std::env::var_os("LS_REUSE").is_some() => ("ttr01_o01_01".to_string(), nodes[i]),
            None => (tile_name(tx, ty), nodes[i]),
        };
        let _ = write!(
            s,
            "[TILE{id}]\nModel={}\nWalkMesh=msb01\nTopLeft={tl}\nTopLeftHeight=0\nTopRight={tr}\nTopRightHeight=0\n\
             BottomLeft={bl}\nBottomLeftHeight=0\nBottomRight={br}\nBottomRightHeight=0\n\
             Top={top}\nRight={right}\nBottom={bottom}\nLeft={left}\n\
             MainLight1=1\nMainLight2=1\nSourceLight1=0\nSourceLight2=0\nAnimLoop1=0\nAnimLoop2=0\nAnimLoop3=0\n\
             Doors=0\nSounds=0\nPathNode={}\nOrientation={}\nVisibilityNode=A\nVisibilityOrientation=0\nImageMap2D={}\n\n",
            model,
            // .set orientations are degrees.
            node.0,
            u32::from(node.1) * 90,
            if std::env::var_os("LS_REUSE").is_some() { "mitr01_A01".to_string() } else { minimap_name(tx, ty) }
        );
    }
    s.push_str("[GROUPS]\nCount=0\n");
    s
}

/// The `.set` section of tile `i`, an original tile kept as it was: its own model (and walkmesh), path node, minimap and lights,
/// and the generated set's corners and edges (the edge scenery's keys), given as the area sees them.
fn kept_entry(i: usize, t: &crate::keep::Tile, corners: [&str; 4], edges: [&str; 4]) -> String {
    let ([tl, tr, bl, br], [top, right, bottom, left]) = turned_keys(t.orientation, corners, edges);
    let f = t.set_flags.map(u8::from);
    format!(
        "[TILE{i}]\nModel={}\nWalkMesh=msb01\nTopLeft={tl}\nTopLeftHeight=0\nTopRight={tr}\nTopRightHeight=0\n\
         BottomLeft={bl}\nBottomLeftHeight=0\nBottomRight={br}\nBottomRightHeight=0\n\
         Top={top}\nRight={right}\nBottom={bottom}\nLeft={left}\n\
         MainLight1={}\nMainLight2={}\nSourceLight1={}\nSourceLight2={}\nAnimLoop1={}\nAnimLoop2={}\nAnimLoop3={}\n\
         Doors=0\nSounds=0\nPathNode={}\nOrientation={}\nVisibilityNode={}\nVisibilityOrientation={}\nImageMap2D={}\n\n",
        t.model, f[0], f[1], f[2], f[3], f[4], f[5], f[6], t.path_node, t.path_orientation, t.visibility.0, t.visibility.1, t.minimap
    )
}

/// Original tile `t`'s corner terrains (TopLeft, TopRight, BottomLeft, BottomRight) and crossers (Top, Right, Bottom, Left) as the
/// area sees them, turned by its `Tile_Orientation`: area corner or side c is its `.set` slot (c + o) & 3 (SET-EDGE-020), what
/// [`turned_keys`] turns back. Empty for a tile the import didn't record them for.
pub(super) fn area_keys(t: &crate::keep::Tile) -> ([String; 4], [String; 4]) {
    let Some(([tl, tr, bl, br], edges)) = t.keys.clone() else { return Default::default() };
    let o = usize::from(t.orientation % 4);
    // Clockwise from the north-east corner and the north side.
    let slots = [tr, br, bl, tl];
    let corner = |c: usize| slots[(c + o) & 3].clone();
    let side = |c: usize| edges[(c + o) & 3].clone();
    ([corner(3), corner(0), corner(2), corner(1)], [side(0), side(1), side(2), side(3)])
}

/// The `.set` corners (TopLeft, TopRight, BottomLeft, BottomRight) and edges (Top, Right, Bottom, Left) that a tile placed with
/// `Tile_Orientation` `o` shows the area as `corners` and `edges`: the client reads the area's corner or side c from slot
/// (c + o) & 3, both counted clockwise from the north-east corner and the north side (tileset spec SET-EDGE-020).
fn turned_keys<'a>(o: u8, [tl, tr, bl, br]: [&'a str; 4], [top, right, bottom, left]: [&'a str; 4]) -> ([&'a str; 4], [&'a str; 4]) {
    let o = usize::from(o % 4);
    let (c, e) = ([tr, br, bl, tl], [top, right, bottom, left]);
    let slot = |s: usize| (s + 4 - o) % 4;
    ([c[slot(3)], c[slot(0)], c[slot(2)], c[slot(1)]], [e[slot(0)], e[slot(1)], e[slot(2)], e[slot(3)]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_faces_near_full_swim_depth_take_the_deep_water_surface() {
        // Water at 2.5 m everywhere, the tile's base 1 m up: a face is swum when its highest corner is 0.8 m or more under.
        let hm = heightmap::Heightmap { water: vec![2.5; 9], ..heightmap::plain() };
        let face = |top: f32| [[0.0, 0.0, 0.6], [1.0, 0.0, 0.6], [0.0, 1.0, top - 1.0]];
        let swum_at = |top: f32| swum(Some(&hm), &face(top), 5.0, 5.0, 1.0);
        assert!(swum_at(2.5 - heightmap::SWIM_DEPTH), "at full swim depth");
        assert!(swum_at(1.7), "0.8 m under: the boundary holds");
        assert!(!swum_at(1.71), "a corner shallower than 0.8 m: the wading strip");
        assert!(!swum_at(2.2));
        assert!(!swum(None, &face(1.6), 5.0, 5.0, 1.0), "no terrain");
    }

    #[test]
    fn a_tall_models_crown_fades_cut_flat_and_its_trunk_and_small_models_stay_solid() {
        assert_eq!(fade_cut(10.0, 18.5), Some(14.0), "a tree: cut 4 m over its base");
        assert_eq!(fade_cut(10.0, 13.5), None, "a 3.5 m bush");
        assert_eq!(fade_cut(-0.3, 0.6), None, "a rock");
        let area = |t: &[[f32; 3]; 3]| {
            let (u, v) =
                ([t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]], [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]]);
            let c = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt()
        };
        let uv = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        let up = [[0.0, 0.0, 1.0]; 3];
        // Whole on one side: a trunk's triangle below the cut, a crown's above.
        let (below, above) = objects::split_at_height(([[0.0, 0.0, 10.0], [1.0, 0.0, 11.0], [0.0, 1.0, 14.0]], uv, up), 14.0);
        assert_eq!((below.len(), above.len()), (1, 0));
        let (below, above) = objects::split_at_height(([[0.0, 0.0, 16.0], [1.0, 0.0, 17.0], [0.0, 1.0, 14.0]], uv, up), 14.0);
        assert_eq!((below.len(), above.len()), (0, 1));
        // One across it: cut at the plane, the halves' areas adding up and their corners on the plane the same points.
        let tri = [[0.0, 0.0, 12.0], [1.3, 0.2, 15.7], [0.1, 0.9, 13.1]];
        let (below, above) = objects::split_at_height((tri, uv, up), 14.0);
        assert!(!below.is_empty() && !above.is_empty());
        let total: f32 = below.iter().chain(&above).map(|(t, ..)| area(t)).sum();
        assert!((total - area(&tri)).abs() < 1e-5, "{total} against {}", area(&tri));
        assert!(below.iter().flat_map(|(t, ..)| t).all(|p| p[2] <= 14.0) && above.iter().flat_map(|(t, ..)| t).all(|p| p[2] >= 14.0));
        let on = |pieces: &[objects::Piece]| {
            let mut v: Vec<[u32; 3]> = pieces.iter().flat_map(|(t, ..)| *t).filter(|p| p[2] == 14.0).map(|p| p.map(f32::to_bits)).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        assert_eq!(on(&below).len(), 2);
        assert_eq!(on(&below), on(&above), "the cut edge's ends, bit for bit");
        // Texture coordinates follow: where the cut meets edge 0-1 (u from 0 to 1), u is the share of the way up it.
        let t = (14.0 - 12.0) / (15.7 - 12.0);
        assert!(below.iter().any(|(p, u, _)| p.iter().zip(u).any(|(p, u)| p[2] == 14.0 && (u[0] - t).abs() < 1e-5)));
        // And normals: all up, so every cut corner's is up too.
        assert!(below.iter().chain(&above).all(|(.., n)| n.iter().all(|n| *n == [0.0, 0.0, 1.0])));
    }

    /// A placed copy of a small model of four meshes: two of texture `fern` (solid), one of `leaf` (see-through) and one of `fern`
    /// see-through, each two triangles, standing at (x, y) in the first tile.
    fn fern(x: f32, y: f32) -> objects::Placed {
        let mut positions = Vec::new();
        for m in 0..4 {
            let z = m as f32 * 0.1;
            for [a, b, c] in [[[0.0, 0.0], [0.3, 0.0], [0.0, 0.3]], [[0.3, 0.0], [0.3, 0.3], [0.0, 0.3]]] {
                positions.extend([a, b, c].map(|p: [f32; 2]| [x + p[0], y + p[1], z]));
            }
        }
        objects::Placed {
            uvs: positions.iter().map(|p| [p[0], p[1]]).collect(),
            normals: Vec::new(),
            groups: vec![("fern".into(), 0, 2, 0), ("leaf".into(), 2, 2, 1), ("fern".into(), 4, 2, 0), ("fern".into(), 6, 2, 1)],
            glow: Vec::new(),
            footprint: Vec::new(),
            min: [x, y, 0.0],
            max: [x + 0.3, y + 0.3, 0.3],
            baked: true,
            placeable: false,
            halo: false,
            what: String::new(),
            model: [0; 20],
            positions,
        }
    }

    #[test]
    fn a_tiles_baked_copies_of_a_many_mesh_model_are_one_node_a_look() {
        let copies: Vec<objects::Placed> = (0..12).map(|k| fern(0.5 + (k % 4) as f32 * 2.0, 0.5 + (k / 4) as f32 * 3.0)).collect();
        let write = |apart: bool| {
            let mut s = String::new();
            baked_nodes(&mut s, "t", copies.iter().enumerate(), [0.0, 0.0], [5.0, 5.0, 0.0], mdl::Batches::apart(apart), None);
            s
        };
        let faces = |s: &str| s.lines().filter_map(|l| l.trim().strip_prefix("faces ")).map(|n| n.parse::<usize>().unwrap()).sum::<usize>();
        let merged = write(false);
        // fern solid, fern see-through, leaf see-through.
        assert_eq!(merged.matches("node trimesh ").count(), 3, "{merged}");
        assert_eq!(merged.matches("bitmap fern").count(), 2);
        assert_eq!(merged.matches("transparencyhint 1").count(), 2);
        assert_eq!(faces(&merged), 12 * 8, "every triangle kept");
        // LS_SCATTER_NODES: each copy's each mesh, as before.
        let apart = write(true);
        assert_eq!(apart.matches("node trimesh ").count(), 12 * 4);
        assert_eq!(faces(&apart), 12 * 8);
    }

    #[test]
    fn a_merged_node_past_the_vertex_limit_is_split_between_triangles() {
        let mut b = mdl::Batches::apart(false);
        let n = mdl::NODE_VERTICES / 3 + 10;
        let part = b.get(0, 0, mdl::Look::new("fern", 0, false, None, false));
        for t in 0..n {
            let x = t as f32;
            part.verts.extend([[x, 0.0, 0.0], [x + 0.5, 0.0, 0.0], [x, 1.0, 0.0]]);
            part.uvs.extend([[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
        }
        let mut s = String::new();
        let mut node = 0;
        b.write(&mut s, "t_o", &mut node, "t", |_| String::new());
        assert_eq!(node, 2, "two nodes");
        let verts: Vec<usize> = s.lines().filter_map(|l| l.trim().strip_prefix("verts ")).map(|n| n.parse().unwrap()).collect();
        assert!(verts.iter().all(|&v| v <= mdl::NODE_VERTICES), "{verts:?}");
        assert_eq!(verts.iter().sum::<usize>(), 3 * n);
    }

    #[test]
    fn a_kept_tile_names_the_original_model_path_node_and_minimap_beside_the_generated_ones() {
        let t = crate::keep::Tile {
            model: "ttr01_a01_01".into(),
            orientation: 1,
            height: 1,
            path_node: 'c',
            path_orientation: 270,
            visibility: ("A".into(), 90),
            minimap: "mitr01_a01".into(),
            set_flags: [true, true, false, false, true, false, false],
            are: [0; 7],
            fingerprint: String::new(),
            keys: None,
            rim: String::new(),
        };
        let e = kept_entry(7, &t, ["a", "b", "c", "d"], ["n", "e", "s", "w"]);
        // (Turned a quarter anticlockwise: its own top faces the area's west, its top-left corner the south-west.)
        assert!(e.starts_with("[TILE7]\nModel=ttr01_a01_01\nWalkMesh=msb01\nTopLeft=c\n"), "{e}");
        assert!(e.contains("\nTop=w\nRight=n\nBottom=e\nLeft=s\n"), "{e}");
        assert!(e.contains("MainLight1=1\nMainLight2=1\nSourceLight1=0\nSourceLight2=0\nAnimLoop1=1\nAnimLoop2=0\n"), "{e}");
        assert!(e.contains("\nPathNode=c\nOrientation=270\nVisibilityNode=A\nVisibilityOrientation=90\nImageMap2D=mitr01_a01\n\n"), "{e}");
        // As a .set reads it, beside a generated tile.
        let set = format!(
            "[GENERAL]\nName=T\nTransition=3\n\n[TILES]\nCount=2\n\n{e}[TILE8]\nModel=lsp01_x1y0\nWalkMesh=msb01\nPathNode=A\nOrientation=0\nImageMap2D=lsm01_x1y0\n\n"
        )
        .replace("[TILE7]", "[TILE0]")
        .replace("[TILE8]", "[TILE1]");
        let parsed = mg_set::Tileset::parse(set.as_bytes(), mg_core::Codepage::default()).unwrap();
        assert_eq!((parsed.tiles[0].model.as_str(), parsed.tiles[1].model.as_str()), ("ttr01_a01_01", "lsp01_x1y0"));
        assert_eq!((parsed.tiles[0].path_node.as_deref(), parsed.tiles[0].orientation), (Some("c"), 270));
        assert_eq!(parsed.tiles[0].image_map_2d.as_deref(), Some("mitr01_a01"));
        assert_eq!(parsed.general.transition, 3.0);
    }

    #[test]
    fn a_kept_tiles_edge_keys_reach_the_client_on_the_area_side_they_were_meant_for_at_every_rotation() {
        // The area's corners (TopLeft, TopRight, BottomLeft, BottomRight) and sides (Top, Right, Bottom, Left) as edge.rs keys them.
        let (corners, edges) = (["CornerNW", "CornerNE", "CornerSW", "CornerSE"], ["LSE_N00", "LSE_E00", "LSE_S00", "LSE_W00"]);
        // Clockwise from the north-east corner and the north side, as the client counts them.
        let (area_corner, area_edge) = (["CornerNE", "CornerSE", "CornerSW", "CornerNW"], edges);
        for o in 0..4u8 {
            let t = crate::keep::Tile {
                model: "ttr01_i08_01".into(),
                orientation: o,
                height: 0,
                path_node: 'E',
                path_orientation: 0,
                visibility: ("A".into(), 0),
                minimap: "mitr01_i08".into(),
                set_flags: [false; 7],
                are: [0; 7],
                fingerprint: String::new(),
                keys: None,
                rim: String::new(),
            };
            let set = format!("[GENERAL]\nName=T\n\n[TILES]\nCount=1\n\n{}", kept_entry(0, &t, corners, edges));
            let tile = &mg_set::Tileset::parse(set.as_bytes(), mg_core::Codepage::default()).unwrap().tiles[0];
            // The .set's slots clockwise from NE / N; the client reads area corner or side c from slot (c + o) & 3 (SET-EDGE-020).
            let slots_c = [&tile.corners[1].0, &tile.corners[3].0, &tile.corners[2].0, &tile.corners[0].0];
            for c in 0..4 {
                let s = (c + usize::from(o)) & 3;
                assert_eq!(slots_c[s], area_corner[c], "rotation {o}, area corner {c}");
                assert_eq!(tile.edges[s], area_edge[c], "rotation {o}, area side {c}");
            }
        }
    }

    #[test]
    fn an_original_tiles_edge_keys_turn_into_the_area_and_back_at_every_rotation() {
        // The original .set's slots: TopLeft, TopRight, BottomLeft, BottomRight and Top, Right, Bottom, Left.
        let keys = (["tl", "tr", "bl", "br"].map(String::from), ["top", "right", "bottom", "left"].map(String::from));
        for o in 0..4u8 {
            let t = crate::keep::Tile {
                model: "wsf10_s12_01".into(),
                orientation: o,
                height: 0,
                path_node: 'A',
                path_orientation: 0,
                visibility: ("A".into(), 0),
                minimap: String::new(),
                set_flags: [false; 7],
                are: [0; 7],
                fingerprint: String::new(),
                keys: Some(keys.clone()),
                rim: String::new(),
            };
            let (c, e) = area_keys(&t);
            // The client reads area corner c (NE, SE, SW, NW) and side s (N, E, S, W) from slot (c + o) & 3 (SET-EDGE-020).
            let slots_c = ["tr", "br", "bl", "tl"];
            let slots_e = ["top", "right", "bottom", "left"];
            let at = |c: usize| (c + usize::from(o)) & 3;
            assert_eq!(c, [slots_c[at(3)], slots_c[at(0)], slots_c[at(2)], slots_c[at(1)]], "rotation {o}");
            assert_eq!(e, [slots_e[at(0)], slots_e[at(1)], slots_e[at(2)], slots_e[at(3)]], "rotation {o}");
            // A kept tile's entry writes them back into its own slots: the game sees the original's keys.
            let (cs, es) = (c.each_ref().map(String::as_str), e.each_ref().map(String::as_str));
            let set = format!("[GENERAL]\nName=T\n\n[TILES]\nCount=1\n\n{}", kept_entry(0, &t, cs, es));
            let tile = &mg_set::Tileset::parse(set.as_bytes(), mg_core::Codepage::default()).unwrap().tiles[0];
            assert_eq!(tile.corners.clone().map(|c| c.0), keys.0, "rotation {o}");
            assert_eq!(tile.edges, keys.1, "rotation {o}");
        }
        // (Turned half round, its own bottom-right corner is the area's north-west.)
        let t = crate::keep::Tile {
            model: String::new(),
            orientation: 2,
            height: 0,
            path_node: 'A',
            path_orientation: 0,
            visibility: ("A".into(), 0),
            minimap: String::new(),
            set_flags: [false; 7],
            are: [0; 7],
            fingerprint: String::new(),
            keys: Some(keys),
            rim: String::new(),
        };
        assert_eq!(area_keys(&t).0[0], "br");
        assert_eq!(area_keys(&crate::keep::Tile { keys: None, ..t }), Default::default(), "an older import's: none");
    }

    #[test]
    fn grass_is_off_unless_the_area_turns_it_on() {
        let on = serde_json::json!({ "on": true, "density": 3, "height": 0.7 });
        assert_eq!(grass_of(false, None), None);
        assert_eq!(grass_of(false, Some(&serde_json::json!({ "density": 3 }))), None);
        assert_eq!(grass_of(false, Some(&serde_json::json!({ "on": false, "density": 3 }))), None);
        assert_eq!(grass_of(true, Some(&on)), None, "never under ground");
        let g = grass_of(false, Some(&on)).unwrap();
        assert_eq!((g.texture.as_str(), g.density, g.height), ("grass", 3.0, 0.7));
        let set = grass_section(Some(&g));
        assert!(set.starts_with("[GRASS]\nGrass=1\nGrassTextureName=grass\nDensity=3.000\nHeight=0.700\n"), "{set}");
        assert_eq!(grass_section(None), "[GRASS]\nGrass=0\n\n");
    }

    #[test]
    fn the_water_runs_over_the_dry_shallows_up_to_the_bank() {
        // 3 by 3 tiles: a lake to 1.5 m over ground at 1 m west of x = 15 m, a shelf under 7.5 cm of water to x = 25 m, then dry
        // ground at 2 m.
        let dir = std::env::temp_dir().join(format!("ls-tile-water-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let n = 3 * 16 + 1;
        let heights: Vec<f32> = (0..n * n)
            .map(|k| match k % n {
                0..24 => 1.0,
                24..40 => 1.5 - heightmap::WET_DEPTH / 2.0,
                _ => 2.0,
            })
            .collect();
        std::fs::write(dir.join("t.f32"), heights.iter().flat_map(|h| h.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        let header = serde_json::json!({
            "name": "t", "tiles": 3, "spacing": 0.625, "width": n, "height": n, "data": "t.f32",
            "water": [{ "i": 2, "j": 2, "level": 1.5 }],
        });
        std::fs::write(dir.join("t.json"), header.to_string()).unwrap();
        let hm = heightmap::read(&dir.join("t.json")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        // The shelf is dry to walk on...
        assert!(hm.water_at(20.0, 15.0).is_none());
        // ...but the water's surface runs on over it, at the lake's level, to the cell where the bank comes up through it: the
        // ground hides it from there, so the shore isn't cut along the cells where the shallows begin.
        let east = water_cells(&hm, 2, 1, 0.0).expect("water over the shelf");
        let reach = east.verts.iter().map(|v| v[0] + 2.5 * TILE).fold(f32::MIN, f32::max);
        assert!((reach - 25.0).abs() < 1e-3, "reaches x = {reach}");
        assert!(east.verts.iter().all(|v| (v[2] - 1.5).abs() < 1e-6));
    }
}
