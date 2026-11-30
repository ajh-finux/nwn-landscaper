<!-- markdownlint-disable-file MD041 -->
- **Trees as placeables is the default.** An area that never chose now writes its trees as shaded placeables rather than
  baking them into every tile they stand over: the vale showcase's hak goes from 53 to 29 MB. On a GTX 1050 the vale and the
  grassland drew as fast as baked, and the dense forest about 16% slower (80 to 67 frames a second)
  ([Trees as placeables](../docs/handbook/export.md#trees-as-placeables)). `"trees": "baked"` in the area's `export`, or
  `LS_TREE_PLACEABLES=0`, bakes them as before.
