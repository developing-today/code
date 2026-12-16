// The real public Worker, isolated Miniflare D1 and R2, and throwaway
// Launchpad accounts. No requests or writes to the deployed graph.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { createRequire } from "node:module";
import test from "node:test";
import { build } from "esbuild";

import { descriptor, digest, pack } from "../graph/pack.mjs";
import { art } from "../../id/packages/id-sprites/web/art.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const origin = "https://id.test";
const api = origin + "/try/graph/api";
const bytes = data => new TextEncoder().encode(JSON.stringify(data));

async function worker(t, bindings = {}) {
  const { outputFiles } = await build({
    entryPoints:["src/public.ts"], format:"esm", bundle:true,
    write:false, external:["cloudflare:*","node:*"],
  });
  const options = {cf:{}, workers:[{
    name:"launchpad",
    modules:[{type:"ESModule", path:"public.mjs", contents:outputFiles[0].text}],
    compatibilityDate:"2026-10-01", compatibilityFlags:["nodejs_compat"],
    durableObjects:{ STORE:{className:"PublicLaunchpad", useSQLite:true} },
    d1Databases:{GRAPH:"sprite-test"}, r2Buckets:["PACKAGES","GRAPH_BLOBS"],
    ...bindings,
  }]};
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(()=>mf.dispose());
  return mf;
}

async function ok(pending) {
  const response=await pending;
  if (!response.ok) assert.fail(response.status+" "+await response.text());
  return response;
}

async function session(mf) {
  const auth = command => ok(mf.dispatchFetch(origin+"/try/store/auth",{
    method:"POST", headers:{origin,"content-type":"application/json"}, body:JSON.stringify(command),
  }));
  const {ticket,options}=await (await auth({op:"key"})).json();
  const keys=await crypto.subtle.generateKey("Ed25519",false,["sign","verify"]);
  const id=Buffer.from(await crypto.subtle.exportKey("raw",keys.publicKey)).toString("hex");
  const signature=Buffer.from(await crypto.subtle.sign(
    "Ed25519",keys.privateKey,Buffer.from(options.challenge),
  )).toString("hex");
  const response=await auth({op:"finish",ticket,response:{id,signature}});
  return {actor:"u-"+id,cookie:response.headers.get("set-cookie").split(";")[0]};
}

