# Shared human/AI canvas

The matching web editor can host one live map in the personal editor. Open a saved
area, choose **Shared canvas → Host this map**, and keep that host tab open. Other
controllers choose **Shared canvas → Find sessions → Join**. They receive the last
acknowledged snapshot. Tools, brush values and selection belong to each controller;
the map, camera, chronological undo/redo and path-check result are shared.

The browser host owns the existing `Area`, its 40-step undo history and brush
implementation. A bounded engine HTTP relay assigns arrival-order sequence numbers
and deduplicates `(contributor, operation ID)` retries. The host applies each input
once and acknowledges its result, map revision and patch. The relay retains an
acknowledged full snapshot for reconnect; guests apply the host's patches, including
undo results, rather than maintaining competing undo stacks. The host alone uses
the normal autosave API and version checks. Existing unshared saves retain their
409 protection. A stale ordinary tab cannot save over a shared map.

Host wakeups use an authenticated bounded long poll, so incoming edits are not
held behind background-tab timer throttling. Guest updates use short polling. Heavy
checks and the live relay share a four-thread personal request pool; existing
per-area save locks and heavy-job serialization remain in effect.

## Commands and boundaries

All edits use `/api/canvas/command`: `{op, area, command}` with the joined contributor's
`X-Canvas-Token`. The response is a queued receipt. `/api/canvas/result?op=...`
returns its final error/result/revision. The browser host alone may acknowledge
commands, save, checkpoint, and publish path-check results. A retry retains its
original receipt. A sequence includes view/presence actions; a map revision
increments only for a successful map mutation.

Supported commands are `select`, `focus`, `move`, `terrain`, `camera`, `presence`,
`undo`, `redo`, `checkpoint`, and `check`. Objects use `object:<id>`, `thing:<id>` or
`original:<retained GIT key>`. An exact unique name/tag can also identify an object.
Moves are absolute east/north area metres; later moves can overwrite earlier ones.

Raise, Lower and Smooth reuse the web editor's brush. A terrain command contains
1–64 world-space points, each with an explicit 0.001–0.1 second dose, radius
0.625–25 m and strength 0–1. Total path extent is at most 64 m. Each accepted bounded
command is one global undo step. A continuous human drag emits bounded dabs; undo
reverses the latest dab, including when another contributor interleaved a stroke.
It never rewinds a different contributor's intervening action as part of a drag.
The remaining editing tools use `brush` (Flatten/Paint/Dig as well as sculpting),
`water`, `room`, `ramp`, `descent`, `create`, `edit`, `remove`, `restore`, `revert`,
`scatter`, `entrance`, and `properties`. They reuse the same editor algorithms,
including flood fill, cave carving and stairs. Water levels are absolute metres;
`water` set/remove acts on the body at the given east/north point. Structured
properties are validated before changing the document. Patches include paint,
water, entrances and metadata, so guest undo and reconnect retain the entire map.
Scatter takes a bounded count, explicit seed and spacing; repeated operations do
not reroll placement. Imported objects retain stable keys; restore/revert work on
the original instance, without recreating it.

Checkpoints are exclusive files under the existing areas directory's `checkpoints/`
folder, labelled by map and revision. Path checks capture the submitted revision,
continue independently of edits, and display **obsolete** when the map has changed.
Checks do not export or deploy. The shared camera follows commands in relay order.

## Failure and access

The host heartbeat expires after 60 seconds. Guests freeze visibly if the host or
engine disappears; they never become new autosave writers. Reconnect receives the
current snapshot and shared view. Closing or reloading the host loses in-memory undo
and pending work: recover its saved map/checkpoint explicitly, end the old session
(or restart the local engine), then host again. No host migration or offline edits.
The relay is in memory and does not survive an engine restart; normal saves and
checkpoints do. It bounds contributors (32), pending commands (256), retained events
(256) and deduplication receipts (100,000); save/end/start when reaching a limit.

The existing Host/Origin/X-Landscaper gate applies to every canvas request. Default
listening remains loopback. Shared mode currently requires the personal editor,
not the authenticated team-workspace product. Remote use requires an explicitly
configured existing personal-server `--bind ... --allow-remote` boundary and a
trusted network/tunnel. This feature adds no listener or public exposure and does
not replace the existing editor's access controls. MCP remains loopback-only.

## Local MCP adapter

