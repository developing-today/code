import { snapshot } from "../history-snapshot.mjs";
import test from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { publicFeed } from "../src/feed-bridge.mjs";
import { graphResponse, readFeed } from "../src/graph.mjs";
import { rememberVisit, recents } from "../community/recents.mjs";

test("only explicit anonymous feed filters cross the Explorer boundary", async () => {
  const calls=[];
  const community={
    idFromName(name){assert.equal(name,"catalog");return name;},
    get(){return {fetch(req){
      calls.push(req);
      return Response.json({items:[],next:null},{headers:{"set-cookie":"session=public","access-control-allow-origin":"*"}});
    }};},
  };
  const url="https://private.invalid/try/graph/api?";
  const get=(p,method="GET")=>publicFeed(new Request(url+p,{method,headers:{
    cookie:"session=secret",authorization:"secret","Cf-Access-Jwt-Assertion":"secret",
    referer:"https://private.invalid/notes", "x-publisher":"admin",
  }}),community);
  const query="feed=room&room=forum&before=23&limit=6";
  const res=await get(query);
  assert.deepEqual(await res.json(),{items:[],next:null});
  assert.equal(res.headers.get("X-ID-Public-Origin"),"https://id-launchpad.developing-today.workers.dev");
  assert.equal(res.headers.get("set-cookie"),null);
  assert.equal(res.headers.get("access-control-allow-origin"),null);
  assert.match(res.headers.get("cache-control"),/no-store/);
  assert.equal(calls[0].url,res.headers.get("X-ID-Public-Origin")+"/try/graph/api?"+query);
  assert.deepEqual([...calls[0].headers],[]);
  assert.equal(calls[0].redirect,"manual");
  for (const params of ["feed=target&target=id:secret","feed=mine","room=chat","feed=room",
    "feed=recent&tenant=","feed=forum&feed=chat","feed=room&room=user/path","feed=recent&limit=51",
    "feed=links&before=123&after=345","feed=recent&after=bad","feed=chat&peer=x","feed=chat&limit=5&limit=7"])
    assert.equal((await get(params)).status,400,params);
  assert.equal((await get(query,"POST")).status,405);
  assert.equal(calls.length,1);
  assert.equal((await publicFeed(new Request(url+query),null)).status,503);
});

test("recent apps opt in, deduplicate and discard state and explicit peer destinations", () => {
  const storage={getItem(){return this.value;},setItem(_,value){this.value=value;}};
  const visit=href=>rememberVisit(new URL("https://local.invalid/try/"+href),storage);
  visit("graph/");
  assert.equal(storage.value,undefined);
  storage.value="[]";
  visit("player/?app=phpbb&room=private&thread=sensitive#draft");
  visit("player/?app=irc&tenant=");
  visit("graph/?iroh-id=abc");
  visit("player/?app=phpbb&app=irc");
  visit("services/unknown/../../private?t=secret");
  visit("store/");
  visit("player/?app=phpbb&target=https://secret.invalid");
  assert.deepEqual(recents(storage).map(x=>x.path),["/try/player/?app=phpbb"]);
  assert.doesNotMatch(storage.value,/sensitive|secret|private|draft/);
  for (let i=0;i<14;i++) visit("player/?app=number-"+i);
  assert.equal(recents(storage).length,12);
  assert.equal(recents(storage)[0].path,"/try/player/?app=number-13");
  storage.value=JSON.stringify(["javascript:alert(1)","//secret.invalid","/try/graph/?token=s"].map(path=>({path,at:100})));
  assert.deepEqual(recents(storage),[]);
  storage.value="{broken";
  assert.equal(recents(storage),null);
});

