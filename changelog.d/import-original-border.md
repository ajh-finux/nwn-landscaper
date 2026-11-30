<!-- markdownlint-disable-file MD041 -->
- **An imported area keeps its original border.** Past its edge the game draws the original tileset's own hills, trees and
  cliffs, as round the original area, instead of a flat plane: the export names the original tiles' edge keys for the tiles
  along the edge and adds the original tileset's edge table (from the module's haks, then the game) to its own, a few KB of
  hak. A tile along the edge you change gets the Landscaper's scenery past it, or keeps the original border when its outer side
  is unchanged; where that scenery meets the original border, a wall closes the gap a raised or lowered edge left. **Scenery
  past the edge** in the Export settings offers **Keep the original border** (an import's default), **Rebuild the edge
  scenery** (the band built, the tiles along the edge rebuilt to draw it) and **None**
  ([An imported area's border](../docs/handbook/export.md#an-imported-areas-border)). Re-import an area to get this.
