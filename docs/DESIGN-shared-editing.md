# Design: shared editing

> **Finux integration status (2026-12-01): upstream protocol deferred.**
> This document describes the retained upstream design, not the active Finux
> session implementation. Finux continues to use the validated host queue in
> `serve/canvas.rs`, with `/api/canvas/start`, join, command, ack, wake, result,
> checkpoint, chat, assistant, image and end routes. Existing contributor/host
> tokens, resource checks, workspace ownership, assignment and read-only guards
> stay in force. The existing personal/local-only live-canvas restriction is
> unchanged. Persistent canvas routes are separate.
>
> `serve/session.rs`, `serve/invites.rs` and `serve/look.rs` are retained as
> dormant upstream source, with no registered routes, SSE entry point or
> startup worker. Authenticated requests to `/api/session` and
> `/api/invites` (including descendants) receive 404; the ordinary request
> gate and authentication run first. Upstream `in=<owner>` delegation on
> editor API routes is refused, not silently interpreted as a local write.
> The read-only service export routes remain separate.
>
> Deferred: deterministic participant replay, persisted SSE command journal
> and snapshot/fingerprint recovery, upstream team invitations and their
> expiry/revocation, upstream agent identity/MCP participation, session look
> jobs and upstream chat transport. None of these is advertised as active.
> Finux host-side participant undo uses upstream carry/revert for independent
> terrain, atomic before/after checks for coupled edits; its history is bounded
> and host-resident, not an upstream durable journal.
>
> Native HTTP integration tests for the dormant protocols
> (`tests/shared_session.rs`, `tests/invites.rs`) are explicitly ignored
> until that contract is integrated. Run the active route regression
> `cargo test --test serve_guard alternate_shared_routes_are_inactive_and_cannot_delegate_workspace_writes`
> and `cargo test --test serve_guard shared_canvas_orders_deduplicates_guards_saves_and_reconnects`.
> Do not re-enable the dormant entry points merely to pass upstream feature tests.
> Reconcile participant authorization, validated command semantics, resource
> identity, layer/group/curve ownership and persistence before replacing the
> active host protocol.


Status: step 5 built (AI participants through MCP, and the session's chat). Written 2026-11-30, step 5 2026-12-01. Step 1,
every map change as a plain-JSON command applied by one function, is landscaper-web's `js/commands.js` (its pull request 209);
step 2 is the ordered command log, pushed live, saved through the area's own save; step 3 is invites on a team server (other
signed-in team users join an area's session in its owner's workspace); step 4 an undo of one's own per person; step 5 an AI
that joins as a participant (below). Next: tokens for AIs on a team server, and a guest link for your own machine (both
below, not built).

Several editors open one area and change it at once; each sees the others' changes as they are made. The engine (this
repository, `src/serve/session.rs`) keeps one ordered log of the area's commands and pushes it to every editor; it never runs a
command. The editors (landscaper-web's `js/share.js`) apply the log in its order, so every editor ends with the same area, byte
for byte.

Words used here:

- **Session:** one shared area, while anyone edits it live or its log holds changes not saved yet.
- **Participant:** one editor in a session (one browser tab), with an id the engine gives it (`pid`).
- **Command:** one edit, as `commands.js` makes it: plain JSON, one undo step.
- **Pending:** an editor's own commands, applied in that editor, that the engine hasn't sent back yet.
- **Snapshot:** the whole area as one editor has it at a given place in the log, uploaded for the engine to save.

## The short version

- **The engine is the order, not the authority on content.** It numbers each command as it comes (`seq`), keeps it byte for
  byte, and sends it to everyone. Applying it is the editors' job: the same commands in the same order on the same area make
  the same area (`commands.js` reads no clock, no page and no `Math.random`).
- **Edits are applied at once where they are made**, and sent when they are done (a drag on release). When someone else's
  command comes back before an editor's own pending ones, that editor takes its pending ones back (each is one undo step),
  applies theirs, and applies its own again on top.
- **Saving:** each editor's autosave is off while shared. Editors report a fingerprint of the area now and then; the engine
  asks one of them for a snapshot, writes it through the area's own save (its lock, its `.bak`, its version), and drops the
  log before it. An editor whose fingerprint differs from the saved one loads the snapshot and the log after it again.
- **Nothing is lost to a restart:** each command is appended to `areas/<name>.session.jsonl` before the engine says it took
  it.

## Not copied

A version of this built elsewhere made one browser tab the authority, sent a full-map snapshot with every edit, polled for
changes, and put camera moves in the edit queue. None of that is here: the engine orders, a command is the edit (a stroke is
a few hundred bytes, not an 8 MB area), changes are pushed, and only map changes are commands.

## Protocol

Every request is an API request (the `X-Landscaper: 1` header, the request gate in `src/serve.rs`), through the editor's
`api()`. A team server checks the participant's assignment of the area as for any other route, and a participant id belongs
to the signed-in user who joined with it. A participant's name (`by`) on a team server is their sign-in name (the proxy's name
header, else their user name), whatever the editor sends. An invitee's requests carry `in=<owner>` and are checked whole before
the session sees them (see "Invites" below).

