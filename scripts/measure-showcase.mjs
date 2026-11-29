// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

// Measures what each showcase area (docs/assets/showcase/index.json) costs to export: it exports each one as the editor does,
// with an empty cache, and writes its `tiles`, its `baked` objects and its hak's size (`hak_bytes`) into index.json, for the
// handbook's showcase page and the editor's File → Open a showcase. Run it again after an engine change that changes what an
// export writes.
//
// Usage: node scripts/measure-showcase.mjs LANDSCAPER [AREA...]
//   LANDSCAPER      the engine to export with (a release's `landscaper`, or target/release/landscaper)
//   AREA            only these areas (lsforest...); all of them by default
//   NWN_ROOT        the game install, as for any export
// Each export (`landscaper export` of the area's file, which exports it as the editor's Export does) runs in its own temporary
// data folder (XDG_DATA_HOME, so on Linux) and user folder, removed after.

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const [bin, ...only] = process.argv.slice(2);
if (!bin) {
    console.error('usage: node scripts/measure-showcase.mjs LANDSCAPER [AREA...]');
    process.exit(2);
}
const root = path.join(import.meta.dirname, '..');
const showcase = path.join(root, 'docs/assets/showcase');

/** Exports area file `file` as the editor's Export does, on fresh folders with the texture library a new install builds and
 *  the Preset skies the showcase's looks use: its tiles, its baked objects, its hak's bytes and the seconds it took. */
function measure(file) {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'ls-measure-'));
    try {
        const env = { ...process.env, XDG_DATA_HOME: path.join(tmp, 'data'), NWN_HOME: path.join(tmp, 'home') };
        for (const d of ['hak', 'modules', 'tlk']) fs.mkdirSync(path.join(env.NWN_HOME, d), { recursive: true });
        execFileSync(bin, ['textures', 'init'], { env, stdio: 'ignore' });
        execFileSync(bin, ['skies', 'get', 'preset-skies'], { env, stdio: 'ignore' });
        const area = JSON.parse(fs.readFileSync(path.join(showcase, file), 'utf8'));
        const start = Date.now();
        try {
            execFileSync(bin, ['export', path.join(showcase, file)], { env, stdio: ['ignore', 'ignore', 'pipe'] });
        } catch (e) {
            throw new Error(`${file}: ${e.stderr?.toString().slice(-2000) ?? e.message}`);
        }
        const seconds = (Date.now() - start) / 1000;
        const report = JSON.parse(fs.readFileSync(path.join(env.XDG_DATA_HOME, 'landscaper/exports', `${area.name}_nwn`, 'report.json'), 'utf8'));
        // (a model the game lacks is left out of the tiles, and the hak measured smaller than a builder's)
        if (report.missing_models?.length) throw new Error(`${file}: models missing: ${JSON.stringify(report.missing_models)}`);
        return {
            tiles: [area.tiles, area.tilesY ?? area.tiles],
            // (a save leaves `baked` out when it is true)
            baked: (area.objects ?? []).filter(o => ('baked' in o ? o.baked : true)).length,
            hak_bytes: fs.statSync(path.join(env.NWN_HOME, 'hak', `${area.name}.hak`)).size,
            seconds,
        };
    } finally {
        fs.rmSync(tmp, { recursive: true, force: true });
    }
}

const list = path.join(showcase, 'index.json');
const entries = JSON.parse(fs.readFileSync(list, 'utf8'));
for (const e of entries) {
    const name = e.area && path.basename(e.area, '.json');
    if (!name || (only.length && !only.includes(name))) continue;
    const m = measure(e.area);
    e.tiles = m.tiles;
    e.baked = m.baked;
    e.hak_bytes = m.hak_bytes;
    console.log(`${name}\t${m.tiles.join('x')}\t${m.baked} baked\t${m.hak_bytes} bytes\t${m.seconds.toFixed(0)} s`);
    // (written after each area: a long run stopped halfway keeps what it measured)
    fs.writeFileSync(list, `${JSON.stringify(entries, null, 4).replace(/\[\s+(\d+),\s+(\d+)\s+\]/g, '[$1, $2]')}\n`);
}
