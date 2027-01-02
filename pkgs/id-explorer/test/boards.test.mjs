import test from "node:test";
import assert from "node:assert/strict";
import { pointCommand, winningFour, endBoardAction } from "../player/boards.mjs";

test("touch reaches every square from every cursor without wrapping or confirming early",()=>{
  for (const game of ["chess","checkers"]) {
    for (let cursor=0;cursor<64;cursor++) for (let target=0;target<64;target++) {
      const path=pointCommand(game,target,{cursor});
      assert.match(path,/^[wasd]* $/);
      let x=cursor%8,y=cursor>>3;
      for (const key of path.trimEnd()) {
        x += Number(key==="d")-Number(key==="a");
        y += Number(key==="s")-Number(key==="w");
        assert.ok(x>=0 && x<8 && y>=0 && y<8);
      }
      assert.equal(y*8+x,target);
    }
  }
});
test("every intersection, column and pit maps to its guest coordinate",()=>{
  for (const [id,n] of [["go",9],["reversi",8]]) {
    for (let i=0;i<n*n;i++) assert.equal(pointCommand(id,i),String(Math.floor(i/n))+String(i%n));
  }
  for (let i=0;i<42;i++) assert.equal(pointCommand("connect-four",i),String(i%7));
  for (let i=1;i<=6;i++) {
    assert.equal(pointCommand("mancala",i-1),String(i));
    assert.equal(pointCommand("mancala",i+6),String(i));
  }
});
test("the winning line respects row boundaries and both diagonals",()=>{
  const win=marks=>winningFour(Array.from({length:42},(_,i)=>marks.includes(i)?"O":"-").join(""));
  for (const line of [[38,39,40,41],[20,27,34,41],[17,25,33,41],[20,26,32,38]]) assert.deepEqual(win(line),line);
  for (const wrap of [[5,6,7,8],[2,8,14,20],[5,13,21,29],[]]) assert.deepEqual(win(wrap),[]);
});
test("shogi maps 9x9 board indices from 9a top-left to 1i bottom-right",()=>{
  assert.equal(pointCommand("shogi",0),"9a");
  assert.equal(pointCommand("shogi",8),"1a");
  assert.equal(pointCommand("shogi",40),"5e");
  assert.equal(pointCommand("shogi",80),"1i");
});