| Request | Body | Answer |
|---|---|---|
| `POST /api/session/join?area=` | `{ name, kind? }` (the name on your own machine; a team server uses the sign-in name) | `{ pid, session, head, saved, version, presence, chat }` |
| `POST /api/session/leave?area=&pid=` | | `{ left }` |
| `POST /api/session/command?area=&pid=` | `{ op, cmd, if_last? }` | `{ seq, duplicate }` |
| `GET /api/session/events?area=&pid=&session=&after=&name=` (`&kind=`, `&fresh=1`) | | Server-Sent Events |
| `POST /api/session/report?area=&pid=` | `{ seq, fingerprint }` | `{ upload, resync, saved }` |
| `GET /api/session/snapshot?area=` | | the area as saved; `X-Landscaper-Seq`, `X-Landscaper-Version`, `X-Landscaper-Session` |
| `PUT /api/session/snapshot?area=&pid=&seq=&fingerprint=` | the area's JSON | `{ saved, version, unsaved }` |
| `GET /api/session?area=` | | `{ active, participants, unsaved }` |
| `POST /api/session/chat?area=&pid=` | `{ text }` | `{ no }` |
| `POST /api/session/look?area=&pid=&view=` | the area as a save holds it | `{ job, running, eta_s }` (202), or the picture (200) |
| `GET /api/session/look?area=&job=` | | `{ job, running, step, elapsed_s, eta_s, error?, result? }` |

`op` is the editor's own id for a command (1 to 64 letters, digits, `-_.:`); a command sent again with the same `op` (its answer
was lost) gets its first `seq` back, `duplicate: true`, and is not logged twice. The engine checks a command's shape and size
only: a JSON object with a `type` of 1 to 32 letters or digits, at most 2 MB (a whole 32 by 32 area's heights is 1.4 MB as
base64).

The stream's events, each one line of JSON:

| Event | Data |
|---|---|
| `hello` | `{ session, head, saved, version, presence, chat }`, first: `chat` the last 50 messages |
| `command` (with `id: seq`) | `{ seq, by, pid, op, cmd }` |
| `presence` | `{ participants: [{ pid, by, kind, base }], floor }` |
| `chat` | `{ no, at, pid, by, kind, text }` |
| `saved` | `{ seq, version, fingerprint }` |
| `resync` | `{ why }`: this editor differs from the save |
| `reload` | `{ why }`, then the stream ends: the editor is too far behind, ahead of the log, or the session it knew is gone |
| `removed` | `{ why }`, then the stream ends: an invitee's invite was revoked or ran out; they don't join again |
| `ping` | `{ head }`, every 5 s when nothing else is sent |

`after` is the last command the editor applied; the stream starts at the next one, so a reconnect resumes without a gap or a
command twice. The engine keeps 512 commands before the last save for that; an editor further behind is told to reload. A
session dropped and opened again has a new id (`session`), so an editor that knew the old one reloads instead of reading another
log's numbers.

## Chat

The session has a chat on the same stream: `POST /api/session/chat` with `{ text }`, and a `chat` event to every stream,
the sender's too. It is the session's alone, apart from the map:

- **Never in the log,** so never in the area, its saves, its fingerprint or anyone's undo; nor on disk: a restart of the
  engine starts the chat afresh.
- **Who said it** comes from the sender's place in the session (`by` and `kind`), never from the message: on a team server the
  sign-in name, as for commands.
- **Bounded:** plain text, trimmed, control characters dropped but line breaks and tabs, 1 to 2,000 characters (16 KB a
  request); 10 messages in 10 s a participant (429 past that); the last 200 kept, the last 50 sent in each hello and join.
