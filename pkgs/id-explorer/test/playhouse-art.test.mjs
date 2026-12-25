import test from "node:test";
import assert from "node:assert/strict";
import { boardRows, draw, portrait } from "../player/club/playhouse.mjs";
import { extractTextGrid } from "../player/club/grid-canvas.mjs";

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
  ["ice-crown",["ICE CROWN   A to play","1 human + 3 CPU","(A)[.] B  C  D  .  # ",...Array(6).fill(" . ".repeat(7))],[2,8]],
  ["domino-docks",["DOMINO DOCKS   B to play","1 human + 3 CPU","[1][4] A  B  C  D  3 ",...Array(6).fill(" 2 ".repeat(7))],[2,8]],
  ["ribbon-rush",["R","@ o o * # ! + . . . .",...Array(8).fill(". . . . . . . . . . .")],[1,9]],
  ["orbit-sweep",["O",...Array(8).fill(". . * . . ! ."),". . @ . . . ."],[1,9]],
  ["vault-dice",["V",scores,"Dice  1 4 5 6 2","Locks  . H H . .","Die  3   Rolls  1"],[2,4]],
  ["brass-darts",["D",scores,"Aim  D 20","Left  101   Darts  3"],[2,3]],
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

test("oracle: darts sectors match the clockwise wheel and bull labels stay distinct",()=>{
  for (const [aim,title] of [["D 20","Double"],["S 1","Single"],["T 18","Triple"],["B 25","Outer bull"],["B 50","Inner bull"]]) {
    const out=recorder();
    const input=["D",scores,"Aim  "+aim,"Left  101   Darts  3"];
    assert.deepEqual(draw(out.c,"brass-darts",input),[2,3]);
    assert.equal(out.labels.slice(8,28).join(" "),"20 1 18 4 13 6 10 15 2 17 3 19 7 16 8 11 14 9 12 5");
    assert.ok(out.labels.includes(title));
    assert.ok(out.labels.includes(aim));
  }
  assert.equal(draw(recorder().c,"brass-darts",["D",scores,"Aim  D 21","Left  101   Darts  3"]),null);
});

test("oracle: blank dice have no pips and a held pair stays visible",()=>{
  const blank=recorder(), rolled=recorder();
  assert.deepEqual(draw(blank.c,"vault-dice",["V",scores,"Dice  - - - - -","Locks  . . . . .","Die  1   Rolls  0"]),[2,4]);
  assert.equal(blank.labels.filter(x=>x==="—").length,5);
  draw(rolled.c,"vault-dice",samples.find(([id])=>id==="vault-dice")[1]);
  assert.equal(rolled.labels.filter(x=>x==="Held").length,2);
  assert.equal(rolled.labels.filter(x=>x==="Free").length,3);
  assert.ok(rolled.labels.includes("Die 3     Rolls 1"));
});

test("oracle: cargo values, owners, open ice and holes are different tile types",()=>{
  const docks=samples.find(([id])=>id==="domino-docks")[1];
  const ice=samples.find(([id])=>id==="ice-crown")[1];
  const first=boardRows(docks,"domino-docks")[0];
  assert.deepEqual(first.filter(cell=>cell.target).map(cell=>cell.tile),["1","4"]);
  assert.equal(first[2].owner,0);
  assert.equal(boardRows(ice,"ice-crown")[0][6].tile,"#");
  assert.equal(boardRows(ice,"ice-crown")[0][1].target,true);
  assert.equal(boardRows(ice,"domino-docks"),null);
  assert.equal(boardRows(docks,"ice-crown"),null);
});

test("oracle: a previous bank notice never moves the turn marker away from the active seat",()=>{
  const input=samples.find(([id])=>id==="vault-dice")[1];
  const render=(notice,next)=>{
    const out=recorder();
    draw(out.c,"vault-dice",[...input,"Preview",notice,"A/D die  Z hold  X roll",next]);
    return out.calls;
  };
  const prompt="P2 CPU  /  C advance";
  assert.deepEqual(render("P1  House +20",prompt),render("",prompt));
  assert.notDeepEqual(render("",prompt),render("","P3 CPU  /  C advance"));
});

