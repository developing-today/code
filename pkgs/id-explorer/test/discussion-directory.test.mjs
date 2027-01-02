import test from "node:test";
import assert from "node:assert/strict";
import {DatabaseSync} from "node:sqlite";
import {graphResponse} from "../src/graph.mjs";
import {directoryLink} from "../community/panel.mjs";

function fixture(t){
  const sql=new DatabaseSync(":memory:");
  t.after(()=>sql.close());
  const db={
    prepare(query){
      let args=[];
      return {
        bind(...values){args=values;return this;},
        all(){return {results:sql.prepare(query).all(...args)};},
        run(){return sql.prepare(query).run(...args);},
      };
    },
    batch(statements){return statements.map(s=>s.run());},
  };
  return {db,sql};
}
const get=(env,query)=>graphResponse(new Request("https://id.test/try/graph/api?"+query),env);

test("Public directory oracle • only discussion events count, all pages preserve legacy topics and omit actor data",async t=>{
  const {db,sql}=fixture(t);
  const env={GRAPH:db,GRAPH_BLOBS:{}};
  assert.deepEqual(await (await get(env,"directory=rooms")).json(),{items:[],next:null});
  const add=(seq,name,parent=null)=>{
    sql.prepare("INSERT INTO events VALUES(?,?,?,'secret-identity',123,?)").run(seq,name,"id"+seq,parent);
  };
  add(1,"forum");add(2,"forum");add(3,"forum","id2");add(4,"chat");add(5,"sailing");
  for(const [i,name] of ["code","docs","connections","sprites","app-actions"].entries())add(i+6,name);
  sql.exec("INSERT INTO publication_actions VALUES(10,'action','app.score','{}','edge')");
  sql.exec("INSERT INTO post_context(seq,category) VALUES(2,'games'),(3,'games')");
  assert.deepEqual(await (await get(env,"directory=rooms&limit=2")).json(),{
    items:[{name:"chat",topics:1,posts:1},{name:"forum",topics:2,posts:3}],next:"forum",
  });
  assert.deepEqual(await (await get(env,"directory=rooms&after=forum&limit=2")).json(),{
    items:[{name:"sailing",topics:1,posts:1}],next:null,
  });
  assert.deepEqual(await (await get(env,"directory=sections&room=forum")).json(),{
    items:[{name:"-",topics:1,posts:1},{name:"games",topics:1,posts:2}],next:null,
  });
  sql.exec("INSERT INTO objects(id,body,actor,created) SELECT id,'{}',actor,created FROM events");
  const topics=async filter=>(await (await get(env,"room=forum&details=1&topics=1&"+filter)).json()).items.map(row=>row.id);
  assert.deepEqual(await topics("unfiled=1"),["id1"]);
  assert.deepEqual(await topics("category=games"),["id2"]);
  assert.deepEqual(await topics(""),["id2","id1"]);
  for(const query of ["directory=sections","directory=rooms&room=chat","directory=rooms&after=a/b",
    "directory=rooms&limit=51","directory=rooms&directory=rooms","directory=rooms&feed=mine",
    "directory=sections&room=sprites","room=forum&details=1&unfiled=1&category=games"])
    assert.equal((await get(env,query)).status,400,query);
  const other=fixture(t);
  await get({GRAPH:other.db},"directory=rooms");
  other.sql.exec("INSERT INTO events VALUES(1,'art','example','anonymous',456,NULL)");
  const shards={GRAPH:db,GRAPH_SHARD_B:other.db,GRAPH_SHARDS:{shards:["GRAPH","GRAPH_SHARD_B"]}};
  assert.deepEqual((await (await get(shards,"directory=rooms&limit=2")).json()).items.map(r=>r.name),["art","chat"]);
});

test("Section links select one room and category without leaking other context",()=>{
  assert.equal(directoryLink("forum",true,"games"),"/try/player/?app=forums&room=forum&section=games");
  assert.equal(directoryLink("sailing",false),"/try/player/?app=irc&room=sailing");
  assert.throws(()=>directoryLink("chat&target=bad",true));
  assert.throws(()=>directoryLink("forum",true,"<img>"));
  assert.throws(()=>directoryLink("forum",false,"games"));
});
