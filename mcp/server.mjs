// SPDX-FileCopyrightText: Copyright (C) 2026 Finux contributors
// SPDX-License-Identifier: GPL-3.0-or-later
import { McpServer } from '@modelcontextprotocol/server';
import { serveStdio } from '@modelcontextprotocol/server/stdio';
import * as z from 'zod/v4';
import { randomUUID } from 'node:crypto';

const origin = new URL(process.env.LANDSCAPER_URL || 'http://127.0.0.1:8765');
if(origin.protocol!=='http:' || !['127.0.0.1','localhost','[::1]'].includes(origin.hostname)) throw new Error('MCP adapter requires a loopback HTTP editor URL');
let session=process.env.LANDSCAPER_SESSION || '', token='', contributor='';
async function http(path, body, suffix='') {
    const u=new URL(path,origin);
    if(session)u.searchParams.set('session',session);
    for(const [k,v] of new URLSearchParams(suffix))u.searchParams.set(k,v);
    const r=await fetch(u,{method:body?'POST':'GET',headers:{'X-Landscaper':'1','X-Canvas-Token':token,'Content-Type':'application/json'},
        ...(body?{body:JSON.stringify(body)}:{}),signal:AbortSignal.timeout(15000)});
    const value=await r.json();if(!r.ok)throw new Error(value.error || `HTTP ${r.status}`);return value;
}
async function join() {
    if(token)return;
    if(!session){const list=await http('/api/canvas/sessions');if(list.sessions.length!==1)throw new Error('Open the map in the editor and Host this map first');session=list.sessions[0].session;}
    const joined=await http('/api/canvas/join',{name:process.env.LANDSCAPER_CONTRIBUTOR || 'AI designer',kind:'agent'});
    token=joined.token;contributor=joined.contributor;
}
async function state(snapshot=false){await join();return http('/api/canvas',null,snapshot?'snapshot=1':'');}
const pause=ms=>new Promise(r=>setTimeout(r,ms));
async function command(c,op=randomUUID()) {
    await join();
    try{await http('/api/canvas/command',{op,command:c});}
    catch{await http('/api/canvas/command',{op,command:c});} // same operation: safe retry
    const deadline=Date.now()+30000;
    while(Date.now()<deadline){
        const r=await http('/api/canvas/result',null,`op=${encodeURIComponent(op)}`);
        if(r.status==='applied')return {...r,operation_id:op,error:r.error || null};
        await pause(100);
    }
    throw Object.assign(new Error('host did not acknowledge within 30 s; retry with the same operation_id to inspect its outcome'),{operation_id:op});
}
function objects(s) {
    const a=s.snapshot;
    return [...a.objects.map(o=>({...o,identity:`object:${o.id}`,name:o.name || o.model})),
        ...a.things.map(o=>({...o,identity:`thing:${o.id}`,name:o.name || o.tag || o.blueprint})),
        ...(s.originals || []).filter(o=>!a.originals.removed.includes(o.key)).map(o=>({...o,...a.originals.moved[o.key],identity:`original:${o.key}`}))];
}
const operation_id=z.string().min(1).max(160).optional().describe('Reuse this ID when retrying an operation; it will not be applied twice');
const identity=z.string().min(1).max(160).describe('Stable object identity from inspect_session, or an unambiguous exact name/tag');
const metre=z.number().finite().min(0).max(320);
function reply(value){return {content:[{type:'text',text:JSON.stringify(value)}],structuredContent:value,isError:!!value.error};}
serveStdio(()=>{
    const server=new McpServer({name:'landscaper-shared-canvas',version:'0.1.0'});
    function tool(name,description,schema,handler){
        server.registerTool(name,{description,inputSchema:z.object(schema)},async args=>{
            try{return reply(await handler(args));}
            catch(err){let revision=null;try{revision=(await state()).revision;}catch{/* disconnected */}
                return reply({changed:false,revision,error:err.message,operation_id:err.operation_id || args.operation_id || null});}
        });
    }
    tool('inspect_session','Inspect the authoritative map, contributors, selections and named objects. No export or deployment.',{query:z.string().optional(),limit:z.number().int().min(1).max(500).default(100)},async({query='',limit})=>{
        const s=await state(true);return {changed:false,revision:s.revision,error:null,session:s.session,area:s.area,connected:s.connected,contributor,contributors:s.contributors,view:s.view,chat:s.chat || [],assistant:s.assistant,
            map:{tiles:s.snapshot.tiles,tilesY:s.snapshot.tilesY,metres:[s.snapshot.tiles*10,s.snapshot.tilesY*10]},
            objects:objects(s).filter(o=>`${o.name} ${o.tag} ${o.identity}`.toLowerCase().includes(query.toLowerCase())).slice(0,limit)};
    });
    tool('send_chat_message','Send plain text to the shared session chat. Does not edit or save the map.',{text:z.string().min(1).max(1000),operation_id},async({text,operation_id:op=randomUUID()})=>{
        await join();return http('/api/canvas/chat',{op,text});
    });
    tool('select_object','Select or focus a feature. Focus updates the shared camera.',{identity,focus:z.boolean().default(false),operation_id},({identity,focus,operation_id})=>command({type:focus?'focus':'select',identity},operation_id));
    tool('move_object','Move the same visible object in area metres; globally undoable.',{identity,x:metre,y:metre,bearing:z.number().min(-Math.PI*2).max(Math.PI*2).optional(),operation_id},({operation_id,...args})=>command({type:'move',...args},operation_id));
    tool('terrain_stroke','Apply one bounded, globally undoable Raise/Lower/Smooth stroke. Maximum 64 m path, 64 points, 0.1 seconds per point.',{
        tool:z.enum(['raise','lower','smooth']),radius:z.number().min(.625).max(25),strength:z.number().min(0).max(1),
        points:z.array(z.object({x:metre,y:metre,dt:z.number().min(.001).max(.1)})).min(1).max(64),operation_id},({operation_id,...args})=>command({type:'terrain',...args},operation_id));
    for(const type of ['undo','redo'])tool(type,`${type} the most recent shared map action, regardless of contributor.`,{operation_id},({operation_id})=>command({type},operation_id));
    tool('checkpoint','Save through the host and retain an explicit revision checkpoint.',{label:z.string().max(160).default('AI checkpoint'),operation_id},({label,operation_id})=>command({type:'checkpoint',label},operation_id));
    tool('run_path_check','Start a check of the current shared revision; get_path_check returns progress/results.',{operation_id},({operation_id})=>command({type:'check'},operation_id));
    tool('get_path_check','Read the shared path check and identify obsolete results.',{},async()=>{const s=await state();return {changed:false,revision:s.revision,error:null,check:s.check,obsolete:!!s.check && s.check.revision!==s.revision};});
    return server;
});
