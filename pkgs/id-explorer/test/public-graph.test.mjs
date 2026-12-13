// Exercise graph routes on isolated Launchpad bindings and real sessions.
import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest, pack } from "../graph/pack.mjs";
import { adjacencyQuery, feedQuery, readFeed } from "../src/graph.mjs";
import { worker, ok, origin, signIn } from "./launchpad-fixture.mjs";

const api = origin + "/try/graph/api";

test("public graph in workerd preserves publisher, reply direction, pages and pack identity", async t => {
  const mf = await worker(t);
  const { actor, cookie } = await signIn(mf);
  // Oracle: only public hosts acquire the shared reader. Explicit targets
  // survive site navigation, and personal session responses stay same-origin.
  const page = async path => (await ok(mf.dispatchFetch(origin+path))).text();
  // Oracle: actual Everyday links have public destinations. Launcher tabs
  // escape the iframe and calculator tabs stay on their hash-only routes.
  const starter = await page("/try/?dns=here");
  assert.doesNotMatch(starter, /href="\/(files|obsidian|apps)|Full workspace/);
  assert.match(starter, /Open Launchpad ↗/);
  assert.match(starter, /href="#recipe-scaler"/);
  const links = [...starter.matchAll(/<a\b[^>]*href="([^"]+)"[^>]*>/g)];
  const targets = links.map(([,href]) => new URL(href.replaceAll("&amp;", "&"),origin));
  for (const app of ["file-explorer","obsidian"]) {
    assert.ok(targets.some(url=>url.pathname==="/try/player/" &&
      url.searchParams.get("app")===app && url.searchParams.get("dns")==="here"));
  }
  assert.ok(targets.some(url=>url.pathname==="/try/graph/" && url.searchParams.get("dns")==="here"));
  const storeLinks = links.filter((_,i)=>targets[i].pathname==="/try/store/");
  assert.equal(storeLinks.length,2);
  for (const [tag] of storeLinks) {
    assert.match(tag,/target="_blank"/);
    assert.match(tag,/rel="noopener noreferrer"/);
  }
  const discovery=JSON.parse(await page("/.well-known/id-graph"));
  assert.ok(discovery.feeds.includes("recent"));
  assert.deepEqual(discovery.feedPage,{max:50,cursors:["before","after"],signedIn:["mine"]});
  assert.match(await page("/try/store/"), /graph-links/);
  assert.match(await page("/try/store/"), /data-public-activity/);
  assert.match(await page("/try/player/?app=irc"), /community\/visit\.mjs/);
  assert.doesNotMatch(await page("/try/player/?app=irc&iroh_id="), /data-public-activity|community\/visit\.mjs/);
  assert.doesNotMatch(await page("/try/player/?app=unknown-private-token"), /community\/visit\.mjs/);
  // Oracle: a dedicated layout links only its stable public app identity.
  // Even if the original page carries an invitation, it cannot propagate.
  for (const app of ["reach","crew","signal","haven","realms","tables"]) {
    const address = "/try/"+app+"/";
    const html = await page(address+"?invite=private-value");
    const match = html.match(/href="([^"]+)">Discuss this app/);
    assert.ok(match,app);
    const href = new URL(match[1].replaceAll("&amp;","&"), origin);
    assert.equal(href.pathname,"/try/player/");
    assert.deepEqual([...href.searchParams],[["app","irc"],["room","links"],["target","id:app/"+app]]);
    assert.doesNotMatch(html,/community\/panel\.mjs/);
    assert.doesNotMatch(await page(address+"?peer=local"),/Discuss this app/);
  }
  assert.match(await page("/try/player/?app=irc"), /community\/panel.mjs/);
  assert.match(await page("/try/graph/"), /data-graph-room="connections"/);
  assert.match(await page("/try/platforms/?dns=here"), /dns=here/);
  assert.equal((await mf.dispatchFetch(api)).headers.get("access-control-allow-origin"), "*");
  assert.equal((await mf.dispatchFetch(api,{headers:{cookie}})).headers.has("access-control-allow-origin"), false);
  const get = async (params, headers = {}) =>
    (await ok(mf.dispatchFetch(api + "?" + new URLSearchParams(params), { headers }))).json();
  const post = (message, headers = {}) => mf.dispatchFetch(api, {
    method: "POST", body: JSON.stringify(message),
    headers: { origin, cookie, "content-type": "application/json", ...headers },
  });
  const publish = async message => (await ok(post(message))).json();
  const message = { room: "chat", text: "Hello 🌿", nonce: crypto.randomUUID() };

  // Oracle: only the signed-in account at the correct origin can publish.
  const guest = await post(message, { cookie: "", "x-explorer-curator": actor });
  assert.ok([401, 403].includes(guest.status));
  assert.equal((await post(message, { origin: "https://other.test" })).status, 403);
  assert.deepEqual((await get({ room: "chat" })).items, []);
  const parent = await publish(message);
  assert.equal((await publish(message)).id, parent.id);
  const text = "long reply 🌿 ".repeat(400);
  const reply = await publish({ room: "chat", text, replyTo: parent.id, nonce: crypto.randomUUID() });

  // Oracle: replay is invisible, and authenticated and anonymous readers
  // see the same two messages with one stable descending cursor.
  const first = await get({ room: "chat", limit: 1 }, { cookie });
  assert.equal(first.viewer, actor);
  assert.equal(first.items.length, 1);
  const [latest] = first.items;
  assert.equal(latest.id, reply.id);
  assert.equal(latest.replyTo, parent.id);
  assert.equal(latest.text, undefined);
  assert.equal(first.next, latest.seq);
  const second = await get({ room: "chat", limit: 1, before: first.next });
  assert.equal(second.viewer, null);
  assert.equal(second.next, null);
  assert.deepEqual(second.items.map(item => item.id), [parent.id]);
  assert.equal(second.items[0].text, message.text);
  assert.equal(second.items[0].actor, actor);
  assert.deepEqual((await get({ room: "forum" })).items, []);

  // Oracle: canonical descriptor, bytes and both indexes agree.
  const stored = await get({ id: reply.id });
  assert.equal(descriptor(stored.object), reply.id);
  const bytes = await ok(mf.dispatchFetch(api + "?blob=" + encodeURIComponent(reply.id)));
  assert.equal(await bytes.text(), text);
  assert.equal(stored.object.hash, digest(new TextEncoder().encode(text)));
  const incoming = await get({ node: parent.id, direction: "in" });
  const outgoing = await get({ node: reply.id, direction: "out" });
  assert.equal(incoming.items.length, 1);
  assert.deepEqual(outgoing.items.map(item => item.id), [incoming.items[0].id]);
  const edge = incoming.items[0];
  assert.equal(descriptor(edge.object), edge.id);
  assert.deepEqual([edge.object.from, edge.object.relation, edge.object.to], [reply.id, "reply", parent.id]);
  assert.deepEqual((await get({ node: parent.id, direction: "out" })).items, []);

  // Oracle: room events form a forest. A thread page has exactly its
  // immediate children, even when the parent has fallen off the timeline.
  const add = async (text,replyTo)=>publish({room:"chat",text,replyTo,nonce:crypto.randomUUID()});
  const nested=await add("Grandchild",reply.id);
  const other=await add("Another topic");
  const last=await add("Later reply",parent.id);
  const topics=await get({room:"chat",topics:1});
  assert.deepEqual(topics.items.map(x=>[x.id,x.hasReplies]),[[other.id,false],[parent.id,true]]);
  const branch=await get({room:"chat",thread:parent.id,limit:1});
  assert.equal(branch.parent.id,parent.id);
  assert.deepEqual(branch.items.map(x=>x.id),[last.id]);
  const earlier=await get({room:"chat",thread:parent.id,limit:1,before:branch.next});
  assert.equal(earlier.next,null);
  assert.deepEqual(earlier.items.map(x=>[x.id,x.hasReplies]),[[reply.id,true]]);
  const sub=await get({room:"chat",thread:reply.id});
  assert.equal(sub.parent.replyTo,parent.id);
  assert.equal(sub.parent.text,undefined);
  assert.deepEqual(sub.items.map(x=>x.id),[nested.id]);
  const fresh=await get({room:"chat",after:latest.seq,limit:2});
  assert.deepEqual(fresh.items.map(x=>x.id),[nested.id,other.id]);
  assert.equal(fresh.next,fresh.items[1].seq);
  const next=await get({room:"chat",after:fresh.next,limit:2});
  assert.deepEqual(next.items.map(x=>x.id),[last.id]);
  assert.equal(next.next,null);
  assert.equal((await get({room:"chat",thread:parent.id,after:latest.seq})).items[0].id,last.id);
  for (const [params,code] of [
    [{room:"forum",thread:parent.id},404], [{room:"chat",thread:edge.id},404],
    [{room:"chat",thread:parent.id,topics:1},400], [{room:"chat",thread:"abc"},400],
    [{room:"chat",topics:0},400], [{room:"chat",after:1,before:2},400],
    [{room:"chat",after:0},400], [{node:parent.id,topics:1},400],
  ]) assert.equal((await mf.dispatchFetch(api+"?"+new URLSearchParams(params))).status,code);
  assert.equal((await mf.dispatchFetch(api+"?room=chat&room=forum")).status,400);

  // Oracle: metadata and full packs share one ID. A corrupt transfer
  // cannot hydrate references. The successful retry round-trips byte for byte.
  const payload = Uint8Array.from({ length: 8193 }, (_, i) => i % 256);
  const file = { kind: "file", format: "bytes", hash: digest(payload), size: payload.length,
    label: "sample", sources: [] };
  const state = {
    objects: new Map([[descriptor(file), file]]),
    blobs: new Map([[file.hash, payload]]),
  };
  const refs = pack(state), full = pack(state, true);
  const upload = body => mf.dispatchFetch(api + "?room=connections", {
    method: "POST", body, headers: { origin, cookie, "content-type": "application/octet-stream" },
  });
  const packId = digest(refs);
  const download = mode => mf.dispatchFetch(api + "?" + new URLSearchParams({ pack: packId, full: mode }));
  const read = async mode => new Uint8Array(await (await ok(download(mode))).arrayBuffer());
  assert.equal((await (await ok(upload(refs))).json()).id, packId);
  assert.deepEqual(await read(0), refs);
  const damaged = full.slice();
  damaged[damaged.length - 1] ^= 1;
  const rejected = await upload(damaged);
  assert.ok(rejected.status >= 400 && rejected.status < 500);
  assert.equal((await download(1)).ok, false);
  assert.equal((await (await ok(upload(full))).json()).id, packId);
  assert.deepEqual(await read(1), full);
  const packs=await get({feed:"connections"});
  assert.deepEqual(packs.items.map(x=>[x.id,x.label,x.text]),[[packId,"1 object",undefined]]);
  assert.equal(packs.next,null);
  // Oracle: v2 symmetric adjacency and properties are discoverable even
  // through a second collection sharing an already published blob.
  const alias={...file,label:"alternate"};
  const [from,to]=[descriptor(file),descriptor(alias)].sort();
  const link={kind:"link",from,to,undirected:true,note:"",relation:"alias"};
  const prop={kind:"property",key:"rank",subject:descriptor(link),value:42};
  for (const obj of [alias,link,prop]) state.objects.set(descriptor(obj),obj);
  const more=await (await ok(upload(pack(state)))).json();
  for (const node of [from,to]) for (const direction of ["in","out"])
    assert.deepEqual((await get({node,direction})).items.map(x=>x.id),[descriptor(link)]);
  assert.deepEqual((await get({subject:descriptor(link)})).items[0].object,prop);
  assert.equal((await get({hash:file.hash})).items.length,2);
  assert.equal((await get({member:descriptor(file)})).items.length,2);
  const upgraded=await ok(mf.dispatchFetch(api+"?pack="+encodeURIComponent(more.id)+"&full=1"));
  assert.deepEqual(new Uint8Array(await upgraded.arrayBuffer()),pack(state,true));
  assert.deepEqual(await read(0), refs);

  // A loop is visible in both directions but only once in the merged
  // page. A cursor may cross a run of directed edges pointing the other way.
  const loop={kind:"link",from,to:from,relation:"cycle",note:""};
  const cycleEdges=[loop,{...loop,to},{...loop,from:to},...Array.from({length:6},(_,i)=>({...loop,to,note:String(i)}))];
  for (const obj of cycleEdges) state.objects.set(descriptor(obj),obj);
  await ok(upload(pack(state)));
  const merged=(await get({node:from})).items;
  assert.equal(merged.length,cycleEdges.length+1);
  assert.equal(new Set(merged.map(x=>x.id)).size,merged.length);
  for (const direction of ["in","out","both"]) {
    const collected=[];
    let before;
    do {
      const page=await get({node:from,direction,limit:2,...(before?{before}:{})});
      collected.push(...page.items);
      assert.ok(collected.length<=merged.length);
      before=page.next;
    } while (before);
    const expected=merged.filter(({object:o})=>direction==="both" || o.undirected ||
      (direction==="in"?o.to===from:o.from===from));
    assert.deepEqual(collected,expected);
    assert.ok(collected.every((x,i)=>!i || collected[i-1].seq>x.seq));
  }
});

