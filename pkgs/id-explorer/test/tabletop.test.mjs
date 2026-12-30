import test from "node:test";
import assert from "node:assert/strict";
import {pegJumps,bridgeLayout,bridgesCross,laserEdges,laserPlan,setCards,mixedTrait,matchingTiles,usesPuzzleDeck} from "../player/club/grid-canvas.mjs";
import {hasArcadeControls} from "../super/arcade-games.mjs";

test("Five interactive puzzle boards can join cabinet rotation",()=>{
  for(const id of ["peg-solitaire","hashi-bridges","mahjong-solitaire","set-daily","mirror-lasers"]){
    assert.ok(hasArcadeControls({id,surface:"text"})&&usesPuzzleDeck(id));
  }
});

test("English peg solitaire only permits jumps into the open centre, including an existing selection",()=>{
  const rows=["  ooo  ","  ooo  ","ooooooo","ooo.ooo","ooooooo","  ooo  ","  ooo  "];
  const jumps=[[10,24],[22,24],[26,24],[38,24]];
  assert.deepEqual(pegJumps(rows),jumps);
  rows[3]="oo@+ooo";
  assert.deepEqual(pegJumps(rows),jumps);
  rows[3]="ooooooo";
  assert.deepEqual(pegJumps(rows),[]);
});

test("Hashi edges stop at intervening islands and can meet at endpoints without crossing",()=>{
  const numbers=Array(49).fill("0"),right=numbers.slice(),down=numbers.slice();
  for(const i of [0,2,5,7,12,16])numbers[i]="3";
  right[0]="2";down[2]="1";
  const {edges,degree}=bridgeLayout(numbers.join(""),right.join("")+"/"+down.join(""));
  assert.equal(degree[0],2);
  assert.equal(degree[2],3);
  assert.equal(degree[16],1);
  assert.ok(!edges.some(e=>e.start===0&&e.end===5));
  const horizontal=edges.find(e=>e.start===7&&e.end===12);
  const vertical=edges.find(e=>e.start===2&&e.end===16);
  assert.ok(bridgesCross(horizontal,vertical));
  assert.ok(bridgesCross(vertical,horizontal));
  assert.ok(!bridgesCross(edges[0],vertical));
});

test("Mirror splitters and corner mirrors illuminate both crystals without a spurious branch",()=>{
  const cells=Array(25).fill(0);
  cells[10]=1;cells[11]=5;cells[12]=3;cells[2]=3;cells[4]=cells[21]=2;
  const beams=[11,12,16,7,21,2,3,4];
  const lines=laserEdges({cells,beams}).map(e=>e.join("-")).sort();
  assert.deepEqual(lines,["10-11","11-12","11-16","16-21","2-3","2-7","3-4","7-12"]);
});

test("Mahjong pairs only exposed free tiles, including the two wildcard families",()=>{
  const face=(id,face,free=true)=>({id,face,free});
  for(const [a,b,match] of [["F1","F3",true],["S2","S4",true],["S2","s2",false],["We","Ww",false],["p1","p1",true],["??","??",false]]){
    assert.equal(matchingTiles(face(1,a),face(2,b)),match);
    assert.equal(matchingTiles(face(1,a),face(2,b,false)),false);
    assert.equal(matchingTiles(face(1,a),face(1,b)),false);
  }
});

test("Trio feedback explains the first two-of-a-kind trait",()=>{
  const cards=setCards(["A: 1 green solid oval","B: 2 purple solid diamonds","C: 3 red solid squiggles"]);
  assert.equal(mixedTrait(cards),undefined);
  for(const key of ["shape","fill","colour","count"]){
    const third={...cards[2],[key]:key==="fill"?"open":cards[1][key]};
    assert.equal(mixedTrait([...cards.slice(0,2),third]),key);
  }
});


test("Optical hints choose a shortest solution, keep state unchanged and bound imported levels",()=>{
  const cells=Array(25).fill(0);
  cells[10]=1;cells[11]=5;cells[12]=3;cells[2]=4;cells[4]=cells[21]=2;
  const before=cells.slice();
  assert.deepEqual(laserPlan(cells),[2]);
  assert.deepEqual(cells,before);
  cells[2]=3;
  assert.deepEqual(laserPlan(cells),[]);
  cells[12]=4;
  assert.deepEqual(laserPlan(cells),[12]);
  assert.equal(laserPlan([1,0,0,0,0,2,...Array(19).fill(0)]),null);
  assert.equal(laserPlan([1,2,...Array(23).fill(3)]),null);
});
