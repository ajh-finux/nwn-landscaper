<!-- markdownlint-disable-file MD041 -->
- **Trees as placeables are shaded as baked trees**: a tree under other crowns or in a cliff's shadow comes out as dark as it
  would baked, not lit by the game alone. Each tree's placeable carries its shade (at its foot and its top) as a material
  parameter in the area file, read by a small material named after each tree texture; no model is copied. The trees are no
  longer static, so the game can read it, and are seen across the whole area. It costs about 0.6 KB of module a tree and 4 KB of
  hak ([Trees as placeables](../docs/handbook/export.md#trees-as-placeables)). `LS_UNSHADED_TREES` writes them as before
  ([Debugging switches](../docs/DEBUGGING.md)).
