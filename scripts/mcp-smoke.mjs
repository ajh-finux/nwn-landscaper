// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later

// Checks the MCP server an unpacked release package ships (web/mcp/server.js, scripts/release-smoke.sh): starts it as an AI client
// would, over standard input and output, and asks for its tools. It needs no engine for that, so a package missing a module or a
// package of its own fails here rather than in a builder's AI client.
//
// Usage: node scripts/mcp-smoke.mjs <unpacked package folder>

import { spawn } from 'node:child_process';
import path from 'node:path';

const dir = process.argv[2];
if (!dir) {
    console.error('usage: node scripts/mcp-smoke.mjs <unpacked package folder>');
    process.exit(2);
}
const server = spawn(process.execPath, [path.join(dir, 'web', 'mcp', 'server.js')], { stdio: ['pipe', 'pipe', 'inherit'] });
const fail = why => {
    console.error(`mcp-smoke: ${why}`);
    server.kill();
    process.exit(1);
};
const timer = setTimeout(() => fail('no answer in 60 s'), 60_000);
server.on('exit', code => fail(`the server stopped (${code})`));

// (The stdio transport is one JSON-RPC message a line.)
const send = m => server.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...m })}\n`);
let buffer = '';
server.stdout.on('data', chunk => {
    buffer += chunk;
    let at;
    while ((at = buffer.indexOf('\n')) >= 0) {
        const line = buffer.slice(0, at).trim();
        buffer = buffer.slice(at + 1);
        if (line) answer(JSON.parse(line));
    }
});

function answer(m) {
    if (m.error) fail(`${m.id}: ${m.error.message}`);
    if (m.id === 1) {
        send({ method: 'notifications/initialized' });
        send({ id: 2, method: 'tools/list' });
    } else if (m.id === 2) {
        const names = m.result.tools.map(t => t.name);
        if (!names.includes('join_area') || !names.includes('view_map')) fail(`unexpected tools: ${names.join(', ')}`);
        console.log(`mcp-smoke: ${names.length} tools (${names.slice(0, 4).join(', ')}...)`);
        clearTimeout(timer);
        server.removeAllListeners('exit');
        server.kill();
    }
}

send({
    id: 1,
    method: 'initialize',
    params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'mcp-smoke', version: '1' } },
});
