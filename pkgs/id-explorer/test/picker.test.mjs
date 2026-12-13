import assert from 'node:assert/strict';
import { test } from 'node:test';
import { skinCatalog } from '../graph/picker.mjs';
import { art } from '../../id/packages/id-sprites/web/art.mjs';
import { encode } from '../../id/packages/id-sprites/web/assets.mjs';
import { descriptor,digest } from '../graph/pack.mjs';

const base='hero/pilot';
const scout=art.find(s=>s.name==='hero/scout');
const signal=()=>new AbortController().signal;

test('only the selected stock name is referenced, even after searching by tags',async()=>{
  const calls=[];
  const id='content/raw-blake3-256.'+'a'.repeat(64);
  const catalog=skinCatalog({base,reference:async name=>{calls.push(name);return id;}});
  const {items}=await catalog.page('stock','SCOUT scarf');
  assert.deepEqual(items.map(row=>row.name),['hero/scout']);
  const selected=await items[0].read();
  assert.deepEqual(calls,[]);
  const choice=await catalog.selection(items[0],selected,signal());
  assert.deepEqual(calls,['hero/scout']);
  assert.equal(choice.id,id);
  assert.equal(await catalog.restore(choice,signal()),scout);
});

test('saved drawings and searches stay local and a reused name cannot replace a pinned image',async()=>{
  const privateArt=Array.from({length:14},(_,i)=>({...scout,name:'saved/runner-'+i}));
  const rows=[...privateArt,{...scout,name:'other/slot',slot:'icon'},{...scout,name:'other/time',frames:scout.frames.slice(1)}]
    .map(artwork=>({name:artwork.name,artwork}));
  const calls=[];
  const noNetwork=async(...args)=>{ calls.push(args);throw Error('unexpected'); };
  const catalog=skinCatalog({base,shelf:async()=>rows,reference:noNetwork,send:noNetwork});
  const page=await catalog.page('device');
  assert.equal(page.total,14);
  const tail=await catalog.page('device','',page.next);
  assert.deepEqual(tail.items.map(item=>item.name),['saved/runner-12','saved/runner-13']);
  assert.equal(tail.next,null);
  const [picked]=(await catalog.page('device','runner 12')).items;
  const choice=await catalog.selection(picked,await picked.read(),signal());
  assert.equal(choice.id,undefined);
  assert.equal(await catalog.restore(choice,signal()),privateArt[12]);
  rows[12].artwork={...privateArt[12],frames:privateArt[12].frames.map(frame=>({...frame,ms:123}))};
  await assert.rejects(catalog.restore(choice,signal()),/changed or is missing/);
  assert.deepEqual(calls,[]);
});

test('a public picker requests the host slot, dimensions and frame count then restores by graph ID',async()=>{
  const document={...scout,name:'user/mint'};
  const bytes=encode(document);
  const object={kind:'file',format:'json',label:document.name,size:bytes.length,hash:digest(bytes),sources:['id:sprite/v1']};
  const id=descriptor(object);
  const requests=[];
  const send=async(url,init)=>{
    assert.equal(init.credentials,'omit');
    const params=Object.fromEntries(new URL(url,'https://id.test').searchParams);
    requests.push(params);
    if (params.blob) return new Response(bytes);
    return Response.json({items:[{id,object,actor:'creator'}],next:null});
  };
  const catalog=skinCatalog({base,send});
  const [item]=(await catalog.page('public','mint')).items;
  for (const [key,value] of Object.entries({slot:'hero',width:'24',height:'24',frames:'8',q:'mint',origin:'user'}))
    assert.equal(requests[0][key],value);
  const choice=await catalog.selection(item,await item.read(),signal());
  assert.equal(choice.id,id);
  assert.deepEqual(await catalog.restore(choice,signal()),JSON.parse(new TextDecoder().decode(bytes)));
  assert.equal(requests[1].blob,id);
  assert.equal(requests[2].sprite,id);
  assert.equal(requests[3].blob,id);
});

test('bundled selections tolerate a graph outage and cancelled references never commit',async()=>{
  const controller=new AbortController();
  const catalog=skinCatalog({base,reference:async()=>{throw Error('offline');}});
  const [item]=(await catalog.page('stock','scout')).items;
  const sprite=await item.read();
  const choice=await catalog.selection(item,sprite,signal());
  assert.equal(choice.id,undefined);
  assert.equal(await catalog.restore(choice,signal()),scout);
  const cancel=skinCatalog({base,reference:async()=>controller.abort()});
  await assert.rejects(cancel.selection(item,sprite,controller.signal),{name:'AbortError'});
});
