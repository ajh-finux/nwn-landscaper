<!-- markdownlint-disable-file MD041 -->
- **Deep water at swim depth.** The Export settings' **Deep water: Swim depth** (`"deep_water": "swim"`) lays the walkmesh
  over deep water 0.9 m under the surface, or on the bed where that is higher, so a swim animation's swimmer keeps its head
  above the water; the ground and water look the same
  ([Walkable deep water](../docs/handbook/export.md#walkable-deep-water)). Closed and Walkable export as before.
- **Walked deep water's surface row.** Walkable and Swim depth write deep water with `surfacemat.2da` row 17 unless the area
  chooses another (the dialog's surface row, `"deep_water_surface"` in `export`, 0 to 255), for modules whose row 17 also
  marks chasms or lava ([Walkable deep water](../docs/handbook/export.md#walkable-deep-water)).
- **Swim depth's shore strip wades.** At swim depth, only walkmesh 0.8 m or more under the water takes the deep-water surface;
  the slope up to the shore keeps the wading surface, so a swim script doesn't swim a creature that sticks out of the water.
