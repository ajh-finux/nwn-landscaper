# Debugging switches

Environment variables named `LS_*` turn a step of the Landscaper off, print what a step did, or try a variant. The research
behind the Landscaper used them, and working on it still does; none is needed to use it. **Some change what an export writes**
(*differs* in the Export column), so the program says at start which switches are set, those first, and names any `LS_*` variable
it doesn't know.

`src/switches.rs` holds the same list; a test fails when the code reads a switch that is missing from it or from this file.

A switch is on when it is set to anything (`LS_TIMING=1`); one that takes a value says so.

## The test terrain (research commands, and an export with no heightmap)

| Switch | What it does | Export |
|---|---|---|
| `LS_HEIGHTMAP` | A heightmap file (the editor's JSON) the research commands work on, instead of the built-in test terrain | the same |
| `LS_CLIFF` | The test terrain's cliff height in metres | *differs* |
| `LS_FLAT` | The test terrain without height: its cliff becomes a strip of non-walkable ground | *differs* |
| `LS_RUGGED` | The rugged test terrain: terraced noise over 8 x 8 tiles | *differs* |
| `LS_CONTROL` | `generate` adds a control area made of the game's own rural tiles (ttr01) | *differs* |

## Walkmesh and path nodes

| Switch | What it does | Export |
|---|---|---|
| `LS_SAMPLES` | Height samples along a tile's side for its walkmesh (2^k + 1; default 17) | *differs* |
| `LS_WALK_ERROR` | How far the walkmesh may stray from the terrain, in metres | *differs* |
| `LS_NOLEVEL` | No tile height levels: every tile at level 0 | *differs* |
| `LS_NO_OPENING` | Keep thin walkable slivers that the walkmesh normally closes | *differs* |
| `LS_OLD_SEAMS` | The older way of matching tile edges and choosing path nodes | *differs* |
| `LS_UNTANGLE` | An experimental pass that untangles path node choices (slow) | *differs* |
| `LS_NO_PRUNE` | Keep walkable faces that no path node layout reaches | *differs* |
| `LS_KEEP_UNREPRESENTED` | Keep walkable faces at tile edges that the chosen path node layouts don't represent | *differs* |
| `LS_KEEP_HOLES` | Keep small holes in tile walkmeshes instead of filling them | *differs* |
| `LS_UPPER` | Choose only from the upper case path node layouts | *differs* |
| `LS_LOOSE_EXITS` | Match tile exits to walkable regions loosely | *differs* |
| `LS_IGNORE_POS` | Accept a path node layout even when a node lies off its region | *differs* |
| `LS_NO_SPREAD` | Score the path node layouts without the penalty for crossings that break | *differs* |
| `LS_NO_UNBREAK` | Skip the pass that removes crossings that break | *differs* |
| `LS_NO_LONE` | Leave a tile no path node layout fits without one, rather than reach its ground through crossings | *differs* |
| `LS_NO_SURFACES` | Walkmesh surfaces as grass and non-walkable only, not the painted surfaces | *differs* |

## The tiles' files

| Switch | What it does | Export |
|---|---|---|
| `LS_BAKE` | Pixels a side of each tile's baked texture (a power of two), whatever the area chose (its Export dialog's ground picture size; default 512) | *differs* |
| `LS_BLEND_GROUND` | `1` or `0`: every area's ground where textures meet blended in the game's shader, or baked, whatever the area chose (its Export dialog's ground setting) | *differs* |
| `LS_TREE_PLACEABLES` | `1` or `0`: every area's trees (objects over 4 m tall) written as placeables, or baked, whatever the area chose (its Export dialog's trees as placeables) | *differs* |
| `LS_WALK_DEEP_WATER` | `1`, `swim` or `0`: every area's deep water walked ground on its bed or at swimming depth (still the deep-water surface), or closed, whatever the area chose (its Export dialog's deep water) | *differs* |
| `LS_RDO` | `1` or `0`: every area's baked pictures encoded for a smaller download, or not, whatever the area chose (its Export dialog's smaller download) | *differs* |
| `LS_BLEND_MAP` | Pixels a side of each blended tile's score map (default 64) | *differs* |
| `LS_SCORE_TGA32` | Every score map a 32-bit TGA (the old way), not 24-bit where it holds three paints or fewer | *differs* |
| `LS_FULL_GROUND` | Each tile's ground as the whole 0.5 m grid, not simplified where it is plain | *differs* |
| `LS_FULL_WALKMESH` | Each tile's walkmesh as the plan made it, not simplified where it is plain | *differs* |
| `LS_FINE_MESHES` | The ground and walkmesh simplified as before 2026-11-30: ground within 1 cm and 1 degree everywhere, walkmesh within 1 cm with its border kept | *differs* |
| `LS_GROUND_HEIGHT` | How far the simplified ground may stray from the grid, in metres (default 0.02, 0.01 near water) | *differs* |
| `LS_GROUND_ANGLE` | How far the simplified ground's normals may turn from the grid's, in degrees (default 3, 1 near water) | *differs* |
| `LS_SHADOW` | How dark baked shadows are, 0 to 1, over the editor's setting | *differs* |
| `LS_SHADOW_DEBUG` | `half` or `corner`: test patterns in the shadow maps, to see how the game lays them | *differs* |
| `LS_MINIMAP` | `terrain`: the minimaps from the terrain alone, not the area drawn from above with what stands on it | *differs* |
| `LS_REUSE` | Every tile uses one of the game's models and minimaps (ttr01_o01_01): to test the tileset alone | *differs* |
| `LS_NO_EDGE` | No scenery beyond the area's edge, whatever the area chose (its Export dialog's scenery past the edge) | *differs* |
| `LS_SCATTER_NODES` | Each baked object's each mesh its own node in a tile (the old way), not one node a texture and look: to compare | *differs* |
| `LS_UNSHADED_TREES` | Trees as placeables lit by the game alone and static (the old way), not shaded as baked trees: to compare | *differs* |
| `LS_UNSHADED_OBJECTS` | Baked objects drawn by the game's own shader, not shaded as the ground under them (the old way): to compare | *differs* |
| `LS_NO_ORIGINAL` | An imported area without the original's identity, scripts and objects: to test pathing alone | *differs* |
| `LS_REBUILD_ALL` | An imported area's every tile rebuilt, the ones left as they were too, whatever the area chose (its Export dialog's imported tiles) | *differs* |
| `LS_ONLOAD` | The test module runs its route test from OnModuleLoad (for tracing under a debugger) | *differs* |
| `LS_CASE` | With LS_ONLOAD: the one route the test runs (default `detour`) | *differs* |
| `LS_DUMP` | Also write each tile's baked texture as a PNG and each tile's model as text (`.mdl.txt`) beside the export | the same |

