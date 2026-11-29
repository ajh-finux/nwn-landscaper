<!-- markdownlint-disable-file MD041 -->
- **Baked trees, ferns, weeds, reeds and rocks draw much faster in the game.** Each tile now holds its baked objects as one mesh
  a texture and look (see-through or solid, fading crown, glow), past the area's edge too, instead of one mesh for each mesh of
  each object: a fern alone was 20, so a forest tile had about 190 and an edge tile up to 1,450, and the game was held up by the
  number of meshes it drew, not by the graphics card. The picture is the same (only the order in which see-through leaf edges
  overlap can differ). On a GTX 1050, the forest showcase went from 38–51 to 64–71 frames a second and the swamp from 28–59 to
  55–76 (the swamp's reeds, at their slowest, from 12 to 54); the forest's hak from 329 to 287 MB and the swamp's from 350 to
  318 MB. `LS_SCATTER_NODES=1` writes them the old way, to compare ([Debugging switches](../docs/DEBUGGING.md)).