test("D1 seeks feed cursors and both halves of adjacency in ordered indexes",async t=>{
  const mf=await worker(t);
  await ok(mf.dispatchFetch(api+"?feed=recent"));
  const db=await mf.getD1Database("GRAPH");
  const explain=async (sql,args)=>{
    const {results}=await db.prepare("EXPLAIN QUERY PLAN "+sql).bind(...args).all();
    const plan=results.map(r=>r.detail).join("\n");
    // The bounded page itself may be scanned or sorted.
    assert.doesNotMatch(plan,/SCAN (events|post_context|objects|blobs|e|o|c|b)\b/);
    return plan;
  };
  for (const [query,index] of [
    ["feed=recent",/SEARCH events USING INTEGER PRIMARY KEY/],
    ["feed=chat",/INDEX timeline /],
    ["feed=mine",/INDEX event_actor /],
    ["feed=target&target=id:app%2Fmaps",/INDEX by_target /],
  ]) for (const cursor of ["&after=5000","&before=5000"]) {
    const {sql,args}=feedQuery(new URLSearchParams(query+cursor),"u-alice");
    const plan=await explain(sql,args);
    assert.match(plan,index);
    assert.match(plan,/SEARCH e USING INTEGER PRIMARY KEY/);
  }
  for (const [direction,src,dst] of [
    ["both","outgoing","incoming"],["in","symmetric_outgoing","incoming"],["out","outgoing","symmetric_incoming"],
  ]) {
    const plan=await explain(adjacencyQuery(direction),["hub",5000,11]);
    assert.ok(plan.includes("INDEX "+src+" ") && plan.includes("INDEX "+dst+" "),plan);
    assert.match(plan,/SEARCH o USING INTEGER PRIMARY KEY/);
  }
});

