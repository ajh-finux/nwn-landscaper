# An AI in the session

An AI can join an area you [share live](share-live.md) and work on it with you: it sees the map, changes it with the same
edits you make, and talks with you in the session's chat. It joins through MCP (the Model Context Protocol), from an AI
client you already use, such as Claude Code or Claude Desktop. The Landscaper runs no AI of its own: the client brings the
model, and the Landscaper's MCP server is the client's way into the session.

![The editor sharing an area with an AI: the hill and trees it made, Live: Ann (you), Claude (AI), and the chat](../assets/handbook/mcp.webp)

## What you see

- **In the people list** the AI is marked: `Live: Ann (you), Claude (AI)`.
- **Its changes** come in as anyone's do, a stroke or a placed object at a time. Your undo takes back only your own changes,
  and the AI's undo only its own.
- **The chat** opens at the lower right while the area is shared. Type and press Enter to send; the AI's messages say `(AI)`.
  The × closes it, and **Chat** in the status bar opens it again with how many messages came meanwhile. Everyone in the
  session sees the chat, people and AIs alike. It is plain text, 2,000 characters a message, and the session keeps the last
  200 messages while it is open; it is never part of the area, its saves or its undo.

## Set it up

The MCP server comes with the Landscaper's download (the archive, not the installers): `web/mcp/server.js` in the folder you
unpacked, its packages beside it. It needs [Node.js](https://nodejs.org/) 24 or later.

1. Find `web/mcp/server.js` in the unpacked download. With an installer, or to work on it, get the editor's files at the
   version of your Landscaper (the same release tag) and install the server's two packages instead:

    ```sh
    git clone --branch vX.Y.Z https://github.com/plenarius/nwn-landscaper-web
    cd nwn-landscaper-web/mcp
    npm ci
    ```

2. Start the Landscaper (the app, or `landscaper serve`), open the area and click **Share live**. The area must be saved once.
3. Add the server to your AI client, as below. Its options, or the same in the environment:

   | Option | Environment | What it is |
   |---|---|---|
   | `--engine URL` | `LANDSCAPER_URL` | The engine; `http://127.0.0.1:8765`, the app's and `landscaper serve`'s, when not given |
   | `--name NAME` | `LANDSCAPER_NAME` | How the others see the AI; `AI` when not given |
   | `--area NAME` | `LANDSCAPER_AREA` | An area to join at once; else the AI joins one with its `join_area` tool |

### Claude Code

```sh
claude mcp add landscaper -- node /path/to/nwn-landscaper/web/mcp/server.js --name Claude --area town
```

Then ask in Claude Code, for example: "Raise a small hill near the middle of the area and tell me in chat." Claude Code asks
before each tool the first time; `/mcp` lists the server and its tools.

### Claude Desktop

Add the server to Claude Desktop's configuration file (Settings, Developer, Edit Config:
`claude_desktop_config.json`), then restart Claude Desktop:

```json
{
    "mcpServers": {
        "landscaper": {
            "command": "node",
            "args": ["/path/to/nwn-landscaper/web/mcp/server.js", "--name", "Claude", "--area", "town"]
        }
    }
}
```

On Windows, write the path with forward slashes or doubled backslashes (`C:/Users/you/nwn-landscaper/web/mcp/server.js`).

### On a team server

An AI can't sign in through the team server's sign-in page, so for now it joins only on your own machine (the engine at
`127.0.0.1`). Tokens for AIs on a team server are planned: see [the design](../DESIGN-shared-editing.md#ai-participants).

## What the AI can do

Places are in metres: `x` east and `y` north from the area's south-west corner, as the editor's grid shows them. Every edit
answers whether it changed anything, its place in the session's order, any error, and a short summary (the heights in the
part it changed, the objects added).

| Tools | What they do |
|---|---|
| `join_area`, `session_info` | Join an area's live session; the area's size, kind and textures, who is in, the last chat |
| `view_map` | The map from above, drawn in a fraction of a second: textures, slopes, water, objects and things, a grid in metres |
| `inspect_region` | A rectangle in numbers: heights, textures by share, water, objects and things in it |
| `list_textures`, `list_placeables`, `list_blueprints`, `list_starters` | What there is to paint, place and add |
| `stroke` | A brush stroke: raise, lower, smooth, flatten, paint, dig, chasm (radius 0.5 to 50 m, at most 2,000 points) |
| `room`, `ramp`, `water_add`, `water_level`, `water_drain` | Rooms in a cave, ramps, and water |
| `place_objects`, `scatter`, `remove_objects` | Objects one by one, or scattered along a stroke from a seed |
| `add_things`, `edit_thing`, `remove_things` | Creatures, waypoints, triggers, doors and the rest |
| `set_area` | The area's settings: light, fog, weather and the rest |
| `undo`, `redo` | Its own last change, as yours |
| `chat_send`, `wait_for_chat` | Talk; wait until a person says something |
| `look_in_game` | The area as the game draws it (below) |

## Look in game

`view_map` is the AI's quick look, drawn from its own copy of the area. `look_in_game` is the game's own drawing: the engine
exports the AI's copy into a temporary folder (never your `hak` or `modules` folders) and [nwn-bake](https://github.com/plenarius/nwn-bake)
draws it straight down, or from a corner at 30°, with the game's models and textures.

![An area drawn by look_in_game from the south-west: a hill with its top painted, and three trees](../assets/handbook/mcp-look.webp)

- **It needs the game's files** where the engine runs; without them it says so.
- **It is slow:** the export comes first. A 4 by 4 tile area took 9 to 48 seconds on a 6-core machine, the longer when the
  engine built its texture hak for it; another view of the same area took 2 to 4 seconds, and the same view again came at once
  from the engine's cache. A large area takes minutes. The AI is told roughly how long, and asks again for the picture.
- **The paint is baked** into each tile's picture for the look, at 256 pixels a tile, as nwn-bake draws a tile's picture and
  not the blended ground the game draws.
- It takes its turn with exports and checks: one heavy job runs at a time.
