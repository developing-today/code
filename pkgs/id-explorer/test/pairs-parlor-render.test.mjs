import assert from "node:assert/strict";
import test from "node:test";
import {draw} from "../player/club/cards.mjs";
import {wireBoard} from "../player/club/tap.mjs";
function canvas() {
  const listeners=new Map();
  const canvas={midwayFigures:[],classList:{add(){}},
    getBoundingClientRect:()=>({left:0,top:0,width:480,height:288}),
    addEventListener:(type,fn)=>listeners.set(type,fn),
    removeEventListener:type=>listeners.delete(type),
    click:(x,y)=>listeners.get("click")({clientX:x,clientY:y})};
  const ctx=new Proxy({canvas,createLinearGradient:()=>({addColorStop(){}})}, {
    get(target,key){return key in target?target[key]:()=>{};}
  });
  return {canvas,ctx};
}
test("Pairs current GOAL and legacy layout both paint 12 exact public cards",()=>{
  const rows=[">##   ##   ##   ##  "," ##   ##   ##   ##  "," ##   ##   ##   ##  "];
  for(const header of [["PAIRS PARLOR"],["PAIRS PARLOR","GOAL: claim more pairs than Teal CPU in 18 turns."]]){
    const lines=[...header,...rows,"Rose to play"];
    const {canvas:c,ctx}=canvas();
    assert.deepEqual(draw(ctx,"pairs-parlor",lines),[header.length,header.length+2]);
    const cards=c.midwayFigures.filter(f=>f.kind==="card");
    assert.equal(cards.length,12);
    assert.ok(cards.every(f=>f.value==="##"));
    assert.deepEqual(cards.filter(f=>f.selected).map(f=>[f.x,f.y]),[[96,51]]);
    const sent=[];
    wireBoard(c,"pairs-parlor",()=>lines.join("\n"),keys=>sent.push(keys));
    c.click(12,14); assert.deepEqual(sent,[]);
    c.click(288,143); assert.deepEqual(sent,["dds","x"]);
  }
});
test("Pairs malformed grid falls back with no inferred cards",()=>{
  const {canvas:c,ctx}=canvas();
  assert.equal(draw(ctx,"pairs-parlor",["PAIRS PARLOR","GOAL: 4H","## ## ## ##"]),false);
  assert.deepEqual(c.midwayFigures,[]);
});
