<!-- markdownlint-disable-file MD041 -->
- **An imported area keeps the tiles you didn't change.** They stay the original tileset's own tiles in the export (stock or a
  hak's), placed, lit and walked as before, and cost nothing in the area's hak; only the changed tiles are built again, planned
  to meet them ([An imported area's tiles](../docs/handbook/export.md#an-imported-areas-tiles)). An untouched import of Lake
  Dantuc (wsf10, 14 x 10) exports a 2.3 MB hak instead of 57 MB, from the editor or the command line. The band round an import
  stays out of its export until you shape it or place something on it: then the tiles along the edge are built again to draw
  it. Re-import an area to get this: older imports rebuild every tile as before. `LS_REBUILD_ALL` rebuilds every tile
  ([DEBUGGING.md](../docs/DEBUGGING.md)).
