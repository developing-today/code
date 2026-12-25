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

function anyPidGuest(describe, step) {
  let position;
  return {
    probes:0,
    restore(value) { position = value; },
    update(pid,command) {
      assert.ok(pid === 1 || pid === 2);
      this.probes++;
      position = step(position,command);
    },
    snapshot() { return position; },
    records() { return describe(position); },
  };
}

test("Connect Four club and master block immediate threats on 42-cell '-' boards",async()=>{
  // X has 4 pieces (35,36,37 bottom left + 39) and threatens column 3 (index 38); O has 3 pieces.
  const cells = Array(42).fill("-");
  cells[35]="X"; cells[36]="X"; cells[37]="X"; cells[39]="X";
  cells[40]="O"; cells[41]="O"; cells[33]="O";
  const start = cells.join("");
  for (const level of ["club","master"]) {
    const scratch = guest(s=>({
      board:s,
      plays: s === start ? 7 : 8,
      winner:"",
    }),(s,c)=>c==="3" ? s.slice(0,38)+"O"+s.slice(39) : (c>="0"&&c<="6"?s.slice(0,Number(c))+"O"+s.slice(Number(c)+1):s));
    assert.equal(await chooseMove("connect-four",scratch,start,level), "3");
  }
});

test("Reversi club and master claim available corners",async()=>{
  const board = Array(64).fill("-");
  board[27]="O"; board[28]="X"; board[35]="X"; board[36]="O";
  board[54]="X"; // enables O corner capture at 63 ("77") from 45? set O at 45!
  board[45]="O";
  const start = board.join("");
  for (const level of ["club","master"]) {
    const scratch = guest(s=>({
      board:s, turn:"O", plays:s===start?6:7, winner:"",
    }),(s,c)=>{
      if (c==="77" || c==="24") return s+"!";
      return s;
    });
    assert.equal(await chooseMove("reversi",scratch,start,level), "77");
  }
});

test("Mancala AI selects extra-turn opening move pit 3, forced captures, and winning endgames",async()=>{
  const start = "X04040404040400040404040404000";
  const scratch = guest(s=>({
    pits:[4,4,4,4,4,4,0,4,4,4,4,4,4,0],
    turn:"X",
    plays:s===start?0:1,
    winner:"",
  }),(s,c)=>/^[1-6]$/.test(c) ? s+c : s);
  assert.equal(await chooseMove("mancala",scratch,start,"tactical"), "3");
  for (const level of ["club","master"]) {
    assert.ok(["3","6"].includes(await chooseMove("mancala",scratch,start,level)));
  }

  // Pit 1 has 1 seed landing in empty pit index 1 (pit 2), capturing 8 seeds opposite in index 11
  const captureBoard = "X01000000000010000000000801100";
  const capturePits = [1,0,0,0,0,0,10, 0,0,0,0,8,1,10];
  const scratchCap = guest(s=>({
    pits:capturePits,
    turn:"X",
    plays:s===captureBoard?10:11,
    winner:"",
  }),(s,c)=>c==="1" ? s+c : s);
  for (const level of ["tactical","club","master"]) {
    assert.equal(await chooseMove("mancala",scratchCap,captureBoard,level), "1");
  }

  // Forced extra-turn winning endgame: pit 6 earns store +24, then pit 5 sweeps X's row to win
  const endBoard = "X00000000020123000000000104170";
  const endPits = [0,0,0,0,2,1,23, 0,0,0,0,1,4,17];
  const scratchEnd = guest(s=>({
    pits:endPits,
    turn:"X",
    plays:s===endBoard?20:21,
    winner:"",
  }),(s,c)=>c==="6" || c==="5" ? s+c : s);
  assert.equal(await chooseMove("mancala",scratchEnd,endBoard,"club"), "6");
  assert.equal(await chooseMove("mancala",scratchEnd,endBoard,"master"), "6");
});

test("Chess AI captures undefended Black rook with White queen on d1d4",async()=>{
  const board = Array(64).fill(".");
  board[4]="k";   // e8
  board[35]="r";  // d4 undefended rook
  board[59]="Q";  // d1 queen
  board[60]="K";  // e1 king
  const start = JSON.stringify({ phase:"playing", board:board.join(""), turn:"white", castling:0, ep:64, plies:0 });
  const scratch = anyPidGuest(s=>JSON.parse(s),(s,c)=>/^[a-h][1-8][a-h][1-8][qrbn]?$/.test(c) ? s+" " : s);
  scratch.records = ()=>JSON.parse(start);
  assert.equal(await chooseMove("chess",scratch,start,"club"), "d1d4");
});

test("Checkers AI finds mandatory jump d4f6",async()=>{
  const board = Array(64).fill(".");
  board[35]="o"; // d4 red man
  board[28]="x"; // e5 black man
  const start = JSON.stringify({ phase:"playing", board:board.join(""), turn:"red", sel:0, chain:0, plies:0 });
  const scratch = anyPidGuest(s=>JSON.parse(s),(s,c)=>c==="d4f6" ? s+" " : s);
  scratch.records = ()=>JSON.parse(start);
  assert.equal(await chooseMove("checkers",scratch,start,"club"), "d4f6");
});

test("Shogi AI finds winning capture and promotion 5e5b+",async()=>{
  const sfen = "4k4/4r4/9/9/4R4/9/9/9/4K4 b - 1";
  const rec = {
    sfen,
    turn:"sente",
    check:false,
    status:"play",
    legal_moves:["5e5b+","5e5c","5i4h"],
    moves:[],
  };
  const scratch = guest(()=>rec,(s,c)=>rec.legal_moves.includes(c) ? s+"!" : s);
  assert.equal(await chooseMove("shogi",scratch,sfen,"club",()=>false,rec), "5e5b+");
});

