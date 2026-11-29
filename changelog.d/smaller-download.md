<!-- markdownlint-disable-file MD041 -->
- **A smaller download, if you ask for it.** A new choice, now in the Export settings dialog,
  [Smaller download](../docs/handbook/export.md#a-smaller-download), encodes the area's baked ground pictures (tiles and edge
  scenery) so that NWSync and zip compress them better: each 4 x 4 block may repeat one of the 32 before it when the error that
  adds is small (rate-distortion optimisation, after Rich Geldreich's). The hak is the same size. Off by default; shadow maps are
  never encoded this way, as their steps would show. Measured on the showcase:

  | Area | Download (NWSync, zstd 3), off → on | Zipped hak | Export, processor time |
  |---|---|---|---|
  | Grassland (lsplains) | 35.8 → 32.3 MB (−10 %) | 35.7 → 32.6 MB (−9 %) | 583 → 678 s (+16 %; 110 → 125 s on the clock) |
  | Canyon (lscanyon) | 30.4 → 28.2 MB (−7 %) | 30.0 → 28.2 MB (−6 %) | 370 → 418 s (+13 %; 74 → 78 s on the clock) |

  The ground comes out about 0.8 dB softer, half of what #171's encoder gained. `LS_RDO=1` or `0` turns it on or off for every
  area ([Debugging switches](../docs/DEBUGGING.md)).