test("Sprite Studio publishes canonical graph objects, finite gallery pages and verified remixes",async t=>{
  const mf=await worker(t);
  const {actor,cookie}=await session(mf);
  const other=await session(mf);
  const read=async params=>(await ok(mf.dispatchFetch(api+"?"+new URLSearchParams(params)))).json();
  const post=(data,headers={},suffix="?room=sprites")=>mf.dispatchFetch(api+suffix,{
    method:"POST",headers:{origin,cookie,"content-type":"application/json",...headers},
    body:JSON.stringify(data),
  });
  const publish=async (body,headers)=>(await ok(post(body,headers))).json();
  const load=async id=>new Uint8Array(await (await ok(mf.dispatchFetch(
    api+"?"+new URLSearchParams({blob:id}),
  ))).arrayBuffer());
  const sprite={name:"local/fern",slot:"leaf",width:2,height:1,
    frames:[{ms:140,pixels:["#237642",""]},{ms:90,pixels:["","#237642"]}]};
  const raw=bytes(sprite);
  const sha256=createHash("sha256").update(raw).digest("hex");
  const obj={kind:"file",format:"json",label:sprite.name,hash:digest(raw),size:raw.length,sources:["id:sprite/v1"]};
  const root=descriptor(obj);

  // Oracle: the public ingress authenticates the writer and reserves gallery
  // membership. A lookalike graph pack or a chat post cannot enter this room.
  const guest=await post({sprite},{cookie:"","x-explorer-curator":actor});
  assert.ok([401,403].includes(guest.status));
  assert.equal((await post({sprite},{origin:"https://other.test"})).status,403);
  assert.equal((await post({sprite,actor:"somebody"})).status,400);
  assert.equal((await post({sprite},{"content-type":"application/octet-stream"})).status,415);
  assert.equal((await post({sprite},{},"?room=sprites&room=chat")).status,400);
  assert.equal((await post({room:"sprites",text:"fake",nonce:crypto.randomUUID()},{},"")).status,400);
  assert.equal((await post({sprite:{...sprite,width:3}})).status,400);
  assert.equal((await post({sprite:{...sprite,name:"../invalid"}})).status,400);
  assert.equal((await post({sprite:{...sprite,frames:[{ms:90,pixels:["", "invalid"]}]}})).status,400);
  assert.equal((await post({sprite:{...sprite,width:512,height:205,
    frames:[{ms:80,pixels:Array(512*205).fill("#111111")}]}})).status,413);
  const copy={...sprite,name:"user/fern"};
  const forged=pack({objects:new Map([[root,obj]]),blobs:new Map([[obj.hash,raw]])},true);
  await ok(mf.dispatchFetch(api+"?room=connections",{
    method:"POST",headers:{origin,cookie:other.cookie,"content-type":"application/octet-stream"},body:forged,
  }));
  assert.equal((await read({id:root})).actor,other.actor);
  assert.equal((await post({sprite:copy,parent:root})).status,404);
  assert.deepEqual((await read({room:"sprites"})).items,[]);
  assert.deepEqual((await read({room:"sprites",sprite:root})).items,[]);

  // Oracle: a hand-built file descriptor derived from canonical bytes is the
  // share ID. Browser-only state and field order do not affect the stored file.
  const noisy={frames:sprite.frames,privatePath:"not for publication",...sprite};
  assert.deepEqual(await publish({sprite:noisy}),{id:root});
  assert.deepEqual(await publish({sprite}),{id:root});
  assert.deepEqual(await publish({sprite},{cookie:other.cookie}),{id:root});
  assert.equal((await read({id:root})).actor,actor);
  const page=await read({room:"sprites"});
  assert.equal(page.viewer,null);
  assert.equal(page.items.length,1);
  assert.equal(page.items[0].id,root);
  assert.equal(page.items[0].actor,actor);
  assert.deepEqual(page.items[0].object,obj);
  assert.deepEqual(page.items[0].sprite,{parent:null,width:2,height:1,slot:"leaf",frames:2,sha256,origin:"user"});
  assert.equal(page.items[0].text,undefined);
  assert.deepEqual(await load(root),raw);
  assert.equal((await post({sprite,parent:root})).status,400);
  const props=await read({subject:root});
  assert.deepEqual(Object.fromEntries(props.items.map(({object})=>[object.key,object.value])),{
    width:2,height:1,slot:"leaf",frames:2,sha256,
  });

  // Oracle: an independent publisher's remix crosses the chat request limit
  // and the inline D1 limit. Anonymous readers receive identical R2 content.
  const changed={...copy,width:480,height:200,frames:[{ms:90,pixels:Array(480*200).fill("#123456")}]};
  const {id}=await publish({sprite:changed,parent:root},{cookie:other.cookie});
  assert.notEqual(id,root);
  assert.equal((await post({sprite,parent:id},{cookie:other.cookie})).status,409);
  assert.deepEqual(await publish({sprite:changed,parent:root}),{id});
  assert.deepEqual(await load(id),bytes(changed));
  const stored=await read({id});
  assert.equal(stored.actor,other.actor);
  assert.equal(descriptor(stored.object),id);
  const first=await read({room:"sprites",limit:1});
  assert.equal(first.items[0].id,id);
  assert.equal(first.items[0].sprite.parent,root);
  assert.equal(first.items[0].actor,other.actor);
  assert.equal(first.next,first.items[0].seq);
  const second=await read({room:"sprites",limit:1,before:first.next});
  assert.deepEqual(second.items.map(row=>row.id),[root]);
  assert.equal(second.next,null);
  const matches=async filter=>(await read({room:"sprites",...filter})).items.map(row=>row.id);
  assert.deepEqual(await matches({after:second.items[0].seq}),[id]);
  assert.deepEqual(await matches({slot:sprite.slot}),[id,root]);
  assert.deepEqual(await matches({name:changed.name}),[id]);
  assert.deepEqual(await matches({sprite:id}),[id]);
  assert.deepEqual(await matches({sha256}),[root]);
  assert.deepEqual(await matches({sha256,slot:"other"}),[]);
  for (const query of ["sha256=bad","name=..","slot=leaf&slot=leaf","sprite=bad","thread="+id]) {
    assert.equal((await mf.dispatchFetch(api+"?room=sprites&"+query)).status,400);
  }
  const out=await read({node:id,direction:"out"});
  const incoming=await read({node:root,direction:"in"});
  assert.deepEqual(out.items,incoming.items);
  assert.equal(out.items.length,1);
  assert.deepEqual(out.items[0].object,{kind:"link",relation:"remix-of",from:id,to:root,note:""});
  assert.deepEqual((await read({node:root,direction:"out"})).items,[]);
  assert.deepEqual(await load(root),raw);

  // Oracle: revisions sharing a name are discoverable without taking over
  // existing links, and a normal graph discussion can target a revision.
  const revision={...sprite,frames:sprite.frames.slice(0,1)};
  const edited=await publish({sprite:revision,parent:root});
  assert.deepEqual(await matches({name:sprite.name}),[edited.id,root]);
  assert.deepEqual(await matches({sha256}),[root]);
  const discussion={room:"links",target:edited.id};
  const comment=await (await ok(post({...discussion,text:"Leaf",nonce:crypto.randomUUID()},{},""))).json();
  assert.deepEqual((await read(discussion)).items.map(row=>row.id),[comment.id]);
  assert.deepEqual(await matches({}),[edited.id,id,root]);
});