// One real cookie per publisher. Never promote a pack's asserted source,
// uploader or arbitrary imported edges into the authority for a quotation.
test("public comments, quotes and pictures preserve source and object across apps", async t => {
  const mf=await worker(t);
  const alice=await signIn(mf), bob=await signIn(mf);
  const query=params=>mf.dispatchFetch(api+"?"+new URLSearchParams(params));
  const get=async params=>(await ok(query(params))).json();
  const post=(account,msg)=>mf.dispatchFetch(api,{
    method:"POST",headers:{origin,cookie:account.cookie,"content-type":"application/json"},
    body:JSON.stringify({nonce:crypto.randomUUID(),...msg}),
  });
  const publish=async (account,msg)=>(await (await ok(post(account,msg))).json()).id;
  const chat={room:"chat",text:"A first post",nonce:crypto.randomUUID()};
  const bytes=new TextEncoder().encode(chat.text);
  const file={kind:"file",format:"text",label:chat.room+" / "+chat.nonce,
    sources:["id:public/"+alice.actor+"/chat/"+chat.nonce],hash:digest(bytes),size:bytes.length};
  const target=descriptor(file);
  const upload=await ok(mf.dispatchFetch(api+"?room=connections",{
    method:"POST",headers:{origin,cookie:bob.cookie,"content-type":"application/octet-stream"},
    body:pack({objects:new Map([[target,file]]),blobs:new Map([[file.hash,bytes]])},true),
  }));
  const packId=(await upload.json()).id;
  const forum={room:"forum",text:"Linked from the forum",quote:target};
  assert.equal((await post(bob,forum)).status,404);
  assert.deepEqual((await get({feed:"chat"})).items,[]);
  assert.equal(await publish(alice,chat),target);
  assert.equal((await get({id:target,details:1})).actor,alice.actor);
  const [firstPost]=(await get({feed:"chat"})).items;
  assert.equal(firstPost.actor,alice.actor);
  assert.equal(firstPost.id,target);
  assert.equal(firstPost.text,chat.text);
  const repost=await publish(bob,forum);
  assert.deepEqual((await get({id:repost,details:1})).quoted,
    {actor:alice.actor,id:target,room:"chat",text:chat.text});
  const packPost=await publish(alice,{...forum,quote:packId});
  assert.deepEqual((await get({id:packPost,details:1})).quoted,
    {actor:bob.actor,id:packId,room:"connections"});

  // Oracle: a normalized message payload binds the whole descriptor; both
  // upload and ID retries map to the same picture and the same post.
  const png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
  const imageData="data:image/png;base64,"+png;
  const comment={room:"links",target,category:"maps",viewer:alice.actor,
    text:"See this corner",nonce:crypto.randomUUID()};
  const id=await publish(alice,{...comment,imageData});
  const card=await get({id,details:1});
  assert.equal(card.target,target);
  assert.equal(card.category,"maps");
  assert.equal(descriptor(card.object),id);
  assert.equal(await publish(alice,{...comment,image:card.image}),id);
  assert.equal(await publish(alice,{...comment,imageData}),id);
  const other=await publish(alice,{...comment,category:"tips",imageData});
  assert.notEqual(other,id);
  const raster=await ok(query({image:card.image}));
  assert.equal(raster.headers.get("content-type"),"image/png");
  assert.equal(raster.headers.get("x-content-type-options"),"nosniff");
  assert.equal(raster.headers.get("cross-origin-resource-policy"),"same-origin");
  assert.equal(raster.headers.has("access-control-allow-origin"),false);
  assert.equal(Buffer.from(await raster.arrayBuffer()).toString("base64"),png);
  const edges=(await get({node:id,direction:"out"})).items;
  assert.deepEqual(edges.map(x=>[x.object.relation,x.object.to]).sort(),
    [["comment",target],["image",card.image]]);
  assert.deepEqual((await get({subject:id})).items.map(x=>x.object),
    [{kind:"property",subject:id,key:"category",value:"maps"}]);
  const quotedId=await publish(bob,{...forum,quote:id});
  const quoted=(await get({room:"forum",details:1})).items[0];
  assert.equal(quoted.id,quotedId);
  assert.equal(quoted.quote,id);
  assert.equal((await get({id,details:1})).hasForumQuotes,true);
  assert.deepEqual((await get({room:"forum",quoting:id})).items.map(item=>item.id),[quotedId]);
  assert.deepEqual((await get({room:"chat",quoting:id})).items,[]);
  assert.equal((await query({room:"forum",quoting:id,thread:quotedId})).status,400);
  assert.deepEqual(quoted.quoted,{id,actor:alice.actor,room:"links",text:comment.text,target});
  assert.deepEqual((await get({node:quotedId,direction:"out"})).items.map(x=>x.object),
    [{kind:"link",relation:"quote",from:quotedId,to:id,note:""}]);
  // Legacy clients reject unrecognized keys, even on a rich message.
  assert.deepEqual(Object.keys(await get({id})).sort(),["actor","created","id","object","seq","text"]);
  assert.equal((await get({room:"forum"})).items[0].quoted,undefined);

  // Oracle: filtering the model before pagination yields the same stable
  // sequence. Reply scope cannot be changed or used to escape a filter.
  const reply={room:"links",text:"Which corner?",replyTo:id};
  const replyId=await publish(bob,reply);
  const scope={room:"links",details:1,target,category:"maps"};
  const first=await get({...scope,limit:1});
  assert.deepEqual(first.items.map(i=>[i.id,i.target,i.category]),[[replyId,target,"maps"]]);
  assert.deepEqual((await get({...scope,before:first.next})).items.map(i=>i.id),[id]);
  assert.deepEqual((await get({...scope,images:1})).items.map(i=>i.id),[id]);
  assert.deepEqual((await get({...scope,thread:id})).items.map(i=>i.id),[replyId]);
  assert.equal((await query({...scope,thread:id,target:packId})).status,404);
  assert.equal((await post(bob,{...reply,category:"tips"})).status,409);
  assert.equal((await post(bob,{...reply,target:packId})).status,409);
  assert.equal((await post(bob,comment)).status,409);

  // Oracle: canonical links materialize graph objects without requesting
  // their destination. Verified long-body previews stay bounded.
  const url="https://example.invalid/article?x=1#part";
  const linkPost=await publish(alice,{room:"links",target:"https://EXAMPLE.invalid:443/article?x=1#part",
    text:"🌍".repeat(1600)});
  const anchor=(await get({node:linkPost,direction:"out"})).items[0].object;
  assert.equal((await get({id:anchor.to})).text,url);
  assert.deepEqual((await get({room:"links",target:url})).items.map(i=>i.id),[linkPost]);
  const quote=await publish(bob,{...forum,quote:linkPost});
  assert.equal((await get({id:quote,details:1})).quoted.text,"🌍".repeat(320)+"…");
  const photoReply=await publish(alice,{room:"chat",text:"Here",image:card.image,replyTo:target});
  const photos=await get({room:"chat",thread:target,images:1});
  assert.equal(photos.parent.id,target);
  assert.deepEqual(photos.items.map(i=>i.id),[photoReply]);

  // Feed identity follows the event even when a descriptor was first
  // imported by someone else. No expansion of raw objects, quotes or blobs.
  const mine=async account=>{
    const response=await ok(mf.dispatchFetch(api+"?feed=mine",{headers:{cookie:account.cookie}}));
    assert.equal(response.headers.has("access-control-allow-origin"),false);
    assert.match(response.headers.get("cache-control"),/no-store/);
    const page=await response.json();
    assert.ok(page.items.every(i=>i.actor===account.actor));
    return page.items.map(i=>i.id);
  };
  assert.deepEqual(await mine(alice),[photoReply,linkPost,other,id,packPost,target]);
  assert.deepEqual(await mine(bob),[quote,replyId,quotedId,repost,packId]);
  const recent=await get({feed:"recent",limit:2});
  assert.deepEqual(recent.items.map(i=>i.id),[photoReply,quote]);
  assert.equal(recent.next,recent.items[1].seq);
  assert.equal(recent.items[0].replyTo,target);
  assert.equal(recent.items[0].image,card.image);
  assert.equal(recent.items[1].quote,linkPost);
  assert.deepEqual(Object.keys(recent.items[1]).sort(),["actor","created","id","quote","room","seq","text"]);
  assert.deepEqual((await get({feed:"recent",before:recent.next,limit:2})).items.map(i=>i.id),[linkPost,replyId]);
  const forward=await get({feed:"recent",after:firstPost.seq,limit:2});
  assert.deepEqual(forward.items.map(i=>i.id),[repost,packPost]);
  assert.equal(forward.next,forward.items[1].seq);
  assert.deepEqual((await get({feed:"recent",after:forward.next,limit:2})).items.map(i=>i.id),[id,other]);
  // A read-only archive may overlap other shards physically. Seek only
  // the configured interval, joining that interval with the user's cursor.
  const db=await mf.getD1Database("GRAPH");
  const range={first:forward.items[0].seq,last:forward.next};
  const mirror={prepare:sql=>db.prepare(sql)};
  const archive=options=>readFeed(mirror,new URLSearchParams({feed:"recent",...options}),null,range);
  assert.deepEqual((await archive({})).items.map(i=>i.id),[packPost,repost]);
  assert.deepEqual((await archive({after:range.first})).items.map(i=>i.id),[packPost]);
  assert.deepEqual((await archive({before:range.last})).items.map(i=>i.id),[repost]);
  assert.deepEqual(await archive({before:range.first}),{items:[],next:null});
  assert.deepEqual(await archive({after:range.last}),{items:[],next:null});
  assert.deepEqual(await archive({after:Number.MAX_SAFE_INTEGER}),{items:[],next:null});
  assert.deepEqual((await get({feed:"forum"})).items.map(i=>i.id),[quote,quotedId,packPost,repost]);
  assert.deepEqual((await get({feed:"links"})).items.map(i=>i.id),[linkPost,replyId,other,id]);
  assert.deepEqual(await get({feed:"room",room:"links"}),await get({feed:"links"}));
  const byId=await get({feed:"target",target,limit:2});
  assert.deepEqual(byId.items.map(i=>[i.id,i.target,i.category]),[[replyId,target,"maps"],[other,target,"tips"]]);
  assert.deepEqual((await get({feed:"target",target,before:byId.next})).items.map(i=>i.id),[id]);
  const byUrl=await get({feed:"target",target:"https://EXAMPLE.invalid:443/article?x=1#part"});
  assert.deepEqual(byUrl.items.map(i=>[i.id,i.text,i.target]),[[linkPost,"🌍".repeat(320)+"…",url]]);
  assert.equal(byUrl.next,null);
  const custom=await publish(bob,{room:"maps",target,text:"🐝".repeat(321)});
  const customFeed=await get({feed:"room",room:"maps"});
  assert.deepEqual(customFeed.items.map(i=>[i.id,i.text]),[[custom,"🐝".repeat(320)+"…"]]);
  assert.deepEqual((await get({feed:"target",target})).items.map(i=>i.id),[custom,replyId,other,id]);

  for (const headers of [{},{"x-explorer-curator":alice.actor},{cookie:alice.cookie.split("=")[0]+"="+alice.actor}]) {
    const response=await mf.dispatchFetch(api+"?feed=mine",{headers});
    assert.equal(response.status,401);
    assert.equal(response.headers.has("access-control-allow-origin"),false);
  }
  for (const params of [
    "feed=chat&feed=forum","feed=recent&limit=1&limit=2","feed=recent&after=1&before=3",
    "feed=recent&limit=51","feed=recent&after=0","feed=recent&before=9007199254740992",
    "feed=mine&actor="+bob.actor,"feed=mine&viewer="+bob.actor,"feed=recent&actor="+alice.actor,
    "feed=room","feed=room&room=bad!","feed=room&room=chat&room=chat","feed=chat&room=forum",
    "feed=target","feed=target&target=javascript:alert(1)","feed=links&target=id:app/maps",
    "feed=recent&blob="+target,"feed=connections&full=1","feed=recent&details=1","feed=maps",
    "feed=recent&first=2&last=7",
  ]) assert.equal((await mf.dispatchFetch(api+"?"+params,{headers:{cookie:alice.cookie}})).status,400,params);
  assert.equal((await mf.dispatchFetch(api+"?feed=recent",{method:"POST",body:JSON.stringify(chat),
    headers:{origin,cookie:alice.cookie,"content-type":"application/json"}})).status,405);

  // Oracle: invalid content and ambiguous routes cannot write a post.
  assert.equal((await query({image:target})).status,415);
  const huge=Buffer.from(png,"base64");
  huge.writeUInt32BE(65535,16);
  for (const [extra,status] of [
    [{imageData:"data:image/svg+xml;base64,PHN2Zy8+"},415],
    [{imageData:"data:image/png;base64,"+huge.toString("base64")},415],
    [{imageData:imageData.replace("png","jpeg")},415],
    [{imageData,image:card.image},400], [{image:target},415],
    [{category:" Bad "},400],[{target:"javascript:alert(1)"},400],
    [{quote:card.image},404],[{quoted:{actor:alice.actor}},400],
  ]) assert.equal((await post(bob,{room:"rejected",text:"No",...extra})).status,status);
  assert.deepEqual((await get({room:"rejected"})).items,[]);
  assert.equal((await query({id,images:1})).status,400);
  assert.equal((await query({room:"chat",images:0})).status,400);
  assert.equal((await mf.dispatchFetch(api+"?category=maps&category=tips")).status,400);
});

