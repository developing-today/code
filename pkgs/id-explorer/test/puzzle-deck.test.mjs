import test from "node:test";
import assert from "node:assert/strict";
import {usesPuzzleDeck, tracePair, trafficMoves, wordLine, prismHints} from "../player/club/grid-canvas.mjs";
import {hasArcadeControls} from "../super/arcade-games.mjs";

test("All six boards work as text-guest arcade cabinets",()=>{
  for(const id of ["traffic-jam","prism-match","mastermind","pair-paths","hex-minesweeper","word-search"]){
    assert.ok(usesPuzzleDeck(id));
    assert.ok(hasArcadeControls({id,surface:"text"}));
    assert.equal(hasArcadeControls({id,mode:"cli"}),false);
  }
  assert.equal(usesPuzzleDeck("awg-wire-drop"),false);
});

test("Traffic Jam destinations stop at a vehicle in either direction",()=>{
  const rows=[".AA.BB","......","XX...C","DDEE.C","FFFGGH",".II..H"];
  assert.deepEqual([...trafficMoves(rows,{id:"X",row:2,col:0,horizontal:true,length:2})],[[14,"Xr1"],[15,"Xr2"],[16,"Xr3"]]);
  assert.deepEqual([...trafficMoves(rows,{id:"B",row:0,col:4,horizontal:true,length:2})],[[3,"Bl1"]]);
  assert.deepEqual([...trafficMoves(rows,{id:"C",row:2,col:5,horizontal:false,length:2})],[[11,"Cu1"]]);
});

test("Word Search accepts every horizontal, vertical and diagonal segment in either direction without line wrap",()=>{
  const segments=new Map();
  for(let a=0;a<100;a++){
    let x=a%10,y=Math.floor(a/10);
    for(const [dx,dy] of [[0,1],[1,0],[1,1],[-1,1]]){
      const path=[];
      for(let u=x,v=y;u>=0&&u<10&&v<10;u+=dx,v+=dy){
        const b=u+v*10;
        path.push(b);
        segments.set(a*100+b,[...path]);
        segments.set(b*100+a,[...path].reverse());
      }
    }
  }
  for(let a=0;a<100;a++)for(let b=0;b<100;b++)assert.deepEqual(wordLine(a,b),segments.get(a*100+b)||[]);
  assert.deepEqual(wordLine(-1,0),[]);
});

test("Pair Paths interpolates straight strokes, retracts and stops at any endpoint",()=>{
  const rows=["A...B",".....",".....","...A.","B...."];
  const initial=[0];
  const first=tracePair(rows,initial,4);
  assert.deepEqual(first,[0,1,2,3]);
  assert.deepEqual(tracePair(rows,first,1),[0,1]);
  assert.deepEqual(tracePair(rows,first,7),first);
  const last=tracePair(rows,first,23);
  assert.deepEqual(last,[0,1,2,3,8,13,18]);
  assert.deepEqual(tracePair(rows,last,19),last);
  assert.deepEqual(initial,[0]);
});

test("Prism Match hints agree with exhaustive scans across 100 settled boards",()=>{
  let seed=285;
  function matched(board){
    for(let k=0;k<36;k++)for(const step of [1,6]){
      if(step===1 && k%6>=4)continue;
      if(board[k]===board[k+step] && board[k]===board[k+step*2])return true;
    }
    return false;
  }
  for(let round=0;round<100;round++){
    let board;
    do {
      board=Array.from({length:36},()=>1+((seed=seed*16807%2147483647)%6));
    }while(matched(board));
    const expected=[];
    for(let i=0;i<36;i++)for(let j=i+1;j<36;j++){
      if(j-i!==6 && !(j-i===1 && j%6!==0))continue;
      const next=board.slice();
      [next[i],next[j]]=[next[j],next[i]];
      if(matched(next))expected.push([i,j]);
    }
    assert.deepEqual(prismHints(board.join("")),expected);
  }
});
