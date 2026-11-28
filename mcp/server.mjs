// SPDX-FileCopyrightText: Copyright (C) 2026 Finux contributors
// SPDX-License-Identifier: GPL-3.0-or-later
import { McpServer } from '@modelcontextprotocol/server';
import { serveStdio } from '@modelcontextprotocol/server/stdio';
import * as z from 'zod/v4';
import { randomUUID } from 'node:crypto';

const origin = new URL(process.env.LANDSCAPER_URL || 'http://127.0.0.1:8765');
if(origin.protocol!=='http:' || !['127.0.0.1','localhost','[::1]'].includes(origin.hostname)) throw new Error('MCP adapter requires a loopback HTTP editor URL');
let session=process.env.LANDSCAPER_SESSION || '', token=process.env.LANDSCAPER_TOKEN || '', contributor=process.env.LANDSCAPER_CONTRIBUTOR_ID || '';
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
    const area=(await state()).area;
    try{await http('/api/canvas/command',{op,area,command:c});}
    catch{await http('/api/canvas/command',{op,area,command:c});} // same operation: safe retry
    const deadline=Date.now()+(c.type==='file'?180000:30000);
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
        ...(s.originals || []).filter(o=>!a.originals.removed.includes(o.key)).map(o=>({...o,...a.originals.moved[o.key],...a.originals.edited[o.key],fields:{...o.fields,...a.originals.edited[o.key]?.fields},identity:`original:${o.key}`}))];
}
const operation_id=z.string().min(1).max(160).optional().describe('Reuse this ID when retrying an operation; it will not be applied twice');
const identity=z.string().min(1).max(160).describe('Stable object identity from inspect_session, or an unambiguous exact name/tag');
const metre=z.number().finite().min(0).max(320);
function reply(value){return {content:[{type:'text',text:JSON.stringify(value)}],structuredContent:value,isError:!!value.error};}
serveStdio(()=>{
    const server=new McpServer({name:'landscaper-shared-canvas',version:'0.1.0'});
    function tool(name,description,schema,handler){
        server.registerTool(name,{description,inputSchema:z.object(schema)},async args=>{
            try{const value=await handler(args);return reply({changed:false,revision:value.revision ?? (await state()).revision,error:null,...value});}
            catch(err){let revision=null;try{revision=(await state()).revision;}catch{/* disconnected */}
                return reply({changed:false,revision,error:err.message,operation_id:err.operation_id || args.operation_id || null});}
        });
    }
    tool('inspect_session','Inspect the authoritative map, contributors, selections and named objects. No export or deployment.',{query:z.string().optional(),limit:z.number().int().min(1).max(500).default(100)},async({query='',limit})=>{
        const s=await state(true);return {changed:false,revision:s.revision,error:null,session:s.session,area:s.area,connected:s.connected,contributor,contributors:s.contributors,view:s.view,chat:s.chat || [],assistant:s.assistant,
            map:{groups:s.snapshot.groups||[],tiles:s.snapshot.tiles,tilesY:s.snapshot.tilesY,metres:[s.snapshot.tiles*10,s.snapshot.tilesY*10],water:s.snapshot.water,entrances:s.snapshot.entrances,atmosphere:s.snapshot.atmosphere,settings:s.snapshot.settings,shadow:s.snapshot.shadow,kind:s.snapshot.kind,roof:s.snapshot.roof,clearance:s.snapshot.clearance,module:s.snapshot.module,palette:s.snapshot.palette},
            removed_originals:(s.originals||[]).filter(o=>s.snapshot.originals.removed.includes(o.key)).map(o=>({identity:'original:'+o.key,name:o.name,kind:o.kind})),
            objects:objects(s).filter(o=>`${o.name} ${o.tag} ${o.identity}`.toLowerCase().includes(query.toLowerCase())).slice(0,limit)};
    });
    tool('send_chat_message','Send plain text to the shared session chat. Does not edit or save the map.',{text:z.string().min(1).max(1000),operation_id},async({text,operation_id:op=randomUUID()})=>{
        await join();return http('/api/canvas/chat',{op,text});
    });
    tool('inspect_terrain','Sample authoritative terrain and water near a point, in metres. No screen reading.',{x:metre,y:metre,radius:z.number().min(0).max(25).default(5),step:z.number().min(.625).max(10).default(2.5)},async({x,y,radius,step})=>{
        const s=await state(true),a=s.snapshot,nx=a.tiles*16+1,ny=a.tilesY*16+1;
        const raw=Buffer.from(a.heights,'base64'),samples=[];
        for(let north=Math.max(0,y-radius);north<=Math.min(a.tilesY*10,y+radius);north+=step)for(let east=Math.max(0,x-radius);east<=Math.min(a.tiles*10,x+radius);east+=step){
            const i=Math.min(nx-1,Math.round(east/.625)),j=Math.min(ny-1,Math.round(north/.625));
            samples.push({x:i*.625,y:j*.625,height:raw.readFloatLE((j*nx+i)*4)});
        }
        return {changed:false,revision:s.revision,area:s.area,samples,water:a.water};
    });
    tool('list_resources','Find available textures, placeables, blueprints, saved maps, import sources, scripts or area settings. Use these IDs in editing commands.',{
        kind:z.enum(['textures','placeables','blueprints','areas','imports','area_lists','scripts','conversations']),query:z.string().max(160).default(''),blueprint_kind:z.string().max(32).default('creature'),limit:z.number().int().min(1).max(200).default(50)
    },async({kind,query,blueprint_kind,limit})=>{
        const paths={textures:'/textures/catalog.json',placeables:'/api/placeables',blueprints:'/api/blueprints',areas:'/api/areas',imports:'/api/import-sources',area_lists:'/api/area-lists',scripts:'/api/scripts',conversations:'/api/dialogs'};
        const params=new URLSearchParams({q:query,kind:blueprint_kind,limit:String(limit)});
        const value=await http(paths[kind],null,params.toString());
        const filter=list=>list.filter(x=>JSON.stringify(x).toLowerCase().includes(query.toLowerCase())).slice(0,limit);
        if(Array.isArray(value))return {kind,items:filter(value)};
        const result={...value};for(const [key,list]of Object.entries(result))if(Array.isArray(list))result[key]=filter(list);
        return result;
    });
    tool('read_resource','Read scripts, conversations and custom blueprints, or the editable fields/contents of a game blueprint.',{
        kind:z.enum(['script','conversation','blueprint','blueprint_fields','blueprint_contents']),resref:z.string().regex(/^[a-z0-9_]{1,16}$/),blueprint_kind:z.string().max(32).default('creature'),ext:z.enum(['utc','uti','utp','utd','utm','uts','ute','utt','utw']).default('utc')
    },async({kind,resref,blueprint_kind,ext})=>{
        const paths={script:'/api/script',conversation:'/api/dialog',blueprint:'/api/new-blueprint',blueprint_fields:'/api/blueprint-fields',blueprint_contents:'/api/blueprint-contents'};
        return http(paths[kind],null,new URLSearchParams({resref,kind:blueprint_kind,ext,any:'1'}).toString());
    });
    tool('write_resource','Create/save local scripts, conversations or custom blueprints through the shared host. Does not deploy. Use read_resource first. Resource changes are separate files, outside terrain Undo. Delete requires confirm equal to the exact resref.',{
        resource:z.enum(['script','conversation','blueprint']),operation:z.enum(['create','save','delete','gear']),resref:z.string().regex(/^[a-z0-9_]{1,16}$/),from:z.string().max(16).optional(),kind:z.string().max(32).optional(),ext:z.enum(['utc','uti','utp','utd','utm','uts','ute','utt','utw']).optional(),name:z.string().max(160).optional(),source:z.string().max(32768).optional(),data:z.record(z.string(),z.json()).optional(),confirm:z.string().max(16).optional(),operation_id
    },({operation_id:op,...args})=>command({type:'file',action:'resource',...args},op));
    const point=z.object({x:metre,y:metre});
    const jsonObject=z.record(z.string(),z.json());
    const edit=z.discriminatedUnion('type',[
        z.object({type:z.literal('water'),action:z.enum(['set','remove']),x:metre,y:metre,level:z.number().finite().min(-1000).max(1000).optional()}),
        z.object({type:z.literal('brush'),tool:z.enum(['raise','lower','smooth','flatten','paint','dig']),radius:z.number().min(.625).max(25),strength:z.number().min(0).max(1),points:z.array(point.extend({dt:z.number().min(.001).max(.1)})).min(1).max(64),level:z.number().finite().optional(),texture:z.string().max(64).optional()}),
        z.object({type:z.literal('room'),from:point,to:point,level:z.number().finite(),texture:z.string().max(64).optional()}),
        z.object({type:z.literal('ramp'),from:point,to:point,width:z.number().min(6).max(50),rise:z.number().finite().optional(),keepWalkable:z.boolean().optional(),step:z.number().min(.05).max(2).optional(),carve:z.boolean().optional()}),
        z.object({type:z.literal('descent'),from:point,to:point,floors:z.number().int().min(2).max(16),drop:z.number().min(.1).max(100),clearance:z.number().min(2).max(20),flip:z.boolean().optional(),texture:z.string().max(64).optional()}),
        z.object({type:z.literal('create'),kind:z.enum(['object','thing']),properties:jsonObject}),
        z.object({type:z.literal('edit'),identity:z.string().max(160),properties:jsonObject}),
        z.object({type:z.literal('remove'),identity:z.string().max(160)}),
        z.object({type:z.literal('restore'),identity:z.string().max(160)}),
        z.object({type:z.literal('revert'),identity:z.string().max(160),part:z.enum(['movement','properties','all'])}),
        z.object({type:z.literal('scatter'),action:z.enum(['add','remove']),x:metre,y:metre,radius:z.number().min(.625).max(25),count:z.number().int().min(1).max(100).optional(),seed:z.number().int().min(0).max(4294967295).optional(),spacing:z.number().min(.1).max(25).optional(),minScale:z.number().min(.1).max(5).optional(),maxScale:z.number().min(.1).max(5).optional(),models:z.array(jsonObject).max(32).optional(),avoidSteep:z.boolean().optional(),solid:z.boolean().optional()}),
        z.object({type:z.literal('entrance'),action:z.enum(['create','update','remove']),id:z.number().int().positive().optional(),properties:jsonObject.optional()}),
        z.object({type:z.literal('properties'),properties:jsonObject})
    ]);
    tool('edit_map','Apply one undoable semantic edit: water, any terrain brush, room, ramp/stairs, descent, placeable/thing creation or properties/removal, scatter, cave entrances, area atmosphere/settings/ceiling. Inspect and find resource IDs first. Water level is absolute metres. Does not export or deploy.',{command:edit,operation_id},({command:c,operation_id:op})=>command(c,op));
    tool('map_file','Host-ordered file operations. create/import/copy require a fresh 1–9 character map name and never overwrite. open switches every contributor together after saving the prior map. export builds local files; it never deploys the game server. delete requires confirm equal to the exact map name and refuses the open shared map.',{
        action:z.enum(['create','open','save','copy','import','export','package','delete']),name:z.string().regex(/^[a-z0-9_]{1,9}$/).optional(),source:z.string().max(512).optional(),area:z.string().max(32).optional(),upload:z.string().max(64).optional(),editorExport:z.string().regex(/^[a-z0-9_]{1,9}$/).optional(),start:z.enum(['flat','hills','rough','cave','interior','crypt','dungeon','descending-cave']).default('flat'),tiles:z.number().int().min(3).max(32).default(8),tilesY:z.number().int().min(3).max(32).default(8),base:z.number().min(0).max(100).default(5),confirm:z.string().max(9).optional(),whole:z.boolean().optional(),module:z.string().regex(/^[a-zA-Z0-9_]{1,16}$/).optional(),operation_id
    },({operation_id:op,...args})=>command({type:'file',...args},op));
    tool('select_object','Select or focus a feature. Focus updates the shared camera.',{identity,focus:z.boolean().default(false),operation_id},({identity,focus,operation_id})=>command({type:focus?'focus':'select',identity},operation_id));
    const groupMember=z.object({identity,expected:z.object({x:metre,y:metre,z:z.number().finite().optional(),bearing:z.number().finite().optional()})});
    const groupId=z.string().min(1).max(80);
    tool('manage_group','Create an explicit saved group, rename it, or ungroup without deleting any objects. Inspect stable member identities and poses first.',{action:z.enum(['create','rename','ungroup']),id:groupId,name:z.string().max(120).optional(),members:z.array(groupMember).min(2).max(1024).optional(),expectedMembers:z.array(identity).max(1024).optional(),operation_id},({operation_id:op,...args})=>command({type:'group',...args},op));
    tool('transform_group','Atomically move and rotate a saved group about its first member. Supply all members in saved order with inspected expected poses. Angle in radians, positive east toward north.',{id:groupId,members:z.array(groupMember).min(2).max(1024),dx:z.number().finite(),dy:z.number().finite(),angle:z.number().min(-Math.PI*2).max(Math.PI*2),operation_id},({operation_id:op,...args})=>command({type:'group-transform',...args},op));
    tool('move_object','Move an ungrouped visible object in area metres; globally undoable. For saved group members use transform_group with all inspected poses.',{identity,x:metre,y:metre,bearing:z.number().min(-Math.PI*2).max(Math.PI*2).optional(),operation_id},({operation_id,...args})=>command({type:'move',...args},operation_id));
    tool('terrain_stroke','Apply one bounded, globally undoable Raise/Lower/Smooth stroke. Maximum 64 m path, 64 points, 0.1 seconds per point.',{
        tool:z.enum(['raise','lower','smooth']),radius:z.number().min(.625).max(25),strength:z.number().min(0).max(1),
        points:z.array(z.object({x:metre,y:metre,dt:z.number().min(.001).max(.1)})).min(1).max(64),operation_id},({operation_id,...args})=>command({type:'terrain',...args},operation_id));
    for(const type of ['undo','redo'])tool(type,`${type} the most recent shared map action, regardless of contributor.`,{operation_id},({operation_id})=>command({type},operation_id));
    tool('checkpoint','Save through the host and retain an explicit revision checkpoint.',{label:z.string().max(160).default('AI checkpoint'),operation_id},({label,operation_id})=>command({type:'checkpoint',label},operation_id));
    tool('run_path_check','Start a check of the current shared revision; get_path_check returns progress/results.',{operation_id},({operation_id})=>command({type:'check'},operation_id));
    tool('get_path_check','Read the shared path check and identify obsolete results.',{},async()=>{const s=await state();return {changed:false,revision:s.revision,error:null,check:s.check,obsolete:!!s.check && s.check.revision!==s.revision};});
    return server;
});
