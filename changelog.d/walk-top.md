<!-- markdownlint-disable-file MD041 -->
- **Walk on top of baked objects.** A baked object with `"walkTop": true` puts its model's top into the tile walkmesh, so
  stairs, ramps, bridges, platforms and flat rocks you place become ground creatures walk on, with a walk sound of their own
  (`"walkSurface"`: stone by default, or wood, dirt, grass, carpet, metal, sand, snow). Where its top covers the ground, the top
  is walked (one surface a point, as NWN's walkmeshes have), over water and chasms too. Stairs join the ground as a ramp; a top
  that rises more than about a riser over a stride (a rock's 1 m lip, a bridge's side) is a wall. The route check walks it as
  the game does. Off by default: an area without it exports byte for byte as before
  ([Scatter and Place](../docs/handbook/scatter.md#walkable-tops)).
