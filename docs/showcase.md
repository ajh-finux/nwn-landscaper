# Showcase

Areas made in the Landscaper, filmed in the game. Each card is a short clip of one area, with a still of it. **Open in
Landscaper** opens the area in [the Landscaper in your browser](handbook/try.md); **Download** saves its file, for File → Open
area from a file there, or to keep.

Under each area, what it costs to export: its size in tiles (10 m each), the size of the hak its export writes, and how many
objects are baked into its tiles (thousands of trees are what make the forest's and the swamp's haks large). Sizes are in MB of
1,048,576 bytes, as Windows and the editor count them. A team's review service may limit what it publishes (**Try on dev**
takes any size).

<!-- showcase -->

## Adding an area

Add an entry to `docs/assets/showcase/index.json`, the gallery's list in its order, and put the still beside it. An entry
has a `title` (the area's name), a `text` (one line: what it shows), a `still` (a WebP or PNG picture, 1280 wide at most), a
`clip` and an `area`; paths are from that folder. The clip itself stays out of the repository: upload it to the `showcase`
release and give its path as `clips/<file>.mp4` (or a video's address, or a page that plays it); the docs workflow copies
the release's clips into the site when it builds it. The area itself, as the Landscaper saved it (Download area), goes under
`areas/`, named in the entry's `area`. An entry with no still and no clip shows "Clip to come".

Then measure it: `node scripts/measure-showcase.mjs LANDSCAPER lsname` (with `NWN_ROOT` set, and the editor's checkout beside
this one or in `LANDSCAPER_WEB`) exports it with that `landscaper` from an empty cache and writes its `tiles`, `hak_bytes` and
`baked` into the entry. Run it with no area name after an engine change that changes what an export writes: it measures them
all (25 minutes on eight slow cores); then update the Vault page's captions (`vault/page.yml`) to match.

The editor carries the same folder (but the clips) as its `showcase/`, for **File → Open a showcase**:
`scripts/pack-showcase.sh` copies it wherever the editor is packed.
