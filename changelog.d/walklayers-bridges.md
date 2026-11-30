<!-- markdownlint-disable-file MD041 -->
- **Bridges for NWNX WalkLayers.** An area file's `bridges` (`from`, `to`, `width`, optional `deck` height) become stacked
  tiles: creatures walk over the deck while others walk under it, on a server with the WalkLayers plugin. Only tiles where the
  deck is over walkable ground below are stacked; where it rests on the rims it is part of the plain tile's walkmesh. The
  export adds a floor and a deck tile for each stacked tile to the tileset, each with its own walkmesh and path node, and
  `<area>.jui`, the plugin's setup file, to the hak. No editor tool makes bridges yet. The placed tile,
  which players' clicks are checked on, follows the plugin's rules for clicks onto a deck: its path node joins both layers'
  exits, the deck's faces come first and meet the ground on shared vertices, and nothing non-walkable stands in the way on it.