test("createTable Play again invokes restart callback instead of reloading",async t=>{
  const { createTable } = await import("../player/boards.mjs");
  const prevDoc = globalThis.document;
  const makeEl = tag => ({
    tagName: tag.toUpperCase(), textContent: "", className: "", type: "", hidden: false,
    inert: false, attrs: {}, dataset: {}, children: [], onclick: null,
    classList: { add() {}, remove() {}, toggle() {} },
    setAttribute(k, v) { this.attrs[k] = v; },
    append(...items) { this.children.push(...items); },
    add(option) { this.children.push(option); },
    replaceChildren(...items) { this.children = [...items]; },
    addEventListener() {}, removeEventListener() {},
  });
  globalThis.document = { createElement: makeEl, createElementNS: (_ns, tag) => makeEl(tag) };
  t.after(() => { globalThis.document = prevDoc; });

  const findBtn = (node, label) => {
    if (!node) return null;
    if (node.tagName === "BUTTON" && node.textContent === label) return node;
    for (const c of node.children ?? []) {
      const hit = findBtn(c, label);
      if (hit) return hit;
    }
    return null;
  };
  const surface = makeEl("div");
  let restarted = 0;
  const table = createTable({
    id: "chess", surface,
    current: () => ({
      records: () => ({ board: "-".repeat(64), phase: "won", turn: "white", winner: "white", white_player: "X", black_player: "AI" }),
      snapshot: () => JSON.stringify({ board: "-".repeat(64), phase: "won", turn: "white", winner: "white", cursor: 0 }),
      legal_actions: () => [],
    }),
    instantiate: () => null, send: () => {}, selectPlayer: () => {}, player: () => 1, repaint: () => {},
    restart: () => { restarted++; },
  });
  table.draw();
  const playAgain = findBtn(surface, "Play again");
  assert.ok(playAgain, "Play again button must be rendered when over");
  playAgain.onclick();
  assert.equal(restarted, 1);

  // Connect Four is a special match-aware guest: next is not a restart.
  let state = {board:"-".repeat(42),winner:"X",plays:7,x_wins:1,o_wins:0};
  const sent=[];
  const matchSurface=makeEl("div");
  matchSurface.focus=()=>{};
  matchSurface.querySelector=()=>null;
  const connect = createTable({
    id:"connect-four",surface:matchSurface,
    current:()=>({records:()=>state,snapshot:()=>JSON.stringify(state)}),
    instantiate:()=>null,send:command=>{sent.push(command);state={...state,plays:0,winner:""};},
    selectPlayer:()=>{},player:()=>1,repaint:()=>{},restart:()=>{restarted++;},
  });
  connect.draw();
  assert.equal(findBtn(matchSurface,"Play again"),null);
  findBtn(matchSurface,"Next round").onclick();
  assert.deepEqual(sent,["next"]);
  state={...state,winner:"X",plays:7,x_wins:3};
  connect.draw();
  findBtn(matchSurface,"Next match").onclick();
  assert.deepEqual(sent,["next","next"]);
  // The empty post-next round can reset without invoking the full restart.
  const prevOption=globalThis.Option;
  globalThis.Option=class { constructor(label,value){this.label=label;this.value=value;} };
  t.after(()=>{if(prevOption===undefined) delete globalThis.Option; else globalThis.Option=prevOption;});
  connect.draw();
  findBtn(matchSurface,"Reset round").onclick();
  assert.deepEqual(sent,["next","next","reset"]);
  // The native guest defaults to CPU even if old shell metadata says
  // shared. Selecting a host bot first puts the guest in hotseat mode.
  let m={pits:[4,4,4,4,4,4,0,4,4,4,4,4,4,0],turn:"X",winner:"",plays:0,mode:"cpu"};
  const mancalaSurface=makeEl("div");
  mancalaSurface.focus=()=>{};
  mancalaSurface.querySelector=()=>null;
  const nativeSent=[];
  const mancala=createTable({
    id:"mancala",surface:mancalaSurface,
    current:()=>({records:()=>m,snapshot:()=>JSON.stringify(m)}),
    instantiate:()=>{throw Error("unexpected host bot");},
    send:cmd=>{nativeSent.push(cmd);m={...m,mode:cmd};},
    selectPlayer:()=>{},player:()=>1,repaint:()=>{},
  });
  const select=node=>node.tagName==="SELECT"?node:(node.children??[]).map(select).find(Boolean);
  mancala.restoreMode("master");
  mancala.draw();
  assert.equal(select(mancalaSurface).value,"native");
  assert.equal(mancala.mode(),"shared");
  select(mancalaSurface).value="club";
  select(mancalaSurface).onchange();
  assert.deepEqual(nativeSent,["duo"]);
  assert.equal(mancala.mode(),"club");
  mancala.draw();
  assert.equal(select(mancalaSurface).value,"club");
  select(mancalaSurface).value="native";
  select(mancalaSurface).onchange();
  assert.deepEqual(nativeSent,["duo","cpu"]);
  m={...m,turn:"O",plays:2};
  mancala.restoreMode("master");
  mancala.draw();
  assert.equal(select(mancalaSurface).disabled,true);
  assert.equal(mancala.busy(),false,"guest CPU must not schedule host bot");
  assert.equal(restarted,1);
});



test("round-aware native guest commands preserve match progression instead of restart",()=>{
  for(const id of ["reversi","mancala","go"]) assert.deepEqual(endBoardAction(id,{}),{label:"Next round",command:"next"});
  assert.deepEqual(endBoardAction("connect-four",{x_wins:2,o_wins:1}),{label:"Next round",command:"next"});
  assert.deepEqual(endBoardAction("connect-four",{x_wins:3,o_wins:1}),{label:"Next match",command:"next"});
  assert.deepEqual(endBoardAction("shogi",{}),{label:"Play again",command:"restart"});
  for(const id of ["chess","checkers"]) assert.deepEqual(endBoardAction(id,{}),{label:"Play again",command:null});
});
