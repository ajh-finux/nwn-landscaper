<!-- markdownlint-disable-file MD041 -->
- **Smaller score maps.** Blended ground's score map is a 24-bit TGA when it holds three paints or fewer, as the shader reads
  no channel past the tile's paints: the same texels, a quarter fewer bytes. The showcase grassland's hak is 0.8 MB smaller
  (28.9 to 28.1 MB), the dunes' 1.3 MB. `LS_SCORE_TGA32` writes 32-bit maps as before.