`mcp/server.mjs` is a stdio adapter over exactly the same commands. It uses the
[official SDK](https://ts.sdk.modelcontextprotocol.io/v2/serving/stdio) and
[tool registration API](https://ts.sdk.modelcontextprotocol.io/v2/servers/tools.html),
with pinned dependencies and a lockfile. Node 22 or newer is required.

```sh
cd mcp
npm ci --omit=dev --ignore-scripts
LANDSCAPER_URL=http://127.0.0.1:8765 node server.mjs
```

Configure an MCP client to launch that process, then host a map in the browser.
The adapter joins the single active session as `AI designer` (override with
`LANDSCAPER_CONTRIBUTOR`; choose a session with `LANDSCAPER_SESSION`). It exposes
inspect_session, select_object (optional shared focus), move_object, terrain_stroke,
undo, redo, checkpoint, run_path_check and get_path_check. Results include changed,
revision and error. The adapter also exposes send_chat_message, inspect_terrain,
list_resources, read_resource, edit_map, map_file and write_resource (16 tools).
Reuse `operation_id` when retrying a timed-out edit. Local export and resource
files are supported; game-server deployment/control and speech are not exposed. A tool process is not
the canvas transport, and must not replace the authoritative browser.

## Imported-instance previews

The originals API preserves stable keys, GIT fields, tags, variables and resource
provenance. Names and placeable/door appearances resolve in the retained import's
hak order and TLK context, directly from the instance even if TemplateResRef is
empty. Contextual model and texture routes reuse the existing static flattening
and model renderer; the client loads them asynchronously with two model jobs at
once. Unsupported kinds, missing models and unsupported static geometry remain
selectable markers, with explicit labels/status rather than disappearing. This
is a placement preview, not animated creature rendering or native tile groups.
The original retained ARE/GIT/haks are not rewritten by preview loading.

## Session chat

A collapsible IRC-style chat panel sits at the bottom while sharing. Messages show
contributor names and timestamps. Enter sends; Shift+Enter inserts a line break.
Typing and draft undo do not operate the map. Failed sends retain the draft and
retry with the same operation ID. The relay attributes senders from their joined
identity, retains the last 100 messages (up to 1,000 characters each), and returns
them to authenticated contributors on join/reconnect. Session discovery does not
expose chat. Messages are plain text, not HTML.

Chat uses its own ordered IDs and never changes the map revision, map undo or
autosave. History is in memory for this session only and ends with the session or
engine restart. The MCP inspect_session result includes chat; send_chat_message
posts to the same conversation. Chat is coordination text, not an automatic edit
instruction or a voice service.

## Agent notifications and chat layout

Agent clients join with `kind: "agent"`; ordinary browser controllers default to
`human`. Messages retain this annotation so notification adapters can ignore agent
replies and avoid feedback loops. This is an identity annotation in personal mode,
not a permission tier. Optional `reply_to` identifies an existing chat message.
Authenticated agent clients publish short-lived `ready`/`working`/`queued`/`error`
status through `/api/canvas/assistant`; the editor marks stale heartbeats offline.
A local adapter may use chat events to notify its linked AI conversation and send
replies through the same API. The editor does not start an AI process or expose
external control endpoints itself.

Chat now reserves a real layout row. Drag its top edge, or focus the separator
and use Up/Down, Home/End to resize it. Its local height is remembered. The map
renderer resizes into the visible space above chat; minimising restores map space
while retaining the same shared camera target.

## Shared file operations

`file` commands run on the host after it verifies the current saved map. New maps,
imports and Save As copies require a fresh name and never replace an existing map.
Copy retains the complete import context and remaps its owned resource IDs. Open
switches the authoritative map for all contributors, retaining session chat and
sequence numbers. An `area` input guard prevents queued old-map gestures from
editing the newly opened map. The host alone publishes replacement snapshots.

File operations include create (all existing terrain starters), open, save, copy,
import from discovered sources or uploaded modules, export, package and delete.
Delete refuses the open map and requires confirmation matching the exact other
map name; the existing engine moves it into its recoverable deleted folder. The
human File menu includes Save As, and Open lists deletable non-current maps.

Script, conversation and custom blueprint creation/saving/deletion are available
through the resource tools; script saves use the existing native compiler. These
are separate files, outside map Undo, with the editor's existing access and name
checks. Resource deletion requires the exact resref confirmation. Shared browser
property forms edit contributor-local drafts and submit semantic commands.
Resource authoring through the AI does not publish or restart a game server.

The optional LANDSCAPER_TOKEN and LANDSCAPER_CONTRIBUTOR_ID environment variables
let a local owner adapter reuse a joined agent identity across short tool calls.
Keep tokens private. These are personal-mode credentials, not user accounts.