- **Numbered** in the order the engine took them (`no`), from the session's start in Unix milliseconds, so a session read
  back after a restart never gives a number twice and an editor that reconnects drops what it has had (`share.js` `heard`).

## AI participants

An AI joins a session through MCP (the Model Context Protocol), as a participant like any editor. The MCP server is
landscaper-web's `mcp/`, built on the official SDK (`@modelcontextprotocol/sdk`, its versions pinned and locked), over
standard input and output: the user's own AI client starts it ([the handbook](handbook/mcp.md)). The Landscaper runs no model
and uses no hosted framework.

- **A full participant.** The server loads the editor's own modules in Node (`area.js`, `commands.js`, `edits.js`, `share.js`
  and what they import, through the page's import map) and joins with a `Share` of its own, `kind: "agent"`: the same join,
  snapshot, events, ordering, rebase and undo as a browser tab, through a transport of its own over one HTTP helper
  (`mcp/engine.js`, the `X-Landscaper` header as `api()` sends it). So it keeps its own copy of the area, answers questions
  about the map from it, and its edits are commands through `applyCommand`, like everyone's.
- **Marked as an AI.** `kind` is the join's (`human` when not given) and goes with the participant into presence and its chat
  messages; the editors show its name with `(AI)`. An event stream opened again after a restart says its kind too (`&kind=`).