test("oracle: default playhouse fallback renders themed sprite tiles for games without bespoke scenes",()=>{
  const caveLines = [
    "CAVE COPTER  Normal  0 pts",
    "########################",
    "#......................#",
    "#..H...................#",
    "#......................#",
    "########################",
    "Distance 0 of 240",
  ];
  const dusk = recorder(), mint = recorder();
  assert.deepEqual(draw(dusk.c,"cave-copter",caveLines,{tiles:"dusk"}),[1,5]);
  dusk.balanced();
  assert.ok(dusk.calls.length > 40);
  assert.deepEqual(draw(mint.c,"cave-copter",caveLines,{tiles:"mint"}),[1,5]);
  mint.balanced();
  assert.notEqual([...dusk.colors].sort().join(),[...mint.colors].sort().join());

  const binairoLines = [
    "BINAIRO",
    "0 1 . .",
    ". . 0 1",
    "1 . . 0",
    ". 0 1 .",
  ];
  const binOut = recorder();
  assert.deepEqual(draw(binOut.c,"binairo",binairoLines,{tiles:"ember"}),[1,4]);
  binOut.balanced();
  assert.ok(binOut.labels.includes("BINAIRO"));
  assert.equal(draw(recorder().c,"unknown",["too short"]),null);
});

test("oracle: extractTextGrid handles 3-row Sokoban episode 1 via records.rows",()=>{
  const rows = ["########","#.  $@ #","########"];
  const text = ["SOKOBAN episode 1/7 Loading Dock seed=0",...rows,"Moves 0","Push every crate"].join("\n");
  const grid = extractTextGrid(text,{rows});
  assert.ok(grid);
  assert.equal(grid.startLine,1);
  assert.equal(grid.endLine,3);
  assert.equal(grid.rows.length,3);
  assert.equal(grid.rows[0].length,8);
});

test("oracle: playhouse draw() falls back to dusk for non-string/null-proto/TOCTOU themes and tolerates non-string lines", () => {
  const caveLines = [
    "CAVE COPTER  Normal  0 pts",
    "########################",
    "#......................#",
    "#..H...................#",
    "#......................#",
    "########################",
  ];
  const dusk = recorder();
  draw(dusk.c, "cave-copter", caveLines, { tiles: "dusk" });
  dusk.balanced();
  const expected = [...dusk.colors].sort();

  let calls = 0;
  for (const badTheme of [
    ["mint"],
    { toString: () => "ember" },
    Object.create(null),
    { toString() { throw new Error("boom"); } },
    { toString() { return calls++ === 0 ? "mint" : "missing"; } },
    "__proto__",
    "constructor",
  ]) {
    const rec = recorder();
    assert.doesNotThrow(() => draw(rec.c, "cave-copter", caveLines, { tiles: badTheme }));
    rec.balanced();
    assert.deepEqual([...rec.colors].sort(), expected);
  }

  const hostileRec = recorder();
  assert.doesNotThrow(() => draw(hostileRec.c, "cave-copter", [Object.create(null), ...caveLines.slice(1), Symbol("s")], { tiles: "dusk" }));
  hostileRec.balanced();

  // Case-insensitive EPIDEMIC-GRID must match lowercase epidemic-grid pixel sprite count on '.' cells
  const epidemicLines = [
    "EPIDEMIC GRID  Day 3",
    " . . * . o .",
    " . * . o . .",
    ">o . . . * .",
    " . . o . . .",
  ];
  const lowerRec = recorder();
  const upperRec = recorder();
  draw(lowerRec.c, "epidemic-grid", epidemicLines, { tiles: "dusk" });
  draw(upperRec.c, "EPIDEMIC-GRID", epidemicLines, { tiles: "dusk" });
  lowerRec.balanced();
  upperRec.balanced();
  const lowerZeroRadius = lowerRec.calls.filter(op => op[0] === "roundRect" && op[5] === 0).length;
  const upperZeroRadius = upperRec.calls.filter(op => op[0] === "roundRect" && op[5] === 0).length;
  assert.ok(lowerZeroRadius > 0, "epidemic-grid must render pixel sprites");
  assert.equal(upperZeroRadius, lowerZeroRadius, "EPIDEMIC-GRID must render identical sprite count to epidemic-grid");

  // Null-prototype / Symbol id must never throw in defaultBoard
  const nullProtoIdRec = recorder();
  assert.doesNotThrow(() => draw(nullProtoIdRec.c, Object.create(null), caveLines, { tiles: "dusk" }));
  assert.doesNotThrow(() => draw(nullProtoIdRec.c, Symbol("id"), caveLines, { tiles: "dusk" }));
  nullProtoIdRec.balanced();
});


