<!-- markdownlint-disable-file MD041 -->
- **Deep water can be walkable**, for modules that script swimming. The Export settings' **Deep water: Walkable**
  (`"deep_water": "walkable"` in the area's `export`) keeps the deep-water surface but makes it walked ground for the
  walkmesh, the path nodes and the path check; the module marks row 17 walkable in its own `surfacemat.2da`
  ([Walkable deep water](../docs/handbook/export.md#walkable-deep-water)). Off by default, and the export is unchanged then.
