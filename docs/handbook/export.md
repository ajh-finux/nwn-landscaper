# Export

**Export to NWN** builds the area into the game: its hak into your user folder's `hak/`, its module into `modules/`. Open the
module in the toolset or the game.

## Export an area

1. Click **Export to NWN** in the toolbar. The [Export settings](#export-settings) dialog opens; press **Export** (or `Enter`).
2. The export builds the tiles, the hak and the module, then checks paths: it sends the game's pathfinding along random routes
   over the area.
3. Read the result in the report, and on the map with **Markers** (`M`) on: they start hidden.
   - **Red markers:** a route is blocked: it stops short, and shorter clicks don't get there either. Open up the ground between
     the two ends.
   - **Orange markers:** a tile whose walkable ground is too winding for the game's search within a tile. Straighten or widen the
     passage.

## Export settings

**Export to NWN** opens the **Export settings** dialog each time. It holds every choice that changes what the export builds,
each with what it costs in the open area under it. The area keeps your choices, so `Enter` exports again as last time; `Esc`
closes the dialog without exporting. For a canvas, the dialog's choices are its every piece's.

![The Export settings dialog on the grassland showcase](../assets/handbook/export-settings.webp)

- **Ground where textures meet**: **Blended** (the default) or Baked ([below](#ground-where-textures-meet)).
- **Smaller download**: the ground pictures encoded so players download less ([below](#a-smaller-download)).
- **Scenery past the edge**: **Build it** (the default) draws the band round the area in the game
  ([Past the edge in the game](#past-the-edge-in-the-game)); **None** leaves it out. In a forest it is about a quarter of the hak
  (the trees within 25 m of the edge, the cards and the ground). Caves and interiors have none either way. An
  imported area offers **Keep the original border** (its default): past the tiles along its edge the game draws the original
  tileset's own border, its hills and trees, as in the original area, for a few KB of hak
  ([An imported area's border](#an-imported-areas-border)); **Rebuild the edge scenery** builds the band instead, so the tiles
  along the edge are built again to draw it (the untouched Lake Dantuc: 25.9 MB of hak against 2.0 MB); **None** shows nothing
  past the edge but the fog colour.
- **Imported tiles** (an imported area only): **Keep untouched tiles** (the default) leaves every tile you didn't change as the
  original tileset's own ([An imported area's tiles](#an-imported-areas-tiles)); **Rebuild every tile** builds them all again,
  as the Landscaper's own. Kept, the untouched Lake Dantuc adds 2.3 MB to the hak; rebuilt, about 53 MB.
- **Ground picture size**: each baked tile's ground picture, **512 px** for its 10 m (the default), **256 px** (a quarter of the
  pictures' size in the hak, and softer) or **1024 px** (sharper up close, four times their size). Blended ground has few baked
  pictures, so it changes little there.
- **Trees as placeables**: **On** (the default) writes the trees as placeables; **Off** bakes them into the tiles
  ([below](#trees-as-placeables)).
- **Deep water**: **Closed** (the default) keeps creatures out of water deeper than they wade; **Walkable (lake bed)** and
  **Swim depth** are for a module that scripts swimming ([below](#walkable-deep-water)).

The estimates come from the open area: its tiles, the tiles that mix textures, the objects past the edge, and an import's
kept tiles as the last path check counted them. They say "about", and name the area a number was measured on. Under them,
once the area has been exported, are the last export's hak size and how long it took, from its report. The report says what
each setting was, and names any [debugging switch](../DEBUGGING.md) that overrode it.

The light, the fog, the sky, the shadows' strength and the grass stay in [Sky & fog](atmosphere.md): they change how the area
looks, not what the export builds.

### Ground where textures meet

**Ground where textures meet** chooses how the game draws a tile painted with more than one texture. Its note says how many
tiles mix textures in the open area and what each way costs there.

- **Blended** (the default): the game mixes the library textures as it draws, from a small map a tile (12 KB for two or three
  textures, 16 KB for four, up to 32 KB for more). The grassland showcase's hak is 22 MB instead of 49 MB and its export five
  times faster, the edge scenery's pictures shrink the same way, and up close the ground is as sharp as a tile of one texture.
  It is slower to draw where textures meet: on a GTX 1050 or a laptop's Intel Iris Plus, about a tenth to a third fewer frames
  there. Players with an older or slower graphics card feel it first.
- **Baked**: the export draws each such tile into a picture of its own, 512 pixels for its 10 m. Each picture adds about
  171 KB to the area's hak, and drawing them is most of a big export's time. Up close the ground is soft: a pixel covers 2 cm.
  Choose it when frame rate matters more than the hak's size.

Either way looks alike from the play camera. Blended, the texture a tile shows least can look a little softer than the rest on
ground seen at a slant, a few tiles off. A tile with an imported area's ground or a decal stays baked, as does one of more
than eight textures. The editor's 3D view draws mixed ground at full detail, as blended ground is, so it shows baked ground
sharper up close than the game will. The export's report says which way it drew the ground and how big the hak came out.

### A smaller download

**Smaller download** encodes the area's baked ground pictures, its tiles' and those past the edge, so they compress better. The
hak stays the same size, but players download less of it: on the grassland showcase a tenth less through NWSync (32.3 MB
instead of 35.8 MB), on the canyon 7 % less. The export takes a sixth more processor time, and the ground is a little softer up
close. Shadow maps are left as they are, as their pixels are stretched far enough for the change to show. It is off unless you
turn it on; the report says when it was on.

### Trees as placeables

A baked tree is copied into every tile it stands over, each copy a few dozen KB of hak. **Trees as placeables** writes the area's trees into
its area file as placeables instead: the game draws each from its own model, so it costs about 2.4 KB of module and nothing in the hak but 4
KB of materials an area. A tree here is any object standing more than 4 m tall (the height at which a baked crown starts to fade); bushes,
ferns, weeds and rocks stay baked and merged into the tiles. Each tree stands where it did, at its bearing and size, still casts its shadow
onto the ground and onto the baked objects round it, and still blocks walking. With blended ground, the vale showcase's hak goes from 53.3
to 29.1 MB, the forest's from 267.6 to 188.4 MB, the grassland's from 27.5 to 22.6 MB; the snowy pass's 45 pines save 0.4 MB. Trees past the
edge stay baked or cards, as a placeable can't stand outside the area, and an object you set as a placeable in Place is written as before.

The game draws a placeable tree from its own model, so the export can't darken its vertices as it does a baked tree's. Each
tree's placeable carries its shade instead: the shade at its foot and at its top, worked out as for a baked tree (other crowns
over it, a cliff's shadow), set as a material parameter in the area file and read by a small material named after each tree
texture. It costs about 0.6 KB of module a tree and 4 KB of hak; no model is copied. On the vale showcase, a shaded tree comes out
within 3 levels of brightness (of 255) of the baked one, where unshaded it was 6 to 19 lighter. The game reads a placeable's
material only for one it sends from the server, so these trees are not static: they are sent to the whole area at once, and
unlike a baked crown they aren't cut away between the camera and the player. Each tree is a few draws of its own, where a baked
tile draws all its trees of one texture at once, so a dense forest draws slower: on a GTX 1050, the forest showcase drew about
16% slower than baked (80 to 67 frames a second), while the vale and the grassland drew as fast. It is on unless you turn it off.

### Walkable deep water

**Deep water: Walkable (lake bed)** and **Swim depth** are for a module that scripts swimming. Such a script tells deep
water from the shallows by the walkmesh surface under the creature (`GetSurfaceMaterial`), so the water deeper than 0.5 m keeps
the game's deep-water surface (row 17 of `surfacemat.2da`), but the Landscaper treats it as walked ground: the tile walkmeshes
keep it as ground creatures stand on, the path nodes and the path check route through it, and a canvas's crossings may cross
it. The water looks the same.

The game itself walks a surface only where `surfacemat.2da` says so, and its own table says deep water isn't walkable. The
module must change that: in its own `surfacemat.2da`, set row 17's `Walk` to `1`. The Landscaper never writes a
`surfacemat.2da`, as one in its hak would override the module's. If the module doesn't, creatures still won't enter the deep
water, but the path nodes say they can, so the game may plan a route across the water that a creature then can't follow. Tiles an import
keeps as the original tileset's walk as that tileset made them.

**Surface row** (beside the choice, for Walkable and Swim depth): the `surfacemat.2da` row walked deep water is written with,
17 (deep water) unless you set another, a whole number from 0 to 255. Many modules use row 17 for chasms, pits or lava too, so
they can't make it walkable; give walked deep water a row of the module's own instead (`"deep_water_surface": 24` in the
area's `export`), and make that row walkable. Its swimming scripts then look for that row. Steep ground under the water, which
nothing walks, stays row 17.

Which to pick:

- **Walkable (lake bed)**: creatures walk the bottom of the water, however deep: for wading or walking under water, or a swim
  animation drawn at the feet.
- **Swim depth**: the walkmesh over deep water lies 0.9 m under the surface, or on the bed where that is higher. Swim
  animations hold the body about 0.6 to 0.7 m over the ground a creature stands on, so on the bed a swimmer is under the water;
  at swim depth its head and shoulders are out. Only the walkmesh is raised: the ground you see and the water stay as they are.
  It rises from the bed where the water gets deeper than 0.9 m, as a slope with no step, and a step between two water levels
  (a weir, a terraced river) becomes a slope, a wall where the levels are more than about 0.75 m apart. A bridge's deck stays
  over it, with less headroom under it than over the bed; a walkable object lower than the swim surface sinks under it.
  Only the walkmesh at swim depth, 0.8 m or more under the water, takes the deep-water surface row; the slope up to the shore,
  over deep water but shallower than that, keeps the wading surface (row 6), so a swim script never swims a creature that
  would stick out of the water. Creatures walk both.

Either way, the module must make the surface row (17 unless you chose another) walkable in its own `surfacemat.2da`, as above.

Closed, the export is the same as before the setting came, and so is Walkable.

## How long it takes

As the tiles start, the report box says how long the export should take and how many tiles a past export already made, for
example **About 3 min · 40 of 256 tiles already cached**. A bar follows it, with the step it is at and the time left:
**Building the tiles: 120 of 256 · about 1 min 20 s left**, then writing the hak, checking the routes and installing the
module.

- **What the estimate counts:** each tile's ground to bake and shadows to draw, unless an export kept them from before (an
  area exported again mostly has the same ground), the placed objects' triangles, and the threads the export works on.
- **This machine's speed:** each export measures how long those took here and keeps it for the next estimate
  (`export-speed.json` in the data folder). The first export on a machine goes by the Landscaper's own measurements, so its
  estimate can be a third out either way; the time left comes closer as the tiles finish.
- **Cancel export** stops it at the next tile. Nothing changes: the last export's module and hak stay as they were. The page
  in a browser has no **Cancel**, as its engine can't be reached until the export ends, and counts one thread.

A module already there takes only the new tiles. The module before is kept as `<module>.mod.bak`, and a failed export leaves the
module and the hak as they were. `report.json`, beside the module, holds the whole report.

![Check paths on a wooded valley: every route gets there, and orange markers show the tiles too winding](../assets/handbook/export.webp)

## Routes too long for one click

The game's route search gives up when the way is about 20 tiles (200 m) longer than going straight there, so in a long descent
one click from one end to the other walks a few metres and stops. Two or three shorter clicks get there. The path check tries
those shorter clicks for each route that stops: when they get there, the route counts as working, too long for one click. It is
not blocked and has no marker; the report says how many there are and how many clicks they take.

![Check paths on the sample descending cave: all 400 routes work, 105 of them in 2 or 3 shorter clicks](../assets/handbook/long-routes.webp)

## Check without exporting

- **Check paths** runs the path check with nothing exported.
- **The paths button** checks paths after each edit and says how it went: **Paths…** while it checks, **Paths OK** (green),
  every route gets there; **N spots** (orange), every route gets there but some tiles are too winding or a passage is closed;
  **N blocked** (red), routes that don't get there. Its tooltip counts the routes too long for one click. Click it to turn the
  check after each edit off (**Paths off**) or on.
- **Markers** (`M`) shows or hides the markers; the checks go on. They start hidden, and the browser remembers your choice.

## What stops an export

A thing or entrance more than 10 m outside the area, an object past the band, an object scaled outside 0.1 to 5, or an entrance
wider or deeper than the area stops the export, with a message naming it. Move it or take it out, and export again.

## Past the edge in the game

The game draws scenery for 50 m past an area's edge. An outdoor area's export builds that scenery from
[the band round the area](terrain.md#the-band-round-the-area): its ground, its paint and its water, as you shaped them, fading
into the area's fog colour from 25 m out. Trees standing past the edge are drawn there too: their own models within 25 m of
the edge, and farther out as cards, two crossed pictures of the tree ([Scatter and Place](scatter.md#past-the-edge) put them
there). They cast their shade and block nothing. Nothing past the edge is walked, and the path check sends no route there. The
report counts the objects on the band: scenery past the edge, not objects outside the area. Caves and interiors have no band, so
their export draws nothing past the edge.

## What goes into the game

- `<area>.hak`: the area's own tiles (an import's changed ones only), with the scenery, shadows and particles baked in, and
  the ground where textures meet as the area draws it ([baked or blended](#ground-where-textures-meet)); the
  report says which, and the hak's size.
- `ls_textures.hak`: the texture library's textures the area paints with, shared by every area.
- `ls_skies.hak`: the installed sky packs' skies, when there are any.
- the module, with the area, its doors, its things and the blueprints, conversations and scripts it uses.

### An imported area's tiles

An imported area's export keeps every tile you left as it was as the original tileset's own tile (its model, walkmesh, path
node, minimap and lights, at its own rotation and height), so it looks and walks exactly as before and adds nothing to the hak.
Only the tiles you changed are built again, and the path check plans them to meet the kept ones. A tile counts as changed when
anything the export builds it from changed on it or within a sample of its edge: its ground's height, its paint, its water, a
chasm, its light colours, or a baked object or particle placement within 5 m of it. The export says how many tiles it kept, for
example **original tiles: 137 kept as the wsf10 tileset's own, 3 rebuilt**.

Every tile is built again when you change something that changes how all of them are drawn: the
[ground where textures meet](#ground-where-textures-meet), **Rebuild every tile** in the
[Export settings](#export-settings), the water's look, the shadows' strength, or a cave's
settings. Light, fog and sky don't: the game draws them on the original tiles too. The rebuilt tiles have no baked shadows
unless the area sets their strength (which rebuilds every tile), as the original tiles have none: one with them stands out as
a darker square among them. The [band](terrain.md#the-band-round-the-area) round an import stays out of
its export while it is as the import left it, so nothing is built past the edge and the tiles along the edge stay the original's.
Sculpt or paint the band, or place something on it, and the export builds the scenery past the edge, which the tiles along the
edge draw, so those are built again (unless **Scenery past the edge** is **None**). An import made before this version keeps
nothing: import it again to keep its tiles.

Some original tiles are always built again: one with no model, one whose path node the game has no layout for (the rural
tileset's stream tiles, `T`), and the tiles of a group drawn by one model (a two by two tower), when any of them changes. The
module lists the original area's haks, which hold the kept tiles; the editor needs them too (its hak list, or the module's), or
the tiles they hold are built again and the export says so.

### An imported area's border

The game draws a ring of models 50 m deep round an area, picked from the tileset's edge table by the tiles along the edge. With
**Keep the original border**, an imported area's export names the original tiles' own keys for the tiles along its edge and adds
the original tileset's edge table (from the module's haks first, then the game) to its own, so the game draws the same hills,
trees and cliffs past the edge as it did round the original area, from the original tileset's own models: the hak gains only the
table, about 1 KB for the rural tileset and 12 KB for Layonara's summer forest.

A tile along the edge you change is built again; past it the export draws the Landscaper's scenery (the edge's ground carried
outward), or keeps the original border when the tile's outer side, its heights, paint and water along the edge, is as the
import found it. Shaping the band, or placing something on it, builds the band past the whole edge instead, as **Rebuild the edge
scenery** does. An import made before this version has no record of its border: the Landscaper's scenery goes past its edge;
import it again to keep the original's.

Each entrance's door is tagged `<area>_ent<id>`. On a re-export, the door of an entrance you took out is removed and listed in
the report; doors placed by hand stay.
