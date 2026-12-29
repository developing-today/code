// Storage and object verification are separate boundaries. This model
// exercises replication without a browser, network, clock or account.
import assert from "node:assert/strict";
import { test } from "node:test";
import { createReplica } from "../community/replica.mjs";

const id = n => "content/raw-blake3-256." + n.toString(16).padStart(64,"0");
const post = (seq, extra = {}) => ({room:"chat", seq, id:id(seq), created:seq * 50, ...extra});
const chat = {room:"chat"};
const page = (items, extra = {}) => Response.json({items, next:null, viewer:null, ...extra});
function memory() {
  const data = new Map();
  return {
    list: () => structuredClone(Array.from(data.values(), row => row.scope)),
    read: key => structuredClone(data.get(key)),
    clear: () => data.clear(),
    update: (key, apply) => {
      const value = apply(structuredClone(data.get(key)), data.size);
      if (value === null) data.delete(key);
      else if (value !== undefined) data.set(key, structuredClone(value));
      return structuredClone(data.get(key));
    },
  };
}
const verified = id => ({id, object:{kind:"file", format:"text"}, text:"verified " + id, edges:[], refs:[]});
const create = options => createReplica({store:memory(), guard:()=>true, pullObject:verified, ...options});

test("one-off pull pins the exact normalized topic and persists nothing from the timeline", async () => {
  const store = memory();
  const topic = {room:"links", category:"projects", target:"HTTPS://Example.org:443/test?x=1&y=2#part"};
  const target = "https://example.org/test?x=1&y=2#part";
  const replica = create({store, fetch:(url, init) => {
    const [path, params] = url.split("?");
    assert.equal(path, "/try/graph/api");
    assert.deepEqual(Object.fromEntries(new URLSearchParams(params)), {
      room:"links", category:topic.category, target, details:"1", limit:"8",
    });
    assert.equal(init.credentials,"omit");
    assert.equal(init.mode,"same-origin");
    assert.equal(init.redirect,"error");
    assert.equal(init.referrerPolicy,"no-referrer");
    return page([post(4,{...topic,target,text:"not verified",actor:"session",quoted:{text:"other room"}})]);
  }});
  const copy = await replica.preview({...topic,images:true});
  assert.equal(copy.scope.target,target);
  assert.equal(copy.items[0].text,verified(id(4)).text);
  assert.ok(!JSON.stringify(copy).includes("session") && !JSON.stringify(copy).includes("other room"));
  assert.deepEqual(await replica.list(),[]);
  assert.equal(await replica.read(topic),null);
  assert.equal(await replica.pull(topic),null);
});

test("an invalid destination, field, scope or guard never causes wider public reads", async () => {
  const replica = create({guard:()=>false,fetch:()=>assert.fail("must not fetch")});
  for (const value of [{room:"connections"},{room:"links"},{room:""},{room:"../path"},
      {...chat,target:"https://example.org"}, {...chat,category:""}, {...chat,thread:"x"},
      {...chat,images:"1"}, {...chat,token:"test"}, {...chat,group:"team"},
      {room:"links",target:"https://user:password@example.org/test"}]) {
    await assert.rejects(replica.follow(value));
  }
  await replica.follow(chat);
  await assert.rejects(replica.pull(chat),/paused/);
  assert.equal((await replica.read(chat)).items.length,0);
});

test("every item must belong to the requested topic before any object gets pulled", async () => {
  const thread = id(1), scope = {...chat,thread,category:"book"};
  const event = post(3,{replyTo:thread,category:"book"});
  for (const invalid of [{room:"forum"},{category:"other"},{replyTo:id(9)},{seq:4},{id:id(3)}]) {
    let calls = 0;
    const replica = create({
      fetch:()=>page([event,post(2,{replyTo:thread,category:"book",...invalid})],
        {parent:post(1,{category:"book"})}),
      pullObject:() => { calls++; },
    });
    await assert.rejects(replica.preview(scope),/did not match/);
    assert.equal(calls,0);
  }
});

test("ascending after pages advance only on complete verification, including across restarts", async () => {
  const store = memory(), requests = [];
  let broken = true;
  const options = {
    store,
    fetch:url => {
      const params = new URL(url,"https://id.test").searchParams;
      const after = params.get("after");
      requests.push(after);
      if (!after) return page([post(8),post(5)]);
      if (after === "8") return page(Array.from({length:8},(_,i)=>post(i+10)),{next:17});
      return page([post(22)]);
    },
    pullObject:key => {
      if (key === id(13) && broken) throw new Error("Corrupt object");
      return verified(key);
    },
  };
  const first = create(options);
  await first.follow(chat);
  assert.equal((await first.pull(chat)).cursor,8);
  await assert.rejects(first.pull(chat),/Corrupt object/);
  const second = create(options);
  assert.equal((await second.read(chat)).cursor,8);
  broken = false;
  const copy = await second.pull(chat);
  assert.equal(copy.more,true);
  assert.equal(copy.cursor,17);
  const last = await second.pull(chat);
  assert.equal(last.more,false);
  assert.deepEqual(last.items.map(i=>i.seq), [22,17,16,15,14,13,12,11,10,8,5]);
  assert.deepEqual(requests,[null,"8","8","17"]);
});

