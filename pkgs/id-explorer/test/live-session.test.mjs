import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { LiveSession, Stepper, Timeline, newer, validInput } from "../live/session.mjs";

test("clock conservation across arbitrary jitter and a suspended window", () => {
  // Oracle: executed plus dropped equals floor(elapsed * Hz / 1000)
  // after each callback regardless of partitioning and the per-frame cap.
  for (const hz of [1, 25, 30, 60, 90, 120, 144, 1000]) {
    const clock = new Stepper(hz, 5);
    let now=0,total=0;
    clock.reset(now);
    for (let i=1;i<=2000;i++) {
      now += (i * 73) % 84 + (i===517 ? 123456 : 0);
      const n=clock.advance(now);
      assert.ok(n <= 5 && n >= 0);
      total+=n;
      assert.equal(total + clock.dropped, Math.floor(now*hz/1000));
      assert.equal(clock.carry,(now*hz)%1000);
      assert.equal(clock.advance(now-1),0);
    }
    clock.reset(now+5000);
    assert.equal(clock.advance(now+5000),0);
  }
});
test("the forward half of a uint16 control stream is unambiguous",()=>{
  // Oracle: adding 1..32767 to a serial moves it forward even over wrap.
  for (const start of [0,1,32767,65535]) {
    for (let gap=0;gap<65536;gap++) {
      assert.equal(newer(start,(start+gap)&65535),gap>0 && gap<32768);
    }
  }
  for (const bad of [null,{}, {v:1,t:"input",n:1,mask:0,again:false,seat:1}]) {
    assert.equal(validInput(bad),false);
  }
});

const packet=(n,mask,again=false)=>({t:"input",v:1,n,mask,again});
test("one-tick taps, stuck-control recovery, vote quorum and disconnect",()=>{
  const events=[];
  let phase="ready";
  const host=new LiveSession({
    records:()=>({phase}),
    update(id,text) { assert.equal(id,0); events.push(text); phase=text==="restart"?"ready":"running"; },
  },{waitFor:2});
  host.join(1,0);
  host.join(2,500);
  assert.ok(host.input(1,packet(65535,16),503));
  assert.ok(host.input(1,packet(0,0),509));
  assert.equal(host.input(1,packet(65535,2),510),false);
  host.input(2,packet(0,2),510);
  host.advance(620);
  // Oracle: tap and release during one interval consumes exactly one edge.
  assert.deepEqual(events,["frame 16 2 1","frame 0 2 2"]);
  host.advance(950);
  assert.equal(events.at(-1),"frame 0 0 5");
  host.leave(2);
  host.advance(1000);
  assert.equal(events.at(-1),"frame 0 32 1");
  host.join(2,1000);
  host.state.phase="lost";
  host.input(1,packet(1,0,true),1010);
  assert.equal(host.advance(1020),false);
  host.input(2,packet(0,0,true),1030);
  assert.equal(host.advance(1040),true);
  assert.equal(events.at(-1),"restart");
  assert.equal(host.frame().round,2);
});

test("a renderer cannot move authoritative positions or interpolate across rounds",()=>{
  const timeline=new Timeline();
  const data=(n,at,x,round=1)=>({n,at,round,state:{phase:"running",pilots:[{x,y:60}],items:[{id:4,x,y:10}]}});
  timeline.push(data(65535,40,0),100);
  timeline.push(data(0,120,40),180);
  // Oracle: halfway between two samples is 20, with no extrapolation.
  assert.equal(timeline.read(220).items[0].x,20);
  assert.equal(timeline.read(400).pilots[0].x,40);
  assert.equal(timeline.push(data(65535,40,0),450),false);
  timeline.push(data(1,0,110,2),480);
  assert.equal(timeline.read(480).pilots[0].x,110);
});

test("a real 75-second run can be won and replays identically after restore",
  {skip:!process.env.LIVE_WASM},async()=>{
    const wasm=readFileSync(process.env.LIVE_WASM);
    const a=await WebWasmApp.instantiate(wasm),b=await WebWasmApp.instantiate(wasm);
    const start=a.records();
    // Oracle: world participant 9 cannot forge clock steps. A world
    // lease adds a clock request, and a silent player parks after 10 ticks.
    a.update(9,"frame 1 0 5");
    assert.deepEqual(a.records(),start);
    a.update(9,"hold 2");
    assert.deepEqual(a.wants().subscribe,["time.tick:40"]);
    for (let i=0;i<10;i++) a.sendHostEvent({cap:"time.tick",interval:40,now:i*40});
    assert.equal(a.records().tick,10);
    assert.equal(a.records().pilots[0].active,false);
    assert.deepEqual(a.wants().subscribe,[]);
    a.update(0,"restart");
    const began=performance.now();
    let frame=a.records(), enabled=false;
    while (frame.phase!=="lost" && frame.phase!=="won" && frame.tick<2000) {
      const p=frame.pilots[0];
      const next=frame.items.filter(o=>o.kind==="mote" && o.y<=p.y+15).sort((x,y)=>y.y-x.y)[0];
      const delta=(next?.x??p.x)-p.x;
      const danger=frame.items.some(o=>o.kind==="rock" && Math.abs(o.x-p.x)<50 && p.y-o.y>=0 && p.y-o.y<=50);
      const mask=(delta>14 ? 2 : delta< -14 ? 1 : 0) | (danger && !p.cool && !p.hit ? 16 : 0);
      const command="frame "+mask+" 32 1";
      a.update(0,command);
      const nextFrame=a.records();
      assert.equal(nextFrame.tick,frame.tick+1);
      assert.ok(nextFrame.items.length<=15);
      assert.ok(nextFrame.pilots.every(q=>q.x>=44 && q.x<=596 && q.y>=260 && q.y<=724));
      if (enabled) {
        b.update(0,command);
        assert.deepEqual(b.records(),nextFrame);
      }
      if (nextFrame.tick%73===0) {
        b.restore(a.snapshot());
        assert.equal(b.snapshot(),a.snapshot());
        enabled=true;
      }
      frame=nextFrame;
    }
    console.log("Roc course",frame.phase,frame.tick,frame.score,frame.lives,"elapsed ms",Math.round(performance.now()-began));
    assert.equal(frame.phase,"won");
    assert.equal(frame.tick,1875);
    assert.ok(frame.lives>0 && frame.score>=frame.goal);
  });
