import assert from "node:assert/strict";
import { test } from "node:test";
import { address, hint, lastBoard, neighbor, powered, puzzle, rotate, turn, undo } from "../signal/model.mjs";

// Oracle independent of the model's flood fill. Build only east/south
// edges and union reciprocal endpoints. No implicit wrap at row boundaries.
function checkNetwork({size,source,tiles}) {
  const groups = tiles.map((_,i)=>i);
  function join(a,b) {
    const from=groups[a], to=groups[b];
    for (let i=0;i<groups.length;i++) if (groups[i]===from) groups[i]=to;
  }
  for (let i=0;i<tiles.length;i++) {
    if ((i+1)%size && (tiles[i]&2) && (tiles[i+1]&8)) join(i,i+1);
    if (i+size<tiles.length && (tiles[i]&4) && (tiles[i+size]&1)) join(i,i+size);
  }
  return new Set(tiles.map((_,i)=>i).filter(i=>groups[i]===groups[source]));
}

test("worked three-turn tutorial and terminal state",()=>{
  const g=puzzle(1);
  assert.deepEqual(powered(g),new Set([4,5,8]));
  for (const i of [5,7,1]) assert.ok(turn(g,i));
  assert.equal(powered(g).size,9);
  assert.equal(hint(g),null);
  assert.equal(turn(g,0),false);
  assert.equal(g.turns,3);
  assert.ok(undo(g));
  assert.equal(g.turns,2);
  assert.equal(powered(g).size,6);
});

test("board address and difficulty preserve only supported positive integers",()=>{
  assert.deepEqual(address("?dock=16&board=314&extra=1"),{dock:16, board:314});
  for (const x of ["0","-4","bad","1e2","6.0","000001","1000000","Infinity",""]) {
    assert.deepEqual(address("?dock="+x+"&board="+x),{dock:1, board:1});
  }
  assert.deepEqual(address("?dock=64&board=999999"),{dock:64,board:lastBoard});
  assert.deepEqual(address("?dock=65&board=999999"),{dock:1,board:lastBoard});
  for (const n of [0,-1,1.5,lastBoard+1,"3",NaN]) assert.throws(()=>puzzle(n),RangeError);
  assert.deepEqual([1,3,4,10,11,21,22,lastBoard].map(n=>puzzle(n).size),[3,3,4,4,5,5,6,6]);
});

test("every clockwise turn has period four and boundaries stop cursor movement",()=>{
  for (let mask=1; mask<15; mask++) {
    assert.notEqual(rotate(mask),mask);
    assert.equal(rotate(rotate(rotate(rotate(mask)))),mask);
  }
  for (let size=3;size<=6;size++) {
    assert.equal(neighbor(size-1,1,size),-1);
    assert.equal(neighbor(size,3,size),-1);
    assert.equal(neighbor(0,0,size),-1);
    assert.equal(neighbor(size*size-1,2,size),-1);
    for (let i=0;i<size*size;i++) for (let d=0;d<4;d++) {
      const next=neighbor(i,d,size);
      if (next>=0) assert.equal(neighbor(next,(d+2)%4,size),i);
    }
  }
});

test("seeded boards are reproducible rotatable trees solvable with bounded hints after arbitrary edits",()=>{
  const boards=[...Array.from({length:32},(_,i)=>i+1),lastBoard];
  for (let i=1;i<=240;i++) boards.push(1+(i*91771)%lastBoard);
  for (const n of boards) {
    const g=puzzle(n);
    assert.deepEqual(g,puzzle(n));
    const count=g.tiles.length;
    assert.equal(count,g.size**2);
    assert.ok(g.tiles.every(mask=>mask>=1 && mask<=14));
    const degreeSum=g.tiles.map(mask=>mask.toString(2).replaceAll("0","").length)
      .reduce((a,b)=>a+b,0);
    assert.equal(degreeSum,2*count-2);
    assert.equal(checkNetwork({...g,tiles:g.goal}).size,count);
    assert.ok(checkNetwork(g).size<count);
    const initial=[...g.tiles];
    for (let i=0;i<8;i++) turn(g,(n+5*i)%count);
    assert.deepEqual(powered(g),checkNetwork(g));
    while (undo(g)) assert.deepEqual(powered(g),checkNetwork(g));
    assert.deepEqual(g.tiles,initial);
    assert.equal(g.turns,0);
    for (let i=0;i<4;i++) turn(g,(n+i)%count);
    for (let steps=0;steps<3*count;steps++) {
      const next=hint(g);
      if (!next) break;
      assert.ok(next.turns>=1 && next.turns<=3);
      assert.ok(turn(g,next.i));
      if (steps%11===0) assert.deepEqual(powered(g),checkNetwork(g));
    }
    assert.equal(checkNetwork(g).size,count,"seed "+n);
  }
});

test("undo retains only the last 1,024 moves, never inventing a shorter result",()=>{
  const g=puzzle(1);
  for (const i of [-1,999,1.5,"2",null]) assert.equal(turn(g,i),false);
  for (let i=0;i<1050;i++) turn(g,0);
  assert.equal(g.turns,1050);
  assert.equal(g.history.length,1024);
  while (undo(g)) {}
  assert.equal(g.turns,26);
  assert.equal(powered(g).size,3);
});