- **Its tools** (`mcp/tools.js`): each one's input is one zod shape, both the schema its client sees and the check made before
  anything is built, so the two can't disagree; places are absolute metres east and north; every edit answers `{ changed, seq,
  error }` and a short summary. Everything is bounded: 2,000 points a stroke, a brush of 0.5 to 50 m, 500 records an edit,
  2,000 characters a chat message, a map picture of 1,024 pixels a side.
- **Seeing the map, two ways.** `view_map` is drawn by the server from its copy in milliseconds: each sample's texture colour
  (the mean of its swatch), shaded by the slope, water by depth, chasms, objects and things as marks, a grid in metres; PNG
  written with `node:zlib`. `look_in_game` is the game's own drawing, by nwn-bake: `POST /api/session/look` with the AI's copy
  as a save holds it (8 MB at most, as a save) starts a job that takes its turn with the other heavy jobs; the engine exports
  that copy into a scratch folder in the system's temporary folder (`workspace::with_scratch` moves this thread's exports and
  NWN user folder there; the shared texture hak and the imports are lent by a link, never written), with the paint baked into
  the tiles at 256 px (nwn-bake draws a tile's own picture, not the blended ground's shader), then draws one view, straight
  down or from a corner at 30°, about 1,536 px on its long side, with its manifest (`matrix`: game metres to pixels). The
  engine keeps the last 8 pictures by the area's bytes and the view, and a second view of the same area reuses its export. It
  refuses without the game's files (503, `no_game`), and refuses invitees, who can't export either. Measured on a 6-core VM, a
  4 by 4 tile area: 9 to 48 s for the first view, 2 to 4 s for another, at once from the cache.

### Next: AIs on a team server

On a team server every request comes through the sign-in proxy (Authentik's forward auth), which an MCP process can't get
through: it has no browser to sign in with. The plan, not built:

- **A personal token for AIs,** made in the editor (File, AI access…) by a signed-in user: 32 random bytes shown once, kept
  hashed in the data folder beside `invites.json`, with its owner, a name, an end, and a revoked mark. It is scoped like an
  invite: to the areas named (or all of the owner's), and to the session's routes and the reads an editor makes of those
  areas; never export, publish, save, delete, scripts, blueprints or uploads.
- **Sent as `Authorization: Bearer <token>`** by the MCP server (`LANDSCAPER_TOKEN`). The engine checks it in one place, as it
  checks an invite (`serve/invites.rs`), before the request reaches a route, and the participant joins as the token's owner
  with `kind: "agent"`; its name is the token's, marked as an AI.
- **The proxy needs a rule for it:** Authentik's forward auth would send such a request to its sign-in page. The outpost's
  provider needs an exception for requests with an `Authorization: Bearer` header to `/api/session*` and the area reads (an
  unauthenticated path rule), leaving them to the engine's own check; the engine must then never trust the proxy's identity
  headers on a request that carries a token.
- **Revoking** marks the token and takes its participants out of their sessions at once, as a revoked invite does.

## Threads

A stream is sent from a thread of its own, started for it, not from one of the server's: on your own machine the server answers
one request at a time, so a stream on its thread would stop every other request, and on a team server 32 open editors would
take all 32 answering threads. The request hands its connection over (`Request::into_writer`) and returns at once; the stream's
thread sleeps on the session's condition variable until a command, a notice or the 5 s ping. Its stack is 256 KB. At most 128
streams are open at once (one engine), each costing that thread and its connection; tiny_http's own thread for the connection
goes after its 30 s idle timeout, as for any connection, and the stream writes on (`a_stream_outlasts_its_connections_idle_timeout`).
On your own machine the session's requests are also answered on one thread of their own, in order, so a path check or an export
in one editor doesn't hold up everyone's edits.

A participant whose connection drops is found by the second ping that fails to write (10 s at most) and leaves after 5 s more,
unless it reconnects. One who joined has 60 s to open their first stream: they load the area and draw it first, which a busy
machine takes many seconds over (the editor asks for the stream before it draws).

## Ordering in the editor

The editor keeps its own commands pending until they come back. When a command from someone else arrives:

1. the pending commands are taken back, last first: a command that takes an undo step by the area's own undo, a `set` that
   takes none by putting its fields back; and the counters that give new records their ids (objects, things, entrances), which
   undo leaves alone, are put back with each;
2. the other's command is applied;
3. the pending commands are applied again, in order, on top.

Its own command coming back is the first pending one, confirmed in place. Commands are sent one at a time, so the engine takes
an editor's commands in the order it made them. Someone else's commands that arrive during a drag wait for its end, and then go
under it. Two people who add a thing, an object or an entrance at once may pick the same id: the one applied later takes the next
free id, the same in every editor, as every editor applies them in the same order.

## Undo of one's own

Ctrl+Z takes back the editor's own last change, even when others have changed the area since, and keeps theirs; Ctrl+Y makes it
again. Without sharing, undo is the area's own undo stack, as before.

The area's undo stack can't do this: its steps are in the log's order, so undoing an earlier step takes back everything after
it, and an editor that joined late, or loaded the area again (a resync), has no steps for what came before. So the undo is a
command of its own, `revert`, that **carries what it needs** (landscaper-web's `js/revert.js`): what the change found and what
it left, `b` and `a`. Every editor applies it at its place in the log as a **three-way revert**: each value goes back to `b`
only where the area still holds `a`; where someone changed it since, it stays as they left it. A late joiner and a resynced
editor apply it to the same area as everyone else, so the result is the same, byte for byte. A redo is the same command with
`b` and `a` swapped.

What a `revert` carries:

- **Samples** (`grid`, and `band` for the band past the edge): the rectangle the change touched, and for each channel
  (height, paint, chasm) a bit mask of the samples it changed and their values before and after, base64. Each channel goes back
  on its own: Bob's lowering over Ann's paint keeps his heights while her paint goes. Paint is compared and written by texture
  id (`pal`: the palettes before and after), as indices move once someone adds a texture; textures the change added leave the
  palette only when nothing paints with them.
- **Records** with ids (`records`: objects, things, entrances, water): one added is taken out, one taken out is put back at its
  place, one changed gets back each field (recursively) that still holds what the change left. Water bodies have ids for this
  (`Area.giveWaterIds`: an older save's get the next free ones in order, the same in every editor).
- **Fields** (`fields`): settings, atmosphere, the ceiling height and the like, as a patch key by key; ambience particles as
  the ones added and taken out; tile lights tile by tile.

Values are compared as a save keeps them, since a late joiner holds what the save kept: objects' numbers rounded and defaults
left out, the band's heights to the centimetre, a weightless blend as 0. A revert that writes band samples marks the band as
shaped in every editor, as one loaded from a save can't tell it is still its first fill.

How it is found: when an editor's own command is applied (and each time it is applied again under someone else's), the area's
undo base still holds the area as the command found it, so the change is what differs from it (`changeOf`). When the command
comes back from the engine, its last application was at its place in the log, and that change is kept: the last 40. A change
whose `revert` would pass the engine's 2 MB limit (a whole heightmap of a 32 by 32 area is about 2.8 MB) is kept as too big:
its undo says so and goes on to the change before it.

The `revert` is applied in its sender's editor at once and sent like any edit, so it needs no `if_last` and no floor: both
stay in the engine for older editors' plain `undo` and `redo` commands. An undo or redo waits while one of the editor's own
changes is on its way, as the change's carried values aren't final until it is in the log. The status bar says when part of an
undo stayed as someone else left it.

## Saving

An editor that has nothing pending, no drag under way and no undo on its way reports `{ seq, fingerprint }` a second after its
area last changed. The fingerprint is two 32-bit FNV-1a hashes of the area's JSON with every object's keys sorted, leaving out
each editor's own last export (`js/share.js`, `fingerprint`). The first report at the head of the log, when the log holds
unsaved commands, is answered `upload: true`, and that editor sends the snapshot. The engine:

- refuses a snapshot for a place before the last save or past the head (409, `stale`);
- writes it through the area's own save: the per-area lock, the copy before kept as `.bak`, and the version check against the
  session's last save (a save past the session can't happen, as below; if one did, the session ends and everyone reloads);
- truncates the log on disk to the commands after it, and tells everyone (`saved`), including the version, which each editor
  keeps for the autosave after sharing;
- tells each participant whose report at that place differed to resync, and answers a later report there that differs the same.

While a session is open, or its log holds unsaved commands, the area's own save and delete are refused (409, `live: true`): they
would go past the session. The editor opens an area that others edit live by joining their session. An editor leaving uploads a
snapshot first when the log is ahead of the last save, and its autosave takes over again.

## Invites

On a team server each workspace is its owner's, and the session of an area lives in it (its key is the workspace's `areas/`
path). An invite (docs/TEAM-SERVER.md "Invites") lets another signed-in user's editor work in that workspace for that area:
it sends `in=<owner>` with every request, the engine checks it in one place (`src/serve/invites.rs`) and then answers the
session's routes as for the owner, with the invitee as the participant. Nothing in the session itself changed: it orders the
invitee's commands like anyone's, and its snapshot save stays the only writer. Two things are new:

- **Taken out at once.** A revoke takes the user's participants out of the session (`State::remove_user`) and wakes the
  streams; theirs sends `removed` with the reason and ends, and their next command is refused by the invite check. An invite
  that runs out is found by the invitee's own stream, which checks it at every ping, so within 5 s.
- **Which name.** A participant's name comes from the sign-in identity, so the others see the name each person signed in
  with, not one they typed.

### A guest link on your own machine (later)

On your own machine there is no sign-in: the engine answers this machine only, and every request is its one user's. Letting
someone else in means a second way to say who is asking, scoped to one session. The plan, not built:

- The owner makes a link from the area's Share live: the engine mints a random token (32 bytes, kept hashed in the data folder
  with the area, an end, and a revoked mark) and the link carries it once; the guest's editor turns it into an HttpOnly,
  SameSite=Strict cookie of its own and drops it from the address.
- The engine would have to answer more than 127.0.0.1 (a `--share` bind, or a tunnel), and its request gate would take a
  request from elsewhere only with such a cookie.
- A request with the cookie goes through the same single check as an invitee's here, with the token standing for the invite:
  the session routes and the reads of that one area, nothing else. Its participant's name is the one the guest gives, marked as
  a guest.
- Revoking the link marks the token and takes its participants out, exactly as a revoked invite does.

## Failure cases

- **The connection drops:** the editor says so, edits wait (the tools are read-only), and the stream reconnects from the last
  command applied, every 1 to 8 s. Commands made as it dropped are sent once it is back; one whose answer was lost is deduped.
- **The engine restarts:** the log on disk is read back the first time the area is asked for; the editors' reconnecting streams
  take their places back (a command from an editor not back yet is answered 409, `rejoin`). A log whose header names another
  save than the area on disk (the area was saved some other way since) can't be applied to it, and is set aside as
  `<name>.session.jsonl.stale-<time>`.
- **A line cut short** by a crash is the last line of the log, and was never acknowledged: it is dropped.
- **An editor differs** from the save (a bug, or a command that failed differently): told to resync, it loads the snapshot and
  the log after it. Its own commands not yet confirmed are applied again and sent again.
- **The engine refuses a command** (its shape, its size): the editor takes it back alone and says so.
- **Too many unsaved changes:** past 20,000 commands or 64 MB since the last save, a command is refused (503, `full`) until a
  save; the editor tries again.
- **Bounds:** 16 participants a session, 64 sessions and 128 streams an engine, 2 MB a command; chat as above.
- **A canvas** can't be shared: its blocks save separately, and a command doesn't say which.
- **The browser build** (`landscaper wasi-request`) answers one request per run and has no sessions.
