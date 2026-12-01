# Blended ground: the ground drawn in the shader

Status: an area's choice since 2026-11-29, and the default since 2026-11-30: **Ground where textures meet** in the editor's
**Export settings** dialog, `"ground": "baked"` or `"blended"` in the area's `export` (export_settings.rs; an area set before
keeps it in `atmosphere`); the handbook's [Ground where textures meet](handbook/export.md#ground-where-textures-meet) is the
builder's side. `LS_BLEND_GROUND=1` or `=0` overrides every area's choice, for testing. Written 2026-11-28 for the prototype
(branch `proto/blend-ground`); the measurements and stills below are the prototype's unless they say otherwise.

A tile painted with more than one texture gets its own 512 px picture (171 KB in the hak), and so does each halo square of the edge
scenery's first ring. This prototype draws those tiles in the game's shader instead, from the shared library textures and a small
**score map** per tile, and measures what that saves and how it looks.

## How it works

- **Score map** (`painter.rs`, `score_maps`): 64 by 64 texels over the tile (16 cm each), corner to corner, so neighbouring tiles share
  their border texels and agree there. One TGA holds four paints; a tile of five to eight paints gets a second map. A map of three
  paints or fewer is a 24-bit TGA, as the shader reads no channel past the tile's paints (`lsCount`). A channel is
  the paint's smoothed weight there (soft.rs's `mix`) plus, on a broken edge, its noise (soft.rs's `fbm`): both change over half a
  metre or more, so 16 cm texels and the GPU's bilinear filter carry them. An absent paint reads the range's floor.
- **Shader** (`shared.rs`, `ls_bl_fs`, `ls_bl8_fs`; `ls_blf_fs`, `ls_blf8_fs` with the edge scenery's fade): each paint's library
  texture is drawn as `ls_tp_fs` draws one (three sides by the slope, the varied repeat), then weighed as soft.rs's `colour` weighs
  them: the score, plus on a broken edge the paint's own light and dark against its partner's mean, eased by tau. That last term
  reads the paint two mip levels blurrier (`BLEND_LUM_BIAS`; from the side it is drawn from most, in the same pass and cells as
  its colour), see "How it looks". What it doesn't read: a paint scoring `BLEND_CUT` (0.6) under the best (on a soft edge, one
  weighing nothing); light and dark where only one paint can show; a side of the three whose weight is under
  `BLEND_SIDE_FLOOR` (ground gentler than about 20 degrees is read from above alone); a hex cell weighing under `VARY_SKIP`
  (under 1% of the colour). Each paint is weighed in as it is read, so no paint's colour is kept: see "Frame rate".
- **Material**: texture0 to 3 (and 4 to 6, 10) the paints, texture7 the shadow map as before, texture8 and 9 the score maps, the
  paints' repeat and mean luminance as parameters. The mesh is box mapped in its middle's paint, so viewers without the shader
  (Moonglow, nwn-bake) show that texture.
- **Edge scenery** (`overhang.rs`): every halo square gets score maps and its shade as a 32 px map in texture7 (the halo had it baked
  into its picture), drawn by `ls_blf_fs`.
- Imports and decals still bake, as do tiles mixing more than eight paints (none in the showcase).

## Measured (xora, the showcase areas as the editor exports them)

| | lsplains master | lsplains prototype | lscanyon master | lscanyon prototype |
|---|---|---|---|---|
| Area hak | 72.35 MB | 36.25 MB (−50%) | 59.44 MB | 35.42 MB (−40%) |
| Ground pictures | 144 baked, 25.17 MB | 156 score maps, 2.56 MB | 74 baked, 12.93 MB | 74 score maps, 1.21 MB |
| Edge scenery pictures | 15.74 MB | 1.72 MB | 13.99 MB | 1.10 MB |
| Bake thread time | 846 s | 0.4 s | 516 s | 0.1 s |
| Export, wall (4 threads, busy machine) | 354 s | 52 s | 252 s | |

Again on 2026-11-29, as the option ships (after master's simpler walkmeshes and smaller edge scenery), each area exported baked
and blended by the same build: lsplains 56.0 MB baked, 28.8 MB blended, its export 205 s and 36 s; lscanyon 50.4 MB and
34.2 MB, 95 s and 22 s (xora, 4 threads, empty caches).

The shared hak grows by 32 KB (four shaders), whichever ground an area picks. What is left of the prototype's lsplains hak:
models 21.5 MB, walkmeshes 6.2 MB, shadow maps 3.1 MB, score and shade maps 4.0 MB, minimaps 0.8 MB.

Paints per tile after smoothing (`tile_materials`): lsplains 112 tiles with one, 103 with two, 7 with three, 22 with four, 12 with
five; lscanyon 118, 24, 30, 20 (four at most).

## How it looks

Game client stills on xora (Mesa software rendering: no anti-aliasing or dynamic shadows), the same spots and camera each way.

![The trail at the play camera](blend-ground-plains_play_a.webp)

![The trail close up](blend-ground-plains_close_a_crop.webp)

![A corner of four mixed tiles, from above](blend-ground-plains_down_a.webp)

![Two grasses meeting, close up, at the area's west edge](blend-ground-plains_edge_near.webp)

![Gravel into sand, from above](blend-ground-canyon_down_a.webp)

![The canyon's edge scenery](blend-ground-canyon_edge.webp)

- At the play camera and from high up the two are hard to tell apart.
- Close up the prototype is sharper: it reads the library texture with its own mipmaps; the bake's 2 cm pixels, DXT1 and the
  mean of 2 by 2 points blur it.
- Where two textures meet, the broken edge's light-and-dark term read at full detail picked single bright texels (grass tips) and
  scattered them as flecks over the other texture; the bake's 2 cm pixels averaged them away. Read two mip levels blurrier (texels
  4 times as big), it picks clumps and stones instead, each drawn at full detail: the edge follows them, without lone flecks.
- Inside the grass, blended ground is speckled and a little yellower close up than the baked tiles were: that is the library
  texture at full detail, as every tile of one texture already draws it (a baked tile beside one showed a seam; blended, none).
  Its mean colour is the bake's within a few per cent.
- **Texture slots** (xora, 2026-11-29): the game reads a material's texture0 as it reads a tile of one texture, but every other
  slot blurrier and about 6% lighter on ground seen at a slant, without the anisotropic filtering texture0 gets by the look of it
  (slots 1 to 6 and 10 tried, the same texture under another name, a TXI asking for mipmaps). A blended tile whose grass was in
  texture1 showed a seam against its one-texture neighbour at 10 to 20 m; with the grass in texture0 it matched within 1%. So
  each tile's paints go in order of how much of it they cover (`most_first`): the main one meets its one-texture neighbours
  without a seam, and the others, blurrier at a slant, show only where they meet.
![A grass tile beside a tile of one texture at 10 to 20 m: baked, the prototype (its grass in texture1), blended now](blend-ground-slots.webp)

![Grass meeting the trail's dirt close up: baked, the prototype's flecks, blended now](blend-ground-trail-edge.webp)

![A tile of one texture (left) beside a mixed one: baked, then blended](blend-ground-one-texture-seam.webp)

- The canyon's gravel looks darker and more contrasty close up, for the same reason: its crevices at full detail. Its mean is
  the bake's.
- The varied repeat's cells show as ghosted stones in the gravel close up, as they already do on tiles in one texture; the bake's
  blur hid them on mixed tiles.
- No seam at tile borders or corners.

## What remains

- **Frame rate** (2026-11-29, the showcase spots where paints mix, against the same areas baked): on an Intel Iris Plus (a 2020
  MacBook, the game's grass off) 14 to 22% fewer frames on the grassland, 9 to 18% in the canyon; on a GTX 1050 3 to 30% on the
  grassland before the last step below, and that step bought the GTX another 9 to 28% against the first cut at a held-down clock
  (the GPU stayed at 721 MHz that night). The editor says so beside the choice. What made it cheaper than the first cut (which
  cost the Iris 28 to 62%, the GTX 26 to 52%): reading only what shows (each paint under an `if`, not a `?:` the compiler
  evaluated anyway; one side of three on gentle ground; no light and dark where one paint shows), and weighing each paint as it
  is read instead of keeping every paint's colour (the Iris's five-paint corner 19 to 40 fps). Reading the blurred light and
  dark in the colour's pass and the share's power multiplied out measured no faster, but stay. A baked tile reads one texel.
- **The other slots' filtering**: a paint not in texture0 still draws blurrier at a slant where it shows. A fix would draw every
  paint from texture0: an atlas of a tile's paints (mipmaps and repeats need care), or engine support (NWNX can't reach the
  client).
- **Texture units**: a material uses 6 (four paints) or 10 (eight) of the 11 a material has (0 to 10). GLES 2 guarantees 8 in a
  fragment shader; older mobile GPUs may refuse the eight-paint shader. Fallback: bake those tiles.
- **Shader on older or mobile GPUs**: not tried. It indexes its arrays by loop index only (GLSL ES 1.00).
- **Per point versus per tile edge style**: the bake picks soft, broken or crisp per point (the softest of the textures there); the
  prototype per tile (the softest of the tile's textures). They differ only on tiles mixing a soft texture with others.
- **The editor's view** (nwn-landscaper-web, softpaint.js) already draws mixed ground per pixel at full detail, as blended ground
  is drawn, so it is baked ground that the game shows softer up close than the editor; the handbook says so. nwn-bake draws the
  mesh's own texture (its middle's paint), not the blend.
- **Halo fallback**: the halo mesh's own bitmap names its material, with no picture behind it, so viewers without the shader show
  nothing past the edge.
- **Score map size**: 64 px; `LS_BLEND_MAP` changes it. 12 KB for two or three paints, 16 KB for four; see "Score map encoding".

## Score map encoding

Measured 2026-11-30 (burst server, the showcase areas exported blended). Each candidate's weight error is the most a paint's
weight changes against the 32-bit maps, as the shader weighs them (bilinear, softmax at tau; the light-and-dark term left out), at 4
points a texel. Every map in the four areas has a broken edge.

| | 32-bit TGA | 24-bit where it can be | DXT5 | 32 px | 16 px |
|---|---|---|---|---|---|
| lsplains maps | 3.89 MB | 3.10 MB | 1.31 MB | 0.78 MB | 0.20 MB |
| the same, each file zstd | 1.14 MB | 1.12 MB | 0.43 MB | 0.34 MB | 0.10 MB |
| Most weight error | 0 | 0 | 0.97 | 0.41 | 0.96 |
| Most weight error at a tile's border | 0 | 0 | 0.95 | 0.25 | 0.77 |

- **24-bit TGA** (the default): the same texels in fewer bytes, so the same picture. The haks: lsplains 28.88 to 28.07 MB,
  lscanyon 34.16 to 33.73 MB, lsvale 55.89 to 55.31 MB, lsdunes 29.15 to 27.87 MB. The download barely changes (each file
  zstd: lsplains 12.75 to 12.66 MB), as a channel that holds the floor everywhere compresses to almost nothing.
  `LS_SCORE_TGA32` writes 32-bit maps as before, and its haks are master's byte for byte.
- **DXT5** and **smaller maps** flip the weights near an edge: a 0.04 tau turns a score error of a few levels into a different
  paint. DXT5 quantises each 4 by 4 block alone, so two tiles' shared border texels decode differently and the seams show.
  A map smaller only where it draws within half a level of the 64 px one found no such map: the broken edge's noise needs the
  texels everywhere a paint shows.
- **RLE TGA** would take lsplains' maps from 3.17 to 2.85 MB, if the game reads it; not tried.
