<!-- markdownlint-disable-file MD041 -->
- **Fixed: an export without baked shadows could crash the game.** With [Baked shadows](../docs/handbook/light.md#shadows) at
  0, as an imported area keeping its original tiles has by default, a tile with ground in a library texture or a slope steep
  enough to draw as rock stopped the game while it loaded the module. It loads now.
- **Fixed: no scenery past a turned original tile.** An imported area's original tiles along its edge show the scenery past the
  edge beside them when they stand turned in the area; before, the game drew only sky there.