test("a bad sequence, untrusted oversized page or contradictory action cannot poison a cursor", async () => {
  const fetchers = [
    () => page([post(4),post(3)]),
    () => page([post(4)],{next:5}),
    () => page([post(2)]),
    () => page([post(4)],{viewer:"u-123"}),
    () => new Response("x".repeat(262145)),
    () => page([post(4,{action:id(80)})]),
  ];
  for (const next of fetchers) {
    let first = true;
    const replica = create({
      fetch:() => { if (!first) return next(); first = false; return page([post(2)]); },
      pullObject:key => key === id(4) ? {...verified(key),action:{
        id:id(80),value:{object:key,room:"forum"},
      }} : verified(key),
    });
    await replica.follow(chat);
    const old = await replica.pull(chat);
    await assert.rejects(replica.pull(chat),/did not match/);
    assert.deepEqual(await replica.read(chat),old);
  }
});

test("the parent stays pinned and the newest 31 distinct direct replies fit the cache", async () => {
  const scope = {room:"chat",thread:id(1)};
  let seq = 1;
  const replica = create({fetch:url => {
    const params = new URL(url,"https://id.test").searchParams;
    assert.equal(params.get("thread"),scope.thread);
    const rows = Array.from({length:8},()=>post(++seq,{replyTo:scope.thread}));
    return page(params.has("after") ? rows : rows.reverse(),{parent:post(1)});
  }});
  await replica.follow(scope);
  for (let i=0;i<5;i++) await replica.pull(scope);
  const copy = await replica.read(scope);
  assert.equal(copy.cursor,41);
  assert.deepEqual(copy.items.map(i=>i.seq),[1, ...Array.from({length:31},(_,i)=>41-i)]);
});

test("image opt-in backfills retained posts, enforces the byte cap, and opt-out drops bytes immediately", async () => {
  const posts = Array.from({length:8},(_,i)=>post(9-i,{image:id(100-i)}));
  const replica = create({
    fetch:url => {
      const params = new URL(url,"https://id.test").searchParams;
      assert.equal(params.has("images"),false);
      return page(params.has("after") ? [] : posts);
    },
    pullObject:(key,{images}) => ({
      ...verified(key),
      image:{id:posts.find(p=>p.id===key).image,object:{format:"bytes"},
        ...(images ? {bytes:new Uint8Array(512*1024)} : {})},
    }),
  });
  await replica.follow(chat);
  const text = await replica.pull(chat);
  assert.equal(text.items.length,8);
  assert.ok(text.items.every(i=>!i.image.bytes));
  await replica.follow({...chat,images:true});
  const rich = await replica.pull(chat);
  assert.equal(rich.items.length,5);
  assert.ok(rich.items.every(i=>i.image.bytes.byteLength===512*1024));
  await replica.follow(chat);
  assert.equal((await replica.list()).length,1);
  assert.ok((await replica.read(chat)).items.every(i=>!i.image.bytes));
});

test("one in-flight pull per topic, no stale commit after unfollow or an ABA from a second tab",async () => {
  for (const crossTab of [false,true]) {
    const store = memory(), ready = Promise.withResolvers(), resume = Promise.withResolvers();
    let calls = 0;
    const first = create({store,fetch:async () => {
      calls++;
      ready.resolve();
      await resume.promise;
      return page([post(1)]);
    }});
    await first.follow(chat);
    const pending = Promise.all([first.pull(chat),first.pull(chat)]);
    await ready.promise;
    const other = crossTab ? create({store}) : first;
    await other.unfollow(chat);
    await other.follow(chat);
    resume.resolve();
    assert.deepEqual(await pending,[null,null]);
    assert.equal(calls,1);
    assert.equal((await other.read(chat)).cursor,0);
  }
});

test("guard changes during object resolution block every later fetch and commit",async () => {
  let connected = true, count = 0;
  const replica = create({guard:()=>connected,fetch:()=>page([post(2),post(1)]),
    pullObject:(key,{guard})=>{
      count++;
      connected = false;
      assert.equal(guard(),false);
      return verified(key);
    }});
  await replica.follow(chat);
  await assert.rejects(replica.pull(chat),/paused/);
  assert.equal(count,1);
  assert.equal((await replica.read(chat)).cursor,0);
});

test("subscription limit is independent of image options and removal frees a slot",async () => {
  const replica = create({});
  for (let n=0;n<8;n++) await replica.follow({room:"r"+n});
  await replica.follow({room:"r0",images:true});
  await assert.rejects(replica.follow(chat),/eight/);
  await replica.unfollow({room:"r0"});
  await replica.follow(chat);
  assert.equal((await replica.list()).length,8);
  await replica.clear();
  assert.deepEqual(await replica.list(),[]);
});
