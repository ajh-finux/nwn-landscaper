<!-- markdownlint-disable-file MD041 -->
- **An area's export settings**: the area's JSON has an `export` object for what the export builds, set in the editor's new
  Export settings dialog: the ground where textures meet, a smaller download, the scenery past the edge (`"edge": "none"`
  builds none), an import's untouched tiles kept or rebuilt (`"tiles": "rebuild"`), and the ground picture size (`"picture"`:
  256, 512 or 1024). An area set before keeps its ground and download from `atmosphere`; a canvas's settings are its every
  piece's; the debugging switches still override. The report says what each was (`export_settings`) and how long the export
  took (`seconds`) ([Export settings](../docs/handbook/export.md#export-settings)).
