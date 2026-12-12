import test from "node:test";
import assert from "node:assert/strict";
import { boardRows, draw, portrait } from "../player/club/playhouse.mjs";

// Record drawing operations without depending on fonts, antialiasing or
// native canvas bindings. Actual canvas output is checked in player-browser.
function recorder() {
  const calls=[], labels=[], colors=new Set();
  let depth=0;
  const c={
    save() { depth++; },
    restore() { assert.ok(depth>0); depth--; },
    set fillStyle(value) { if (typeof value==="string") colors.add(value); },
    createLinearGradient() {
      return {addColorStop(_,color) { colors.add(color); }};
    },
    fillText(text,...args) {
      assert.equal(typeof text,"string");
      labels.push(text);
      this.moveTo(...args);
    },
  };
  for (const name of ["translate","scale","beginPath","lineTo","moveTo","closePath",
                       "roundRect","ellipse","stroke","fill"]) {
    c[name]=(...args)=>{
      assert.ok(args.every(Number.isFinite),name+" takes finite coordinates");
      calls.push([name,...args]);
    };
  }
  return {c,calls,labels,colors,balanced:()=>assert.equal(depth,0)};
}

const scores="P1 2   C2 4   C3 3   C4 5";
const grid=["TEST   B to play","1 human + 3 CPU  Normal",
  "(A)[B] C  D  .  .  . ",...Array(6).fill(" . ".repeat(7)),"A 1  B 1  C 1  D 1  "];
const table=["EUCHRE","Hand 1  Tricks 0-0","Dealer P4   Up JC   Trump S",
  "P1 called","","Table 1:9H 2:TH","Hand [AS] TD  KC  QH  JD ","P3   a/d card   x play"];
const samples=[
  ["tide-merge",["T","Score 0"," . [.] 1  2  # "," 3  4  5  6  . ",...Array(3).fill(" . ".repeat(5))],[2,6]],
  ["rune-caverns",["C","Stats","Inventory","#.@$k>!*gO~.#",...Array(8).fill("#".repeat(13))],[3,11]],
  ["lantern-lanes",["LANTERN LANES  P1  1/10","|O   .   O   .|","|  O   O   O  |","|    O   O    |",
    "|      O      |","|!            |","|  +          |","|    +        |","|      +      |","|        @    |"],[1,9]],
  ...["quarry-four","compass-flip","citadel-race"].map(id=>[id,grid,[2,8]]),
  ["burrow-bell",["B",...Array(9).fill("@ . H * + ! o # : . .")],[1,9]],
  ["volt-vault",["V","@#*!oH~+".padEnd(18),...Array(6).fill(" ".repeat(18))],[1,7]],
  ["comet-rally",["R","|         |","|= = = = =|","|# # * # #|","|. + . . .|",
    ...Array(5).fill("|. A @ B .|")],[1,9]],
  ["euchre-table",table,[5,6]],
  ["coral-casino",["C",scores,"Dealer  AD ??","P1>  5D TC  / 15","P2   AH KS  / BJ",
    "P3   5D 5C 7H  / 17 x2","P4   ?? ??"],[2,6]],
  ["summit-bluff",["S",scores,"Bid  P2  1 x 3","Cup  1 5 2","Raise  2 x 4"],[2,4]],
  ["harbor-auction",["H",scores,"Cargo  12   Pot  24","Hand  1 2 [3] 4 5 6 7 8 9 T J Q K"],[3,3]],
];

test("oracle: the board reader separates moving pawn and capture target",()=>{
  assert.deepEqual(boardRows(grid)[0].slice(0,3),[
    {owner:0,source:true,target:false},
    {owner:1,source:false,target:true},
    {owner:2,source:false,target:false},
  ]);
  assert.equal(boardRows(grid.slice(0,8)),null);
  assert.equal(boardRows(grid.map(s=>s.replace("[B]","[?]"))),null);
});

test("oracle: portraits have distinct silhouettes and restore the canvas transform",()=>{
  const shapes=new Set();
  for (const name of ["fox","owl","cat","frog"]) {
    const out=recorder();
    portrait(out.c,name,23,22,17);
    out.balanced();
    shapes.add(JSON.stringify(out.calls));
  }
  assert.equal(shapes.size,4);
});

for (const [id,lines,region] of samples) {
  test("oracle: "+id+" substitutes only its own cells and respects shared cosmetics",()=>{
    Object.freeze(lines);
    const palettes=new Set();
    for (const tiles of ["dusk","mint","ember"]) {
      const out=recorder();
      assert.deepEqual(draw(out.c,id,lines,{tiles}),region);
      out.balanced();
      assert.ok(out.calls.length>60);
      assert.ok(out.colors.has("#ff883b"),"first portrait is a fox");
      palettes.add([...out.colors].sort().join());
    }
    assert.equal(palettes.size,3);
    const alternate=recorder();
    assert.deepEqual(draw(alternate.c,id,lines,{tiles:"unknown",avatars:["frog"]}),region);
    assert.ok(alternate.colors.has("#95dc48"));
    assert.ok(!alternate.colors.has("#ff883b"));
    assert.equal(draw(recorder().c,id,["format changed"]),null);
  });
}

test("oracle: pass screens paint no faces from earlier hands",()=>{
  const out=recorder();
  const hidden=[...table.slice(0,5),"Table","Hand -","Pass to P2. X to reveal."];
  assert.deepEqual(draw(out.c,"euchre-table",hidden),[5,6]);
  assert.ok(!out.labels.some(label=>["9","10","A","K","Q"].includes(label)));
  assert.deepEqual(draw(out.c,"harbor-auction",["H",scores,"Cargo  1   Pot  1","Hand  hidden"]),[3,3]);
  assert.deepEqual(draw(out.c,"harbor-auction",["H",scores,"All cargo auctioned","Hand  empty"]),[3,3]);
  assert.deepEqual(draw(out.c,"summit-bluff",["S",scores,"Bid  none","Cup  hidden","Raise  -"]),[2,4]);
  assert.equal(draw(out.c,"unknown",[]),null);
});

test("oracle: bowling uses the throwing seat and preserves a gutter warning",()=>{
  const [,lines]=samples.find(([id])=>id==="lantern-lanes");
  const out=recorder();
  const next=["LANTERN LANES  P3  1/10",...lines.slice(1)];
  assert.deepEqual(draw(out.c,"lantern-lanes",next),[1,9]);
  assert.ok(out.colors.has("#79d3fc"),"seat 3 uses the cat");
  assert.ok(!out.colors.has("#ff883b"));
  assert.ok(out.labels.includes("!"));
});

test("oracle: illustration keeps rank values and refuses an unknown cave tile",()=>{
  const [,shells]=samples.find(([id])=>id==="tide-merge");
  const [,cave]=samples.find(([id])=>id==="rune-caverns");
  const out=recorder();
  draw(out.c,"tide-merge",shells);
  assert.deepEqual(out.labels,["1","2","#","3","4","5","6"]);
  assert.equal(draw(out.c,"rune-caverns",cave.map(s=>s.replace("@","?"))),null);
});