test("oracle: only server catalog bytes can acquire catalog IDs, even when a publisher already used the name",async t=>{
  const mf=await worker(t);
  const {actor,cookie}=await session(mf);
  const ref="?room=sprites&reference=1";
  const post=(body,headers={},query=ref)=>mf.dispatchFetch(api+query,{
    method:"POST",headers:{origin,"content-type":"application/json",...headers},body:JSON.stringify(body),
  });
  const get=params=>ok(mf.dispatchFetch(api+"?"+new URLSearchParams(params)));
  const list=async filter=>(await (await get({room:"sprites",...filter})).json()).items;
  const matches=async filter=>(await list(filter)).map(row=>row.id);
  const name="hero/scout";
  const {slot,width,height,frames}=art.find(a=>a.name===name);
  const sprite={name,slot,width,height,frames};
  const raw=bytes(sprite);
  const obj={kind:"file",format:"json",label:name,hash:digest(raw),size:raw.length,
    sources:["id:sprite/v1","id:sprite/v1/catalog"]};
  const expected=descriptor(obj);
  const signed=async body=>(await (await ok(post(body,{cookie},"?room=sprites"))).json()).id;

  // Any caller may request materialization of an exact catalog name, but
  // this narrow capability cannot carry pixels, credentials or remote URLs.
  const body={reference:name};
  assert.equal((await post(body,{origin:"https://other.test"})).status,403);
  assert.equal((await post(body,{"content-type":"text/plain"})).status,415);
  assert.equal((await post(body,{},"?room=sprites")).status,401);
  assert.equal((await post(body,{},ref+"&reference=1")).status,400);
  assert.equal((await post({reference:"x".repeat(1024)})).status,413);
  for (const invalid of [{},null,{reference:"../bad"},{reference:"https://example.com/image.png"},
    {reference:name,sprite:{}},{...body,parent:expected},{...body,actor:"id:catalog"}]) {
    assert.equal((await post(invalid)).status,400);
  }
  assert.equal((await post({reference:"user/missing"})).status,404);
  assert.deepEqual(await list({}),[]);

  const signedCopy=await signed({sprite});
  assert.notEqual(signedCopy,expected);
  assert.deepEqual(await matches({origin:"catalog"}),[]);
  const resolve=async headers=>(await (await ok(post(body,headers))).json()).id;
  const ids=await Promise.all([resolve(),resolve({cookie}),resolve()]);
  assert.deepEqual(ids,[expected,expected,expected]);
  assert.equal(await resolve(),expected);
  const catalog=await list({origin:"catalog"});
  assert.equal(catalog.length,1);
  assert.equal(catalog[0].actor,"id:catalog");
  assert.equal(catalog[0].sprite.origin,"catalog");
  assert.deepEqual(catalog[0].object,obj);
  assert.equal((await (await get({id:expected})).json()).actor,"id:catalog");
  assert.deepEqual(new Uint8Array(await (await get({blob:expected})).arrayBuffer()),raw);
  assert.deepEqual(await matches({name}),[expected,signedCopy]);
  assert.deepEqual(await matches({slot,width,height,frames:frames.length,q:"SCOu",origin:"catalog"}),[expected]);
  assert.deepEqual(await matches({q:"_"}),[]);
  assert.deepEqual(await matches({q:"hero",origin:"user"}),[signedCopy]);
  assert.deepEqual(await matches({frames:frames.length-1}),[]);
  assert.deepEqual(await matches({height:height+1}),[]);
  assert.deepEqual(await matches({width:width-1}),[]);
  assert.equal((await list({origin:"user"}))[0].actor,actor);
  for (const bad of ["origin=any","q=","q=a&q=b","width=0","height=513","frames=121"]) {
    assert.equal((await mf.dispatchFetch(api+"?room=sprites&"+bad)).status,400);
  }
  // A remix points at a permanent catalog revision. It never changes
  // either the source identity or the earlier user copy's provenance.
  const remixed=await signed({sprite:{...sprite,name:"user/firefly"},parent:expected});
  const [child]=await list({sprite:remixed});
  assert.equal(child.sprite.parent,expected);
  assert.equal(child.sprite.origin,"user");
  assert.equal(child.actor,actor);
  assert.deepEqual(await matches({origin:"catalog"}),[expected]);
  assert.deepEqual(await matches({origin:"user"}),[remixed,signedCopy]);
});

