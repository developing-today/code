import assert from "node:assert/strict";
import test from "node:test";
import { createRunSyncClient, readRunConsent, writeRunConsent } from "../player/replay-viewer.mjs";

test("Oracle: only an explicit private opt-in survives legacy replay preferences", () => {
  const values = new Map();
  const options = { prefix: "profile/", storage: {
    getItem: key => values.get(key),
    setItem: (key, value) => values.set(key, value),
  }};
  const key = "profile/id.runs.consent.v1";
  for (const privateArchive of [true, false, undefined, "true", 1, null]) {
    for (const publicGraph of [true, false, undefined, "true"]) {
      const stale = { privateArchive, publicGraph, replicate: true };
      values.set(key, JSON.stringify(stale));
      const expected = { privateArchive: privateArchive === true, publicGraph: false };
      assert.deepEqual(readRunConsent(options), expected);
    }
  }
  assert.deepEqual(writeRunConsent({privateArchive:true, publicGraph:false}, options), {privateArchive:true, publicGraph:false});
  assert.deepEqual(JSON.parse(values.get(key)), {privateArchive:true, publicGraph:false, publicGraphExplicit:true});
  values.set(key, JSON.stringify({privateArchive: true, publicGraph: true, publicGraphExplicit: true}));
  assert.deepEqual(readRunConsent(options), {privateArchive: true, publicGraph: true});
});

test("Oracle: automatic starts and manual uploads never send public or replication consent", async () => {
  const posts = [];
  const client = createRunSyncClient({
    origin: "https://id.test",
    fetchFn: async (url, init) => {
      posts.push([new URL(url).pathname, JSON.parse(init.body)]);
      return Response.json({ ok: true });
    },
  });
  for (const privateArchive of [false, true]) {
    const header = Object.freeze({ runId: "old-session", format: "id.run/v1",
      consent: Object.freeze({ privateArchive, publicGraph: true, replicate: true }) });
    const frames = [{ seq: 1 }];
    await client.startRun(header);
    await client.uploadBundle({ header, frames });
    const safe = { ...header, consent: { privateArchive, publicGraph: false } };
    assert.deepEqual(posts.splice(0), [
      ["/try/runs/start", safe],
      ["/try/runs/start", safe],
      ["/try/runs/old-session/frames", { frames }],
    ]);
    await assert.rejects(client.startRun({ header }), /single run header/);
    assert.equal(posts.length, 0);
  }
});

test("Oracle: new games can inherit private backups, explicit declines and corrupt settings stay off", () => {
  const storage = {getItem:()=>null};
  assert.equal(readRunConsent({storage}).privateArchive,false);
  assert.deepEqual(readRunConsent({storage,defaultPrivate:true}), {privateArchive:true,publicGraph:false});
  for (const raw of ['{"privateArchive":false}',"null","oops",'{"publicGraph":true}']){
    storage.getItem=()=>raw;
    assert.deepEqual(readRunConsent({storage,defaultPrivate:true}), {privateArchive:false,publicGraph:false});
  }
});

test("Oracle: authenticated device must exactly match the active player profile", async t => {
  const {signedInDevice}=await import("../player/progress.mjs");
  const owner="u-"+"c".repeat(64);
  let id=owner;
  t.mock.method(globalThis,"fetch",async (url,init)=>{
    assert.equal(url,"/try/player/profile");
    assert.equal(init.cache,"no-store");
    if (id===undefined) throw Error("Unavailable");
    return Response.json({id});
  });
  assert.equal(await signedInDevice(owner),true);
  for (id of [null,undefined,"u-"+"d".repeat(64),"malformed"]) assert.equal(await signedInDevice(owner),false);
});

test("Oracle: losing a verified player cannot enqueue an ownerless replay write", async () => {
  const calls=[];
  let session="u-"+"f".repeat(64);
  const client=createRunSyncClient({requireOwner:true,ownerId:()=>session,fetchFn:async(_,init)=>{
    calls.push(init.headers["x-id-viewer"]);
    return Response.json({});
  }});
  await client.startRun({runId:"run-owner-test"});
  assert.deepEqual(calls,[session]);
  session=null;
  await client.flushFrames("run-owner-test",[{seq:1}]);
  await client.deleteRun("run-owner-test");
  assert.equal(calls.length,1);
});
