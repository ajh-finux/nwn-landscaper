<!-- markdownlint-disable-file MD041 -->
- **Blended ground is the default.** Where textures meet, the game now mixes the library textures as it draws, unless the
  area chooses Baked in its Export settings: the grassland showcase's hak is about half the size (53 to 27 MB) and its export
  about five times faster, for about a tenth to a third fewer frames where textures meet on older graphics cards
  ([Ground where textures meet](../docs/handbook/export.md#ground-where-textures-meet)). An area that never chose, such as one
  saved before 0.8.4's Export dialog, now exports blended.
