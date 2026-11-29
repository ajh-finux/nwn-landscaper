<!-- markdownlint-disable-file MD041 -->
- **Walkmeshes have fewer faces where the ground is plain.** Each tile's walkmesh (its `.wok` and the copy in its model) kept
  every face the plan cut it into, 184 on a flat meadow tile. The export now merges them where the walkmesh stays within 1 cm of
  the plan's, keeping every vertex on the tile's border (so neighbours meet) and every boundary between surfaces (walk sounds,
  water, not walkable). The grassland showcase's walkmeshes went from 195 faces a tile to 93, its `.wok` files from 5.9 MB to
  2.8 MB and its hak from 69.0 MB to 61.9 MB. Route checks run on the plan as before and are unchanged. `LS_FULL_WALKMESH=1`
  exports the plan's walkmesh, to compare.
