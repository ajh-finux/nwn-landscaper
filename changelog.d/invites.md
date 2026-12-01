<!-- markdownlint-disable-file MD041 -->
- **Invites: other team users edit an area live, in its owner's workspace.** The owner of an area (or an admin) invites named
  team users, with an optional end (`POST /api/invites`, `/api/invites/revoke`, `GET /api/invites`, `/api/invites/shared`,
  `/api/invites/people`), kept in `invites.json` beside `assignments.json`: a file that doesn't parse stops the server. An
  invitee's requests carry `in=<owner>` and are checked in one place: they reach only that area's live session and what the
  editor reads to show it, never another area, export, publish, save, delete, scripts, blueprints or uploads. Revoking, or an
  invite running out, takes them out of the live session at once. An invite to an area imported from the module stands while
  the owner's assignment does. The audit log records invites, revokes, joins and refusals
  ([Invites](../docs/TEAM-SERVER.md#invites), [Share live](../docs/handbook/share-live.md#invite-others-on-a-team-server)).