## Imports

| Switch | What it does | Export |
|---|---|---|
| `LS_IMPORT_TIMES` | Print how long each stage of an import took | the same |
| `LS_IMPORT_WATER` | Print the water faces an import finds | the same |
| `LS_IMPORT_MATS` | Print the walkable area of each surface an import finds | the same |

## Printing what a step did

| Switch | What it does | Export |
|---|---|---|
| `LS_TIMING` | Print how long each step of an export took | the same |
| `LS_PROGRESS` | Print an export's step, tiles done and time left as `LS_PROGRESS {json}` lines (the browser page's engine) | the same |
| `LS_DEBUG_PLAN` | Print the path node plan, round by round | the same |
| `LS_DEBUG_SEAM` | `a,b`: print the walkmesh faces of tiles a and b along their shared edge | the same |
| `LS_DEBUG_TILE` | A tile number: print its path node regions | the same |
| `LS_DEBUG_BREAKS` | Print the crossings that break, before and after they are removed | the same |
| `LS_DEBUG_ROUTES` | `export` and `check`: print each route the report tries | the same |
| `LS_CHECK_MAP` | `export` and `check`, `x0,y0,x1,y1`: print the ground in that box every 0.5 m (walkable, joined, lost) | the same |
| `LS_CHECK_PAIR` | `export` and `check`, `x0,y0,x1,y1`: print which rules join the two points | the same |

## The route simulator and the oracle (research commands only)

| Switch | What it does | Export |
|---|---|---|
| `LS_QUIET` | Don't print the path nodes each plan chose (less printed) | the same |
| `LS_SIM_ALL` | `sim-check`: print every route, not only the ones that differ | the same |
| `LS_SIM_DEBUG` | The simulator prints its in-tile search | the same |
| `LS_SIM_SUB` | The simulator smooths the sub-tile path first | the same |
| `LS_SIM_LINE_US` | The simulator's cost of a line test, in microseconds (default 0.7) | the same |
| `LS_SIM_GRID_US` | The simulator's cost of a grid line test, in microseconds (default 0.7) | the same |
| `LS_VARIANTS` | `sim-predict`: only these terrain variants, comma separated (cliff3.0 ... cliff6.0, flat, rugged) | the same |
| `LS_VERBOSE` | `sim-predict`: print every route | the same |
| `LS_PAIRS` | `oracle`, `x0,y0,x1,y1;...`: these routes instead of random ones | the same |
| `LS_ORACLE_SECONDS` | `oracle`: how long the server walks each route (default 40) | the same |
| `LS_CW` | `validate-pathnodes`: read tile orientations clockwise | the same |
| `LS_ROTATED` | `validate-pathnodes`: only tiles turned a quarter or three quarters | the same |
