<!-- markdownlint-disable-file MD041 -->
- **Tile models draw plain ground with fewer triangles.** A tile's ground was a grid of 800 triangles, flat meadow or not. The
  export now merges them where the ground stays within 1 cm and its light within 1 degree of the grid, keeping every vertex on
  the tile's border and beside steep, void or cut faces, and each face's texture side and grass. The grassland showcase's ground
  went from 204,800 triangles to 28,066 and its hak from 83.9 MB to 73.4 MB; the forest's from 200,971 to 135,449. Walkmeshes
  and route checks are unchanged. `LS_FULL_GROUND=1` exports the whole grid, to compare.
