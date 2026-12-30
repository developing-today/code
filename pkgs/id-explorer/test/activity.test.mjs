import { anchorSql, parseArgs, snapshot } from "../history-snapshot.mjs";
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
  for (const params of ["feed=target&target=id:secret","feed=mine&target=id:secret","feed=mine","room=chat","feed=room",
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

test("my target feed bounds actor scans, keeps sparse cursors exclusive and never initializes storage",async t=>{
  const db=new DatabaseSync(":memory:");
  t.after(()=>db.close());
  const plans=[];
  // No batch or DDL implementation is available on this binding.
  const primary={prepare:sql=>({bind:(...args)=>({all:()=>{
    plans.push(db.prepare("EXPLAIN QUERY PLAN "+sql).all(...args).map(r=>r.detail));
    return {results:db.prepare(sql).all(...args)};
  }})})};
  db.exec(`CREATE TABLE events(seq INTEGER PRIMARY KEY,id TEXT,actor TEXT,room TEXT,created INTEGER,reply TEXT);
    CREATE INDEX event_actor ON events(actor,seq);
    CREATE TABLE post_context(seq INTEGER PRIMARY KEY,target TEXT,category TEXT,image TEXT,quote_id TEXT,preview TEXT);
    CREATE TABLE objects(id TEXT PRIMARY KEY,body TEXT,hash TEXT);
    CREATE TABLE blobs(hash TEXT PRIMARY KEY,data BLOB,size INTEGER);
    CREATE TEMP TABLE private_events(secret TEXT);
    INSERT INTO private_events VALUES('outside graph');`);
  const insert=db.prepare("INSERT INTO events(seq,id,actor,room,created) VALUES(?,?,?,'links',?)");
  const context=db.prepare("INSERT INTO post_context(seq,target,preview) VALUES(?,?,?)");
  const model=[];
  for(let n=1;n<=1800;n++){
    const who=n%3===0?"bob":"alice";
    const target=who==="bob"||n<20||n>1750||n===769?"id:weekly":"id:daily";
    insert.run(n,"post-"+n,who,n);
    context.run(n,target,"entry-"+n);
    if(who==="alice"&&target==="id:weekly")model.push(n);
  }
  db.exec("PRAGMA query_only=ON");
  const request=async(query,viewer,status=200)=>{
    const response=await graphResponse(new Request("https://local.invalid/try/graph/api?"+query),{GRAPH:primary},viewer);
    assert.equal(response.status,status);
    return response.json();
  };
  const base="feed=mine&target=id:weekly";
  await request(base,null,401);
  await request(base,{id:"alice",guest:true},401);
  await request(base+"&actor=bob",{id:"alice"},400);
  await request(base+"&after=1&before=7",{id:"alice"},400);
  assert.equal(plans.length,0);
  const empty=await request("feed=mine&target=id:absent",{id:"alice"});
  assert.deepEqual(empty,{items:[],next:1417});
  for(const direction of ["before","after"])for(const limit of [1,5,50]){
    const seq=[];
    let cursor=direction==="after"?1:1801,emptyPages=0;
    for(let i=0;i<100&&cursor!==null;i++){
      const page=await request(base+"&limit="+limit+"&"+direction+"="+cursor,{id:"alice"});
      assert.ok(page.items.length<=limit);
      if(!page.items.length&&page.next!==null)emptyPages++;
      for(const item of page.items){
        assert.equal(item.actor,"alice");
        assert.equal(item.target,"id:weekly");
        assert.equal(item.text,"entry-"+item.seq);
        seq.push(item.seq);
      }
      assert.ok(page.next===null||(direction==="after"?page.next>cursor:page.next<cursor));
      cursor=page.next;
    }
    assert.equal(cursor,null);
    assert.ok(emptyPages>0);
    assert.deepEqual(seq,direction==="after"?model.slice(1):[...model].reverse());
  }
  assert.ok(plans.every(plan=>plan.some(s=>s.includes("event_actor")&&s.includes("SEARCH"))));
  assert.ok(plans.every(plan=>!plan.some(s=>s.includes("private_events"))));
});

test("offline snapshots reproduce public windows with neither blobs nor unrelated objects",async t=>{
  const primary=new DatabaseSync(":memory:"), archive=new DatabaseSync(":memory:");
  t.after(()=>{primary.close();archive.close();});
  const binding=db=>({
    prepare:sql=>({sql,first:()=>db.prepare(sql).get(),bind:(...params)=>({
      all:()=>({results:db.prepare(sql).all(...params)}),
      first:()=>db.prepare(sql).get(...params) ?? null,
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
    "feed=mine&limit=32","feed=mine&target=id:weekly&limit=32","feed=mine&target=id:weekly&after=3",
    "feed=connections","feed=chat&before=5"]) {
    const page=await read(query,{...env,GRAPH_HISTORY:catalog});
    assert.deepEqual(page,await read(query,env),query);
    if(query==="feed=connections")assert.equal(page.items[0].label,"Maps");
  }
  // An anchor that differs from the primary's own boundary rows blocks the prune.
  const before={};
  for (const query of ["feed=recent","feed=forum&before=100","feed=mine&target=id:weekly&after=3","feed=connections"])
    before[query]=await read(query,env);
  const stale=new DatabaseSync(":memory:");
  t.after(()=>stale.close());
  stale.exec("CREATE TABLE events(seq INTEGER PRIMARY KEY, room TEXT, id TEXT, actor TEXT, created INTEGER, reply TEXT)");
  for (let seq=1;seq<=113;seq++) stale.prepare("INSERT INTO events VALUES(?,?,?,?,?,NULL)").run(seq,"forum","other-"+seq,"alice",seq);
  for (const sql of anchorSql(stale,1,113)) primary.exec(sql);
  for (const sql of anchorSql(primary,1,113,{prune:true})) primary.exec(sql);
  assert.equal(primary.prepare("SELECT count(*) AS n FROM events").get().n,114);
  primary.exec("DELETE FROM archived_windows");
  // The matching anchor prunes exactly the sealed range, and the mirror still
  // verifies and serves the same pages from fresh bindings.
  const statements=anchorSql(primary,1,113,{prune:true});
  assert.ok(statements.every(sql=>!sql.includes("\n")));
  for (const sql of statements) primary.exec(sql);
  assert.deepEqual(primary.prepare("SELECT seq FROM events ORDER BY seq").all().map(r=>r.seq),[114]);
  assert.equal(primary.prepare("SELECT count(*) AS n FROM post_context").get().n,0);
  const pruned={GRAPH:binding(primary),GRAPH_LOG_01:binding(archive),GRAPH_HISTORY:catalog};
  for (const [query,page] of Object.entries(before)) {
    const now=await read(query,pruned);
    assert.deepEqual(now.items.filter(item=>item.seq<=113),page.items.filter(item=>item.seq<=113),query);
  }
  // A mirror whose boundary disagrees with the anchor fails closed.
  archive.exec("UPDATE events SET actor='mallory' WHERE seq=113");
  const forged=await graphResponse(new Request("https://local.invalid/try/graph/api?feed=recent"),
    {GRAPH:binding(primary),GRAPH_LOG_01:binding(archive),GRAPH_HISTORY:catalog},{id:"alice"});
  assert.equal(forged.status,503);
  assert.throws(()=>anchorSql(primary,1,113),/Incomplete/);
  primary.exec("INSERT INTO events VALUES(1,'forum','post-1','bob',1,NULL)");
  assert.throws(()=>anchorSql(primary,1,113),/Incomplete/);
  primary.exec("DELETE FROM events WHERE seq=1");
});

test("history snapshot arguments are strict",()=>{
  assert.deepEqual(parseArgs(["g.sqlite","1","113","out.sql"]),
    {file:"g.sqlite",first:1,last:113,output:"out.sql",anchor:null,prune:false});
  assert.deepEqual(parseArgs(["g.sqlite","1","113","out.sql","--emit-anchor-sql","a.sql","--prune-sealed"]),
    {file:"g.sqlite",first:1,last:113,output:"out.sql",anchor:"a.sql",prune:true});
  for (const argv of [["g.sqlite","1","113"],["g.sqlite","1","113","out.sql","--prune-sealed"],
    ["g.sqlite","1","113","out.sql","--emit-anchor-sql"],["g.sqlite","1","113","out.sql","--emit-anchor-sql","--prune-sealed"],
    ["g.sqlite","1","113","out.sql","--prune"],["g.sqlite","01","113","out.sql"],["g.sqlite","1","1e3","out.sql"],
    ["g.sqlite","1","113","out.sql","--prune-sealed","--prune-sealed","--emit-anchor-sql","a.sql"],
    ["--help","1","113","out.sql"],["g.sqlite","1","113","out.sql","extra"]])
    assert.throws(()=>parseArgs(argv),/Usage|needs/,argv.join(" "));
});

test("offline snapshots reject gaps",async t=>{
  const primary=new DatabaseSync(":memory:");
  t.after(()=>primary.close());
  const binding=db=>({
    prepare:sql=>({sql,first:()=>db.prepare(sql).get(),bind:(...params)=>({
      all:()=>({results:db.prepare(sql).all(...params)}),
      first:()=>db.prepare(sql).get(...params) ?? null,
    })}),
    batch:stmts=>db.exec(stmts.map(s=>s.sql).join(";")),
  });
  await readFeed(binding(primary),new URLSearchParams("feed=recent"));
  const add=primary.prepare("INSERT INTO events VALUES(?,?,?,?,?,?)");
  for(let i=1;i<=113;i++) add.run(i,"forum","post-"+i,"alice",i,null);
  primary.exec("DELETE FROM events WHERE seq=4");
  await assert.rejects(snapshot(primary,1,113,()=>{}),/Gap/);
  await assert.rejects(snapshot(primary,1,999,()=>{}),/Gap/);
});
