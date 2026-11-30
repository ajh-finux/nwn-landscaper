<!-- markdownlint-disable-file MD041 -->
- **An area exported with [Baked shadows](../docs/handbook/light.md#shadows) at 0 no longer crashes the game.** In 0.8.3 the
  game stopped while loading such an area when a tile had ground in a library texture or rock: without a shadow map, those
  meshes were written in a way the game can't read. They load now.
