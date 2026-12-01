# Share live

Several people can edit one area at once. Everyone who has it open sees each change as it is made: a stroke when the brush
lifts, a thing as it is placed. [The design](../DESIGN-shared-editing.md) explains how the engine keeps everyone's area the
same.

## Share an area

1. Open the area. It must be saved once: a new area is, as soon as it is made.
2. Click **Share live** in the top bar. On your own machine, give the name the others see you by; on a team server it is
   your sign-in name.
3. The status bar lists who is in: `Live: Ann (you), Bob`.

Anyone who then opens the area on the same engine joins at once. **Sharing live** again leaves; the last change is saved first,
and autosave takes over again.

![Two editors sharing live1: the Sharing live button, and Live: Ann, Bob (you) in the status bar](../assets/handbook/share-live.webp)

## While shared

- **Saving:** the engine saves the area a second or so after everyone stops changing it. Each editor's own autosave is off.
- **Undo and redo** take back only your own latest change: if someone changed the area after it, the status bar says whose
  change is the latest, and nothing is undone. A change from before someone joined can't be undone either.
- **The connection drops:** the status bar says `connection lost: edits wait, reconnecting…`, the tools stop taking edits,
  and the editor reconnects by itself. Nothing is lost when the engine restarts.
- **Canvases** can't be shared live, only single areas.
- **Who can join:** on your own machine the engine answers this machine only, so the editors sharing are browser tabs on it.
  On a team server each workspace is its owner's, so it is you on several computers. Inviting someone else in comes later.
