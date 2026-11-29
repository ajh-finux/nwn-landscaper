# Blend-ground stills (docs/DESIGN-blend-ground.md)

How the master and prototype stills were made on xora: `export-showcase.mjs` (scripts/measure-showcase.mjs, keeping its output,
`OUT=<dir>`, `LS_BLEND_GROUND=1` for the prototype), then `client-prep.sh TAG AREA` and `stills.py` (off-screen client, Xvfb and
Mesa from ~/rs-step1/xroot) with the module's OnClientEnter set to `ls_tour` (compiled from `ls_tour.nss`). Paths are xora's.
