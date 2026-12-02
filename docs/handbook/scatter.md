# Scatter and Place

Scenery from the game's models: trees, rocks, bushes, ruins. What you put down is baked into the tiles, so it casts baked shadows
and costs the game no objects.

To see the ground under a forest while you sculpt or paint, untick **Show > Scenery (Place and Scatter)**: the view hides it,
but Place, Scatter and Things still show it, and the area and its export keep it.

## Scatter

**Scatter** (`9`) paints models over the ground.

1. Click models in the panel to add them to the mix; click one again to take it out.
2. Set **Density**, and the **Smallest** and **Largest** size.
3. With two models or more, the list under the sliders gives each a **share**: how often it is picked against the others. 5 for
   willows and 20 for birches makes one willow in five; the percentage beside each says what it comes to. A share of 0 leaves
   the model out without taking it from the mix, and × takes it out.
4. Drag over the ground to scatter. Shift-drag erases.

- **Blocks walking:** creatures walk round what you scatter.
- **Not on steep ground or water:** keeps trees off cliffs and out of lakes.

![Trees scattered round a lake](../assets/handbook/scatter.webp)

## Place

**Place** (`8`) puts one model down where you click; drag to turn it. Shift-click one to remove it. **Size**, **Random turn** and
**Blocks walking** apply to the next one, and so does the mode:

- **Bake into terrain:** scenery, part of the tiles, with baked shadows.
- **Placeable:** a real placeable from the model, to use, open or script in the toolset.

- **Walkable top** (baked only): creatures walk on the model's top instead of round it. See [Walkable tops](#walkable-tops).

Click a placed model to select it, then:

| Key | Does |
| --- | --- |
| `G` | move (then `X` or `Y` locks an axis) |
| `R` | turn |
| `S` | size |
| `Q`, `E` | turn 15 degrees |
| `Delete` | remove |
| `Esc` | deselect, or cancel a move |

After `G`, `R` or `S`, move the mouse and click, or type a number for an exact value. Ctrl snaps. You can also drag the handles
on the model: the arrows move it, the ring turns it, the corner box sizes it.

## Walkable tops

A real placeable in NWN can only stand in the way: nothing walks on it. Tick **Walkable top** before placing a model (or
with it selected) and its top goes into the ground the game walks on: stairs, ramps, bridges, platforms and flat rocks become
places to stand. Pick what it sounds like underfoot from the list under it (stone, wood, dirt and so on).

- **One surface a point.** Where the top covers the ground, the top is walked, never the ground under it: you can't walk
  under a bridge you made walkable. A bridge over water or a chasm carries you across.
- **It must join the ground to be reached.** Stairs and ramps climb from the ground. A top that rises more than a step from the
  ground beside it (a rock with a 1 m lip, a block) is ground of its own that nothing reaches.
- **Make walkways wide.** A railing or an edge takes about half a metre of the top, and the game's pathfinding needs room:
  keep bridges, stairs and ramps at least 4 m across. The route check (**Check paths**) says when one is too narrow or too
  winding.
- Only the model's art counts, not its walkmesh, so a top that looks walkable is walked as it looks.

## Your module's haks

Place and Scatter offer the game's own models until the Landscaper knows your module's haks. Tell it once, and they offer the
haks' placeables too; an export bakes and draws them, and lists the haks in the module it builds.

1. Choose **Area > Module haks…**.
2. Click **Use a module's haks…** and pick your module: the list fills with its haks, in its order. Or type their names, one a
   line, the highest first, as the toolset's hak list has them.
3. Click **Save**. The editor reloads with the haks' placeables; nothing restarts.

The haks must be in your user folder's `hak` (or the game's `data/hk`): the dialog names those it can't find. The list is kept in
`settings.json` in [the data folder](first-start.md#where-your-work-is). On a team server the team's module gives the haks, so the
item isn't there; if `LANDSCAPER_HAKS` or `--haks` is set, it wins, and the dialog says so.

## Past the edge

Scatter and Place work on [the band round the area](terrain.md#the-band-round-the-area) too: drag or click past the edge. What
stands there is scenery the game draws beyond the area, its own model within 25 m of the edge and a card (two crossed pictures)
farther out. It casts its shade and never blocks walking. On the band, *Not on steep ground or water* reads the band's slopes and
water, and Shift-drag erases there as inside.

- **Carry the scenery outward** (in the Scatter panel) fills the band with scenery like what stands within 25 m of the area's
  edge: the same models, in about the same density and mix, sized a little apart and turned at random, on dry ground no steeper
  than walkable, thinning a little towards the band's outer rim. A forest's edge goes on as forest and a clearing stays bare.
  Press it again and it tops the band up rather than doubling it. One undo takes it all back.
- **Place** keeps baked scenery within the band's outer edge. A **Placeable** stays inside the area: the game has no objects
  past its edge, so the editor says so and keeps it at the edge.
- Opening an area never adds anything to its band: only these tools do.

!!! tip "Scenery or a placeable"
    Place puts down scenery from a model. For a placeable with settings (a chest that holds items, a lever with a script), use
    [Things](things.md), which places one from its blueprint.

## In the toolset

Baked trees fade their crowns, as the stock forest tiles' trees do: on a model taller than 4 m, what stands more than 4 m above its
base fades, cut flat, and the trunk stays. In the game the crowns fade out about the player. In the toolset, turn on Fade Geometry
to hide them and work on the ground underneath, between the trunks. Bushes, boulders and rocks stay solid.
