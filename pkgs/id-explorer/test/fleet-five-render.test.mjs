import assert from "node:assert/strict";
import test from "node:test";
import {draw} from "../player/club/dice.mjs";
import {wireBoard} from "../player/club/tap.mjs";

function board() {
  const listeners=new Map();
  const canvas={midwayFigures:[],classList:{add(){}},
    getBoundingClientRect:()=>({left:0,top:0,width:480,height:288}),
    addEventListener:(type,fn)=>listeners.set(type,fn),
    removeEventListener:type=>listeners.delete(type),
    click:(x,y)=>listeners.get("click")({clientX:x,clientY:y})};
  const ctx=new Proxy({canvas,createLinearGradient:()=>({addColorStop(){}})},{
    get(target,key){return key in target?target[key]:()=>{};}
  });
  return {canvas,ctx};
}
const box=s=>"| "+s.padEnd(74)+" |";
const row=(left,right)=>box(left.padEnd(36)+" | "+right+" | fleet");
const lines=[
  "+----+",box("FLEET FIVE [Harbor] Seed 0 Cargo 0/14"),
  box("GOAL: Bank 14 cargo"),"+----+",box("Voy 1/3 Roll 1/3"),box("Rival 2"),"+----+",
  row(" D1     D2     D3     D4     D5","ROLES      "),
  row(".---.  .---.  .---.  .---.  .---.","[+] Ship  6 "),
  row(["[|6|]"," |5| "," |4| "," |1| "," |3| "].join("  "),"[+] Capt  5 "),
  row("'---'  '---'  '---'  '---'  '---'","[+] Crew  4 "),
  row(["HOLD ","  .  ","HOLD ","  .  ","  .  "].join("  "),"Cargo: 4    "),
  row("  ^                               ","Hold: 2/5   "),"+----+"
];
test("Fleet Five boxed dice, hold flags and cursor map to actual pad controls",()=>{
  const {canvas,ctx}=board();
  assert.deepEqual(draw(ctx,"fleet-five",lines),[8,12]);
  const dice=canvas.midwayFigures.filter(f=>f.kind==="die"),holds=canvas.midwayFigures.filter(f=>f.kind==="hold");
  assert.deepEqual(dice.map(f=>f.value),[6,5,4,1,3]);
  assert.deepEqual(holds.map(f=>f.value),[true,false,true,false,false]);
  assert.deepEqual(holds.filter(f=>f.selected).map(f=>f.x),[60]);
  const sent=[];
  wireBoard(canvas,"fleet-five",()=>lines.join("\n"),k=>sent.push(k));
  canvas.click(13,15); assert.deepEqual(sent,[]);
  canvas.click(dice[3].x,dice[3].y); assert.deepEqual(sent,["ddd","x"]);
});
test("Fleet Five help and invalid boxed cells use text instead of invented dice",()=>{
  for(const input of [[box("FLEET FIVE - HELP")],lines.map((l,i)=>i===9?l.replace("[|6|]","[|9|]"):l)]){
    const {canvas,ctx}=board(); assert.equal(draw(ctx,"fleet-five",input),false);
    assert.deepEqual(canvas.midwayFigures,[]);
  }
});
