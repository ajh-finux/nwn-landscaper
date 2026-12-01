<!-- markdownlint-disable-file MD041 -->
- **Share live: several editors on one area at once.** The engine keeps one ordered log of the area's edit commands and pushes it
  to every editor in the session as Server-Sent Events, each stream on a thread of its own; it saves what one editor uploads
  through the area's own save, and keeps the changes not saved yet in `areas/<name>.session.jsonl`, so a restart loses none.
  While an area is shared its own save and delete are refused (409, `live`)
  ([Share live](../docs/handbook/share-live.md), [the design](../docs/DESIGN-shared-editing.md)).
