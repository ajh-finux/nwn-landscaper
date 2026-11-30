<!-- markdownlint-disable-file MD041 -->
- **Trees past the edge drew white when their mesh names a material.** The edge scenery's fade material took the name a tree's
  mesh gives as its picture; for trees whose mesh names an MTR (the TAP trees) the game found no picture and drew them untextured,
  leaves as solid cards. It now draws that MTR's `texture0`, and gives the fade material the TXI the game reads for the original
  name, so leaves set to punchthrough are cut out.
