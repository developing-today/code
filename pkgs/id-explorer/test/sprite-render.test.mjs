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
