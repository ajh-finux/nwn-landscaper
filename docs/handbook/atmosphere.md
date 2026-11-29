# Atmosphere and skies

An area's look is its light, its fog and its sky, all set in the **Sky & fog** panel: a look sets the light and fog and picks
the sky that suits them.

## Pick a look

**Area > Sky & fog** (`L`), **Looks**: each sets the sun, the moon, the fog and the time of day at once, and picks its sky.

| Look | For | Sky | Without Preset skies |
| --- | --- | --- | --- |
| Clear day | open ground in daylight, day and night cycling | the game's Grass Clear | |
| Golden haze | a low sun, warm light | Golden haze | Desert Clear |
| Dawn | early light through haze | Dawn haze | Winter Clear |
| Dusk | evening light | Dusk | Grass Clear |
| Overcast | grey, even light | Overcast | Grass Storm |
| Swamp | green fog, close in | Swamp | Grass Storm |
| Thick mist | thick white fog | Thick mist | Winter Clear |
| Cave, Torchlit cave | under ground, without and with warm light | none | |
| Indoors | interiors | none | |
| Dark night | a night with little moon | Starry night | Desert Clear |

Change any colour after picking one; [Light](light.md) says what each setting does. **View distance** sets how far the fog
lets the camera see.

**Water**, in the same panel, sets how the area's water looks in the game: **Clear** (the rural tiles' water, as areas had
before), **Murky** (brown-green, the bed barely showing), **Stagnant green** or **Dark pool**, each a stock water texture with
a tint. Swamp picks Murky and the other looks Clear; an area keeps its water when it is reopened, so an older one stays Clear
until you change it.

The panel lies over the tools' panels. Picking a tool closes it, and `L` opens it again; the view keeps the light it set.

![The Sky & fog panel: the Dawn look, its Dawn haze sky in the Sky row and behind the valley](../assets/handbook/atmosphere.webp)

## Pick a sky

Each look picks its sky: the [Preset skies](../PRESET-SKIES.md) one made for it when that pack is installed, else the game's
nearest (the table's last column), and the panel names the pack that would give it its own. **Sky**, in the same panel, shows a strip
of the sky by day or by night and lists the installed Landscaper skies and the game's skies (the module's own rows of
`skyboxes.2da`), to pick another. With **Show in the view** ticked, the 3D view draws the sky behind the terrain, as the game
draws it around its camera; tilt the view towards the horizon to see it. Under ground there is no sky and no Sky row. The sample
landscapes in *New area* take their look's sky.

The sky is chosen here only: **Area settings** has no sky of its own.

## More skies

- **Sky packs** add skies: new rows of `skyboxes.2da` with their models and textures, installed as texture packs are. The export
  puts them in their own hak, `ls_skies.hak`. Setting one up is a job for whoever runs the Landscaper:
  [Sky packs](../SKY-PACKS.md). The first, [Preset skies](../PRESET-SKIES.md), has a sky for each outdoor look but Clear day,
  most of them from Savant1974's Real Skies; install it with `landscaper skies get preset-skies`. The browser page has it.
- **Real Skies** replaces the game's five stock skies with photographed panoramas. It is a hak for the module, made by a script
  from your own download: [Real Skies for modules](../REAL-SKIES.md).

## Grass

**Grass** in the **Sky & fog** panel turns on the game's own animated grass for the area, with its **density** and **height**
(5 and 0.9 m to start; the game's rural tileset has 5 and 1.2). It grows on ground painted with a Grass texture only, so a track
of earth or gravel through a meadow stays bare. Off by default. Players see it when their game's grass setting is on.

## Ground where textures meet

**Ground** in the **Sky & fog** panel chooses how the game draws a tile painted with more than one texture. The box under it
says how many tiles mix textures in the open area and what each way costs there.

- **Baked** (the default): the export draws each such tile into a picture of its own, 512 pixels for its 10 m. Each picture
  adds about 171 KB to the area's hak, and drawing them is most of a big export's time. Up close the ground is soft: a pixel
  covers 2 cm.
- **Blended**: the game mixes the library textures as it draws, from a small map a tile (16 KB; 32 KB for a tile of more than
  four textures). The grassland showcase's hak is 29 MB instead of 56 MB and its export five times faster, the edge scenery's
  pictures shrink the same way, and up close the ground is as sharp as a tile of one texture. It is slower to draw where
  textures meet: on a GTX 1050 or a laptop's Intel Iris Plus, about a tenth to a third fewer frames there. Players with an older
  or slower graphics card feel it first.

Either way looks alike from the play camera. Blended, the texture a tile shows least can look a little softer than the rest on
ground seen at a slant, a few tiles off. A tile with an imported area's ground or a decal stays baked, as does one of more
than eight textures. The editor's 3D view draws mixed ground at full detail, as blended ground is, so it shows baked ground
sharper up close than the game will. The export's report says which way it drew the ground and how big the hak came out.

**Smaller download**, under it, encodes the baked pictures so players download less of the hak, for a longer export and a
little softness ([A smaller download](export.md#a-smaller-download)).

## Weather

Rain, snow and wind, like the toolset's Area Properties, are in **Area > Area settings**, with the area's name, tag, scripts,
music and ambient sound.
