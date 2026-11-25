// SPDX-FileCopyrightText: Copyright (C) 2026 Finux contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// Real stdio/HTTP smoke test: requires a browser hosting a disposable QA map.
import assert from 'node:assert/strict';
import { Client } from '@modelcontextprotocol/client';
import { StdioClientTransport } from '@modelcontextprotocol/client/stdio';
const client=new Client({name:'canvas-smoke',version:'0.1.0'});
const transport=new StdioClientTransport({command:process.execPath,args:[new URL('./server.mjs',import.meta.url).pathname],env:{...process.env}});
await client.connect(transport);
try {
 const list=await client.listTools();assert.equal(list.tools.length,16);
 const call=async(name,args={})=>{
  const result=await client.callTool({name,arguments:args});
  const v=result.structuredContent || JSON.parse(result.content[0].text);
  assert(!v.error,JSON.stringify(v));return v;
 };
 const query=process.env.LANDSCAPER_TEST_OBJECT;assert(query,'set LANDSCAPER_TEST_OBJECT to one unique object on the disposable QA map');
 const s=await call('inspect_session',{query});assert.equal(s.objects.length,1);
 const o=s.objects[0],id='smoke-move-'+Date.now();
 const moved=await call('move_object',{identity:o.identity,x:o.x+1,y:o.y,operation_id:id});assert(moved.changed);
 const retry=await call('move_object',{identity:o.identity,x:o.x+1,y:o.y,operation_id:id});assert.equal(retry.revision,moved.revision);
 const after=await call('inspect_session',{query});assert.equal(after.objects[0].x,o.x+1);
 console.error(JSON.stringify({phase:'mcp-move-visible',before:o.x,after:after.objects[0].x,revision:moved.revision,identity:o.identity}));
 // Leave the move in place for visible browser undo; caller chooses the next phase.
 console.log(JSON.stringify({tools:list.tools.map(t=>t.name),operation_id:id,revision:moved.revision,before:o.x,after:after.objects[0].x}));
} finally {await client.close();}
