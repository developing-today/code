import assert from "node:assert/strict";
import test from "node:test";
import {existsSync} from "node:fs";
import {readFile} from "node:fs/promises";
import {WebWasmApp} from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import {chooseMove} from "../player/board-bot.mjs";

// A tiny directed graph of accepted transitions. Positions are opaque
// tokens, so the adviser has to restore the correct parent for each probe.
function guest(describe, step) {
  let position;
  return {
    probes:0,
    restore(value) { position = value; },
    update(pid,command) {
      assert.equal(pid,1);
      this.probes++;
      position = step(position,command);
    },
    snapshot() { return position; },
    records() { return describe(position); },
  };
}

test("Connect Four accepts exactly a guest-approved column for every legal mask",async()=>{
  // Oracle: membership in the generated set, including the no-moves case.
  for (let mask=0;mask<128;mask++) {
    for (const level of ["easy","tactical"]) {
      const scratch = guest(s=>({plays:s.length,winner:""}),(s,c)=>mask & (1<<Number(c)) ? s+c : s);
      const cmd = await chooseMove("connect-four",scratch,"",level);
      if (mask) {
        assert.match(cmd,/^[0-6]$/);
        assert.ok(mask & (1<<Number(cmd)));
      } else assert.equal(cmd,null);
      assert.ok(scratch.probes<=56);
    }
  }
});

test("Connect Four takes a win before blocking, otherwise blocks a one-turn loss",async()=>{
  // Oracle: only column 6 prevents an immediate X win in the reply graph.
  for (const winning of [false,true]) {
    const scratch = guest(s=>({
      plays:s.length+3,
      winner:winning && s==="1" ? "O" : s.length===2 && s[1]==="6" && s[0]!=="6" ? "X" : "",
    }),(s,c)=>s+c);
    assert.equal(await chooseMove("connect-four",scratch,"","tactical"),winning?"1":"6");
  }
});

test("Reversi favors corners and never mistakes a passed turn for a rejected move",async()=>{
  // Oracle: the guest defines a choice between a corner and an interior
  // move. With only the interior move available, it returns the same side.
  for (const corner of [true,false]) {
    const board = "---------------------------OX------XO---------------------------";
    const scratch = guest(s=>({
      plays:s ? 1 : 0, turn:s==="77"?"O":"X", winner:"",
      board:s ? board.slice(0,Number(s[0])*8+Number(s[1]))+"X"+board.slice(Number(s[0])*8+Number(s[1])+1) : board,
    }),(s,c)=>c==="23" || (corner && c==="77") ? c : s);
    assert.equal(await chooseMove("reversi",scratch,"","tactical"),corner?"77":"23");
    assert.equal(scratch.probes,60);
  }
});

test("cancelled, finished or unrecognized positions never lead to a move",async()=>{
  const scratch = guest(s=>({plays:s.length,winner:s==="done"?"X":""}),(s,c)=>s+c);
  for (const id of ["connect-four","reversi","unknown"]) {
    assert.equal(await chooseMove(id,scratch,"done","easy"),null);
    assert.equal(await chooseMove(id,scratch,"","tactical",()=>true),null);
  }
  assert.equal(scratch.probes,0);
  assert.equal(await chooseMove("connect-four",scratch,"","tactical",()=>scratch.probes>=4),null);
  assert.equal(scratch.probes,4);
  scratch.restore = ()=>{};
  assert.equal(await chooseMove("connect-four",scratch,"invalid","tactical"),null);
  assert.equal(scratch.probes,4);
});

// The release unit test job precedes compilation. Re-run this file after
// staging to check complete matches through the actual guest ABI as well.
for (const id of ["connect-four","reversi"]) {
  const file = new URL("../built/try/player/apps/"+id+"-web.wasm",import.meta.url);
  test(id+" finishes a full match using two isolated Roc instances",{
    skip:existsSync(file) ? false : "requires staged Launchpad modules",
  },async()=>{
    const bytes = await readFile(file);
    const live = await WebWasmApp.instantiate(bytes);
    const scratch = await WebWasmApp.instantiate(bytes);
    const limit = id==="reversi"?60:42;
    // Oracle: guest acceptance exactly once per command and a terminal
    // result within the maximum placement count. No host rule simulation.
    for (let turn=0;turn<limit && live.records().app_result.outcome==="in_progress";turn++) {
      const before = live.snapshot();
      const command = await chooseMove(id,scratch,before,"tactical");
      assert.equal(live.snapshot(),before);
      assert.ok(command, id+" stalled on move "+turn);
      live.update(1,command);
      assert.equal(live.records().plays,turn+1);
    }
    assert.ok(["X","O","draw"].includes(live.records().app_result.outcome));
    assert.equal(await chooseMove(id,scratch,live.snapshot(),"tactical"),null);
  });
}
