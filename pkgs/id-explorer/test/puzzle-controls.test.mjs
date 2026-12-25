import assert from "node:assert/strict";
import test from "node:test";
import { puzzleCells } from "../player/club/grid-canvas.mjs";

test("Oracle: corner and interior presses use the exact 1-based guest coordinates",()=>{
  const lights=Array(5).fill(".*...");
  const {cells}=puzzleCells("lights-out",{lights});
  cells.forEach((c,i)=>{
    assert.equal(c.command,"press "+(Math.floor(i/5)+1)+" "+(i%5+1));
    assert.equal(c.label,i%5===1?"On":"Off");
  });
});

test("Oracle: the knight offers every unvisited L-step and no other target",()=>{
  for(const size of [5,6,8])for(let start=0;start<size*size;start++){
    const {cells}=puzzleCells("knight-tour",{size,visited:1},"K1"+size+":"+start+":");
    cells.forEach((c,i)=>{
      const y=Math.floor(i/size),x=i%size;
      const distance=(x-start%size)**2+(y-Math.floor(start/size))**2;
      assert.equal(c.command,distance===5?""+y+x:"");
    });
  }
});

test("Oracle: queens conflicts, legal slides and Sudoku given protection",()=>{
  assert.equal(puzzleCells("eight-queens",{queens:2},"Q10009:").cells[9].tone,"danger");
  for(let gap=0;gap<16;gap++){
    const tiles=Array.from({length:16},(_,i)=>(i+16-gap)%16);
    const {cells}=puzzleCells("fifteen-puzzle",{tiles});
    cells.forEach((c,i)=>assert.equal(!!c.command,Math.abs(i%4-gap%4)+Math.abs((i>>2)-(gap>>2))===1));
  }
  const pattern=Array(9).fill("6........");
  const {cells}=puzzleCells("sudoku",{cells:pattern,givens:pattern});
  assert.equal(cells[0].command,"");assert.equal(cells[80].command,"select 9 9");
});

test("Oracle: a mark can be placed and cleared on the same cell",()=>{
  for(const [id,r,cmd] of [
    ["akari-lightup",{cells:".".repeat(49)},"mark a1"],
    ["nonogram-picross",{cells:Array(5).fill("....."),size:5},"mark 1 1"],
    ["hitori",{digits:Array(5).fill("12345"),marks:Array(5).fill("....."),size:5},"circle 1 1"],
  ]) {
    assert.equal(puzzleCells(id,r,"",true).cells[0].command,cmd);
    if(id==="akari-lightup")r.cells="x"+".".repeat(48);
    else if(id==="hitori")r.marks[0]="o....";
    else r.cells[0]="x....";
    assert.match(puzzleCells(id,r,"",true).cells[0].command,/^clear /);
  }
});
