<!-- markdownlint-disable-file MD041 -->
- **No dark line where the area's ground meets the edge scenery.** The ground past the area's edge now takes the area's own
  shadow map: trees and other baked objects shade it as they shade the area, and its shade is stored as the area's is. Before, a
  tree past the north edge darkened the area's ground up to the edge and not beyond it (a measured 75 against 97 on a GTX
  1050), and the halo's terrain shade came out lighter (0.87 against 0.73 for the same shade).
