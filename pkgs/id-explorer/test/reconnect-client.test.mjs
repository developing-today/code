import test from "node:test";
import assert from "node:assert/strict";
import { storeChunkedObject } from "../graph/chunks.mjs";
import { partialStore } from "../graph/partial.mjs";
import { queueReconnect, receiveUpload, reconnectCheckpoints } from "../graph/reconnect.mjs";
import { listenReconnect, reconnectTag, startReconnect } from "../graph/reconnect-client.mjs";
import { catalogDb } from "./catalog-db.mjs";

async function scenario(t) {
  const owner = "private-user", policy = "private";
  const db = catalogDb();
  t.after(db.close);
  const checkpoints = reconnectCheckpoints(db.sql), store = new Map();
  const state = { owner, online:true, enabled:true, deny:null, lost:false };
  const attempts = [], ledger = new Map(), events = [], tags = [];
  const access = { owner, policy, report:assert.fail, account:()=>state.owner, authorize:scope=>scope.job!==state.deny };
  const host = {
    ...access, store, checkpoints, online:()=>state.online, enabled:()=>state.enabled,
    background:{ register:tag=>tags.push(tag) }, observe:event=>events.push(event),
    async upload(request,pull,signal) {
      const server = { ...access, signal, job:request.job, store:new Map(),
        commit:({ id, object, bytes })=>{
          attempts.push(id);
          if (ledger.has(id)) assert.deepEqual(ledger.get(id),bytes);
          ledger.set(id,bytes);
          return { ok:true, head:object, history:[{ id:object }] };
        } };
      const result = await receiveUpload(server,request,pull);
      if (state.lost) { state.lost = false; throw Error("lost acknowledgement"); }
      return result;
    },
  };
  const intent = async text => {
    const { id, file } = await storeChunkedObject([new TextEncoder().encode(text)],partialStore(store),
      { maxBytes:65536 });
    return { outgoing:[{ object:id,file,base:null }] };
  };
  const pending = ()=>checkpoints.pending(owner,policy,0);
  return { host, state, ledger, attempts, intent, pending, events, tags };
}

test("pending discovery spans bounded pages and keeps denied work private without starving other jobs", async t=>{
  const { host,state,intent,ledger,pending,events } = await scenario(t);
  for (let i=0;i<19;i++) await queueReconnect({ ...host,job:"job-"+i },await intent("edit-"+i));
  await queueReconnect({ ...host,policy:"other",job:"elsewhere" },await intent("different policy"));
  assert.equal(pending().length,16);
  state.deny = "job-1";
  const client = startReconnect({ ...host,enabled:undefined });
  t.after(client.close);
  assert.deepEqual(await client.started,{ state:"blocked",completed:18,blocked:1 });
  assert.equal(ledger.size,18);
  assert.deepEqual(pending().map(row=>row.job),["job-1"]);
  state.deny = null;
  await client.wake();
  assert.equal(ledger.size,19);
  assert.deepEqual(pending(),[]);
  assert.equal(host.checkpoints.pending(host.owner,"other",0).length,1);
  assert.doesNotMatch(JSON.stringify(events),/private|job-|edit-/);
});

test("an enqueue after the final page read causes another pass even before that read returns", async t=>{
  const { host,intent,ledger,pending } = await scenario(t);
  let release,announce;
  const entered = new Promise(done=>{ announce = done; });
  const gate = new Promise(done=>{ release = done; });
  let first = true;
  const checkpoints = { ...host.checkpoints,
    async pending(...args) {
      const rows = host.checkpoints.pending(...args);
      if (first) { first = false; announce(); await gate; }
      return rows;
    } };
  const client = startReconnect({ ...host,checkpoints });
  t.after(client.close);
  await entered;
  await client.queue("new",await intent("arrived during a drain"));
  release();
  assert.equal((await client.started).state,"idle");
  assert.equal(ledger.size,1);
  assert.deepEqual(pending(),[]);
});

