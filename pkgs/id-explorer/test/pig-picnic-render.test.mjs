import assert from "node:assert/strict";
import test from "node:test";
import {draw} from "../player/club/dice.mjs";
import {wireBoard} from "../player/club/tap.mjs";

function board() {
  const listeners=new Map(), text=[];
  const canvas={midwayFigures:[],classList:{add(){}},
    getBoundingClientRect:()=>({left:0,top:0,width:480,height:288}),
    addEventListener:(type,fn)=>listeners.set(type,fn),
    removeEventListener:type=>listeners.delete(type),
    click:(x,y)=>listeners.get("click")({clientX:x,clientY:y})};
  const ctx=new Proxy({canvas,fillText:v=>text.push(v),createLinearGradient:()=>({addColorStop(){}})},{
    get(target,key){return key in target?target[key]:()=>{};}
  });
  return {canvas,ctx,text};
}
const lines=["PIG PICNIC  (R1/3  Target 50)  vs Hotseat",
  "Goal: reach 50 to win the round; first to 2 rounds wins.",
  "SCORE P1 12 - 7 P2  (target 50, basket 5 at risk)",
  "Rounds: P1 0 - 0 P2   Rolls: 3/36 (Total 3)",
  "P1: 12 pts  Acorns 1  Best 12  Match 12",
  "P2: 7 pts  Acorns 1  Best 7  Match 7",
  "--------------------------------------------------",
  "> P2  |  Basket: 5 (Streak 2: good)  |  SHIELD: ON",
  "  Die: 5 (prev 3)  |  Hazard: 16% (normal)","  next"];
test("Pig Picnic renders current round budget, score, seat, face and bank taps",()=>{
  const {canvas,ctx,text}=board();
  assert.deepEqual(draw(ctx,"pig-picnic",lines),[7,8]);
  assert.ok(text.includes("ROLL 3 / 36"));
  const scores=canvas.midwayFigures.filter(f=>f.kind==="score");
  assert.deepEqual(scores.map(f=>f.value),["12","7","5"]);
  assert.deepEqual(scores.filter(f=>f.selected).map(f=>f.x),[391]);
  assert.equal(canvas.midwayFigures.find(f=>f.kind==="die").value,5);
  const sent=[];
  wireBoard(canvas,"pig-picnic",()=>lines.join("\n"),k=>sent.push(k));
  canvas.click(12,14); canvas.click(89,222); assert.deepEqual(sent,[]);
  canvas.click(240,103); canvas.click(240,231); assert.deepEqual(sent,["x","z"]);
});
test("Pig Picnic malformed and terminal views fall back without hit targets",()=>{
  for(const input of [lines.map((l,i)=>i===2?"*** ROUND OVER ***":l),lines.map((l,i)=>i===8?l.replace("Die: 5","Die: 9"):l),lines.map((l,i)=>i===7?l.replace("Basket: 5","Basket: 9"):l)]){
    const {canvas,ctx}=board(); assert.equal(draw(ctx,"pig-picnic",input),false); assert.deepEqual(canvas.midwayFigures,[]);
  }
});
