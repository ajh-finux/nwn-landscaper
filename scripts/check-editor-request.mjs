// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

// Checks that `landscaper export` and `check` of an area file as the editor saves it send the engine what the editor's Export
// does: for each area file given (every showcase area by default), the request the engine makes of it (src/editor_area.rs,
// `landscaper editor-request`) against the editor's own (its export.js areaRequest, after Area.fromJSON). The heights and the
// paint must be the same bytes, the JSON the same values, the query the same settings. Run it after a change to how the editor
// opens or sends an area (area.js, band.js, things.js, ambience.js, export.js) or to src/editor_area.rs.
//
// Usage: node scripts/check-editor-request.mjs LANDSCAPER [AREA.json...]
//   LANDSCAPER      the engine (target/release/landscaper)
//   LANDSCAPER_WEB  the editor's checkout (nwn-landscaper-web, with its tests/), default ../nwn-landscaper-web

import { execFileSync } from 'node:child_process';
import { isDeepStrictEqual } from 'node:util';
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const [bin, ...given] = process.argv.slice(2);
if (!bin) {
    console.error('usage: node scripts/check-editor-request.mjs LANDSCAPER [AREA.json...]');
    process.exit(2);
}
const root = path.join(import.meta.dirname, '..');
const web = path.resolve(process.env.LANDSCAPER_WEB || path.join(root, '../nwn-landscaper-web'));
const showcase = path.join(root, 'docs/assets/showcase/areas');
const files = given.length ? given : fs.readdirSync(showcase).filter(f => f.endsWith('.json')).map(f => path.join(showcase, f));

// The editor's modules, loaded with the shims its tests use.
await import(pathToFileURL(path.join(web, 'tests/browser.js')).href);
const { Area } = await import(pathToFileURL(path.join(web, 'js/area.js')).href);
const { initExport, areaRequest } = await import(pathToFileURL(path.join(web, 'js/export.js')).href);
let open = null;
initExport({ area: () => open, readOnly: () => false, view: { setMarkers() {} } });

/** A request's body split into its heights and paint (`samples` of each) and its JSON. */
function split(body, samples) {
    const grids = samples * 5;
    return { grids: Buffer.from(body.subarray(0, grids)), json: JSON.parse(Buffer.from(body.subarray(grids)).toString('utf8')) };
}

/** Where `a` (the editor's) and `b` (the engine's) first differ, and how. */
function firstDifference(a, b, at = '') {
    if (a && b && typeof a === 'object' && typeof b === 'object')
        for (const k of new Set([...Object.keys(a), ...Object.keys(b)]))
            if (!isDeepStrictEqual(a[k], b[k])) return firstDifference(a[k], b[k], `${at}.${k}`);
    return `${at || 'the value'}: editor ${JSON.stringify(a)}, engine ${JSON.stringify(b)}`;
}

let failed = 0;
for (const file of files) {
    open = Area.fromJSON(JSON.parse(fs.readFileSync(file, 'utf8')));
    const editor = areaRequest();
    const engine = JSON.parse(execFileSync(bin, ['editor-request', file], { maxBuffer: 1 << 28 }).toString('utf8'));
    const q = new URLSearchParams(editor.query),
        eq = new URLSearchParams(engine.query);
    const halo = Number(q.get('halo') ?? 0);
    const samples = (Number(q.get('tiles')) * 16 + 1 + 2 * halo) * (Number(q.get('tilesY')) * 16 + 1 + 2 * halo);
    const a = split(editor.body, samples),
        b = split(Buffer.from(engine.body, 'base64'), samples);
    const problems = [];
    // (the query's numbers as the engine reads them: "6" and "6.0" are the same roof)
    const settings = p => Object.fromEntries([...p].map(([k, v]) => [k, v === '' || Number.isNaN(Number(v)) ? v : Number(v)]));
    if (!isDeepStrictEqual(settings(q), settings(eq))) problems.push(`query: editor ${editor.query}, engine ${engine.query}`);
    if (a.grids.length !== b.grids.length) problems.push(`grids: editor ${a.grids.length} bytes, engine ${b.grids.length}`);
    else if (!a.grids.equals(b.grids)) {
        let k = 0;
        while (a.grids[k] === b.grids[k]) k++;
        problems.push(`grids differ from byte ${k} (${k < samples * 4 ? `height of sample ${(k / 4) | 0}` : `paint of sample ${k - samples * 4}`})`);
    }
    for (const key of new Set([...Object.keys(a.json), ...Object.keys(b.json)]))
        if (!isDeepStrictEqual(a.json[key], b.json[key])) problems.push(`${key} differs: ${firstDifference(a.json[key], b.json[key])}`);
    // (the JSON's text too: the engine keeps the order of its keys and its numbers' digits in the export's header)
    const text = body => Buffer.from(body.subarray(samples * 5)).toString('utf8');
    if (!problems.length && text(editor.body) !== text(Buffer.from(engine.body, 'base64'))) problems.push('the JSON is the same but not written the same');
    console.log(`${path.basename(file)}\t${problems.length ? `DIFFERENT: ${problems.join('; ')}` : 'same'}`);
    failed += problems.length ? 1 : 0;
}
process.exit(failed ? 1 : 0);
