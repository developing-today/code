import test from "node:test";
import assert from "node:assert/strict";
import { pointCommand, winningFour } from "../player/boards.mjs";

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

