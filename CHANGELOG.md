# Changelog

All notable changes to the Landscaper engine; the editor's are in
[nwn-landscaper-web's CHANGELOG.md](https://github.com/plenarius/nwn-landscaper-web/blob/main/CHANGELOG.md). Versions follow
[Semantic Versioning](https://semver.org/); before 1.0, a minor version may change the commands, the HTTP API between the engine
and the editor, or the files it writes. [nwn-bake](https://github.com/plenarius/nwn-bake) has its own changelog. Changes not
released yet wait in `changelog.d/`, a file each, until the release puts them in its section.

## 0.10.2

- **Report a problem on a team server** goes to the team: with `LANDSCAPER_REPORTS_URL` and `LANDSCAPER_REPORTS_KEY` set, the
  engine's new `POST /api/report` sends the editor's report to the team's reports hub, the hub's key kept on the server, and
  answers its number and page. [TEAM-SERVER.md](docs/TEAM-SERVER.md#reports) says what it sends;
  [Report a problem](docs/handbook/report.md#on-a-team-server) how to use it.
- **Report a problem** without an account: the handbook's new [report page](docs/report.md) files a report as a public issue
  here, and the editor's **Help > Report a problem…** opens it with a draft of the versions and the last errors.
  [PRIVACY.md](PRIVACY.md) says what it sends and keeps; [Report a problem](docs/handbook/report.md) says how.

## 0.10.1

- The desktop app looks for a new release every 4 hours as well as when it starts, so a window left open all day still offers
  the update. A later check that fails leaves the menu as it was.

## 0.10.0

- File, Save area file and Open area file… carry an area, with the textures it paints with and your own blueprints and
  scripts, from the Landscaper on your computer to the Forge, or back. New textures join the team's library under "Brought in",
  and an admin can take one out. See [Area files](docs/handbook/area-files.md).
- An export with two tree models whose names start with the same 12 characters (`dag_falltree_01` and `dag_falltree_02`), or one
  model written in two cases, no longer fails with "lsb_… is added twice": each tree's edge-card picture gets a name of its own.

## 0.9.0

> Finux integration note: the entries below describe the upstream release.
> Finux retains its authenticated host/session and AI bridge. Upstream SSE
> sessions, team invitation delegation, MCP participants and their look jobs
> remain inactive; the separate upstream protocol is not enabled by this
> version update. See [shared-editing integration status](docs/DESIGN-shared-editing.md).

- **An AI in the session: MCP participants and the session's chat.** A live session has a chat on its event stream
  (`POST /api/session/chat`, a `chat` event, the last 50 messages in each hello and join; 2,000 characters a message, kept in
  memory, never part of the area or its undo). A participant joins with a `kind`, `agent` for an AI through landscaper-web's
  MCP server, and presence says which. `POST /api/session/look` draws an AI's copy of the area in game with nwn-bake: exported
  into a scratch folder (never the user's `hak` or `modules`), one view at a time, as a heavy job, cached by the area and the
  view; refused without the game's files ([An AI in the session](docs/handbook/mcp.md),
  [the design](docs/DESIGN-shared-editing.md#ai-participants)).
- **Deep water at swim depth.** The Export settings' **Deep water: Swim depth** (`"deep_water": "swim"`) lays the walkmesh
  over deep water 0.9 m under the surface, or on the bed where that is higher, so a swim animation's swimmer keeps its head
  above the water; the ground and water look the same
  ([Walkable deep water](docs/handbook/export.md#walkable-deep-water)). Closed and Walkable export as before.
- **Walked deep water's surface row.** Walkable and Swim depth write deep water with `surfacemat.2da` row 17 unless the area
  chooses another (the dialog's surface row, `"deep_water_surface"` in `export`, 0 to 255), for modules whose row 17 also
  marks chasms or lava ([Walkable deep water](docs/handbook/export.md#walkable-deep-water)).
- **Swim depth's shore strip wades.** At swim depth, only walkmesh 0.8 m or more under the water takes the deep-water surface;
  the slope up to the shore keeps the wading surface, so a swim script doesn't swim a creature that sticks out of the water.
- **No dark line where the area's ground meets the edge scenery.** The ground past the area's edge now takes the area's own
  shadow map: trees and other baked objects shade it as they shade the area, and its shade is stored as the area's is. Before, a
  tree past the north edge darkened the area's ground up to the edge and not beyond it (a measured 75 against 97 on a GTX
  1050), and the halo's terrain shade came out lighter (0.87 against 0.73 for the same shade).
- **Invites: other team users edit an area live, in its owner's workspace.** The owner of an area (or an admin) invites named
  team users, with an optional end (`POST /api/invites`, `/api/invites/revoke`, `GET /api/invites`, `/api/invites/shared`,
  `/api/invites/people`), kept in `invites.json` beside `assignments.json`: a file that doesn't parse stops the server. An
  invitee's requests carry `in=<owner>` and are checked in one place: they reach only that area's live session and what the
  editor reads to show it, never another area, export, publish, save, delete, scripts, blueprints or uploads. Revoking, or an
  invite running out, takes them out of the live session at once. An invite to an area imported from the module stands while
  the owner's assignment does. The audit log records invites, revokes, joins and refusals
  ([Invites](docs/TEAM-SERVER.md#invites), [Share live](docs/handbook/share-live.md#invite-others-on-a-team-server)).
- **The MCP server comes with the download.** The archives carry landscaper-web's MCP server in `web/mcp/` with its packages
  installed and their licences (`THIRD-PARTY-LICENSES-MCP.txt`), so an AI client points at `web/mcp/server.js` and nothing is
  installed but Node.js 24 ([An AI in the session](docs/handbook/mcp.md)). The installers don't carry it.
- **Share live: several editors on one area at once.** The engine keeps one ordered log of the area's edit commands and pushes it
  to every editor in the session as Server-Sent Events, each stream on a thread of its own; it saves what one editor uploads
  through the area's own save, and keeps the changes not saved yet in `areas/<name>.session.jsonl`, so a restart loses none.
  While an area is shared its own save and delete are refused (409, `live`)
  ([Share live](docs/handbook/share-live.md), [the design](docs/DESIGN-shared-editing.md)).
- **Trees as placeables is the default.** An area that never chose now writes its trees as shaded placeables rather than
  baking them into every tile they stand over: the vale showcase's hak goes from 53 to 29 MB. On a GTX 1050 the vale and the
  grassland drew as fast as baked, and the dense forest about 16% slower (80 to 67 frames a second)
  ([Trees as placeables](docs/handbook/export.md#trees-as-placeables)). `"trees": "baked"` in the area's `export`, or
  `LS_TREE_PLACEABLES=0`, bakes them as before.
- **Deep water can be walkable**, for modules that script swimming. The Export settings' **Deep water: Walkable**
  (`"deep_water": "walkable"` in the area's `export`) keeps the deep-water surface but makes it walked ground for the
  walkmesh, the path nodes and the path check; the module marks row 17 walkable in its own `surfacemat.2da`
  ([Walkable deep water](docs/handbook/export.md#walkable-deep-water)). Off by default, and the export is unchanged then.

## 0.8.5

- **Blended ground is the default.** Where textures meet, the game now mixes the library textures as it draws, unless the
  area chooses Baked in its Export settings: the grassland showcase's hak is about half the size (53 to 27 MB) and its export
  about five times faster, for about a tenth to a third fewer frames where textures meet on older graphics cards
  ([Ground where textures meet](docs/handbook/export.md#ground-where-textures-meet)). An area that never chose, such as one
  saved before 0.8.4's Export dialog, now exports blended.
- **Trees past the edge drew white when their mesh names a material.** The edge scenery's fade material took the name a tree's
  mesh gives as its picture; for trees whose mesh names an MTR (the TAP trees) the game found no picture and drew them untextured,
  leaves as solid cards. It now draws that MTR's `texture0`, and gives the fade material the TXI the game reads for the original
  name, so leaves set to punchthrough are cut out.
- **Smaller score maps.** Blended ground's score map is a 24-bit TGA when it holds three paints or fewer, as the shader reads
  no channel past the tile's paints: the same texels, a quarter fewer bytes. The showcase grassland's hak is 0.8 MB smaller
  (28.9 to 28.1 MB), the dunes' 1.3 MB. `LS_SCORE_TGA32` writes 32-bit maps as before.
- **Smaller tiles.** A tile's walkmesh now thins its border too and may stray 2 cm from the plan instead of 1 cm, and its ground
  2 cm and 3 degrees from the grid instead of 1 cm and 1 degree, except within 2 m of water and 0.5 m of its level, where the
  shoreline is drawn. The showcases' haks are 13 to 27% smaller (the grassland's 26.8 to 22.3 MB, the dunes' 26.6 to 19.5 MB);
  nothing changes in game stills, and on the route tests no terrain had more stuck routes than before. `LS_FINE_MESHES` exports
  as before, byte for byte.
- **Trees as placeables are shaded as baked trees**: a tree under other crowns or in a cliff's shadow comes out as dark as it
  would baked, not lit by the game alone. Each tree's placeable carries its shade (at its foot and its top) as a material
  parameter in the area file, read by a small material named after each tree texture; no model is copied. The trees are no
  longer static, so the game can read it, and are seen across the whole area. It costs about 0.6 KB of module a tree and 4 KB of
  hak ([Trees as placeables](docs/handbook/export.md#trees-as-placeables)). `LS_UNSHADED_TREES` writes them as before
  ([Debugging switches](docs/DEBUGGING.md)).
- **Trees as placeables**, an export setting (`"export": { "trees": "placeables" }`, off by default): the area's trees, any
  object over 4 m tall, are written as static placeables the game draws from its own model, instead of being copied into every
  tile they stand over. They keep their place, bearing and size, their baked shadows on the ground and on baked objects, and
  their walking footprint; bushes, ferns, rocks and the trees past the edge stay baked. With blended ground, the vale showcase's hak
  goes from 53.3 to 29.1 MB, the forest's from 267.6 to 188.4 MB ([Trees as placeables](docs/handbook/export.md#trees-as-placeables)).
  `LS_TREE_PLACEABLES=1` or `0` overrides the area's choice ([Debugging switches](docs/DEBUGGING.md)).
- **Bridges for NWNX WalkLayers.** An area file's `bridges` (`from`, `to`, `width`, optional `deck` height) become stacked
  tiles: creatures walk over the deck while others walk under it, on a server with the WalkLayers plugin. Only tiles where the
  deck is over walkable ground below are stacked; where it rests on the rims it is part of the plain tile's walkmesh. The
  export adds a floor and a deck tile for each stacked tile to the tileset, each with its own walkmesh and path node, and
  `<area>.jui`, the plugin's setup file, to the hak. No editor tool makes bridges yet. The placed tile,
  which players' clicks are checked on, follows the plugin's rules for clicks onto a deck: its path node joins both layers'
  exits, the deck's faces come first and meet the ground on shared vertices, and nothing non-walkable stands in the way on it.

## 0.8.4

- **The handbook no longer says a canvas's Export and Publish aren't in the editor yet**: they are, since 0.8.0
  ([Canvases](docs/handbook/canvases.md), [The whole path](docs/BUILDER-WORKFLOW.md)).
- **Chasms in caves.** [Chasms](docs/handbook/terrain.md#chasms) work in caves and interiors (the editor opens them only in
  dug floor). A chasm against a cave's wall drops under the floor beside it, never under the rock, and the wall stays lit down
  to the floor and fades only below it; before, it was dark from the rock's top down, like a slot cut into the wall.
- **`landscaper export` and `check` take an area file as the editor saves it** (its copy in the data folder's `areas/`, File →
  Download area, a showcase area): they used to stop with "error: spacing", reading only an export's header. The file goes
  through the same steps as the editor's Export, its band round the area included, so the hak and the module are byte for byte
  the editor's ([README](README.md#export)).
- **Sharper baked ground.** Every DXT1 texture an export writes (baked tiles, halo tiles, shadow maps) now has its block
  colours fitted to its pixels by least squares, not taken from the colour box's corners: about 1 dB better on every baked
  tile of the showcase's plains and canyon, with less of the blocky look on gravel. The hak is the same size; an export takes
  about a tenth more processor time.
- **An area's export settings**: the area's JSON has an `export` object for what the export builds, set in the editor's new
  Export settings dialog: the ground where textures meet, a smaller download, the scenery past the edge (`"edge": "none"`
  builds none), an import's untouched tiles kept or rebuilt (`"tiles": "rebuild"`), and the ground picture size (`"picture"`:
  256, 512 or 1024). An area set before keeps its ground and download from `atmosphere`; a canvas's settings are its every
  piece's; the debugging switches still override. The report says what each was (`export_settings`) and how long the export
  took (`seconds`) ([Export settings](docs/handbook/export.md#export-settings)).
- **An imported area keeps the tiles you didn't change.** They stay the original tileset's own tiles in the export (stock or a
  hak's), placed, lit and walked as before, and cost nothing in the area's hak; only the changed tiles are built again, planned
  to meet them ([An imported area's tiles](docs/handbook/export.md#an-imported-areas-tiles)). An untouched import of Lake
  Dantuc (wsf10, 14 x 10) exports a 2.3 MB hak instead of 57 MB, from the editor or the command line. The band round an import
  stays out of its export until you shape it or place something on it: then the tiles along the edge are built again to draw
  it. Re-import an area to get this: older imports rebuild every tile as before. `LS_REBUILD_ALL` rebuilds every tile
  ([DEBUGGING.md](docs/DEBUGGING.md)).
- **An area exported with [Baked shadows](docs/handbook/light.md#shadows) at 0 no longer crashes the game.** In 0.8.3 the
  game stopped while loading such an area when a tile had ground in a library texture or rock: without a shadow map, those
  meshes were written in a way the game can't read. They load now.
- **An imported area keeps its original border.** Past its edge the game draws the original tileset's own hills, trees and
  cliffs, as round the original area, instead of a flat plane: the export names the original tiles' edge keys for the tiles
  along the edge and adds the original tileset's edge table (from the module's haks, then the game) to its own, a few KB of
  hak. A tile along the edge you change gets the Landscaper's scenery past it, or keeps the original border when its outer side
  is unchanged; where that scenery meets the original border, a wall closes the gap a raised or lowered edge left. **Scenery
  past the edge** in the Export settings offers **Keep the original border** (an import's default), **Rebuild the edge
  scenery** (the band built, the tiles along the edge rebuilt to draw it) and **None**
  ([An imported area's border](docs/handbook/export.md#an-imported-areas-border)). Re-import an area to get this.
- **nwn-bake 0.7.2.** Its area pictures and model bakes read a texture name past 16 characters as the game does, by its first 16
  (Layonara's wsf tilesets and titan creatures have such names), and the browser build takes its WASI support from the release
  instead of a pre-release commit.
- **Install with Homebrew or winget.** On macOS, `brew install --cask plenarius/tap/nwn-landscaper`; on Windows,
  `winget install Plenarius.NWNLandscaper` once winget's review has accepted the package. Publishing a release updates both
  (`.github/workflows/packages.yml`). See [Install on macOS](docs/handbook/install-macos.md) and
  [Install on Windows](docs/handbook/install-windows.md).
- **Baked trees, ferns, weeds, reeds and rocks draw much faster in the game.** Each tile now holds its baked objects as one mesh
  a texture and look (see-through or solid, fading crown, glow), past the area's edge too, instead of one mesh for each mesh of
  each object: a fern alone was 20, so a forest tile had about 190 and an edge tile up to 1,450, and the game was held up by the
  number of meshes it drew, not by the graphics card. The picture is the same (only the order in which see-through leaf edges
  overlap can differ). On a GTX 1050, the forest showcase went from 38–51 to 64–71 frames a second and the swamp from 28–59 to
  55–76 (the swamp's reeds, at their slowest, from 12 to 54); the forest's hak from 329 to 287 MB and the swamp's from 350 to
  318 MB. `LS_SCATTER_NODES=1` writes them the old way, to compare ([Debugging switches](docs/DEBUGGING.md)).
- **Baked trees, rocks, ferns and bushes are shaded as the ground under them.** A tree in a cliff's shadow or under another
  tree's crown no longer stands in full sun on dark ground: each of its corners takes the shade the ground's shadow map is made
  from, measured where the corner stands (a crown reaching out of the shadow stays lit). As on the ground, only the sun or moon
  is shaded, so torches and tile lights still light it, and an object in full sun is drawn as before
  ([Light](docs/handbook/light.md)). Haks grow by 8 bytes a baked vertex: the swamp showcase's from 333.3 to 363.6 MB (9%),
  the forest's from 300.6 to 316.0 MB (5%), the others by 0.2–3%. `LS_UNSHADED_OBJECTS=1` draws them the old way, to compare
  ([Debugging switches](docs/DEBUGGING.md)).
- **A smaller download, if you ask for it.** A new choice, now in the Export settings dialog,
  [Smaller download](docs/handbook/export.md#a-smaller-download), encodes the area's baked ground pictures (tiles and edge
  scenery) so that NWSync and zip compress them better: each 4 x 4 block may repeat one of the 32 before it when the error that
  adds is small (rate-distortion optimisation, after Rich Geldreich's). The hak is the same size. Off by default; shadow maps are
  never encoded this way, as their steps would show. Measured on the showcase:

  | Area | Download (NWSync, zstd 3), off → on | Zipped hak | Export, processor time |
  |---|---|---|---|
  | Grassland (lsplains) | 35.8 → 32.3 MB (−10 %) | 35.7 → 32.6 MB (−9 %) | 583 → 678 s (+16 %; 110 → 125 s on the clock) |
  | Canyon (lscanyon) | 30.4 → 28.2 MB (−7 %) | 30.0 → 28.2 MB (−6 %) | 370 → 418 s (+13 %; 74 → 78 s on the clock) |

  The ground comes out about 0.8 dB softer, half of what #171's encoder gained. `LS_RDO=1` or `0` turns it on or off for every
  area ([Debugging switches](docs/DEBUGGING.md)).
- **Walk on top of baked objects.** A baked object with `"walkTop": true` puts its model's top into the tile walkmesh, so
  stairs, ramps, bridges, platforms and flat rocks you place become ground creatures walk on, with a walk sound of their own
  (`"walkSurface"`: stone by default, or wood, dirt, grass, carpet, metal, sand, snow). Where its top covers the ground, the top
  is walked (one surface a point, as NWN's walkmeshes have), over water and chasms too. Stairs join the ground as a ramp; a top
  that rises more than about a riser over a stride (a rock's 1 m lip, a bridge's side) is a wall. The route check walks it as
  the game does. Off by default: an area without it exports byte for byte as before
  ([Scatter and Place](docs/handbook/scatter.md#walkable-tops)).

## 0.8.3

- **Blended ground, an area's choice.** **Ground** in **Sky & fog** can draw tiles where textures meet in the game's shader,
  from the library textures and a 64 px map a tile, instead of a 512 px picture a tile. Baked stays the default. Blended halves
  a mixed area's hak (the grassland showcase 56 MB to 29 MB, the canyon 50 MB to 34 MB), exports faster and is sharper up close,
  but draws slower where textures meet (on a GTX 1050 or a laptop's Intel Iris Plus, about a tenth to a third fewer frames
  there). The area's JSON keeps it as `atmosphere.ground: "blended"`, and the report says which ground an export drew ([Ground
  where textures meet](docs/handbook/atmosphere.md#ground-where-textures-meet)). `LS_BLEND_GROUND=1` or `=0` overrides it for
  testing.
- **Tile models draw plain ground with fewer triangles.** A tile's ground was a grid of 800 triangles, flat meadow or not. The
  export now merges them where the ground stays within 1 cm and its light within 1 degree of the grid, keeping every vertex on
  the tile's border and beside steep, void or cut faces, and each face's texture side and grass. The grassland showcase's ground
  went from 204,800 triangles to 28,066 and its hak from 80 MB to 70 MB; the forest's from 200,971 to 135,449. Walkmeshes
  and route checks are unchanged. `LS_FULL_GROUND=1` exports the whole grid, to compare.
- **Smaller haks: the ground past an area's outer edge is baked at 256 px instead of 512.** The ring of edge scenery touching an
  area showed no line at 256 px in the game, and the grassland showcase's hak is 60.5 MB instead of 69.0 MB. A canvas piece's
  ring beside a cut stays at 512 px: a player crosses a cut, and a low camera there saw the change at 256.
- **An imported area whose tiles name a texture longer than 16 characters exports.** The game looks such a name up by its first
  16 characters (`wsf01_fieldstne44` draws `wsf01_fieldstne4`); the import now does the same, where the export stopped with
  "resref … is longer than 16 bytes". An area imported before needs importing again.
- **Your module's haks from the editor.** On your own machine, **Area > Module haks…** in the editor sets the haks the Place
  and Scatter panels offer placeables from, and that exports bake and list, without `LANDSCAPER_HAKS`: type them, or fill the
  list from a module in your user folder's `modules` (or one you uploaded), in its order. The haks it can't find are named. The
  list is kept in `settings.json` and takes effect at once, no restart. New routes: `GET`/`POST /api/haks`,
  `GET /api/haks/modules` and `GET /api/haks/module` ([CONFIGURATION.md](docs/CONFIGURATION.md#the-editors-haks)). A hak list
  with commas or new lines between its names now keeps a name's spaces (a module's hak may have them); without them, spaces
  still separate.
- **The [showcase](docs/showcase.md)'s sizes are measured again** with the smaller ground, walkmeshes, animations and edge
  scenery: the grassland's hak is 53 MB (80 in 0.8.2), the canyon's 48 MB (65), the forest's 329 MB (454) and the swamp's
  350 MB (443). MB here are 1024 × 1024 bytes, as on the showcase page.
- **Smaller haks for areas with particles:** a tile's day and night animations no longer repeat its meshes, which nothing in them
  moves; each mesh had carried its whole header in all four. The forest showcase's hak is 345 MB instead of 454 MB (the swamp's
  363 instead of 443), and every tile draws as before, its particles switching by day and night as before.
- **Walkmesh heights are written to the millimetre.** A `.wok` is text, and each height carried the eight digits a
  floating-point number prints (`0.43851852`). Rounded to `0.439`, the grassland showcase's walkmeshes went from 6.9 MB to
  5.9 MB, with the same route check.
- **Walkmeshes have fewer faces where the ground is plain.** Each tile's walkmesh (its `.wok` and the copy in its model) kept
  every face the plan cut it into, 184 on a flat meadow tile. The export now merges them where the walkmesh stays within 1 cm of
  the plan's, keeping every vertex on the tile's border (so neighbours meet) and every boundary between surfaces (walk sounds,
  water, not walkable). The grassland showcase's walkmeshes went from 195 faces a tile to 93, its `.wok` files from 5.9 MB to
  2.8 MB and its hak from 69.0 MB to 61.9 MB. Route checks run on the plan as before and are unchanged. `LS_FULL_WALKMESH=1`
  exports the plan's walkmesh, to compare.

## 0.8.2

- **Released with the editor's 0.8.2**, whose canvas note and browser-page notices no longer promise work that shipped or
  isn't planned. [TEAM-SERVER.md](docs/TEAM-SERVER.md) no longer says the editor's canvas buttons come next.
- **The [showcase](docs/showcase.md) says what each area costs to export:** its size in tiles and metres, its hak's size
  and its baked objects, under each area, so you see the cost before you copy the look. `scripts/measure-showcase.mjs`
  measures them again after an engine change.

## 0.8.1

- **Try on dev takes an area of any size.** When the review service refuses a publish only for its size, the check says
  so (no error), so the Publish dialog can still offer Try on dev. A large trial gets more time to upload: 15 minutes, and a
  second more per MB. [REVIEW-SERVICE.md](docs/REVIEW-SERVICE.md) describes the `too_large` refusal.

## 0.8.0

- **An export keeps its baked ground and shadows on disk.** Each tile's baked ground texture and shadow map is kept in the data
  folder's `cache` folder, named by a digest of everything it is made from and of the program's own source, so the command line,
  a restarted `landscaper serve` and the browser page reuse them. Exporting the forest showcase again took 3 min 5 s instead of
  6 min 53 s (408 s of CPU instead of 1,611 s, on 6 threads) and wrote the same hak; its 256 ground textures and shadow maps
  take 62 MB. The cache keeps up to 1 GB of ground and 128 MB of shadows (96 MB and 16 MB in the browser), and removes a file
  unused for 30 days. A shadow's key now holds its objects' models and how their textures let light through, so a hak's changed
  model is drawn again.
- **A canvas exports as one module, an area a piece** (`POST /api/canvas-export`, `landscaper canvas-export`): each piece is cut
  out with 5 tiles of its neighbours' ground round it, its share of the water, and what stands in it; a trigger or a cave
  across a cut is refused by name. Crossings are made along every cut where open ground meets open ground: a transition
  trigger each way, at most 2 tiles long, leading to a waypoint 4 m into the next piece, tagged by its place on the canvas.
  See [the design](docs/DESIGN-canvas-cut.md), step 4.
- **The canvas route check** (`POST /api/canvas-check`) checks each piece, then walks the crossings between them: pieces no
  crossing leads into, pieces a player can't reach from the start piece, and arrivals no route leads on from.
- **Every route check now routes between waypoints, transitions and cave entrances** too, beside its random pairs: the report's
  `fixed` lists them and which pairs a player can walk between.
- **The edge scenery's first ring is as sharp as the area's tiles:** the halo tiles touching an area are baked at its own size
  (512 px), so where a player stands at the edge (a canvas's cut, or a single area's band) the ground past it no longer
  turns soft. The rest of the halo stays at 128 px.
- **A canvas made from an area exports that area back.** A canvas header may name `tagPrefix`, what every tag the engine gives
  in its pieces starts with (else the canvas's name), so a canvas made from an area keeps that area's door, object and
  transition tags. A piece carries its own `originals` (an imported area's own objects, as changed), and what stands in a
  piece is moved into its metres in double precision, to the nanometre, so a piece that is a whole area gives back its
  numbers. Exporting the lsplains showcase as itself and as the only piece of a canvas made from it gives the same report,
  heights, paint, water, objects and area header. See [the handbook's page](docs/handbook/canvases.md).
- **Canvases in the docs:** [a handbook page](docs/handbook/canvases.md) for making, sculpting, cutting and exporting a
  canvas (the editor's draft from Pieces mode, moved here), and
  canvases in [the builder's path](docs/BUILDER-WORKFLOW.md) and [the team server](docs/TEAM-SERVER.md).
- **A canvas piece's own settings are merged over the canvas's** on export, instead of replacing them: a piece given its own
  name in the game keeps the canvas's scripts and the rest of its settings.
- **Which canvas pieces changed since the last publish, and why** (`GET /api/canvas-changes`): each piece's own ground, what
  stands in it, its edge (a neighbour's ground or objects showing in its halo, with that neighbour named), its crossings, its
  settings, or a corner that moved; new pieces, renamed ones and pieces no longer on the canvas. Pieces whose export is older
  than the canvas are marked, so the editor can say "export again" first. See [the design](docs/DESIGN-canvas-cut.md), step 7.
- **A canvas publishes as one review request** (`POST /api/canvas-publish`): the changed pieces by default, or those named,
  through the review service's `publish-module`. What was sent is recorded with the canvas, so the next publish knows what
  changed. A neighbour whose crossings with the sent pieces aren't live yet is named.
- **Package and Try on dev take a canvas** (`/api/canvas-package`, `/api/canvas-package-download`, `POST /api/canvas-trial`):
  every piece by default, together, so their crossings lead to each other's waypoints.
- **Exporting some pieces of a canvas** checks that the neighbours they cross into were exported with the same crossings, and
  names the ones to export first (409 with `exportFirst`) instead of leaving a crossing that leads nowhere. Its route check
  no longer says a piece has no way in when the pieces leading into it weren't part of that export.
- **A canvas exports as an export job** (`POST /api/canvas-export/job`), followed like an area's (`GET /api/export/job`,
  cancel with `/api/export/job/cancel`): the job's `area` says which piece is under way ("rivl02 (piece 2 of 3)"), and its
  progress is that piece's.
- **The showcase areas come with the editor.** Every package of the editor (the app, the program alone, the self-host image,
  the forge and the page in the browser) carries the eight showcase areas and their stills in its `showcase/` folder, for the
  editor's **File → Open a showcase**. `scripts/pack-showcase.sh` copies them from `docs/assets/showcase`, still their only
  copy, and `scripts/check-editor-files.py` fails a package without them; `landscaper serve` run from the source serves that
  folder itself. The showcase's list moved from `docs/showcase.yml` to `docs/assets/showcase/index.json`, which the handbook's
  showcase page and the editor both read.
- **An export says how long it will take, and how far it is.** The editor's export runs as a job (`/api/export/job`) that
  reports its step, its tiles done out of the total, and the time left. It estimates the time before the tiles start, from the
  tiles whose ground and shadows the cache already holds, the placed objects' triangles and the threads, at the speed this
  machine measured on its last export (`export-speed.json` in the data folder). The time left is worked out again as each tile
  finishes. Cancelling stops at the next tile and leaves the last export as it was. Exporting lsforest from nothing on 8
  threads took 113 s against 90 s estimated at the start (at lsplains' speed) and 110 s at half the tiles; again, 52 s against
  51 s. The plain `/api/export` is as before; the browser page's engine prints its progress as `LS_PROGRESS` lines.
- **The handbook's Canvases page covers exporting and publishing a canvas** from the editor: the export's progress, the
  Publish dialog's ticks, "export again first", the check before sending, and Package and Try on dev.
- **Baked objects' corners are written once a place.** A tile's copied trees and ferns had a vertex for every corner of every
  triangle; corners at the same place with the same texture coordinates are now one vertex. Writing and compiling the forest
  showcase's tile models took 63 s of thread time instead of 92 to 105 s. The models draw the same and the hak is the same size.
- **Preset skies 1.0.2 downloads in 26 MB instead of 62 MB:** a pack's zip now compresses its DDS pictures too, which still
  shrink by more than half. The same skies and files as 1.0.1.
- **The browser page serves the game's TGA textures compressed,** as `<name>.tga.bin`, to an editor that asks for them so.
- **Baked objects shade as their models do.** A tree, fern or rock baked into the tiles kept only its triangles and was lit flat,
  one normal a face; it now keeps its model's own normals, cut and clipped with it, so it shades as the model placed on its own
  does. Corners that share a place, texture coordinates and normal are one vertex: the forest showcase's tile 0000 has 37,797
  vertices instead of 140,963, and its hak is 465 MB instead of 660 MB. Imported things, which carry no normals, stay flat.
- **Soft paint's weights (stage 2).** An area may carry a second texture and its weight for each sample (`blend`: two bytes a
  sample, in the area file, the export's body, the exported header and canvas blocks). Where a sample has one, the bake draws
  the edge where the weights are half and half, on the brush's own line, in place of the smoothed paint; elsewhere it is as
  before, and an area without weights exports byte for byte as before. An engine older than this ignores the layer in areas and
  exports (a canvas block holding one is refused as damaged by it). See [the design](docs/DESIGN-soft-paint.md).
- **A texture's `edge` may be `soft`:** where it meets another texture the two blend by their weights, as wide as the brush
  faded. Where two styles meet the softer wins: soft, then broken, then crisp.

## 0.7.4

- **The app updates itself.** At start it looks for a newer release; when there is one, the editor's version menu offers
  **Update to X.Y.Z** with what is new, and on a yes the app downloads it, checks its signature against the key built into the
  app, installs it and starts again (the installer on Windows, the app on macOS, the AppImage on Linux). An app installed from
  the `.deb` is told to install the new `.deb`. Each release now carries `latest.json`, the update files' `.sig` signatures and
  the macOS app as a `.app.tar.gz`. See the install pages: [Windows](docs/handbook/install-windows.md#update-or-remove-it),
  [macOS](docs/handbook/install-macos.md#update-or-remove-it), [Linux](docs/handbook/install-linux.md).
- **The handbook covers scenery past the edge.** [Terrain](docs/handbook/terrain.md#the-band-round-the-area),
  [Scatter and Place](docs/handbook/scatter.md#past-the-edge) and [Export](docs/handbook/export.md#past-the-edge-in-the-game)
  say how the mix brush, Scatter, Place and *Carry the scenery outward* work on the band round the area, and how the band's
  first fill now eases out from the edge. The engine already drew baked objects on the band; nothing in it changed.
- **The forest showcase's band no longer steps.** Its band past the edge ran out row by row into steps up to 3 m high; it is
  eased along and across the edge, keeping its hills and the stream's bed.
- **Handbook: the path check's markers start hidden, Walkable is in the top bar, and Show > Scenery hides Place's and
  Scatter's models in the view** (nwn-landscaper-web's matching change).
- **The handbook, showcase and browser page moved to <https://landscaper.layonara.com/>.** The old address redirects there.
- **Preset skies 1.0.1 installs in one step: `landscaper skies get preset-skies`.** The pack, a sky for each Sky & fog preset with
  pictures from Savant1974's Real Skies, is in the Landscaper's list of packs ([Preset skies](docs/PRESET-SKIES.md)).
- **The browser page has the Preset skies pack and the game's skies.** Each preset shows its sky there, the Sky row lists the
  seven as installed, and an area with one of them, such as the swamp showcase, exports with `ls_skies.hak`. `landscaper
  demo-stock` also writes the game's `skyboxes.2da` and its skies' models.
- **Baked trees now fade their crowns** like the stock rural tiles' trees: on a model taller than 4 m, what stands more than 4 m
  above its base fades, cut flat, and the trunk stays. In the game the crowns fade out about the player, and the toolset's Fade
  Geometry hides them so you can work on the ground under a canopy. Bushes, boulders and rocks stay solid.
- **The browser page keeps its stock models.** The page build adds the stock bundle's SHA-256 to `try/site.json`
  (`stockSha256`), so the page keeps the models it fetched in the browser's Cache Storage until the bundle changes. The
  handbook's [Try it in your browser](docs/handbook/try.md) says where areas are kept, and that areas saved at the old
  address stay there.
- **An interior's walls stand upright.** A room's wall rose across one heightmap sample, so the game drew it leaning about 6°:
  a door in it stood clear of the wall at the top and sank into its foot. The tiles now draw each interior wall straight up on
  the room's edge, its paint as before. A door pushed a little into a wall goes onto the wall's line, and any other thing there
  stands on the floor at its foot, not up the wall. Caves and outdoor areas are unchanged. See
  [Caves and interiors](docs/handbook/caves.md#cut-rooms).
- **Exported natural ground no longer has dark dots every metre or so.** Since 0.7.3 the tiles' shader drew a small dark
  triangle in the middle of each of the cells that hide a natural texture's repeat. The next export rebuilds the shared
  `ls_textures` hak with the fix, for every area.
- **An interior's walls take their own paint down to the floor.** Since walls stand upright, the lower half of each wall took
  the floor's paint (planks under stone). Each wall now takes the paint of the rock above it from its foot to its top, and the
  floor keeps its own paint up to the wall's foot, on a straight line. A drop between two floors of an interior takes the upper
  floor's paint the same way. Caves and outdoor areas are unchanged.

## 0.7.3

- **The game's grass, per area.** An area can turn on the game's own animated grass (off by default, so areas exported again
  keep their look): its tileset gets the grass settings and each piece of walkable ground its painted texture's surface, and the
  game grows grass on the grass-surfaced ground (the Grass textures), not on earth, sand, rock, snow or water. Density and height
  can be set. See [Atmosphere and skies](docs/handbook/atmosphere.md#grass).
- **The installers and archives start the editor again.** Releases 0.7.0 to 0.7.2 packed the editor without its `try/`
  folder, which it loads while it starts, so the page stopped with an empty toolbar and no tools in every browser. The release
  now packs it, and fails if the packed editor names a file it doesn't have.
- **The showcase's areas to download and open.** Each card on the [showcase page](docs/showcase.md) has **Download**, the
  area file its clip was filmed in, and **Open in Landscaper**, which opens that area in the Landscaper in
  the browser.
- **Natural ground and rock hide their repeat.** A texture with stones, tufts or cracks showed the same ones in a grid every
  4 m. Each repeat is now drawn in small hex cells, each shifted its own way and blended into its neighbours, with a slow change
  of brightness, in the game's tile shader, in the baked tiles and in the editor (with the editor of the same release). It is on
  for natural textures and off for laid ones (cobbles, planks, flagstones); a texture's `vary` in the catalog sets it. See
  [Paint](docs/handbook/paint.md#how-large-a-texture-is-drawn).
- **Water that isn't clear.** Sky & fog's **Water** gives an area murky, stagnant green or dark water: a stock water texture
  and a tint for its meshes (the atmosphere's `water`: `texture`, `tint`, `opacity`), checked when the area loads. The Swamp
  look picks Murky. An area without one exports its water exactly as before ([Atmosphere](docs/handbook/atmosphere.md)).

## 0.7.2

- **Tall cliffs read as one rock face.** The starter set's cliff rock, swamp rock and canyon rock pictures end in moss, grass
  or sand where the game's own cliffs meet the ground; repeated every 4 m up a tall face, that band drew a stripe at each
  repeat. It is now replaced by rock from higher up the picture (`foot` in `src/starter_textures.json`). A library made before
  is updated when the Landscaper starts, except a texture you changed. See
  [Paint](docs/handbook/paint.md#walls-and-steep-ground).
- **Tall cliffs read as rock, not fur.** The starter set's cliff rock, swamp rock and canyon rock repeat every 8 m instead of
  every 4 m: their fine layers, repeated up a tall wall, blurred into streaks from the game's camera. A texture's `metres` in the
  library's catalog sets the ground one repeat covers, in the game and in the editor (with the editor of the same release). A
  library made before is updated when the Landscaper starts, except a texture you changed. See
  [Paint](docs/handbook/paint.md#how-large-a-texture-is-drawn).
- **Design: normal maps for the ground** ([DESIGN-normal-maps.md](docs/DESIGN-normal-maps.md)). Real normal maps for the
  stony textures in place of #96's relief from brightness: one shared normal map per library texture, nothing more in an area's
  hak, generated for the starter set on the builder's machine and taken from the demo pack's sources, measured in the client.
- **Blowing sand streams in wisps.** The particle pack's blowing sand drew each particle as a pale oval lying on the ground. It
  is now small, starts 0.6 m up and is drawn with motion blur, its texture faint fibres of grain, so it streams downwind in
  streaks. See [the particle pack](packs/particles/README.md).
- **No bright spot on a cliff from its tile's lights.** Each tile's two main lights hang 5 m over the tile's highest ground,
  as the game's own tiles hang theirs, not 5 m over its base: on a cliff tile they hung against the wall and lit a hot spot on
  the rock that slid about as the camera moved. In a cave they stay over the floor's level. See
  [Light](docs/handbook/light.md).

## 0.7.1

- **Ambience: no particle cap.** The export bakes every placement, however many particles the area keeps alive; its report and
  summary still give the day and night counts. 1,500 is now only the editor's guide to a heavy area.
- **No line along tile borders.** A tile's baked picture now reaches a third of a metre past the tile on each side. Seen from
  afar the game reads a picture's smaller copies, and at a picture's edge it could only repeat its last pixel, so a faint line
  ran down every tile border painted with several textures (clearest along a cave floor at eye level).
- **Cliffs turned from the sun are rock in shade, not black.** The game lights every area from the north-east, so a cliff
  facing south or west gets only the area's ambient light, and the baked shadow map then darkened that again for the shadow
  the face casts on itself. The shadow map now takes a cast shadow only from ground that faces the sun, and the tiles'
  shaders give steep ground some of the sun or moon bounced off the ground below it (none on flat ground). See
  [Light](docs/handbook/light.md#shadows).
- **An area with placeables this install lacks checks and exports.** The path check and the export stopped at the first model they
  couldn't read, so an area from another install or a team showed "Live: error". Such a placeable now blocks nothing and is left
  out of the tiles, and the report names its models (`missing_models`); one in object mode is still written to the module.
- **The browser page carries the game's stock placeables.** `/try/` has every stock placeable model with its walkmesh and
  textures, and the three shaders an export needs, fetched a model at a time: stock trees and rocks draw, block paths and export as
  on the desktop, Place and Scatter work, and Export no longer asks for the game folder.
- **Design: the director's line** ([DESIGN-director-line.md](docs/DESIGN-director-line.md)). A Film tool to draw
  nwn-director's camera flights on the map, preview them on the path the director flies (its planner ported, checked equal on
  five plans), check clearance as they are drawn, and hand them to the director: as a download, on the builder's machine, or
  through a filming queue.
- **The handbook covers the app and the band.** Getting started has an install page for
  [Windows](docs/handbook/install-windows.md), [macOS](docs/handbook/install-macos.md) and
  [Linux](docs/handbook/install-linux.md), one for [the first start and the Help menu](docs/handbook/first-start.md), and
  one for [the program alone](docs/handbook/program-alone.md); README and QUICKSTART put the installers first. Terrain
  describes the band round an area, and Export what the game shows past the edge. A pull request that adds a `changelog.d/`
  entry but changes nothing under `docs/` gets a warning in CI (not a failure).
- **Missing textures:** `/api/textures/starter` lists the starter set and lets an admin add starter textures to the library
  from the game's files, for an area painted with ones the library lacks. Export names every missing texture at once instead of
  the first ([Paint](docs/handbook/paint.md#missing-textures)).
- **Painted edges without the sawtooth.** Where two textures meet in a baked tile, the bake drew the paint's 0.625 m grid, so a
  trail showed square teeth along both sides. It now smooths each texture's paint over about 1.5 m and draws the edge where the
  smoothed paint changes hands: sharp on a smooth line for laid surfaces (cobbles, flagstones, floors, planks), ragged by noise
  and by the textures themselves for natural ground (gravel poking into snow). Every area gets it on its next export, with no
  repainting; specks a sample or two across, like the mix brush's soft edge, are smoothed away. The texture catalog's new
  `edge` (`crisp` or `broken`; unset, the category decides) picks the style, broken winning where the two differ. Tiles
  beside a change of texture are baked too now (about 3% more hak), the minimap follows the smoothed paint, and every tile
  bakes again once. The design: [#88](https://github.com/plenarius/nwn-landscaper/pull/88); how it works, for the editor to
  match: `src/generator/soft.rs`.
- **Design: soft paint** ([DESIGN-soft-paint.md](docs/DESIGN-soft-paint.md)). Why painted edges show the 0.625 m grid as a
  sawtooth in the game, and the fix measured in the client: smoothed weights at bake time for existing areas, then a second
  texture and weight per sample painted by a soft brush.
- **Pebbles, cobbles, bricks and planks come out a believable size.** The starter set's close-ups repeat their picture inside the
  4 m a texture covers (`repeats` in `src/starter_textures.json`): pebbles and cobblestones, brick and plank floors, old
  planks, fieldstone walls and rippled sand twice each way. Drawn once across 4 m, a pebble was a foot wide and the floor read
  as a photograph of rocks. A library made before is updated when the Landscaper starts, except a texture you changed. See
  [Paint](docs/handbook/paint.md#how-large-a-texture-is-drawn).
- **Walls meet the floor without stripes.** A texture's three projections are blended by the ground's own slope (the gentler
  side's on walkable ground, the steeper side's on a steep face), in the baked tiles and in the game's shader through the
  tile's third texture coordinates. They were blended by the light's normal, which is smoothed over several metres on steep
  ground, so flat floor at a cave wall's foot took the projection from the side and smeared into striped bands, and the
  wall's foot took the one from above and streaked. See [Paint](docs/handbook/paint.md#walls-and-steep-ground).
- **The area list says which files it leaves out.** `/api/areas` has `unlisted` (`{ file, why }`) beside `areas`: each `.json`
  of the areas folder that can't be opened, with the reason (a bad name, broken JSON, no header, or a `name` that isn't its
  file's name), and the server's log says each once. A file copied in by hand used to vanish from Open without a word. A file
  whose `name` differs from its file name is no longer listed under that name, which opened another file or none.
- **A lake's shore is smooth in the game, not a sawtooth.** Since water under 15 cm became dry ground (0.7.0), the water's surface
  stopped at the 0.625 m cells where the shallows began, so its edge stepped along the grid. The surface now runs on over the
  shallows and under the bank, and the ground hides it: the shore is where the two meet. The shallows stay dry to walk on, and
  the halo's and the edge scenery's water follow the same surface.

## 0.7.0

- **Export and Check take the editor's band as the area's halo.** `halo` in the query gives the band's samples a side; the
  heights and paint then cover it, and the water's seeds and the chasm's runs, which the editor gives in the area's own grid,
  move into the larger one. The last export's heights, which objects follow when the ground changes, are cut out of a haloed
  file too.
- **The AppImage builds from pinned tools.** Tauri's AppImage tools and the AppImage runtime that appimagetool puts at the start
  of the file come at fixed versions with checked checksums (`deploy/release/appimage-tools.sh`); before, one tool and the
  runtime came from releases that move with every upstream change. The release checks that Tauri fetched nothing of its own
  and that the AppImage starts with the pinned runtime.
- **Particles baked into the tiles.** An area's `ambience` list (`{ "kind": "mist", "x", "y", "z", "scale", "seed" }`, and
  `bearing` for the kinds that blow or lean) exports as the particle pack's emitters in the tiles that hold them, under the
  tile's `<tile>a` dummy, so night-only kinds come on at dusk and day-only ones go off, and mist and ground fog loop
  (`SetTileAnimationLoops` clears them a tile at a time). A placement outside the area, of a kind the pack lacks, or past 1,500
  live particles an area is skipped with a warning; the report gives the live count (`ambience`). The pack is built into the
  program, so a release needs nothing beside it; `LANDSCAPER_PARTICLES` names another pack's folder.
- **Baked shade doesn't darken local light.** A tile's shadow map multiplied all its light, so a torch, a tile light or a
  glowing mesh in a tree's shade was dimmed with it. It now shades only the area's sun or moon (ambient and diffuse), through
  `ls_lighting`, made at run time from the game's `inc_lighting` as the tile shaders are made from `fslit` and `vslit`. Ground
  nothing else lights looks as before. The shared texture hak is rebuilt once, for the new shaders.
- **No dark blotches on steep banks.** A steep face slanting across the samples' grid, like a river's bank, took each
  sample's slope between its neighbours, which swung from one sample to the next with how the face crossed them. The game's
  sun drew that as soft dark blotches along the face. Steep ground now takes its slope over 1.25 m each way, blended in
  between 15 and 30 degrees; gentler ground keeps its normals as they were. The editor still lights steep ground with each
  sample's own slope.
- **An area can carry a halo: the ground beyond its edge, shown past the edge in the game.** The area format gains `halo`
  (samples of ground around the area, whole tiles, at most 5) and `tagPrefix` (what entrance doors' and object-mode placeables'
  tags start with, for the pieces of a canvas). With a halo, the area's normals, baked shade, chasm rims and cave ceilings read
  the ground across its edge, and its boundary tiles draw the halo's real ground out to 50 m: a vertex every 2.5 m with a
  128 px texture a halo tile, the samples' own detail where a shore or a road's groove runs, the halo's water and its trees,
  fading to the fog colour from 25 m out. Trees 25 m or more out are crossed cards showing pictures of the tree's own model, one
  atlas per tree model. The edge models the client repeats 5 deep are left empty. An area without a halo exports as before.
  The canvas-cut design's trial area (10 by 10 tiles) draws 27,900 triangles past its edge (the trial's T, 32,500).
- **Canvases can be stored on the engine** (step 3 of [the canvas design](docs/DESIGN-canvas-cut.md)): a canvas of up to 128
  by 128 tiles is a folder, `canvases/<name>/`, with a small header and its ground in fixed blocks of 16 by 16 tiles, each one
  file with its heights, paint and chasm mask. A save sends only the blocks that changed, with the version of each it started
  from, and is refused whole when another tab saved any of them since; a delete names the versions of everything the tab
  holds. A block or header that is damaged or can't be read stops whatever needs it, names the file, and is never written
  over; only a block that has no file is flat ground. On a team server a canvas is one item of the builder's workspace, and
  needs an assignment for every existing area it is built from, as an area does. The editor's side comes in a later step.
- **Light shafts cross.** The light shafts' second quad leaned along the model's +y while the first leaned along +x, so a placement
  drew two beams splaying apart. Both now lean along +x around one axis and draw one beam, as the design's two crossed quads
  meant; the pack's test checks that every quad of a kind has the same foot and top.
- **A texture pack for the web demo** (`packs/demo`, with its README and credits). One CC0 picture (ambientCG, Poly Haven)
  for each of the 51 starter textures, under the same ids, so the browser demo paints with no game files: 2.7 MB of WebP,
  under a 3 MB budget a test keeps. `packs/demo/make.py` fetches and fits them, and writes the credits.
- **`landscaper textures init --pictures <folder>`** builds the starter set from pictures named by id instead of the game's
  textures, with the starter list's names, groups and footsteps.
- **`/api/me` says whether the engine has the game** (`"game"`): false when `LANDSCAPER_GAME=none`, as the web demo sets it,
  so the editor's panels that need the game say so.
- **Design: the Landscaper as a desktop app.** `docs/DESIGN-desktop-app.md` plans one signed installer per system that runs the
  engine and shows the editor in a window of its own, with no browser: the engine inside a Tauri shell, the installers, signing
  with today's identities, updates, finding the game, and team servers staying in the browser. A prototype drew the editor's 3D
  view in the Linux, Windows and macOS webviews.
- **The desktop app's installers in each release** (step 4 of `docs/DESIGN-desktop-app.md`): an NSIS installer for Windows
  (for one user, no administrator), a `.dmg` with one universal app for macOS 11 and newer, and an AppImage and a `.deb` for
  Linux, built by Tauri with the editor of the same tag inside. On a version tag Tauri signs them with the identities the program
  already uses (Azure Artifact Signing on Windows; a Developer ID on macOS, notarized, with Apple's ticket stapled to the app and
  the `.dmg`). The release checks each installer by installing it and starting the app (`scripts/app-smoke.sh`): its window must
  load the editor at `/?app` from the engine inside it, a second start must only bring it forward, and the engine must stop with
  the app. The archives with the program alone stay beside the installers. The app's log names each page its window loads.
- **The desktop app** (`app/`, step 2 of `docs/DESIGN-desktop-app.md`): the editor in a window of its own, with the engine inside
  it on 127.0.0.1:8766 (else the next free port up to 8785), opened at `/?app` so the editor knows it is in the app. The engine
  in the app also answers `POST /api/app/open` (`{"what": "data" | "log" | "folders"}`: the data folder, the log, or the
  game-folder page again); `landscaper serve` and team servers never do. Only one copy runs; a second start brings its window
  forward. When it can't find the game, its first page asks for the game's folder and the user folder and keeps them in
  `settings.json`. What it prints goes to `landscaper.log` in the data folder. Links to other sites open in the default
  browser, and downloads go to the Downloads folder. On Linux it turns off WebKitGTK's DMA-BUF renderer under NVIDIA's driver,
  and `LANDSCAPER_WEBVIEW_SAFE=1` turns off compositing as well. Not in the release yet: the installers come with step 4.
- **The engine is also a library** (`src/lib.rs`), for the coming desktop app (`docs/DESIGN-desktop-app.md`, step 1): the
  program is its command line, and `serve_local` serves the editor on this machine as `landscaper serve` does. The command line
  and `serve` work as before.
- **A settings file.** Every setting can also be in `settings.json` in the data folder, for a program started without a shell's
  environment (the Dock, a desktop menu); the environment wins over it. `docs/CONFIGURATION.md` says how ("The settings file").
- **The activity log counts an export's routes as the editor does.** It said "332 routes work", the routes that work in one
  click, for an export whose report and editor said all 400 work, 68 of them in shorter clicks. It now says "400 of 400 routes
  work (68 of them in shorter clicks)".
- **A handbook site.** The documents are now also a site, built with MkDocs and published to GitHub Pages at
  <https://plenarius.github.io/nwn-landscaper/>: a step-by-step handbook for builders (terrain, paint and the mix brush, caves,
  scatter, things, light, ambience, skies, texture packs, export, publish), running a server, the design documents, and a
  showcase page for filmed areas. Pull requests build it with `mkdocs build --strict`, so a dead link fails the check.
- **An import whose note can't be read no longer passes as the builder's own area.** Each import keeps a note of the existing
  area it came from (`source.json`), which is what ties it to the builder's assignment. A note that couldn't be read, or
  didn't parse, was taken as "not an import", so the assignment check was skipped: a builder whose assignment had ended could
  still delete or export the area, and its publish went out as a new area instead of a change to the existing one. Now only
  a missing note means "not an import"; a damaged one stops the action with a message naming the file, and nothing changes.
- **Design: why the ambience trial's keyed emitters never switched.** A tile's keyed emitters switch with its `day`, `night`
  and loop animations only under a dummy named after the tile plus `a`, as in stock tiles. `docs/DESIGN-ambience.md` gives the
  rule baked emitters must follow and when the game switches them.
- **Tile lights.** An export takes `lights` from the editor, two `lightcolor.2da` rows a tile, and writes them as the area's
  `Tile_MainLight1` and `Tile_MainLight2`; without them every tile's lights stay off, as before. The editor's Light tool
  paints them.
- **Baked objects keep their glow.** A baked placeable's meshes keep their self-illumination colour (`selfillumcolor`) in the
  tile, so a glowing crystal or mushroom still glows. Before, baking dropped it.
- **Routes too long for one click are no longer called blocked.** The path check now tries shorter clicks along each route
  that stops short. When they get there, the route goes in the report's new `long_routes` list (with how many clicks) and
  `routes.long` counts it, instead of a `failed_route` warning. NWN's route search gives up when the way is about 20 tiles
  longer than going straight there, so a new 12 by 12 *Descending cave* showed 68 blocked routes though every one is walkable
  in two or three clicks; the game client stops and arrives exactly where the check says. `check` and `export` print the
  count after the routes.
- **The particle pack, first cut** (`packs/particles`, with its README). Eleven kinds for the coming
  Ambience tool: water mist, waterfall and rapids spray, fireflies, dust motes, falling leaves, snow gusts, blowing sand, embers,
  light shafts and ground fog. Each is an ASCII model with a day and a darker night look in `pack.json`, keeps at most 56
  particles alive, and doubles as a placeable that a script can switch off, with a sample `placeables.2da` row. Its four own
  textures are placeholders for an artist. The pack is under CC0-1.0, so any team can ship it in its haks.
- **`/api/particles`** gives the editor the particle pack's `pack.json` (its kinds, their colours and live counts) for the
  Ambience tool: the pack the export bakes from, built into the program, or the folder `LANDSCAPER_PARTICLES` names.
- **Preset skies, the first sky pack.** `cargo run --release --example preset-skies` makes it from your own Real Skies
  download, then `landscaper skies pack` zips it: seven skies, each named for the Sky & fog preset it suits. Golden haze, Dusk,
  Overcast, Starry night and Dawn haze put Real Skies' pictures in other times of day (Overcast's greyed); Thick mist and Swamp
  are gradients painted from their presets' fog and light colours, on a dome of their own. The repository ships none of Real
  Skies' pictures ([docs/PRESET-SKIES.md](docs/PRESET-SKIES.md)).
- **Real Skies for modules.** `cargo run --release --example real-skies` turns the EE hak version of Savant1974's Real Skies,
  which you download yourself, into one hak NWSync accepts: each sky texture a DXT1 DDS of 8,192 by 1,024 (5.6 MB, where the
  originals are 77 MB and NWSync refuses files over 15 MB), and Icy's dawn, dusk and night from Winter_Clear. A step outside
  the Landscaper ([docs/REAL-SKIES.md](docs/REAL-SKIES.md)); the repository ships none of Real Skies' pictures.
- **A strip of shore at a tile corner stays reachable.** Where a lake's edge crossed near a tile corner, the tile was water but
  for a strip about a metre wide, and no path node layout fit it: the strip was cut off, and Check paths showed a blocked route
  into it in about 1 in 20 new 16 by 16 Valleys with a lake. Such a tile, and a tile its layout left an island, now takes a
  one-node layout whose crossings (the points 1 to 9 m along an edge the game tries) all land on the strip; the game puts all
  of a one-node tile in one region, so routes reach the strip. Over 64 new 16 by 16 valleys: 0 blocked routes and 0 closed
  passages (were 3 and 41); other samples' routes are unchanged. `LS_NO_LONE` turns it off.
- **An area with a Landscaper sky publishes with its sky.** Publish, a module's publish and Try on dev send `ls_skies.hak`'s
  files as `skies_files` (a check names them in `skies_manifest`), the package for a module has them in `haks/ls_skies/`, and
  `dev-pack` copies the hak and lists it: the area's sky row is in that hak's `skyboxes.2da`. The service routes give it as
  `GET /api/service/skies`. Areas without one send what they did before.
- **The editor picks skies.** `/api/skies` lists the installed Landscaper skies (with the preset each suits) and the module's own
  `skyboxes.2da` rows; `/api/sky-picture/<sky>` draws a sky as the game's camera sees it, a strip of the horizon or the whole
  panorama around, made from its model and textures once and kept in the sky library's `pictures` folder. An area's light and
  fog can pick a game row too (`"skyRow": 3`), which the export writes as its `SkyBox`; an imported area keeps its sky that way
  (or by its id, when it is an installed sky's row).
- **Dirt is brown, not black.** The starter library's Dirt, the floor Dig and Room paint by default, was the game's
  `tcm02_dirt02`, a near-black stone; it is now `tni01_dirt02`, a brown earth. A library that still has the old Dirt as it
  was made gets the new one when the engine starts, and areas painted with it take it at their next export; a Dirt you
  replaced or changed is left alone.
- **Try the Landscaper in your browser**, nothing to install: `/try/` on the handbook site, with a handbook page,
  [Try it in your browser](docs/handbook/try.md). The docs workflow builds it (`scripts/try-page.sh`) from the newest
  release's `landscaper-wasm.zip` and the editor at the same tag, or builds the engine itself until a release has the zip, and
  a release's run puts the new engine on the site.
- **A texture or sky catalog that can't be read is never written over.** A damaged or unreadable `catalog.json` was read as
  an empty library, and the next texture added or pack installed saved a catalog with only that in it: the library lost
  every other texture or sky. Only a missing catalog starts an empty library now; any other stops the change with a message
  naming the file, and lists of what is installed say so instead. A saved area that can't be read is no longer saved over
  without a backup, and an export no longer starts its entrance ids again when the last export's header doesn't read.
- **The engine builds for the browser.** `scripts/build-wasm.sh` builds it for WebAssembly (WASI) with the new `web` feature, for
  the handbook site's coming "try it" page (`docs/DESIGN-web-demo.md`): no threads, the game's archives read without memory maps
  (Moonglow's patched copy on the maintainer's fork), and `landscaper wasi-request` answering one of the editor's requests. Its
  export is byte for byte the native one. Pull requests build it and check its size (1.8 MB with brotli, at most 3), and a
  release carries it as `landscaper-wasm.zip`. Importing an area isn't in it yet.
- **Design: the Landscaper in a browser.** `docs/DESIGN-web-demo.md` plans a public "try it" page with the editor and its engine
  both in the visitor's browser, and no game files served: what of the engine builds for WebAssembly, measured speed, size and
  memory, what needs the game and what stands in for it, saving, hosting on the handbook site, and the stages to build it.
- **Design: the page in the browser, as built.** `docs/DESIGN-web-demo.md` describes step 4 (in nwn-landscaper-web): how the
  page starts the engine and passes it the editor's requests, why the data folder is copied in and out of OPFS rather than
  opened there, the texture library built on the first visit only, the export's zip, the measured start and export times, and
  what to try in Firefox and Safari.
- **On Windows, a file being replaced no longer fails its reader.** Windows can refuse to open a file ("Access is denied") at
  the moment the Landscaper replaces it, for example the texture catalog while a pack installs, or an area while it saves, so
  the request reading it failed once. Reads of the files the Landscaper replaces now try again for up to a second, and so
  does the replace itself while another program has the file open. Publishing a pack no longer starts a new pack list when
  the old one couldn't be read, which dropped every other pack from it.
- **River banks meet the water cleanly.** 0.6.1 cut steep faces where their paint changes on the lines halfway between two
  samples, so the paint still changed in steps of a sample. On a bank that climbs 1.6 m in one sample, each step stood up the
  face: the bed's mud reached up to the water and the bank's sand down into it, a sawtooth seen through the water. Steep ground
  now takes the texture that weighs most in the same blend as walkable ground, cut where two weigh the same. Along a bank that
  line keeps to one height, under the water. In a 10 by 10 test area with a river, no vertex of the mud is above the water
  (150 before, up to 0.23 m), and the tile models are 3% smaller. The editor still draws steep ground with the nearest sample.

- **Sky packs.** `landscaper skies get`, `list`, `remove-pack` and `pack` install skies the way texture packs install textures
  (docs/SKY-PACKS.md). Each sky takes the first free rows of the module's `skyboxes.2da` from 32 up; an area that names one
  (`"atmosphere": { "sky": "<id>" }`) exports with that row, and with `ls_skies.hak`: the skies' files and the module's table
  with their rows. The export refuses a module whose hak list puts another `skyboxes.2da` above `ls_skies`. Texture and sky
  packs now share one download, check and install.
- **Water too shallow to see is dry ground.** The game draws water under about 15 cm almost clear, so a bank a few
  centimetres under the water looked dry until a footstep rippled it. Ground under less than 15 cm of water now exports dry:
  no water surface, the ground's own footsteps and walkmesh surface. It still carries the flood, so a shallow ford doesn't
  split a river. The editor of the same release draws it the same way.
- **Small bakes don't glitter.** A baked texture under 512 px (`LS_BAKE=128`) took 2 by 2 samples a pixel of textures with
  detail at 1 cm, so the ground speckled. It now reads the library textures halved to its samples' spacing. Bakes of 512 px
  and more are unchanged.
- **An imported area's doors and placeables say their model.** `/api/originals` gives each door and placeable its own
  appearance's model as `model` (null when it names none), so the editor draws it: the toolset often gives a door another look
  than its blueprint's.
- **The editor shows which version is running.** `/api/me` gives the engine's version as `version`, and `landscaper
  --version` and the start line say the same: Cargo.toml's, with `+dev` after it in a build from master after that release
  (when CHANGELOG.md starts with `## Unreleased`).

## 0.6.1

- **Released with the editor's 0.6.1**, which is unchanged. The self-host image builds it (`WEB_REF`).
- **The Windows build is signed.** The release's Windows program has an Authenticode signature from Azure Artifact Signing, so
  SmartScreen and antivirus see a verified publisher.
- **No dark teeth along river banks.** Steep ground took one texture a face, the paint nearest the face's middle, so where the
  paint changed on a slope whole faces of one paint stood in the other: along a river, faces of the bed's mud rose above the
  water out of the bank's sand. Steep faces are now cut where the paint changes, halfway between two samples, so each piece
  takes the nearest sample's texture as the editor draws it. In a 20 by 20 test area with a river, the mud's vertices above the
  water went from 291 (up to 0.47 m) to 130 (up to 0.24 m), for 3.5% more triangles.

## 0.6.0

- **Released with the editor's 0.6.0**: painting a mix of textures, quick buttons that match whole words, and lighter undo,
  browser copy and brush. The self-host image builds it (`WEB_REF`).
- **Release notes from the changelogs.** A release's draft notes are this version's section of the engine's and the editor's
  CHANGELOG.md, then how to get started; a tag without its section here fails the release.
- **An entrance undone and redone between path checks keeps its id.** A check judged entrance ids by the last check's header in
  its scratch folder, not the last export's, so an entrance taken out by an undo and brought back by a redo looked like a
  taken-out entrance's id given to another: the check was refused and Live showed an error. A check now reads the last export's
  header, as the export does. An id an export took out still can't go to a new entrance.

## 0.5.0

- **Released with the editor's 0.5.0**: Get more textures, folding texture categories, the module's hak placeables with Small
  and Large plants, textures that keep their size on slopes, and objects that stand on their base. The self-host image builds it
  (`WEB_REF`). The shared texture hak is rebuilt once, for the new `ls_tp_fs` shader.
- **The module's haks' placeables in the editor.** The editor reads the game with the module's haks: on a team server the hak list the
  review service gives (`GET /api/v1/areas/module`), elsewhere `LANDSCAPER_HAKS` (or `--haks`): hak names in the module's order, or
  `module` for the checkout's `module.ifo.json`. Unset, it reads the game alone, as before. Placeables come from the haks' placeables.2da,
  and their models, textures and blueprints from the haks: a module of 57 haks gives 6,259 models where the game alone gives 1,304.
  `/api/placeables` gives each row's `source` (the hak its model is in, `game`, or null for a model that is nowhere). An export lists
  those haks in the module it builds, and adds the ones a module lacks when it installs an area in it: a placed or baked object from a
  hak, its row, model and textures, is there in the game only with them. With that module's haks the first `/api/placeables` takes 0.16 s
  against 0.10 s (the game opened and the table read) and the server holds 108 MB against 76 MB; the haks are mapped, not read.
- **Plant groups.** `/api/placeable-groups`: the plants among the placeables (by the words of their names), each with its model's height
  and width, and whether it is large (1.5 m tall or more), measured once on first request (0.17 s for that module's 367: 274 small, 93
  large).
- **Textures with a hyphen.** `/api/texture/` and `/api/model/` take a hyphen in a name (`des_cactus-01`), as the game does.
- **Texture packs.** Optional sets of textures a user downloads into the library: `landscaper textures get <id | URL | zip>`,
  `list-packs` and `remove-pack`, and `/api/textures/packs` for the editor's Get more textures dialog (install in the background
  with its progress, remove). A pack is one zip of `pack.json` and the library's own pictures; an install checks its size, the
  index's sha256, every file's sha256, every picture and every path, and writes nothing to the catalog until all of it passed.
  Ids are namespaced by each pack's prefix, and any clash with the library or the starter set is refused. A removal is refused
  while an area paints with the pack's textures. The list of packs is `LANDSCAPER_PACKS_URL` (default: an asset of the
  `texture-packs` release); `landscaper textures pack` makes a pack and its index entry from a list of pictures. On a team
  server only admins install or remove. [docs/TEXTURE-PACKS.md](docs/TEXTURE-PACKS.md).
- **Textures keep their size on every slope.** A library texture on the ground is drawn from three sides at once (from above,
  along x and along y), blended by which way the ground faces: triplanar texturing, in a third shader made from the game's
  `fslit` at run time, `ls_tp_fs`. Steep ground took its texture from the side along x + y, so a slope facing north-east or
  south-west smeared it into streaks; walkable slopes took it from above, 1.6 times stretched at 50 degrees. A tile painted with
  several textures bakes the same blend into its picture. Library meshes now always have a material (MTR), shadowed or not, and
  the edge scenery's too; their own texture coordinates, for viewers without the game's shaders (Moonglow, nwn-bake), give each
  face the one side of eight it faces most. Tiles carry the ground's own normals, so light no longer steps at tile and mesh edges.
  Needs the editor of the same release to show it the same way.
- **The macOS build is signed and notarized.** The release's macOS program is signed with a Developer ID and notarized by Apple,
  so it starts without Privacy & Security's Open Anyway. The Windows build is not signed yet.
- **Running out of open files no longer stops the server for good.** When `landscaper serve` had no file descriptor left for a
  new connection (EMFILE: the Forge's team server under Docker's default limit of 1,024, as every open editor tab reconnected after
  an update), its thread that accepts connections ended. The process ran on and answered no one, and the proxy in front answered
  502, until a restart. Now the server drops the connections it can't take, tries again after a pause of 5 ms, doubled up to 1 s,
  and answers again once connections close. The log says so once a burst ("dropping connections: ..."), at most every 10 s while
  it lasts, and once when it ends ("taking connections again: ..."), where it printed a panic for every connection before.
- **A connection is one open file, not four.** The vendored tiny_http copied each connection's socket three times, and a copy that
  failed for want of a file descriptor panicked that connection's thread. Its halves now share the one socket.
- **The server raises its own limit on open files** (`RLIMIT_NOFILE`) to the hard limit at its start, on Linux and macOS, as
  servers commonly do: the soft limit is often 1,024 (Docker) or 256 (macOS). Under 2,048 it prints a warning that says how to
  raise the hard limit (Docker: `--ulimit nofile=65536:65536`); the self-host `compose.example.yml` sets 65,536. Windows is
  unchanged.

## 0.4.0

- **Chasms.** The editor's chasm (its 0.4.0) comes in the export as runs of samples, the header's new, optional `chasm`.
  Each chasm sample drops 20 m below its rim, the nearest ground that isn't chasm. Its walls fade to black and its floor
  is black, so it reads as bottomless from any camera angle; the edge scenery and the minimap draw it black. Nothing walks
  in a chasm or on its rim (the walkmesh, the path nodes and the path check), and water never fills one. A tile's height
  level leaves its chasm out, so ground beside one keeps the level NWN paths on. An older engine ignores the field and
  exports the ground there as it is. The shared texture hak is rebuilt once, for the new fade texture. The self-host image
  builds the editor's 0.4.0 (`WEB_REF`).

## 0.3.1

- **Exports of imported areas are quicker again.** 0.3.0 shipped an early draft of its skip for the ground no one sees under
  imported cliff tops: it found little of that ground and cost more than it saved. The finished test is here: on a large
  imported area it skips about a third of the shadow maps' texels, and their drawing takes about a tenth less time. What the
  game shows is the same. Released with the editor's 0.3.1, which is unchanged (`WEB_REF`).

## 0.3.0

- **Released with the editor's 0.3.0**: four sample landscapes in New area (a canyon, a snowy mountain pass, a dune desert, a
  valley with a lake), Import heightmap, and the underlay, which needs this engine's `/api/underlay`. The self-host image
  builds that editor (`WEB_REF`).
- **Underlays.** `/api/underlay?name=<area>` keeps the editor's underlay, a picture laid under an area to trace over (a
  battlemat, a scanned map), as `areas/<name>.underlay` beside the working copy: `PUT` (PNG, JPEG, WebP, GIF or BMP, up to
  16 MB, told by its first bytes; anything else is refused with 415), `GET` (answered as the type its bytes are) and `DELETE`.
  It counts towards a team workspace's 5 GB. Deleting the area sets it aside with the working copy; a new area that replaces
  one by its name doesn't take its underlay over. Nothing exports it.
- **Baked objects cast their own shadows.** A tree's shadow was its crown filled down to the ground as a column, cast in
  blocky steps, with no trunk: now trunks, fronds and leaves fall on the ground as they stand, through the gaps in cut-out
  textures, sharper near the ground and softer higher up, with a little shade under and around them. Tiles objects shade get a
  shadow map twice as fine (8 cm a pixel); the others are as before.
  Underground, where there is no sun, objects cast no sun shadows, only the shade under and around them.

## 0.2.4

- **No change to the engine.** Released with the editor's 0.2.4, whose Place list pictures check which way up the browser
  hands them back; the self-host image builds that editor (`WEB_REF`).

## 0.2.3

- **No change to the engine.** Released with the editor's 0.2.3, whose Place list pictures are the right way up in every
  browser; the self-host image builds that editor (`WEB_REF`).

## 0.2.2

- **Export works on Windows.** Every export there stopped with "Access is denied (os error 5)" on the module's `.work` copy:
  the copy was flushed to disk through a read-only handle, which Windows refuses. The tests now run on Windows too.
- **A double-click passes over another program on port 8765.** It used to open whatever was listening there (another local
  tool's page) and say it was the Landscaper. Now it opens a Landscaper already running only when `/healthz` says it is one
  (an `X-Landscaper` header), and otherwise starts on the next free port up to 8784, and says which.
- **Export is faster, and an export again much faster.** Each tile's files (its baked texture, shadow map, model, walkmesh and
  minimap) are made on every core at once, the in-tile crossings check spreads single crossings instead of whole tiles, and an
  import's pictures load side by side. `landscaper serve` keeps the last exports' baked textures, shadow maps and simulated routes by
  what they are made from: exported again, only the tiles whose paint or ground changed are baked again, and the route checks
  run again only when the walkmeshes changed. What an export writes is the same, byte for byte.
- **Export's check for winding tiles is faster.** Each way across a tile stops being searched once it is over the limit
  (200,000 units of work), so the step takes about a second where one bad tile made it 8 (a 13x12 area). The warning says
  "over 200,000" instead of the exact cost (the report's `units` is now `over`, the limit), and its marker is on one of the
  tile's ways over the limit, not always the worst. What an export writes is the same, byte for byte.

- **A trusted service can list and fetch a builder's exports.** With `LANDSCAPER_SERVICE_KEY` set, a team server answers
  read-only `/api/service/*` routes: a builder's exports, one export's area files and new blueprints (as Publish packs them), its
  tile hak and the texture library, streamed with an `ETag`. Each is checked as Publish checks it (the name, the assignment) for
  the builder named, and recorded in the activity log. docs/REVIEW-SERVICE.md, "Fetching exports".
- **Publish sends the export's id** (`export`, and in each area of `publish-module`): a hash of the export's header and its hak,
  the same id the service routes list, so a service can tell whether the tiles it fetched are the ones published.
- **Publish's check is much faster.** It sends the review service the tile and library files' names, git blob ids and sizes
  instead of the files (a review service that wants the files gets them, as before), and a hak's files are read and packed once
  per export: the check, the pull requests and Try on dev reuse them, and a check that passes packs the zips in the background
  for what usually follows. docs/REVIEW-SERVICE.md, "Publishing".
- **The minimap shows what is built on the area.** An export draws its area straight down with nwn-bake, from the hak and module
  it has written (the tiles, the placeables and doors, their own textures), and cuts the picture into each tile's minimap:
  houses, walls, towers and platforms are on it now, not only the ground and water. Where nothing is drawn (a cave's rock) the
  terrain's minimap shows, as it does if the drawing fails. `LS_MINIMAP=terrain` keeps the terrain's alone.
  It is lit by the game's sun, from the north-east as the terrain's baked shadows are, so shadows fall south-west; they are
  drawn half as long, so a wall's or a house's shadow marks it and a 10 m tower's (4.3 m) stays off the next tile. Needs
  nwn-bake 0.7.0 (`--sun`, `--shadow-length`).

## 0.2.1

- **The dev server's full test is gone** from the team server: `/api/dev-test` (status, start and release) and the review
  service's `/api/v1/dev/test` calls it made. Try on dev replaces it; new scripts can't be tried on dev and go through Publish.
  `landscaper dev-pack` stays, as a command of its own. An existing area's waypoints, for a transition to lead to, are now
  `/api/waypoints` (was `/api/dev-test/waypoints`), still from the service's `/api/v1/areas/<resref>/waypoints`.

## 0.2.0

- **Try on dev.** A team server whose review service runs a dev game server can put an area, or its whole module, on dev with
  no restart (`/api/dev-trial`): it sends what Publish sends, checked the same way, always with the shared texture library. The
  builder walks in with `;forge <area>`, keeps the trial longer or releases it. docs/REVIEW-SERVICE.md, "Trying areas on a dev
  server".

## 0.1.2

- **Publishing sends only the files the Landscaper made.** An import copies the textures its cliffs and objects use into
  `<name>.import/tex/` (sometimes an EE material's texture under the plain name), and an export puts them in the area's hak so
  it looks right on its own. Those are the game's and the module's haks' own textures, so a publish and a package now leave
  them out: shipped in a hak under the same name, they would replace the originals in every area.
- `url` 2.5.9, for RUSTSEC-2026-0592.

## 0.1.1

- **Downloads to unzip and start.** Each release has an archive for Windows (x86-64), macOS (one program for Apple silicon and
  Intel) and Linux (x86-64), holding the program, the editor of the same release in `web/`, the licences and a QUICKSTART. No
  Rust, compiler or second repository needed. They are made by `.github/workflows/release.yml` on a version tag, as a draft
  release, with `SHA256SUMS` and the complete source. The builds are not signed (README, "Install").
- **Started with no arguments** (a double-click), the program runs `serve` on 127.0.0.1:8765, opens the editor in the default
  browser and keeps its window open, showing the game and user folder it found and how to stop it. Without a game install it says
  what to set (`NWN_ROOT`, and how on that system) and waits for Enter instead of closing. If the editor is already running, it
  opens the browser at it. On Windows it also finds the user folder in OneDrive's `Documents`. Every command, and `serve` with
  any option, works as before.
- **`serve` says what to set when it finds no game or user folder**, and why a `NWN_ROOT` that is set isn't the game's folder.
- **Windows: the data folder is `%LOCALAPPDATA%\landscaper`** (`XDG_DATA_HOME` still wins). Without a `HOME` it was a
  `.local/share/landscaper` folder under wherever the program was started.
- **The engine builds on Windows.** `--reload-on-rebuild` and the team server's disk quota used Unix-only calls; on Windows the
  first starts the new build in the same window, and the second counts a file with two names twice.

## 0.1.0

The first public release: the editor's engine (`serve`, on your own machine or as a team server), area import and export, the
route check, the texture library with a starter set read from the game's files, and the hidden mark on a team server's exports.
The editor, [nwn-landscaper-web](https://github.com/plenarius/nwn-landscaper-web), is released with it under the same version tag
(README, "Releases"), and records its own changes.

It uses nwn-bake 0.6.1 for reading the game's files and drawing pictures.

### Since the private builds

**If you ran a private build, check these first:**

- **The module layout's default is now `nasher`** (nasher's own layout: everything in `src/`). A module laid out a folder per
  kind (`areas/<group>/`, `core/<ext>/`, `core/nss/`, `module.ifo.json` at the root), which was the default, now needs
  `LANDSCAPER_LAYOUT=folders`. A team server refuses to start with a `LANDSCAPER_LAYOUT` that is neither.
- **`serve` without `--team` refuses an address other machines can reach** (`--bind 0.0.0.0`) unless you add `--allow-remote`.
  On your own machine every request is you, with no sign-in. Team servers are not affected.
- **`X-Forwarded-For` is trusted only on requests that carry the proxy secret.** The activity log records the address a request
  came from otherwise, and no user name from its headers.
- **`LANDSCAPER_PROXY_SECRET` is trimmed**, so an env file with a trailing space or Windows line endings works.
- **Uploads have limits on a team server:** 150 MB a file, 20 files and 500 MB in a workspace, one upload at a time per builder
  and four at once in all. More answers 413 or 429 with the reason.
- **Imports are limited to 32 tiles a side.** A bigger area, or one whose tile list doesn't match its size, is refused before
  the game is opened.
- **Check and export refuse what an area can't hold:** an object, thing or entrance more than 10 m outside the area, an object
  scaled outside 0.1 to 5, a value that isn't a number, or an entrance wider or deeper than the area. The message names it.
  (The editor never saves such an area; this stops a hand-made request using all of the server's memory.)
- **A team server refuses to start when `assignments.json` or `markers.json` doesn't parse**, and names the file. Before, it
  read the file as empty, and the next grant or export wrote it back with one row. While it runs, a damaged file makes the
  routes that need it answer an error instead.
- **`--jobs` (`LANDSCAPER_JOBS`) now limits exports and checks too, not only imports.** When it isn't given, an export works on
  every core (it used to bake textures on up to 8 threads and check routes on every core), and an import or a check on half the
  cores (a check's routes used every core). A team server started with `LANDSCAPER_JOBS` or `--jobs` keeps that limit for its
  exports too. `LS_THREADS` is gone.
- **Imports no longer write `<name>.import.png`** (the whole area at full size: 144 MB for 16 by 15 tiles), **and exports no
  longer write each tile's model as text** (`<tile>.mdl.txt` beside the module: 58 MB for 32 by 32). Nothing read either;
  `LS_DUMP` writes the models' text again. A re-import, or removing the import, clears an old `.import.png` away.
- **A team server's workspaces have a disk quota:** 100 areas and 5 GB each, uploads aside. A save, import, export or check
  that would go over is answered 413, and only the newest 3 `<name>.json.replaced-<seconds>` copies of an area are kept. A
  builder makes room by deleting an area in the editor (below).
- **A slow request is cut off.** Reads and writes on a connection wait 30 s at most; a request's line and headers must come
  within 30 s and 1 MB (414, 431 or 408 otherwise), checked as they arrive; a body must average 16 KB/s after its first 20 s
  (408), and one person's requests may be sending at most 8 bodies at once (429). A connection idle for 30 s is closed. A
  body refused unread is thrown away by its connection, not the thread that answered it. The HTTP server is now tiny_http_dh
  0.12.4, the maintained fork of tiny_http, with a patch of ours, in `vendor/tiny_http`.
- **A request whose body is framed two ways is refused** (400, and the connection closed): a `Transfer-Encoding` other than
  `chunked` alone, or one with a `Content-Length`. tiny_http took any `Transfer-Encoding` for chunked, so behind a proxy that
  framed the body by its length a request could be hidden in another's body and answered without the proxy seeing it (request
  smuggling, CVE-2026-66752; fixed in tiny_http_dh).
- **`days` in a grant is 1 to 36,525** (`POST /api/assignments`); more, or a value that isn't a whole number, is refused.
  Before, a huge value overflowed into a grant that ended within a day, and a value that wasn't a number gave the area for good.
- **Answers on a team server name files relative to the builder's workspace:** the check and export reports' `module` and
  `installed_module` read `exports/...` or `nwn/modules/...`, and errors have the server's folders taken out. An upload import's
  `source` is `<file>:<area>` (on your own machine too).
- **`/api/preview-file` and `/api/preview-icon` answer 502 when the review service fails**, and 404 only when it has no such
  file. A preview is served as the type its name says, never the one the service sent.
- **The self-host image builds the editor of the engine's own version** (`WEB_REF`, default `v` and the version).

**New:**

- **Stable entrance ids.** Each entrance keeps its own id, and its door's tag is `<area>_ent<id>`, so taking one entrance out no
  longer renames the doors of the others. Areas saved before keep every door's tag. The export's header keeps the next id
  (`entranceNextId`), and an export that gives a new entrance the id of one taken out is refused.
- **An entrance taken out takes its door with it.** The next export removes that door from the installed module and lists its
  tag in the report (`updated.doors_removed`). Doors placed by hand in the toolset stay.
- **A blueprint's own settings for the editor:** `GET /api/blueprint-fields?kind=<kind>&resref=<resref>` answers the settings
  the blueprint has (on/off as `1` or `0`; one it doesn't have is left out), or 404.
- **Security headers on every answer:** the editor's Content-Security-Policy (read from its `index.html`) with
  `frame-ancestors 'none'`, `X-Frame-Options: DENY` and `X-Content-Type-Options: nosniff`. `Caddyfile.example` gives Caddy's
  own answers the same without replacing the engine's (docs/TEAM-SERVER.md, "Requests from other sites").
- **A new area never replaces another without asking.** The first save of a new area (`/api/save?new=1`) is answered 409 when
  the workspace already has an area of that name, unless `&replace=1`, which keeps the old copy as
  `<name>.json.replaced-<seconds>`.
- **Two tabs on one area no longer save over each other.** `GET /api/area` answers the working copy's version
  (`X-Landscaper-Version`), a save answers the new one, and a save that sends the version it started from (`&base=`) is answered
  409 (`"moved": true`, with when the other copy was saved) when the area was saved from elsewhere since. Areas saved before
  `created` ids are covered too. `&replace=1` keeps the other copy as `<name>.json.replaced-<seconds>`.
- **The read-only view is held by the engine:** while the `ls_as` cookie names another workspace, everything but reads, `POST
  /api/view-as` and `POST /api/check` is answered 403, whatever sends it. Before, such a request worked in the admin's own
  workspace.
- **A builder can delete an area** (`DELETE /api/area?name=<name>&base=<version>`, the editor's File, Delete area). Its working
  copy and import are set aside in `deleted/<name>-<seconds>/` for an admin to bring back (docs/TEAM-SERVER.md, "Deleted
  areas"); its last export, its build folder and the copy before its last save are removed; the installed module, its hak and
  any assignment stay. The name is free again and no longer counts towards the 100 areas. It takes the area's lock as a save
  does, and is answered 409 when the area was saved since the version the editor holds (`"moved": true`, as a save), or while
  another area uses its import (`used_by`); 404 when there is no such area. On a team server it works in the builder's own
  workspace only, never in the read-only view, refuses an area whose assignment has ended (403), and keeps the newest 3
  deleted copies of a name, which count towards the 5 GB.
- **The export's `palette`, `water`, `entrances` and `atmosphere` go in its body's JSON**, beside the objects, not in its query
  string, which keeps the area's name and its simple settings (`tiles`, `tilesY`, `shadow`, `module`, `kind`, `roof`,
  `clearance`). An export or check that still sends one in the query string (an editor older than this engine) is answered 400
  and told to reload the page. The editor of the same release sends the new form.
- **A re-import takes the area's lock** as a save does: another tab's save at that moment was moved aside unseen, or put the old
  area back over the import.
- **The review service's last area list is kept on disk** (`review-areas.json` in the data folder) and read at start, so a
  restart while the service is down no longer stops builders creating, importing and exporting areas (docs/TEAM-SERVER.md,
  "While the review service is down").
- **Releases** tag the engine and the editor with the same `vX.Y.Z`, and a test keeps the self-host image's `WEB_REF` in step.

**Quicker and lighter:**

- Exports draw the tiles' shadow maps on several threads, as the baked textures are: a 32 by 32 export took 38 s and now
  takes 15 s on 12 threads, with the same hak.
- A painted export holds each baked texture once, not twice (about 170 MB less at 32 by 32), and an import no longer holds the
  whole area's picture (1.45 GB at its peak for 16 by 15 tiles, now 0.84 GB, and half the time).
- An export no longer reads the area's hak into memory to put it back if it fails: it keeps it under a second name instead.
- The area list and the links (`/api/areas`, `/api/links`) read only a few fields of each saved area, not its heights: about
  seven times quicker with 40 areas of 32 by 32 tiles.

**Fixed:**

- An import is refused (409, the same answer as a save's) when the workspace has a working copy of that name. Before, the
  editor then opened the old copy, and its next export took in the import's objects.
- Revoking an area removes only the imports no other assignment of the builder still covers: revoking `bay1` from someone who
  also holds `*` keeps their import of it, and a revoke that ends nothing removes nothing. Before, `area=*` removed every
  import of a module area in the workspace, whatever the builder still held.
- A slow or hung review service no longer makes requests wait in turn: one request fetches the area list, references or hak
  list (15 s timeout, was 30 s) while the others use the copy there was, and a failure is kept 30 seconds instead of being
  retried by every request. With no area list at all, a new area's name is refused ("the module's area list isn't available")
  instead of let through unchecked, and `/api/import-sources` answers 503 instead of an empty list.
- Whether a refusal is logged as `denied`, and whether a missing blueprint or script counts as "none", no longer depend on the
  wording of a message.
- `serve` kept every area plan it had made, so a team server grew by one or more megabytes with each Check and export as people
  edited. It now keeps only the current area's.
- A failed export changes nothing: the module is replaced in one step (the one before is kept as `<module>.mod.bak`), and the
  export's own files and hak are put back. Before, the next export could lose changes to light, fog and settings.
- A failed re-import keeps the earlier import, instead of leaving the area with no kept original.
- One request could stop the engine, without signing in: a `Content-Length` of 100 TB on any request whose body wasn't read
  (one the gate refused, say) made it abort, unable to allocate a buffer of that size to throw the body away.
- A builder could read another builder's blueprints and conversations: the `from` of `POST /api/new-blueprint` and
  `POST /api/dialog`, and the `resref` of `GET /api/dialog?any=1`, took a path. They take a resref only now.
- 32 requests whose bodies stopped arriving held every answer thread of a team server, and a request line of hundreds of MB was
  kept in memory before the gate refused it. (See "A slow request is cut off" above.)
- A preview whose type the review service sent wrong could open as a page on the editor's origin; a type no header can hold
  answered 500, and a file over 64 MB was cut short and kept by the browser for a year. All three are refused now (502).
- Saves of one area take turns, and the area's file is replaced in one step: overlapping saves on a team server could leave only
  the `.bak`.
- The area's hak, the shared hak, the texture library's catalogue and the installed module are written in one step, so a crash
  or a full disk can't leave a cut-off file (a cut-off catalogue used to fail every export on a team server).
- A builder's own blueprint is never shared through the cache with another builder who asks for the same resref.
- An area imported into a folder of its own (`landscaper import <source> <name> <dir>`) now exports from there.
- Uploads are written to disk as they arrive instead of being held in memory, each in a part file of its own.
- `publish-module` sends the group the area's files go in as `kind`, instead of always `core`.
- Error answers and log lines no longer show a service's address or a Discord webhook's token. Discord notices are at most one
  of each kind per person every ten minutes, successful imports included.
- `%XX` in a request is decoded only when both characters are hex digits.
- `textures add` and `textures build` explain their arguments in `--help`.
- An admin's activity log (`GET /api/audit`) skipped February's events from 1 to 3 March: "last month" was taken as 31 days
  back, which is January then. It now reads this calendar month and the one before.

**Other:**

- `src/pathnodes.json`, the measured path node layouts, is under CC0-1.0.
- `GET /api/scripts` no longer answers `canWrite`; the editor stopped reading it.
- The self-host image checks the neverwinter.nim download (`NWN_NIM_SHA256`) before unpacking `nwn_gff`.
- New tests, some needing the game's files: the export, re-export and import cycle, an import into a folder of its own,
  entrance doors, and packages in both module layouts (README, "Development").