test("archive reads page both directions, skip sparse windows and never write to a mirror",async t=>{
  // Real SQLite on each binding. Every one has extra overlapping rows.
  const env={},catalog=[],calls=[];
  for (let i=0;i<=8;i++) {
    const db=new DatabaseSync(":memory:");
    t.after(()=>db.close());
    const binding=i===8?"GRAPH":"GRAPH_LOG_"+i;
    const prepare=sql=>({sql,first:()=>db.prepare(sql).get(),bind:(...args)=>({all:()=>{
      if (sql.includes("CROSS JOIN events")) calls.push(binding);
      return {results:db.prepare(sql).all(...args)};
    }})});
    const primary={prepare,batch:stmts=>db.exec(stmts.map(s=>s.sql).join(";"))};
    await readFeed(primary,new URLSearchParams("feed=recent"));
    if (i<8) catalog.push({binding,through:(i+1)*3});
    env[binding]=i===8?primary:{prepare};
    const insert=db.prepare("INSERT INTO events(seq,room,id,actor,created) VALUES (?,?,?,?,?)");
    for (let n=1;n<=27;n++) {
      const slot=Math.floor((n-1)/3);
      const owner=slot===8?"GRAPH":"GRAPH_LOG_"+slot;
      insert.run(n,n===2?"chat":"forum",(i===8?owner:binding)+"-"+n,n%2?"alice":"bob",n);
    }
  }
  env.GRAPH_HISTORY=JSON.stringify(catalog);
  const request=async(query,status=200,actor=null)=>{
    calls.length=0;
    const result=await graphResponse(new Request("https://app.invalid/try/graph/api?"+query),env,actor);
    assert.equal(result.status,status,query);
    assert.ok(calls.length<=4);
    const page=await result.json();
    for(const {seq,id} of page.items??[]){
      const slot=Math.floor((seq-1)/3);
      assert.equal(id,(slot===8?"GRAPH":"GRAPH_LOG_"+slot)+"-"+seq);
    }
    return page;
  };
  for (const direction of ["before","after"]) {
    for (const limit of [1,3,5,50]) {
      const seqs=[];
      let next=direction==="after"?1:28;
      for(let i=0;next!==null && i<30;i++) {
        const page=await request("feed=recent&limit="+limit+"&"+direction+"="+next);
        seqs.push(...page.items.map(x=>x.seq));
        assert.ok(page.next===null || (direction==="after"?page.next>next:page.next<next));
        next=page.next;
      }
      assert.deepEqual(seqs,direction==="after"?Array.from({length:26},(_,i)=>2+i):Array.from({length:27},(_,i)=>27-i));
    }
  }
  assert.deepEqual(await request("feed=chat"),{items:[],next:16});
  assert.deepEqual(await request("feed=chat&before=16"),{items:[],next:4});
  assert.deepEqual((await request("feed=chat&before=4")).items.map(x=>x.seq),[2]);
  assert.deepEqual((await request("feed=mine&limit=4",200,{id:"alice"})).items.map(x=>x.seq),[27,25,23,21]);
  await request("feed=mine",401);
  assert.deepEqual(calls,[]);
  // A future cutoff would conceal new posts. A swapped mirror must
  // not supply records for a different publication sequence.
  env.GRAPH_HISTORY=JSON.stringify([{binding:"GRAPH_LOG_0",through:99}]);
  await request("feed=recent",503);
  env.GRAPH_HISTORY=JSON.stringify([{binding:"GRAPH_LOG_1",through:3}]);
  await request("feed=recent&before=4",503);
  for (const bad of ["broken",JSON.stringify([{binding:"GRAPH",through:1}]),
    JSON.stringify([{binding:"GRAPH_LOG_MISSING",through:5}]),JSON.stringify([catalog[1],catalog[0]]),
    JSON.stringify([catalog[0],{...catalog[0],through:7}])]){
    env.GRAPH_HISTORY=bad;
    await request("feed=recent",503);
    assert.deepEqual(calls,[]);
  }
});

test("offline snapshots reproduce public windows with neither blobs nor unrelated objects",async t=>{
  const primary=new DatabaseSync(":memory:"), archive=new DatabaseSync(":memory:");
  t.after(()=>{primary.close();archive.close();});
  const binding=db=>({
    prepare:sql=>({sql,first:()=>db.prepare(sql).get(),bind:(...params)=>({
      all:()=>({results:db.prepare(sql).all(...params)}),
    })}),
    batch:stmts=>db.exec(stmts.map(s=>s.sql).join(";")),
  });
  const env={GRAPH:binding(primary),GRAPH_LOG_01:binding(archive)};
  await readFeed(env.GRAPH,new URLSearchParams("feed=recent"));
  primary.exec("INSERT INTO blobs VALUES('unrelated',2,X'0001')");
  const add=primary.prepare("INSERT INTO events VALUES(?,?,?,?,?,?)");
  const context=primary.prepare("INSERT INTO post_context VALUES(?,?,?,?,?,?)");
  for(let i=1;i<=112;i++) {
    add.run(i,i%2?"forum":"chat","post-"+i,i%3?"alice":"bob",i,i===2?"post-1":null);
    context.run(i,i%5?"id:weekly":null,"tips",null,null,"a'\n; DROP TABLE events; -- "+i);
  }
  primary.exec("INSERT INTO objects(id,body,actor,created) VALUES ('pack','{\"kind\":\"pack\",\"label\":\"Maps\"}','alice',113)");
  add.run(113,"connections","pack","alice",113,null);
  add.run(114,"chat","new","alice",114,null);
  await snapshot(primary,1,113,sql=>archive.exec(sql));
  assert.deepEqual(archive.prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name").all()
    .map(x=>x.name),["events","sealed_window"]);
  const read=async(query,settings)=>{
    const response=await graphResponse(new Request("https://local.invalid/try/graph/api?"+query),settings,{id:"alice"});
    assert.equal(response.status,200);
    return response.json();
  };
  const catalog=JSON.stringify([{binding:"GRAPH_LOG_01",through:113,format:"preview-v1"}]);
  for (const query of ["feed=recent","feed=forum&before=100","feed=target&target=id:weekly&after=3",
    "feed=mine&limit=32","feed=connections","feed=chat&before=5"]) {
    const page=await read(query,{...env,GRAPH_HISTORY:catalog});
    assert.deepEqual(page,await read(query,env),query);
    if(query==="feed=connections")assert.equal(page.items[0].label,"Maps");
  }
  primary.exec("DELETE FROM events WHERE seq=4");
  await assert.rejects(snapshot(primary,1,113,()=>{}),/Gap/);
  await assert.rejects(snapshot(primary,1,999,()=>{}),/Gap/);
});
