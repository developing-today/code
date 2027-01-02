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
const box=s=>"| "+s.padEnd(74)+" |";
function view(mode){
  const count=mode==="12-tile"?12:9, cells=Array.from({length:count},(_,i)=>{
    const n=i+1;
    return n===1?" [1] ":n===2?"  #  ":n>=10?" "+n+"  ":"  "+n+"  ";
  });
  const marks=Array.from({length:count},(_,i)=>i===1?"     ":i===2?"  +  ":"  .  ");
  return ["+----+",box("SHUTTER NINE ["+mode+"] Score 0"),"+----+",box("Dice [3] [4]  Tgt 7 | 2-die | Rem 45 | Moves 3 | T:1"),
    box("Live"),box("Session"),box("Goal"),box(""),box("Shutters: "+cells.join("")),box("Selected: "+marks.join("")),box("Status")];
}
test("Current Shutter Nine frames preserve every mode, focus and closed/open states",()=>{
  for(const mode of ["9-tile","12-tile","double-round R1/2"]){
    const lines=view(mode),{canvas,ctx,text}=board();
    assert.deepEqual(draw(ctx,"shutter-nine",lines),[8,9]);
    const shutters=canvas.midwayFigures.filter(f=>f.kind==="shutter"),n=mode==="12-tile"?12:9;
    assert.equal(shutters.length,n);
    assert.deepEqual(shutters.slice(0,3).map(f=>f.value),["open","closed","picked"]);
    assert.deepEqual(shutters.filter(f=>f.selected),[shutters[0]]);
    assert.ok(text.includes(String(n)));
    const sent=[];wireBoard(canvas,"shutter-nine",()=>lines.join("\n"),k=>sent.push(k));
    canvas.click(shutters[1].x,75); canvas.click(2,2); assert.deepEqual(sent,[]);
    canvas.click(shutters.at(-1).x,75); assert.deepEqual(sent,["d".repeat(n-1),"x"]);
  }
});
test("Malformed frame never creates inferred controls",()=>{
  const lines=view("12-tile");lines[8]=lines[8].replace(" 11 "," 99 ");
  const {canvas,ctx}=board();
  assert.equal(draw(ctx,"shutter-nine",lines),false);assert.deepEqual(canvas.midwayFigures,[]);
});
