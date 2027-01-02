import assert from "node:assert/strict";
import test from "node:test";
import {draw} from "../player/club/dice.mjs";
import {wireBoard} from "../player/club/tap.mjs";
function board(){
  const listeners=new Map(),text=[];
  const canvas={midwayFigures:[],classList:{add(){}},getBoundingClientRect:()=>({left:0,top:0,width:480,height:288}),
    addEventListener:(t,f)=>listeners.set(t,f),removeEventListener:t=>listeners.delete(t),click:(x,y)=>listeners.get("click")({clientX:x,clientY:y})};
  const ctx=new Proxy({canvas,fillText:v=>text.push(v),createLinearGradient:()=>({addColorStop(){}})},{get:(t,k)=>k in t?t[k]:()=>{}});
  return {canvas,ctx,text};
}
const bars=["###^","=#. ","... ","===^","##. ","#.. "];
const locks=[0,1,0,3,0,0];
const lines=["SUMMIT DICE Lv2   Score 15   Pitch 3/10   Alt 100m (Camp 30m)","GOAL: peak trails","Weather Clear","Route","Trail 1 2 3 4 5 6",
  "Climb "+bars.map(b=>" "+b+" ").join(""),"Lock  "+locks.map(l=>"  "+l+"   ").join(""),
  "Dice 2 / 6   Ropes 2/3   Stam 6/8   Peaks 2/3","Bonus","Rival","Event"];
test("Summit current trails and locks render exact active dice control",()=>{
  const {canvas,ctx,text}=board();
  assert.deepEqual(draw(ctx,"summit-dice",lines),[5,6]);
  assert.deepEqual(canvas.midwayFigures.filter(f=>f.kind==="trail").map(f=>f.value),[3,2,0,3,2,1]);
  assert.deepEqual(canvas.midwayFigures.filter(f=>f.kind==="die").map(f=>f.value),[2,6]);
  assert.ok(text.includes("L1")&&text.includes("L3"));
  const sent=[];wireBoard(canvas,"summit-dice",()=>lines.join("\n"),k=>sent.push(k));
  canvas.click(12,14);canvas.click(182,39);canvas.click(298,39);
  assert.deepEqual(sent,["a","d"]);
});
test("Summit malformed lock/height states fall back without invented hit targets",()=>{
  for(const bad of [lines.map((l,i)=>i===5?l.replace("=#.","#=."):l),lines.map((l,i)=>i===7?l.replace("Dice 2","Dice 9"):l)]){
    const {canvas,ctx}=board();
    assert.equal(draw(ctx,"summit-dice",bad),false);
    assert.deepEqual(canvas.midwayFigures,[]);
  }
});
