<!-- markdownlint-disable-file MD041 -->
- **Blended ground, an area's choice.** **Ground** in **Sky & fog** can draw tiles where textures meet in the game's shader,
  from the library textures and a 64 px map a tile, instead of a 512 px picture a tile. Baked stays the default. Blended halves
  a mixed area's hak (the grassland showcase 56 MB to 29 MB, the canyon 50 MB to 34 MB), exports faster and is sharper up close,
  but draws slower where textures meet (on a GTX 1050 or a laptop's Intel Iris Plus, about a tenth to a third fewer frames
  there). The area's JSON keeps it as `atmosphere.ground: "blended"`, and the report says which ground an export drew ([Ground
  where textures meet](../docs/handbook/atmosphere.md#ground-where-textures-meet)). `LS_BLEND_GROUND=1` or `=0` overrides it for
  testing.
