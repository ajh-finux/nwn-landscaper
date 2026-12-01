# Editor authoring layer metadata (version 1)

The native saved-area JSON and the JSON tail of the binary export/check
request may include the additive **authoringLayers** object. The native
export header retains that same object. Absence leaves older files unchanged;
no default layers are synthesized by Rust. Version other than 1, null,
malformed fields, duplicate identities or dangling layer references are
refused. A saved copy is returned byte-for-byte on reopen, after validation.

The shared definition lives in the web component's
docs/authoring-layers-contract.md. The native engine preserves the layer
definitions, typed assignment IDs, optional areaId, images and extensions.
It does not reinterpret image positions (area-local metres, angle in radians),
change curves' ownership or bake authoring geometry. Existing paintCurves
records, including optional featureKind and authoringOnly, remain metadata
along with groups, stable ID counters, editorThings and original overrides.
Visibility, opacity and layer locking do not mutate native terrain.

Validation follows the model's required default layer IDs and collection names,
128-character ASCII tokens (letters, digits, underscore, hyphen, dot, colon),
256 UTF-16-unit layer names, 1024-unit entity/area ID strings, safe integer
numeric IDs/order, 1024 layers, 250000 assignments, 4096 images, 32 nesting
levels, 2 million JSON values, 65536-unit strings and 1024-unit keys.
Property weight, if supplied, and opacity must be in [0,1].
Native requests retain their existing 8 MiB total area limit; the envelope
itself also has an 8 MiB serialized limit. Native image source.name must be
a valid saved area name (1–9 lowercase ASCII letters, digits or underscore),
not a filename, URL or module resref guessed from placement. Assignment entity
existence is checked by the authoring editor, not by the native metadata
validator: original records can be lazy or external to the saved JSON.

## Scoped image assets

Use the existing same-origin, authenticated endpoint:

    GET    /api/underlay?name=bay
    PUT    /api/underlay?name=bay
    DELETE /api/underlay?name=bay

For a new reference image, add a URL-encoded stable asset ID:

    GET    /api/underlay?name=bay&layer=scan%3A1
    PUT    /api/underlay?name=bay&layer=scan%3A1
    DELETE /api/underlay?name=bay&layer=scan%3A1

The optional parameter selects an image **asset**, not necessarily the
owning layer definition's ID. Omission (not an empty parameter) selects the
legacy file areas/<name>.underlay, exactly as before. New assets live in
areas/<name>.underlays/<lowercase-unpadded-base32-of-id>.underlay.
Case-sensitive IDs map injectively even on a case-insensitive filesystem.
Dots and colons are encoded; slash, backslash, whitespace, percent characters,
non-ASCII and overlong or empty IDs are refused after query decoding. No
user-supplied path is joined directly. The same ID in a different area
or workspace selects a separate file.

All methods use the existing workspace, area assignment, admin viewing,
same-origin and X-Landscaper: 1 checks. For browser display use the existing
api() authenticated GET followed by response.blob(), URL.createObjectURL
and Image.decode(), just like the legacy underlay. There is no unauthenticated
GET exception for this route. Native magic-byte detection accepts PNG, JPEG,
WebP, GIF and BMP, never a caller-selected MIME type. The existing 16 MiB
per-upload body limit, quota accounting and atomic writes remain. PUT
requires the target area to exist and returns {saved: byteCount}. GET
returns original bytes with their detected Content-Type and no-store;
404 means absent. PUT wrong magic returns 415, oversize/quota returns 413;
invalid area or layer token returns 400, existing assignment/access refusals
remain 403. DELETE returns {removed: name} and removes just the addressed
asset; an already absent image is harmless. It does not edit JSON references.
Clients should save the reference record separately and avoid deleting
bytes still needed by Undo or another record.

A normal area save/reopen preserves all image files. Replacing the entire
area with a new identity clears its image directory as for the old underlay;
deleting an area sets aside its image directory and legacy image with the
working copy. A copy with authoring metadata copies each distinct referenced
self-sourced asset (including a referenced legacy image) once and rewrites
only source.name to the destination. Explicit other-area references remain
references and still require access to that area; missing self-sourced bytes
cause copy to fail rather than silently produce a broken reference. Geometry,
transforms, areaId and other IDs are unchanged. Copy does not recursively
copy other areas or unreferenced files.

## Export/import and cut limitations

Editor export metadata and same-workspace editor-export reopen/import
preserve the envelope, but the image bytes are not embedded in the native
module/hak or the export JSON. Porting across workspaces requires moving
the separately scoped assets through the authorized endpoint or explicit
workspace administration. The existing destructive "reimport original NWN
area" command resets the editor's working copy to native source (with the
old copy kept as .bak); this is not the editor-export import operation and
does not reconstruct authoring metadata from baked geometry.

Canvas cutting can carry shared definitions without global content and
explicitly piece-local envelopes without modifying their coordinates or
source names. Piece-local assignments to objects, things and originals are
retained. Canvas-wide assignments, image transforms, extension payloads,
conflicting definitions and piece-local curve/route assignments whose
geometry is not projected are refused. Existing cut guards for groups,
paintCurves and editorThings remain. No clipping, resampling, inferred
placement, duplicated global membership or generic design-curve baking
is implemented. Area IDs and native source geometry are not reinterpreted.
