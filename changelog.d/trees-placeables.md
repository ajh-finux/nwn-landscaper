<!-- markdownlint-disable-file MD041 -->
- **Trees as placeables**, an export setting (`"export": { "trees": "placeables" }`, off by default): the area's trees, any
  object over 4 m tall, are written as static placeables the game draws from its own model, instead of being copied into every
  tile they stand over. They keep their place, bearing and size, their baked shadows on the ground and on baked objects, and
  their walking footprint; bushes, ferns, rocks and the trees past the edge stay baked. The vale showcase's hak goes from 81.9
  to 57.7 MB, the forest's from 301.4 to 222.2 MB ([Trees as placeables](../docs/handbook/export.md#trees-as-placeables)).
  `LS_TREE_PLACEABLES=1` or `0` overrides the area's choice ([Debugging switches](../docs/DEBUGGING.md)).
