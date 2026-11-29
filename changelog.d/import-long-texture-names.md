<!-- markdownlint-disable-file MD041 -->
- **An imported area whose tiles name a texture longer than 16 characters exports.** The game looks such a name up by its first
  16 characters (`wsf01_fieldstne44` draws `wsf01_fieldstne4`); the import now does the same, where the export stopped with
  "resref … is longer than 16 bytes". An area imported before needs importing again.
