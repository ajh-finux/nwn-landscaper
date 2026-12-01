<!-- markdownlint-disable-file MD041 -->
- **An AI in the session: MCP participants and the session's chat.** A live session has a chat on its event stream
  (`POST /api/session/chat`, a `chat` event, the last 50 messages in each hello and join; 2,000 characters a message, kept in
  memory, never part of the area or its undo). A participant joins with a `kind`, `agent` for an AI through landscaper-web's
  MCP server, and presence says which. `POST /api/session/look` draws an AI's copy of the area in game with nwn-bake: exported
  into a scratch folder (never the user's `hak` or `modules`), one view at a time, as a heavy job, cached by the area and the
  view; refused without the game's files ([An AI in the session](../docs/handbook/mcp.md),
  [the design](../docs/DESIGN-shared-editing.md#ai-participants)).
