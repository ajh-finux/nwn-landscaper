// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

// The licences of the packages the MCP server ships with (landscaper-web's mcp/node_modules, as .github/workflows/release.yml
// packs it): each package's name, version, licence and licence text, as one text file for the archive. Stops on a package whose
// licence isn't one we can ship beside the program without asking, so a new dependency is looked at before it goes out.
//
// Usage: node scripts/mcp-licences.mjs MCP_DIR > THIRD-PARTY-LICENSES-MCP.txt

import fs from 'node:fs';
import path from 'node:path';

const ALLOWED = new Set(['MIT', 'ISC', 'BSD-2-Clause', 'BSD-3-Clause', 'Apache-2.0', '0BSD', 'BlueOak-1.0.0']);

const dir = process.argv[2];
if (!dir) {
    console.error('usage: node scripts/mcp-licences.mjs MCP_DIR');
    process.exit(2);
}

/** Every installed package's folder below `modules` (scoped ones too, and packages nested in another's node_modules). */
function packages(modules) {
    if (!fs.existsSync(modules)) return [];
    const out = [];
    for (const name of fs.readdirSync(modules)) {
        if (name.startsWith('.')) continue;
        const p = path.join(modules, name);
        if (name.startsWith('@')) out.push(...packages(p).filter(q => path.dirname(q) === p));
        else if (fs.existsSync(path.join(p, 'package.json'))) out.push(p, ...packages(path.join(p, 'node_modules')));
    }
    return out;
}

/** A package.json's licence as one SPDX expression ("(MIT OR Apache-2.0)" is fine when any part is allowed). */
function licenceOf(pkg) {
    const l = pkg.license ?? pkg.licenses?.map(x => x.type ?? x).join(' OR ');
    return typeof l === 'string' ? l : (l?.type ?? '');
}

const allowed = l =>
    l
        .replace(/[()]/g, '')
        .split(/\s+OR\s+/)
        .some(part => ALLOWED.has(part.trim()));

const found = packages(path.join(dir, 'node_modules')).sort();
const refused = [];
const parts = [];
for (const p of found) {
    const pkg = JSON.parse(fs.readFileSync(path.join(p, 'package.json'), 'utf8'));
    const licence = licenceOf(pkg);
    if (!allowed(licence)) refused.push(`${pkg.name}@${pkg.version}: ${licence || 'no licence given'}`);
    const file = fs.readdirSync(p).find(f => /^(licen[cs]e|copying)(\..*)?$/i.test(f));
    const text = file ? fs.readFileSync(path.join(p, file), 'utf8').trim() : `(${pkg.name} ships no licence file; its package says ${licence}.)`;
    parts.push(`${'='.repeat(100)}\n${pkg.name} ${pkg.version} (${licence})\n${'='.repeat(100)}\n\n${text}\n`);
}
if (!found.length) {
    console.error(`mcp-licences: no packages in ${dir}/node_modules: run npm ci there first`);
    process.exit(1);
}
if (refused.length) {
    console.error(`mcp-licences: licences to look at before shipping:\n  ${refused.join('\n  ')}`);
    process.exit(1);
}
process.stdout.write(
    `The packages the Landscaper's MCP server (web/mcp/) ships with, and their licences: ${found.length} packages.\n\n${parts.join('\n')}`,
);