test("the initial pass and online wake need no extra opt-in, a disabled session cannot read or enqueue", async t=>{
  const { host,state,intent,ledger,pending,tags } = await scenario(t);
  const target = new EventTarget();
  state.online = false;
  const client = startReconnect(host,target);
  t.after(client.close);
  assert.equal((await client.started).state,"idle");
  assert.deepEqual(tags,[]);
  await client.queue("offline",await intent("one"));
  assert.equal(pending().length,1);
  assert.ok(tags.length && tags.every(tag=>tag===client.tag && !tag.includes(host.owner)));
  state.online = true;
  state.enabled = false;
  target.dispatchEvent(new Event("online"));
  assert.equal((await client.wake()).state,"paused");
  await assert.rejects(client.queue("forbidden",await intent("two")),{ code:"forbidden" });
  assert.equal(ledger.size,0);
  state.enabled = true;
  state.owner = "other";
  assert.equal((await client.wake()).state,"paused");
  assert.equal(ledger.size,0);
  state.owner = host.owner;
  target.dispatchEvent(new Event("online"));
  await client.wake();
  assert.deepEqual(pending(),[]);
  assert.equal(ledger.size,1);
  client.close();
  await assert.rejects(client.queue("closed",await intent("three")),{ name:"AbortError" });
});

test("a lost acknowledgement triggers automatic bounded retry and one remote operation", async t=>{
  const { host,state,intent,ledger,pending,attempts } = await scenario(t);
  state.lost = true;
  const done = Promise.withResolvers();
  const client = startReconnect({ ...host,observe:row=>{
    if (row.state==="idle" && ledger.size) done.resolve();
  } });
  t.after(client.close);
  await client.started;
  await client.queue("answer",await intent("saved"));
  const timeout = setTimeout(()=>done.reject(Error("no retry")),10000);
  t.after(()=>clearTimeout(timeout));
  await done.promise;
  assert.deepEqual(pending(),[]);
  assert.equal(attempts.length,2);
  assert.equal(new Set(attempts).size,1);
  assert.equal(ledger.size,1);
});

test("service-worker retries use only the current authenticated host and wait for checkpoint completion", async t=>{
  const { host,state,intent,ledger,pending } = await scenario(t);
  await queueReconnect({ ...host,job:"persisted" },await intent("offline"));
  const target = new EventTarget();
  const close = listenReconnect(target,()=>host);
  t.after(close);
  function dispatch(tag) {
    let work;
    const event = Object.assign(new Event("sync"),{ tag,waitUntil:promise=>{ work=promise; } });
    target.dispatchEvent(event);
    return work;
  }
  assert.equal(dispatch("other"),undefined);
  await dispatch(reconnectTag("someone-else",host.policy));
  assert.equal(ledger.size,0);
  const tag = reconnectTag(host.owner,host.policy);
  state.lost = true;
  await assert.rejects(dispatch(tag),/Pending reconnect/);
  assert.equal(pending().length,1);
  await dispatch(tag);
  assert.equal(ledger.size,1);
  assert.deepEqual(pending(),[]);
  close();
  assert.equal(dispatch(tag),undefined);
});

test("a browser refusing Background Sync cannot erase work before the next foreground starts", async t=>{
  const { host,state,intent,ledger,pending } = await scenario(t);
  let refused = 0;
  state.online = false;
  const first = startReconnect({ ...host,background:{
    async register() { refused++; throw new DOMException("disabled","NotAllowedError"); }
  } });
  await first.started;
  await first.queue("held",await intent("offline without background scheduling"));
  await first.wake();
  assert.ok(refused>0);
  first.close();
  assert.equal(ledger.size,0);
  assert.equal(pending().length,1);
  state.online = true;
  const next = startReconnect(host);
  t.after(next.close);
  assert.equal((await next.started).completed,1);
  assert.deepEqual(pending(),[]);
  assert.equal(ledger.size,1);
});

test("a changed remote head leaves local progress pending while unrelated eligible work completes", async t=>{
  const { host,intent,ledger,pending } = await scenario(t);
  const first = await intent("old progress"), second = await intent("different save");
  await queueReconnect({ ...host,job:"stale" },first);
  await queueReconnect({ ...host,job:"unrelated" },second);
  const head = second.outgoing[0].object;
  const client = startReconnect({ ...host,upload(request,pull,signal) {
    if (request.job!=="stale") return host.upload(request,pull,signal);
    return receiveUpload({ ...host,signal,job:request.job,store:new Map(),commit:()=>
      ({ ok:false,head,history:[{id:head}] }) },request,pull);
  } });
  t.after(client.close);
  assert.deepEqual(await client.started,{ state:"unresolved",completed:1,blocked:1 });
  assert.deepEqual(pending().map(row=>row.job),["stale"]);
  assert.equal(ledger.size,1);
  const row = host.checkpoints.read(JSON.stringify([host.owner,host.policy,"stale"]));
  assert.deepEqual(row.heads,[]);
  assert.equal(row.outgoing[0].object,first.outgoing[0].object);
});
