# NWN Landscaper

Draw terrain in your browser and get a Neverwinter Nights: Enhanced Edition area. For builders of a persistent world, on their own
machine or on a team server.

- **Terrain to area:** turns a sculpted and painted heightmap into a tileset and an area, with the paths creatures need to walk it.
- **Objects:** places creatures, doors, triggers and the rest.
- **Module and haks:** builds the module and the haks it needs.
- **Import:** imports existing areas to rework.
- **Blueprints:** edits creature and item blueprints, conversations and scripts, in the browser.

Two programs: this repository is the engine (Rust; it reads your NWN install, builds the areas and serves the editor) and
[nwn-landscaper-web](https://github.com/plenarius/nwn-landscaper-web) is the editor (three.js). It runs on your own machine, or as a team
server on your own domain where each builder has a workspace.

Made for [Layonara](https://layonara.com)'s builders. The code is configurable for any module ([docs/CONFIGURATION.md](docs/CONFIGURATION.md)).

## Install

Install the app for your system from the [releases](https://github.com/plenarius/nwn-landscaper/releases). It opens the editor in
a window of its own, with the engine inside it: no browser, no terminal window.

- **Windows 10 and 11:** `nwn-landscaper-X.Y.Z-windows-x86_64-setup.exe`, which installs for you alone (no administrator), or
  `winget install Plenarius.NWNLandscaper`.
- **macOS 11 and newer** (Apple silicon and Intel): `nwn-landscaper-X.Y.Z-macos-universal.dmg`; drag NWN Landscaper to
  Applications. The first start asks whether to open an app downloaded from the internet. Or with Homebrew:
  `brew install --cask plenarius/tap/nwn-landscaper`.
- **Linux:** `nwn-landscaper-X.Y.Z-linux-x86_64.AppImage`, or `nwn-landscaper_X.Y.Z_amd64.deb` for Debian 12, Ubuntu 22.04 and
  newer.

The first start looks for the game, asks for its folder when it can't find it, and builds the texture library from it. The
editor's **Help** menu opens the data folder and the log. The handbook has a page for each system:
[Windows](docs/handbook/install-windows.md), [macOS](docs/handbook/install-macos.md), [Linux](docs/handbook/install-linux.md),
and [the first start](docs/handbook/first-start.md). The installers came with 0.7.0; earlier releases have only the archives.

**The program alone** is still in each release, for the command line, a server, or your own browser: a zip (Windows) or tar
archive (macOS, Linux) with the engine and the editor in `web/` beside it. Unpack it anywhere and start `landscaper.exe` or
`landscaper`; a terminal window shows the game and user folder it found, and your browser opens the editor at
<http://127.0.0.1:8765/> (or the next free port). `QUICKSTART.txt` in the archive says what to set when it can't find the game
([The program alone](docs/handbook/program-alone.md)).

**Without installing anything,** [try it in your browser](https://landscaper.layonara.com/try/).

Each download holds the engine and the editor of the same release, so you need nothing else but the game. Check a download
against `SHA256SUMS` on the release page.

To build it from source instead, see [docs/SELF-HOSTING.md](docs/SELF-HOSTING.md) and "Development" below.

## You need

- **Neverwinter Nights: Enhanced Edition**, the game itself (not only the dedicated server's download, which lacks the shaders the
  Landscaper builds on). The Landscaper reads the game's files and ships none of them.
- **A user folder whose `hak/` and `modules/` it may write in:** exports go there. The game makes it when it first starts.
- **`nwn_gff`** from [neverwinter.nim](https://github.com/niv/neverwinter.nim) on your `PATH`, only for **Package for your
  module…**.
- **Linux, Windows or macOS.** It is developed and tested on Linux. The release builds are checked on all three systems, but
  exports on Windows and macOS have had less use.
- To build it from source: **Rust 1.98 or newer**, a C++ compiler and cmake (for glslang, which nwn-bake builds with), and the
  editor's files.

[docs/SELF-HOSTING.md](docs/SELF-HOSTING.md) lists everything.

## Run

[docs/SELF-HOSTING.md](docs/SELF-HOSTING.md): on your own machine, or as a team server with Docker. The engine and the editor
change together: use both from the same release (the same `vX.Y.Z` tag in each), or the engine from its `master` branch and the
editor from its `main` branch, and update them together (SELF-HOSTING.md, "Updating").

## Use

`landscaper --help` lists the commands. `--root`, `--user`, `--tlk` and `--jobs` work before or after any command (the same names
as nwn-bake's options; [docs/CONFIGURATION.md](docs/CONFIGURATION.md)).

### serve

The editor, at the address it prints. At start it prints the game install, the user folder and the module it found.

```sh
landscaper serve --web ../nwn-landscaper-web
```

`--port` (8765) and `--bind` (127.0.0.1) say where it listens; `--team` runs a team server behind a sign-in proxy
([docs/TEAM-SERVER.md](docs/TEAM-SERVER.md)). Without `--team`, an address other machines can reach needs `--allow-remote`.

The editor talks to it over an HTTP API under `/api/`, which changes with the editor (CHANGELOG.md). A script may call it too, with
the header `X-Landscaper: 1` (docs/TEAM-SERVER.md, "Requests from other sites"). For example,
`GET /api/blueprint-fields?kind=placeable&resref=plc_chest1` answers a blueprint's own settings
(`{ "kind", "resref", "fields": { "Useable": 1, "Locked": 0, ... } }`; on/off settings as `1` or `0`, a setting the blueprint
doesn't have left out), and 404 when there is no such blueprint.

### import

An existing area into the editor, from its files or from a module, under the name the editor shows it by.

```sh
landscaper import ~/nwn-module/src/elmwood.are.json elmwood
landscaper import mymodule.mod:elmwood elmwood
```

A third argument says where the import goes (default: the exports folder in the data folder). An area more than 32 tiles a side,
or one whose tile list doesn't match its size, is refused before the game is opened. A re-import that fails keeps the earlier
import as it was.

### export

An area file into the game, exactly as the editor's Export does it: its hak into the user folder's `hak/`, its module into
`modules/`. The file is the area as the editor keeps it (its copy in the data folder's `areas/`, File → Download area, or a
showcase area in `docs/assets/showcase/areas/`), or the header an export left in the exports folder (`<name>.json`). An
editor's file goes through the same steps as the editor's Export, its band round the area included, so the hak and the
module are byte for byte the editor's. A module already there only takes the new tiles. It prints a summary; `report.json`
beside the module has the whole report.
The module is replaced in one step and the one before is kept as `<module>.mod.bak`; a failed export leaves the module and the
hak as they were.

Each entrance's door is tagged `<area>_ent<id>`, from the entrance's own id, so taking out another entrance renames nothing. On a
re-export, the door of an entrance taken out is removed from the module and listed in the report (`updated.doors_removed`);
doors placed by hand stay.

```sh
landscaper export ~/.local/share/landscaper/areas/elmwood.json
landscaper export docs/assets/showcase/areas/lsplains.json
```

### check

The export's analysis of an area file (either kind `export` takes), without building anything, as the editor's Check paths
does: a summary line, then each warning and where it is. `--json` prints the whole report. An object, thing or entrance more than 10 m outside the area, an object scaled outside 0.1 to 5, or a
value that isn't a number stops the check and the export with a message naming it.

```sh
landscaper check ~/.local/share/landscaper/areas/elmwood.json
```

### textures

The texture library the editor paints with. The first start builds the starter set from your game's files; `textures` adds more.

```sh
landscaper textures init                          # the starter set again, adding what is missing
landscaper textures init --pictures ./pics        # the starter set from pictures named by id, no game
landscaper textures add my-textures.json          # the game's or your haks' textures, by name
landscaper textures build ~/pictures/ground --category Grass --surface 3
landscaper textures list
landscaper textures list-packs                    # texture packs: installed, and on offer
landscaper textures get some-pack                 # install one (its id, a URL or a .zip)
landscaper textures remove-pack some-pack
```

Texture packs are described in [docs/TEXTURE-PACKS.md](docs/TEXTURE-PACKS.md), with how to make one (`textures pack`).

### marker

Whose export a hidden mark belongs to (a team server's `ls_ref` variable, or `ref:<id>` in an area's comments).

```sh
landscaper marker 3f9a0c12b7de
```

### dev-pack

A test module for a dev server, made from the production module and a builder's export, entered from a waypoint of an existing
area; how it reaches the dev server is up to you. The editor doesn't use it: its Try on dev goes through the review service.

```sh
landscaper dev-pack prod.mod elmwood.mod ~/nwn/hak town01 WP_Gate out/
```

## Documents

The documents below, with a step-by-step handbook for builders, are also a site:
<https://landscaper.layonara.com/> (`mkdocs serve` with `requirements-docs.txt` installed shows it locally).

- [docs/handbook/](docs/handbook/index.md): the builder's handbook, one tool a page.
- [docs/SELF-HOSTING.md](docs/SELF-HOSTING.md): running it on your machine, or as a team server with Docker.
- [docs/CONFIGURATION.md](docs/CONFIGURATION.md): every setting.
- [docs/BUILDER-WORKFLOW.md](docs/BUILDER-WORKFLOW.md): building an area.
- [docs/TEAM-SERVER.md](docs/TEAM-SERVER.md): the team server.
- [docs/REVIEW-SERVICE.md](docs/REVIEW-SERVICE.md): the calls a review service answers, to write one.
- [docs/DEBUGGING.md](docs/DEBUGGING.md): the `LS_*` debugging switches.
- [docs/TEXTURE-PACKS.md](docs/TEXTURE-PACKS.md): texture packs: installing them, their format, the index, making one.
- [docs/REAL-SKIES.md](docs/REAL-SKIES.md): Savant1974's Real Skies made fit for NWSync, for any module.
- [docs/PRESET-SKIES.md](docs/PRESET-SKIES.md): the first sky pack, a sky for each preset, from Savant1974's Real Skies.
- [MOONGLOW.md](MOONGLOW.md): the Moonglow version the Landscaper is pinned to, and how to move it.
- [CHANGELOG.md](CHANGELOG.md): what changed in each version.
- [SECURITY.md](SECURITY.md): reporting a security problem.

## Development

`cargo build --release` builds the engine, and `cargo test --workspace --locked` runs its tests and the desktop app's.
`scripts/check.sh` runs every check of the code and documentation standard, [STYLE.md](STYLE.md); run it before you push.
Run `scripts/precheck.sh` before every push: in seconds (after a first build) it runs the checks first pushes most often fail
(formatting, clippy, the `LS_*` switch list, the changelog's fragments, Vale and markdownlint on the changed files).

The desktop app is `app/` (Tauri, [docs/DESIGN-desktop-app.md](docs/DESIGN-desktop-app.md)): the editor in a window of its own,
with the engine inside it on 127.0.0.1:8766, at `/?app` so the editor knows. Only there does the engine answer
`POST /api/app/open` (`{"what": "data" | "log" | "folders"}`: 204, or `{"error": ...}` with 409), which the app answers
through `serve_local`'s handler. `cargo run -p nwn-landscaper` starts it; outside a bundle it finds the editor as
`landscaper serve` does (`LANDSCAPER_WEB`, or a `nwn-landscaper-web` checkout beside this one). On Linux it needs WebKitGTK's
development files (`libwebkit2gtk-4.1-dev` and `libxdo-dev` on Debian and Ubuntu). Started from a terminal it prints there;
otherwise to `landscaper.log` in the data folder, the start before kept as `landscaper.previous.log`.

A change that users would notice gets a changelog entry as a file of its own, `changelog.d/<short-name>.md`, holding the bullet
(or bullets) it would have put under `## Unreleased` in CHANGELOG.md, in the same style, with links to our files written from
`changelog.d/` (`../docs/X.md`). Don't edit CHANGELOG.md itself: each
pull request's own file means two of them never conflict there. The release folds the files into its section
(`scripts/changelog.sh`); `scripts/changelog.sh preview` shows them as that section, and `scripts/changelog.sh check` (run by
CI) checks them.

A change a builder sees also updates the handbook page that covers it (`docs/handbook/`), in the same pull request, with a new
screenshot when the old one no longer shows it. In a pull request's CI, `scripts/changelog.sh check` warns (and doesn't fail)
when the pull request adds a `changelog.d/` file but changes nothing under `docs/`.

The tests that need the game's files are ignored by default, as CI has no game: the export, re-export and import cycle
(`tests/game_cycle.rs`), an import into a folder of its own (`tests/import_dir.rs`), entrance doors (`tests/entrance_doors.rs`),
packages in both module layouts (`tests/package_layouts.rs`), a conversation and a blueprint's fields. Where there is an install,
run them too with `NWN_ROOT=<the game> cargo test --workspace --locked -- --include-ignored` (about ten minutes in a debug
build; the package test also needs `nwn_gff` on the `PATH`).

[nwn-bake](https://github.com/plenarius/nwn-bake), the library that reads the game's files and draws the pictures, is a
repository of its own; `Cargo.toml` takes it as a git dependency at a release tag. Changes to it go through pull requests there,
and reach the Landscaper with the next release. To work on both at once, point Cargo at a local checkout of nwn-bake with a
`[patch]` section that you do not commit:

```toml
[patch."https://github.com/plenarius/nwn-bake"]
nwn-bake = { path = "../nwn-bake/nwn-bake" }
```

`tests/nwn_bake_split.rs` checks that the Landscaper pins the same Moonglow as that release ([MOONGLOW.md](MOONGLOW.md)), and that
the files every repository following STYLE.md shares word for word are the same as nwn-bake's at that tag.

### Releases

The engine and the editor (nwn-landscaper-web) change together, so each release tags **both repositories with the same
`vX.Y.Z`**, the version in this repository's `Cargo.toml`. Tag the editor first: the tag here starts
`.github/workflows/release.yml`, which packs the editor of the same tag with the engine for each system and makes a draft release
to check and publish by hand. The self-host image (`deploy/self-host/Dockerfile`) builds the editor
of that tag by default (`WEB_REF`), and `tests/release.rs` fails when its default and `Cargo.toml`'s version disagree: bump both
in the release's pull request, with `app/Cargo.toml`'s version (the app's own test checks it follows the engine's), then tag
the two repositories.

A release, step by step:

1. In each repository, a pull request that runs `scripts/changelog.sh release X.Y.Z`: `## Unreleased`, if there is one, and
   every `changelog.d/` file become the version's section, which the release's notes are made from. Here, also bump by
   hand `Cargo.toml`'s and `app/Cargo.toml`'s versions, `Cargo.lock` (`cargo update -w`) and the self-host image's `WEB_REF`.
2. Merge both, tag the editor `vX.Y.Z`, then this repository. The release workflow fails if a `changelog.d/` file is left at
   the tag.
3. Check the draft release and publish it.

Between releases a build says `+dev` after the last release's version while `changelog.d/` holds an entry, or CHANGELOG.md
starts with `## Unreleased`: the engine counts its own when it is built (`build.rs`), and lists the editor's at `/changelog.d/`
for the editor to say the same.

When the engine moves to a new nwn-bake release (`Cargo.toml`'s tag), also run `scripts/shared-files.sh --pin vX.Y.Z` in
nwn-landscaper-web with that tag, so its shared files (STYLE.md and the check configurations) stay pinned to the same nwn-bake
release as the engine's (`tests/nwn_bake_split.rs` checks the engine's own copies).

## Credits

- [Moonglow](https://github.com/jadzziaa/moonglow-toolset): the crates that read and write the game's files (GPL-3.0).
- [neverwinter.nim](https://github.com/niv/neverwinter.nim): `nwn_gff`, run as a separate program (MIT).
- [tiny_http_dh](https://github.com/dheijl/tiny-http-dh) 0.12.4, the maintained fork of
  [tiny_http](https://github.com/tiny-http/tiny-http), the HTTP server: in `vendor/tiny_http` with a patch of ours that limits
  how long a connection may wait and how large a request's head may be
  ([vendor/tiny_http/LANDSCAPER.md](vendor/tiny_http/LANDSCAPER.md)). MIT or Apache-2.0.
- The tile shaders in the hak the Landscaper builds (shadows, triplanar textures) are the game's stock lit shaders (`fslit` and
  `vslit`) and their lighting (`inc_lighting`), read from your install and changed at run time (`src/shared.rs`); no copy of
  them is in this repository or its releases.

## Licence

Copyright (C) 2026 plenarius

This program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as
published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for more details.

You should have received a copy of the GNU General Public License along with this program. If not, see
<https://www.gnu.org/licenses/>.

- The Landscaper's own source code is licensed under the **GNU General Public License, version 3 or (at your option) any later
  version** (`GPL-3.0-or-later`). The full text is in `LICENSE`.
- Moonglow is licensed under **GPL-3.0 only**. The Landscaper's binaries include Moonglow, so **its binaries are under GPL-3.0**
  (version 3 only).
- `src/pathnodes.json` is measured data: where each tile layout puts its path nodes and exit points, measured on a real game
  install by watching the server route creatures ([research/FINDINGS.md](research/FINDINGS.md)). It holds no file or code from
  the game, and is under **CC0-1.0** (`LICENSES/CC0-1.0.txt`).
- The particle pack (`packs/particles/`: its models, textures, `pack.json` and sample `placeables.2da` rows) is under **CC0-1.0**
  (`packs/particles/LICENSE`), so any team can ship it in its haks. Everything else stays `GPL-3.0-or-later`.