test("player progress is private to the signed-in account and rejects concurrent overwrites", async t => {
  const mf = await worker(t);
  const alice = await signIn(mf), bob = await signIn(mf);
  const url = origin + "/try/player/progress";
  const send = async (command, status = 200, user = alice, headers = {}) => {
    const result = await mf.dispatchFetch(url, {
      method: "POST",
      headers: { origin, cookie: user.cookie, "content-type": "application/json", ...headers },
      body: JSON.stringify({ owner: user.actor, app: "checklist", version: "0.1.0", ...command }),
    });
    assert.equal(result.headers.get("cache-control"), "private, no-store");
    assert.equal(result.headers.has("access-control-allow-origin"), false);
    const data = await result.json();
    if (status) assert.equal(result.status, status, data.error);
    return { status: result.status, data };
  };
  const list = { op: "list" };
  const empty = { head: null, history: [] };
  const payload = JSON.stringify({ state: '{"items":["private note 🌱"]}' });
  const write = { op: "write", base: null, payload };
  assert.equal((await mf.dispatchFetch(url)).status, 405);
  assert.equal((await mf.dispatchFetch(origin + "/internal/player-progress")).status, 404);
  await send(write, 401, alice, { cookie: "", "x-explorer-curator": alice.actor });
  await send(write, 403, alice, { origin: "https://foreign.test" });
  await send(write, 403, alice, { "content-type": "text/plain" });
  await send({ ...write, owner: bob.actor }, 403, alice, { "x-progress-owner": bob.actor });
  assert.deepEqual((await send(list)).data, empty);

  const first = (await send(write)).data;
  assert.match(first.head, /^content\/raw-blake3-256\.[0-9a-f]{64}$/);
  const { savedAt } = first.history[0];
  assert.ok(Number.isSafeInteger(savedAt) && savedAt > 0);
  assert.deepEqual(first.history, [{ id: first.head, savedAt, bytes: Buffer.byteLength(payload) }]);
  // A lost acknowledgement cannot duplicate a revision.
  assert.deepEqual((await send(write)).data, first);
  assert.deepEqual((await send({ ...write, base: first.head })).data, first);
  const read = { op: "read", id: first.head };
  assert.deepEqual((await send(read)).data, { id: first.head, payload });
  await send({ ...read, app: "obsidian" }, 404);
  await send({ ...read, owner: alice.actor }, 403, bob);
  await send(read, 404, bob);
  assert.deepEqual((await send(list, 200, bob)).data, empty);
  assert.equal((await mf.dispatchFetch(api + "?" + new URLSearchParams({ pack: first.head, full: 1 }))).status, 404);
  // Saving a private checkpoint must not create an activity event, even
  // under the author's ID. An anonymous site can read public feeds.
  for (const feed of ["recent","connections","mine"]) {
    const headers = feed === "mine" ? {cookie:alice.cookie} : {};
    const events = await ok(mf.dispatchFetch(api+"?feed="+feed,{headers}));
    assert.deepEqual((await events.json()).items,[]);
  }

  const requests = ["one", "two"].map(state =>
    ({ ...write, base: first.head, payload: JSON.stringify({ state }) }));
  const race = await Promise.all(requests.map(cmd => send(cmd, 0)));
  assert.deepEqual(race.map(r => r.status).sort(), [200, 409]);
  const winner = race.findIndex(r => r.status === 200);
  const second = race[winner].data;
  assert.deepEqual(race[1 - winner].data, second);
  assert.equal((await send({ op: "read", id: second.head })).data.payload, requests[winner].payload);
  assert.deepEqual((await send({ op: "clear", base: first.head }, 409)).data, second);

  const third = (await send({ ...write, base: second.head })).data;
  assert.notEqual(third.head, first.head);
  assert.deepEqual(third.history.map(item => item.id), [third.head, second.head, first.head]);
  await send({ ...write, base: first.head }, 409);
  const fourth = (await send({ ...requests[winner], base: third.head })).data;
  assert.deepEqual(fourth.history.map(item => item.id), [fourth.head, third.head, second.head]);
  await send(read, 404);
  assert.equal((await send({ op: "read", id: third.head })).data.payload, payload);
  assert.deepEqual((await send({ op: "clear", base: fourth.head })).data, empty);
  for (const { id } of fourth.history) await send({ op: "read", id }, 404);
});
