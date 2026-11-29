<!-- markdownlint-disable-file MD041 -->
- **Sharper baked ground.** Every DXT1 texture an export writes (baked tiles, halo tiles, shadow maps) now has its block
  colours fitted to its pixels by least squares, not taken from the colour box's corners: about 1 dB better on every baked
  tile of the showcase's plains and canyon, with less of the blocky look on gravel. The hak is the same size; an export takes
  about a tenth more processor time.
