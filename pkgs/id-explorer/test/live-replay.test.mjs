import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { LiveSession, replayBytes, replayDigest, verifyLiveReplay } from "../live/session.mjs";

const build = "5".repeat(64);
const input = (n,mask,again=false)=>({t:"input",v:1,n,mask,again});

// A tiny independent two-seat game. Holding left earns one point per step,
// right earns two. Bit 16 awards a dash. The last tick ends a round.
function game(limit=66) {
  let tick=0,score=0;
  return {
    records:()=>({tick,score,phase:tick===limit?"won":tick?"running":"ready"}),
    snapshot:()=>JSON.stringify([tick,score]),
    restore() { assert.fail("Never restore a checkpoint from the file"); },
    update(seat,command) {
      assert.equal(seat,0);
      if (command==="restart") { tick=score=0; return; }
      const [,a,b,n] = command.split(" ").map(Number);
      for(let i=0;i<n && tick<limit;i++,tick++) score+=(a&17)+(b&2);
    },
  };
}

async function record() {
  const host=new LiveSession(game(),{recordBuild:build,waitFor:2});
  host.join(1,0);
  host.join(2,500);
  host.input(1,input(1,16),510);
  host.input(1,input(2,0),520);
  host.input(2,input(1,2),520);
  host.advance(620);
  // A between-tick dash contributes exactly once in a 3-tick catch-up.
  assert.deepEqual(host.state,{phase:"running",tick:3,score:22});
  host.leave(2);
  for (let i=1;i<=63;i++) host.advance(620+i*40);
  assert.equal(host.state.phase,"won");
  host.input(1,input(3,0,true),3141);
  host.advance(3150);
  host.input(1,input(4,1),3160);
  host.advance(3190);
  const cut=host.replay();
  host.advance(3230);
  const text=await cut;
  const run=JSON.parse(text).run;
  assert.deepEqual(run.actions.slice(0,3),["frame 16 2 1","frame 0 2 2","frame 0 32 1"]);
  assert.deepEqual(run.actions.slice(-2),["restart","frame 1 32 1"]);
  assert.deepEqual(run.checks,["[0,0]","[65,22]","[66,22]","[0,0]"]);
  assert.equal(run.end,"[1,1]");
  assert.equal(host.state.tick,2);
  return text;
}

test("applied commands, exact checkpoints and restarts reproduce on an independent guest",async()=>{
  const text=await record();
  const report=await verifyLiveReplay(text,build,()=>game());
  assert.deepEqual(report,{updates:67,rounds:2,state:{phase:"running",tick:1,score:1}});
});

test("truncation, unexpected fields, incompatible clocks and altered commands fail before execution",async()=>{
  const text=await record();
  const fresh=()=>assert.fail("File reached guest");
  const invalid=/Invalid or incomplete/;
  const mismatch=/original game build/;
  await assert.rejects(verifyLiveReplay(text.slice(0,-1),build,fresh),invalid);
  await assert.rejects(verifyLiveReplay(text,"d".repeat(64),fresh),mismatch);
  await assert.rejects(verifyLiveReplay(text,build,fresh,50),mismatch);
  await assert.rejects(verifyLiveReplay(" ".repeat(replayBytes+1),build,fresh),invalid);
  for (const edit of [
    r=>r.actions.pop(),
    r=>r.actions[0]="frame 1 2 1",
    r=>r.actions[0]="frame 32 32 1",
    r=>r.actions[0]="frame 0 2 6",
    r=>r.actions[0]="hold 16",
    r=>r.checks.splice(1,1),
    r=>r.invite="untrusted",
  ]) {
    const file=JSON.parse(text);
    edit(file.run);
    await assert.rejects(verifyLiveReplay(JSON.stringify(file),build,fresh),invalid);
  }
});

test("a replaced checksum cannot hide a divergent intermediate, end or pre-restart state",async()=>{
  const text=await record();
  for(const [edit,index] of [
    [r=>r.checks[0]="bad",0],
    [r=>r.actions[0]="frame 0 2 1",64],
    [r=>r.checks[2]="[66,999]",65],
    [r=>r.end="[1,3]",67],
  ]) {
    const file=JSON.parse(text);
    edit(file.run);
    file.sha256=await replayDigest(JSON.stringify(file.run));
    await assert.rejects(verifyLiveReplay(JSON.stringify(file),build,()=>game()),new RegExp("diverged at update "+index+"$"));
  }
});

test("a tap ending a game on the first tick of a late batch stays replayable",async()=>{
  const live=new LiveSession(game(1),{recordBuild:build});
  live.join(1,0);
  live.input(1,input(0,16),5);
  live.input(1,input(1,0),10);
  live.advance(120);
  const result=await verifyLiveReplay(await live.replay(),build,()=>game(1));
  assert.equal(result.updates,1);
  assert.deepEqual(result.state,live.state);
});

test("overflow leaves the game playable without falsely presenting a partial history",async()=>{
  const live=new LiveSession(game(5000),{recordBuild:build});
  live.join(1,0);
  for (let tick=1;tick<=4097;tick++) live.advance(40*tick);
  assert.equal(live.state.tick,4097);
  assert.equal(live.recording.full,true);
  await assert.rejects(live.replay(),/No complete recording/);
});

if (process.env.LIVE_WASM) test("Driftline verifies its own applied actions with a new pinned Wasm instance",async()=>{
  const bytes=readFileSync(process.env.LIVE_WASM);
  const digest=await replayDigest(bytes);
  const guest=()=>WebWasmApp.instantiate(bytes);
  const live=new LiveSession(await guest(),{recordBuild:digest});
  live.join(1,0);
  for(let i=1;i<=150;i++) {
    live.input(1,input(i,i%22===0?16:i%20<10?1:2),i*40);
    live.advance(i*40);
  }
  const report=await verifyLiveReplay(await live.replay(),digest,guest);
  assert.deepEqual(report.state,live.state);
  assert.equal(report.updates,150);
});