// Exercise fetch in the actual Workers runtime. A Node fetch mock accepts
// redirect:"error" even though the deployed compatibility date rejects it.
test("oracle: a pinned preview and a first catalog reference agree in workerd", async t => {
  const name="kenney/2d/1-bit-platformer-pack/tiles/transparent/tile_0001.png";
  const path="2d/1-Bit Platformer Pack/Tiles/Transparent/tile_0001.png";
  const sha="a85eb10ebbf4ee0f01637c6e013c721118c3cb43";
  const tile=Buffer.from("iVBORw0KGgoAAAANSUhEUgAAABAAAAAQAQMAAAAlPW0iAAAABGdBTUEAALGPC/xhBQAAAAZQTFRFAAAA////pdmf3QAAAAF0Uk5TAEDm2GYAAAAaSURBVAjXY2BABcwHGFgUGFgXgBCQAeSiAgBI/AMZwP/FZAAAAABJRU5ErkJggg==","base64");
  assert.equal(createHash("sha1").update("blob 130\0").update(tile).digest("hex"),sha);
  const source="https://raw.githubusercontent.com/shorepine/kenney/3694c6879e487c108f55677be7dd2ca75b07cc3b/"+path.replaceAll(" ","%20");
  const requests=[];
  const mf=await worker(t,{
    serviceBindings:{STARTER:req=>new URL(req.url).pathname==="/try/sprites/kenney/hash/48.json"
      ? Response.json({[name]:[path,sha,16,16,tile.length]})
      : new Response(null,{status:404})},
    outboundService:req=>{
      requests.push(req.url);
      return new Response(tile,{headers:{"content-type":"image/png"}});
    },
  });
  const url=origin+"/try/sprites/kenney.png?name="+encodeURIComponent(name);
  const ref=()=>ok(mf.dispatchFetch(api+"?room=sprites&reference=1",{
    method:"POST",headers:{origin,"content-type":"application/json"},body:JSON.stringify({reference:name}),
  }));
  // Resolve through the Durable Object before any preview can warm its cache.
  const {id}=await (await ref()).json();
  assert.deepEqual(requests,[source]);
  const sprite=await (await ok(mf.dispatchFetch(api+"?"+new URLSearchParams({blob:id})))).json();
  assert.deepEqual([sprite.name,sprite.slot,sprite.width,sprite.height],[name,"tile",16,16]);
  assert.deepEqual(new Set(sprite.frames[0].pixels),new Set(["","#ffffff"]));
  assert.equal((await (await ref()).json()).id,id);
  const preview=await ok(mf.dispatchFetch(url));
  assert.equal(preview.headers.get("etag"),'"'+sha+'"');
  assert.deepEqual(Buffer.from(await preview.arrayBuffer()),tile);
  assert.ok(requests.length<=2 && requests.every(item=>item===source));
});
