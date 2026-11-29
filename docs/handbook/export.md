# Export

**Export to NWN** builds the area into the game: its hak into your user folder's `hak/`, its module into `modules/`. Open the
module in the toolset or the game.

## Export an area

1. Click **Export to NWN** in the toolbar.
2. The export builds the tiles, the hak and the module, then checks paths: it sends the game's pathfinding along random routes
   over the area.
3. Read the result in the report, and on the map with **Markers** (`M`) on: they start hidden.
   - **Red markers:** a route is blocked: it stops short, and shorter clicks don't get there either. Open up the ground between
     the two ends.
   - **Orange markers:** a tile whose walkable ground is too winding for the game's search within a tile. Straighten or widen the
     passage.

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
- **Live** checks paths after each edit, and its button says how it went: **Paths OK** (green), every route gets there;
  **N spots** (orange), every route gets there but some tiles are too winding or a passage is closed; **N blocked** (red), routes
  that don't get there. Its tooltip counts the routes too long for one click. Click it to turn the live check off or on.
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
  the ground where textures meet as the area draws it ([baked or blended](atmosphere.md#ground-where-textures-meet)); the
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
[ground where textures meet](atmosphere.md#ground-where-textures-meet), the water's look, the shadows' strength, or a cave's
settings. Light, fog and sky don't: the game draws them on the original tiles too. The rebuilt tiles have no baked shadows
unless the area sets their strength (which rebuilds every tile), as the original tiles have none: one with them stands out as
a darker square among them. The band round the area is drawn by the
tiles along its edge, so giving an import a band rebuilds those. An import made before this version keeps nothing: import it
again to keep its tiles.

Some original tiles are always built again: one with no model, one whose path node the game has no layout for (the rural
tileset's stream tiles, `T`), and the tiles of a group drawn by one model (a two by two tower), when any of them changes. The
module lists the original area's haks, which hold the kept tiles; the editor needs them too (its hak list, or the module's), or
the tiles they hold are built again and the export says so.

Each entrance's door is tagged `<area>_ent<id>`. On a re-export, the door of an entrance you took out is removed and listed in
the report; doors placed by hand stay.

## A smaller download

**Smaller download** in the **Sky & fog** panel (under **Ground**) encodes the area's baked ground pictures, its tiles' and
those past the edge, so they compress better. The hak stays the same size, but players download less of it: on the grassland
showcase a tenth less through NWSync (32.3 MB instead of 35.8 MB), on the canyon 7 % less. The export takes a sixth more
processor time, and the ground is a little softer up close. Shadow maps are left as they are, as their pixels are stretched
far enough for the change to show. It is off unless you turn it on; the report says when it was on.
