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
//   LANDSCAPER_WEB  the editor's checkout (nwn-landscaper-web, with its tests/), default ../nwn-landscaper-web
// Each export runs in its own temporary data folder (XDG_DATA_HOME, so on Linux) and user folder, removed after.

import { spawn, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const [bin, ...only] = process.argv.slice(2);
if (!bin) {
    console.error('usage: node scripts/measure-showcase.mjs LANDSCAPER [AREA...]');
    process.exit(2);
}
const root = path.join(import.meta.dirname, '..');
const showcase = path.join(root, 'docs/assets/showcase');
const web = path.resolve(process.env.LANDSCAPER_WEB || path.join(root, '../nwn-landscaper-web'));
const PORT = 8790;

// The editor's own export request (its export.js), its modules loaded with the shims its tests use; this script's fetch is the
// real one, kept before they swap it.
const realFetch = globalThis.fetch;
const fetchEngine = (url, opts = {}) => realFetch(url, { ...opts, headers: { 'X-Landscaper': '1' } });
await import(pathToFileURL(path.join(web, 'tests/browser.js')).href);
const { Area } = await import(pathToFileURL(path.join(web, 'js/area.js')).href);
const { initExport, areaRequest } = await import(pathToFileURL(path.join(web, 'js/export.js')).href);
let open = null;
initExport({ area: () => open, readOnly: () => false, view: { setMarkers() {} } });

/** Starts `landscaper serve` on fresh folders under `tmp`: the texture library a new install builds, and the Preset skies
 *  the showcase's looks use. */
async function serve(tmp) {
    const env = { ...process.env, XDG_DATA_HOME: path.join(tmp, 'data'), NWN_HOME: path.join(tmp, 'home') };
    for (const d of ['hak', 'modules', 'tlk']) fs.mkdirSync(path.join(env.NWN_HOME, d), { recursive: true });
    execFileSync(bin, ['textures', 'init'], { env, stdio: 'ignore' });
    execFileSync(bin, ['skies', 'get', 'preset-skies'], { env, stdio: 'ignore' });
    const log = fs.openSync(path.join(tmp, 'serve.log'), 'w');
    const p = spawn(bin, ['serve', '--port', String(PORT), '--web', web], { env, stdio: ['ignore', log, log] });
    for (let i = 0; i < 100; i++) {
        await new Promise(r => setTimeout(r, 200));
        const up = await fetchEngine(`http://127.0.0.1:${PORT}/api/me`).catch(() => null);
        if (up?.ok) return { p, env };
    }
    p.kill();
    throw new Error('landscaper serve did not start');
}

/** Exports area file `file` as the editor's Export does: its tiles, its hak's bytes and the seconds it took. */
async function measure(file) {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'ls-measure-'));
    const { p, env } = await serve(tmp);
    try {
        open = Area.fromJSON(JSON.parse(fs.readFileSync(path.join(showcase, file), 'utf8')));
        const { query, body } = areaRequest();
        const start = Date.now();
        const url = `http://127.0.0.1:${PORT}/api/export/job`;
        let job = await (await fetchEngine(`${url}?${query}`, { method: 'POST', body })).json();
        while (job.running) {
            await new Promise(r => setTimeout(r, 2000));
            job = await (await fetchEngine(url)).json();
        }
        if (job.error) throw new Error(`${file}: ${job.error}\n${fs.readFileSync(path.join(tmp, 'serve.log'), 'utf8').slice(-2000)}`);
        // (a model the game lacks is left out of the tiles, and the hak measured smaller than a builder's)
        if (job.result?.missing_models?.length) throw new Error(`${file}: models missing: ${JSON.stringify(job.result.missing_models)}`);
        const hak = path.join(env.NWN_HOME, 'hak', `${open.name}.hak`);
        return {
            tiles: [open.tiles, open.tilesY],
            baked: open.objects.filter(o => o.baked).length,
            hak_bytes: fs.statSync(hak).size,
            seconds: (Date.now() - start) / 1000,
        };
    } finally {
        p.kill();
        fs.rmSync(tmp, { recursive: true, force: true });
    }
}

const list = path.join(showcase, 'index.json');
const entries = JSON.parse(fs.readFileSync(list, 'utf8'));
for (const e of entries) {
    const name = e.area && path.basename(e.area, '.json');
    if (!name || (only.length && !only.includes(name))) continue;
    const m = await measure(e.area);
    e.tiles = m.tiles;
    e.baked = m.baked;
    e.hak_bytes = m.hak_bytes;
    console.log(`${name}\t${m.tiles.join('x')}\t${m.baked} baked\t${m.hak_bytes} bytes\t${m.seconds.toFixed(0)} s`);
    // (written after each area: a long run stopped halfway keeps what it measured)
    fs.writeFileSync(list, `${JSON.stringify(entries, null, 4).replace(/\[\s+(\d+),\s+(\d+)\s+\]/g, '[$1, $2]')}\n`);
}
