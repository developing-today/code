import test from "node:test";
import assert from "node:assert/strict";
import {drawRetro} from "../player/club/retro.mjs";

function view(width,height,fg) {
  const rows=Array(height).fill(" ".repeat(width));
  const styles=Array.from({length:height},()=>[]);
  if (fg) {
    const x=width>=68?42:8, y=width>=68?3:23;
    rows[y]=" ".repeat(x)+"▀▄█"+" ".repeat(width-x-3);
    styles[y].push({x,length:3,fg,bg:21,bold:false});
  }
  return JSON.stringify({rows,styles,width,height});
}

function render(screen,px=1000) {
  const boxes=[], labels=[], midwayFigures=[];
  const ctx={
    canvas:{midwayFigures},
    save(){}, restore(){}, beginPath(){}, arc(){}, stroke(){}, fill(){},
    moveTo(){}, lineTo(){}, closePath(){},
    createLinearGradient(){return {addColorStop(){}};},
    fillText(text){labels.push(text);},
    fillRect(x,y,w,h){boxes.push([x,y,w,h,this.fillStyle]);}
  };
  const state={px,py:1000,arena_w:3000,arena_h:2000,score:0,multiplier:1,kills:0,phase:"playing"};
  assert.equal(drawRetro(ctx,"pacifism",screen,state),true);
  return {
    actor:midwayFigures.find(f=>f.kind==="actor" && f.value==="pilot"),
    at:(x,y,color)=>boxes.some(([a,b,w,h,paint])=>paint===color && a<=x && x<a+w && b<=y && y<b+h),
    labels
  };
}

test("Pacifism renders the Roc pilot in the portrait and on the moving actor",()=>{
  for (const [width,height] of [[68,22],[40,40]]) {
    const frame=render(view(width,height,196));
    assert.ok(frame.labels.includes("PILOT"));
    assert.ok(frame.at(428,127,"#ff0000"));
    assert.ok(frame.at(428,129,"#0000ff"));
    assert.ok(!frame.at(430,127,"#ff0000"));
    assert.ok(frame.at(430,129,"#ff0000"));
    assert.ok(frame.at(432,127,"#ff0000"));
    assert.ok(frame.at(432,129,"#ff0000"));
    assert.ok(frame.at(172,148,"#ff0000"));
    assert.equal(frame.actor.x,180);
    const next=render(view(width,height,46),1100);
    assert.ok(next.at(428,127,"#00ff00"));
    assert.ok(next.at(184,148,"#00ff00"));
    assert.equal(next.actor.x,192);
  }
});

test("Pacifism keeps the old marker without a visible pilot",()=>{
  for (const screen of [view(68,22),view(40,22)," ".repeat(40).concat("\n").repeat(22)]) {
    const frame=render(screen);
    assert.ok(!frame.labels.includes("PILOT"));
    assert.equal(frame.actor.w,15);
    assert.equal(frame.actor.y,156);
  }
});

test("Paddle Ball paints both edge paddles and the actual ball, not status text",()=>{
  const rows=Array.from({length:20},(_,y)=>{
    const row=Array(40).fill(" ");
    if (y<4) row[1]="#";
    if (y>=16) row[38]="#";
    if (y%2===0) row[20]=":";
    if (y===19) row[22]="O";
    return row.join("");
  });
  const figures=[];
  const ctx={canvas:{midwayFigures:figures},save(){},restore(){},beginPath(){},arc(){},stroke(){},fill(){},
    moveTo(){},lineTo(){},closePath(){},createLinearGradient(){return {addColorStop(){}};},fillText(){},fillRect(){}};
  const state={scores:{left:0,right:0},winner:""};
  const rich=["left 0 right 0","Goal: first to 5 | CPU ON","Hint: top half sends up",...rows,"Controls: [Pause]"].join("\n");
  assert.equal(drawRetro(ctx,"paddle-ball",rich,state),true);
  assert.deepEqual(figures.filter(f=>f.kind==="actor").map(f=>[f.value,f.x,f.y]),
    [["A",27.25,60],["B",452.75,252],["ball",268.75,270]]);
  figures.length=0;
  assert.equal(drawRetro(ctx,"paddle-ball",["left 0 right 0",...rows].join("\n"),state),true);
  assert.deepEqual(figures.filter(f=>f.kind==="actor").map(f=>[f.value,f.y]),[["A",60],["B",252],["ball",270]]);
  figures.length=0;
  assert.equal(drawRetro(ctx,"paddle-ball",rows.slice(1).join("\n"),state),false);
  assert.deepEqual(figures,[]);
});

test("Bricks paints the whole wall, paddle and ball despite the GOAL header",()=>{
  const rows=Array(20).fill(" ".repeat(40));
  for(let i=2;i<=5;i++) rows[i]="[==]".repeat(10);
  rows[18]=" ".repeat(20)+"o"+" ".repeat(19);
  rows[19]=" "+"------"+" ".repeat(33);
  const figures=[];
  const ctx={canvas:{midwayFigures:figures},save(){},restore(){},beginPath(){},arc(){},stroke(){},fill(){},
    moveTo(){},lineTo(){},closePath(){},createLinearGradient(){return {addColorStop(){}};},fillText(){},fillRect(){}};
  const state={score:0,lives:3,bricks_left:40};
  const expected=[["bat",56,270],["ball",245.75,258]];
  const check=()=>{
    assert.equal(figures.filter(f=>f.kind==="brick" && f.value===true).length,40);
    assert.deepEqual(figures.filter(f=>f.kind==="actor").map(f=>[f.value,f.x,f.y]),expected);
  };
  assert.equal(drawRetro(ctx,"bricks",["SCORE: 0","GOAL: clear all 40 bricks (40 left)",...rows,"Buttons: [Pause]"].join("\n"),state),true);
  check();
  figures.length=0;
  assert.equal(drawRetro(ctx,"bricks",["score 0",...rows].join("\n"),state),true);
  check();
  figures.length=0;
  assert.equal(drawRetro(ctx,"bricks",["score 0",...rows.slice(1),"Controls"].join("\n"),state),false);
  assert.deepEqual(figures,[]);
});
