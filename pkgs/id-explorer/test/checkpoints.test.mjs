import test from "node:test";
import assert from "node:assert/strict";
import {checkpoints, slots} from "../player/checkpoints.mjs";

const meta = {id:"demo", version:"1"};
const store = () => {
  const data = new Map();
  return {getItem:key=>data.get(key) ?? null, setItem:(key,value)=>data.set(key,value), removeItem:key=>data.delete(key)};
};
// Oracle: a guest that silently falls back to its initial state on bad input.
const guest = async () => ({
  restore(state) { this.value = state.startsWith("ok") ? state : "initial"; },
  snapshot() { return this.value; },
  view() { return "board"; },
});

test("checkpoints match a reference map across writes and reloads", async()=>{
  const disk = store();
  const expected = new Map();
  let rng = 123;
  for (let n=0;n<250;n++) {
    rng = (rng * 16807) % 2147483647;
    const slot = slots[rng%3], bank = checkpoints(meta,()=>disk);
    const state = "ok|"+"a".repeat(rng%8192), seed = String(rng);
    if (rng%5) {
      await bank.save(slot,state,seed,guest);
      expected.set(slot,{state,seed});
    } else await assert.rejects(bank.save(slot,"bad",seed,guest));
    for (const key of slots) {
      assert.equal(bank.exists(key),expected.has(key));
      if (expected.has(key)) {
        const saved = await bank.load(key,guest);
        assert.deepEqual({state:saved.app.snapshot(),seed:saved.seed},expected.get(key));
      }
    }
  }
  for (const other of [{...meta,id:"other"},{...meta,version:"2"}])
    assert.ok(slots.every(key=>!checkpoints(other,()=>disk).exists(key)));
});

test("legacy saves require matching deal metadata, valid UTF-8 size and exact guest state",async()=>{
  const disk = store(), key="id-midway/v1/demo";
  const bank = checkpoints(meta,()=>disk);
  const state="ok|"+"x".repeat(5000);
  disk.setItem(key,state);
  disk.setItem(key+"/deal",JSON.stringify({save:"wrong",seed:"10"}));
  assert.equal((await bank.load("A",guest)).seed,undefined);
  disk.setItem(key+"/deal",JSON.stringify({save:state,seed:"10"}));
  assert.equal((await bank.load("A",guest)).seed,"10");
  assert.equal(bank.exists("B"),false);
  disk.setItem(key,"bad");
  await assert.rejects(bank.load("A",guest));
  await assert.rejects(bank.save("A","ok"+"😺".repeat(150000),"2",guest));
  await assert.rejects(bank.save("A",state,"123&room=chat",guest));
});

test("failed storage writes preserve both the running tab and the last durable position",async()=>{
  const disk = store();
  let fail = false;
  const bank = checkpoints(meta,()=>{if(fail) throw Error("denied"); return disk;});
  assert.ok(await bank.save("A","ok1",undefined,guest));
  fail = true;
  assert.equal(await bank.save("A","ok2",undefined,guest),false);
  assert.equal((await bank.load("A",guest)).app.snapshot(),"ok2");
  assert.equal((await checkpoints(meta,()=>disk).load("A",guest)).app.snapshot(),"ok1");
});

test("forget clears only the chosen position, including superseded legacy A", async()=>{
  const disk = store();
  const bank = checkpoints(meta,()=>disk);
  disk.setItem("id-midway/v1/demo","ok-legacy");
  await bank.save("A","ok-new",undefined,guest);
  await bank.save("C","ok-other",undefined,guest);
  bank.forget("A");
  const reopened = checkpoints(meta,()=>disk);
  assert.equal(reopened.exists("A"),false);
  assert.equal((await reopened.load("C",guest)).app.snapshot(),"ok-other");
});

test("oracle: four-seat lineups survive independently in separate save slots",async()=>{
  const disk=store();
  const bank=checkpoints(meta,()=>disk);
  await bank.save("A","ok1","3",guest,[2,3,1,0]);
  await bank.save("B","ok2","4",guest,[1,0,2,3]);
  const next=checkpoints(meta,()=>disk);
  assert.deepEqual((await next.load("A",guest)).order,[2,3,1,0]);
  assert.deepEqual((await next.load("B",guest)).order,[1,0,2,3]);
});
