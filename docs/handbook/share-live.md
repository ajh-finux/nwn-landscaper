# Share live

Several people can edit one area at once. Everyone who has it open sees each change as it is made: a stroke when the brush
lifts, a thing as it is placed. [The design](../DESIGN-shared-editing.md) explains how the engine keeps everyone's area the
same.

## Share an area

1. Open the area. It must be saved once: a new area is, as soon as it is made.
2. Click **Share live** in the top bar. On your own machine, give the name the others see you by; on a team server it is
   your sign-in name.
3. The status bar lists who is in: `Live: Ann (you), Bob`.

Anyone who then opens the area on the same engine joins at once. On a team server nobody else can open an area in your
workspace on their own: invite them ([below](#invite-others-on-a-team-server)), and the button and the status line say so.
**Sharing live** again leaves; the last change is saved first, and autosave takes over again.

![Two editors sharing live1: the Sharing live button, and Live: Ann, Bob (you) in the status bar](../assets/handbook/share-live.webp)

## While shared

- **Saving:** the engine saves the area a second or so after everyone stops changing it. Each editor's own autosave is off.
- **Undo and redo** take back your own changes, your last 40, even when others have changed the area since. Ctrl+Z undoes
  your latest change and leaves everyone else's as they made it: where someone has painted, raised or moved something over
  part of your change since, that part stays theirs, and the status bar says so (`Partly undone: 12 parts others changed since
  stay as they left it.`). Ctrl+Y makes your change again, in the same way. Others' undo never takes back your changes.
- **A change too big to undo while shared**, such as a whole heightmap, says so when you press Ctrl+Z, and stays; the next
  Ctrl+Z goes on to the change before it. Undo waits a moment after a change, until the change has reached the others.
- **The connection drops:** the status bar says `connection lost: edits wait, reconnecting…`, the tools stop taking edits,
  and the editor reconnects by itself. Nothing is lost when the engine restarts.
- **Chat:** while the area is shared, the chat at the lower right talks to everyone in the session. Its × closes it; **Chat**
  in the status bar opens it again. The chat is no part of the area: it isn't saved with it, and undo leaves it alone.
- **An AI can join** through MCP, from Claude Code, Claude Desktop or another AI client: the list says `Claude (AI)`, and it
  edits, looks and chats as a participant. See [An AI in the session](mcp.md).
- **Canvases** can't be shared live, only single areas.
- **Who can join:** on your own machine the engine answers this machine only, so the editors sharing are browser tabs on it.
  On a team server each workspace is its owner's: it is you on several computers, and the people you invite (below).

## Invite others on a team server

On a team server you can let other team users edit one of your areas with you, live, in your workspace.

1. Open the area, then **File, Invite…**.
2. Type or pick their sign-in name, choose how long (**Until I revoke it**, or 1 hour up to 30 days), and click **Invite**.
3. The dialog lists who is invited and until when. **Revoke** ends someone's invite.

The person you invite finds the area in **File, Open**, under **Shared with me**. Opening it joins its live session at once,
whether or not you are editing it then; the top bar says `editing alice's town by invite`, with **Back to mine**. They see
the area and its pictures and things, and edit it with you. They can't export, check, publish, save a version of or delete it,
open your other areas, or see your scripts, blueprints and uploads; those menu items are off, and the engine refuses them.

- **Revoking, or an invite running out,** ends their session at once (within 5 seconds for one that runs out): a message
  says why, their changes until then stay in the area, and **Back to my workspace** takes them to their own areas.
- **Deleting the area** ends its invites. A new area of the same name needs new ones.
- **An area imported from the module** can be shared while your assignment of it stands: when it ends, so do the invites you
  made. An admin's invite doesn't need your assignment.
- **Admins** can invite people to anyone's area, from **Open** on that person's workspace (read-only for the admin), and see
  every invite in the Activity log.

On your own machine there are no invites yet: sharing is between your own browser tabs.
