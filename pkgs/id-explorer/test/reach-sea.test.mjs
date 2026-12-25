import test from "node:test";
import assert from "node:assert/strict";
import {paint, reachPreview, voyageScenes, worldAt, chartTarget, viewport, beacon, distance, bearing, hulls} from "../reach/sea.mjs";

const me=Object.freeze({id:"000000000000001a",x:4095,y:0,h:1,c:0});
const peer=Object.freeze({id:"0000000000000001",x:5,y:4094,h:3,c:5});

function fake(width=336,height=342) {
  const ops=[], labels=[], colors=new Set();
  let depth=0;
  const context={
    save() { depth++; },
    restore() { assert.ok(depth>0); depth--; },
    set fillStyle(value) { if (typeof value==="string") colors.add(value); },
    fillText(text,x,y) { labels.push(text); this.lineTo(x,y); },
  };
  for (const name of ["fillRect","rect","beginPath","clip","closePath","lineTo","fill",
      "setTransform","createLinearGradient","createRadialGradient"]) {
    context[name]=(...args)=>{
      assert.ok(args.every(Number.isFinite),name+" requires finite coordinates");
      ops.push([name,...args]);
      if (name.startsWith("create")) return {
        addColorStop(offset,color) {
          assert.ok(offset>=0 && offset<=1);
          colors.add(color);
        },
      };
    };
  }
  return {
    canvas:{
      getBoundingClientRect:()=>({left:13,top:27,width,height}),
      getContext:name=>name==="2d"?context:null,
    },
    ops,labels,colors,balanced:()=>assert.equal(depth,0),
  };
}

test("oracle: CSS taps invert the camera on both sides of either seam",()=>{
  for (const [width,height] of [[336,342],[910,570],[640,220],[325.25,437.5],[1600,600]]) {
    const {canvas}=fake(width,height), {cx,cy,sky,scale}=viewport(width,height);
    assert.ok(sky>0 && sky<=height*.2);
    assert.ok(cx/scale<=30 && (height-cy)/scale<=30);
    for (let dx=-7;dx<=7;dx++) for (let dy=-7;dy<=7;dy++) {
      const x=13+cx+dx*scale, y=27+cy+dy*scale;
      assert.deepEqual(worldAt(canvas,me,x,y),{x:(4095+dx)%4096,y:(4096+dy)%4096});
    }
    assert.deepEqual(worldAt(canvas,{...me,x:4095.75,y:-.25},13+cx,27+cy),{x:0,y:0});
    for (const [x,y] of [[13,26+sky],[12,27+cy],[13+width,27+cy],[13,27+height],[NaN,28]]) {
      assert.equal(worldAt(canvas,me,x,y),null);
    }
  }
});

test("oracle: 64 × 64 sector masks cover the full torus exactly once",()=>{
  const slots=new Set();
  for (let y=8;y<4096;y+=16) for (let x=8;x<4096;x+=16) {
    const {z,bit}=beacon(x,y);
    assert.equal(z,(y>>6)*64+(x>>6));
    assert.equal(bit,((y>>4)&3)*4+((x>>4)&3));
    slots.add(z*16+bit);
  }
  assert.equal(slots.size,65536);
  assert.deepEqual(beacon(-8,-8),{z:4095,bit:15});
  assert.deepEqual(beacon(4104,4104),{z:0,bit:0});
});

test("oracle: off-screen pointers stay on the visible sea and follow the short route",()=>{
  assert.equal(distance(4095.5,.25),.75);
  assert.equal(distance(.25,4095.5),-.75);
  assert.equal(distance(0,2048),-2048);
  const {cx,cy,sky,scale}=viewport(336,342);
  const close=bearing(me,peer,336,342);
  assert.equal(close.edge,false);
  assert.equal(close.x,cx+6*scale);
  assert.equal(close.y,cy-2*scale);
  for (const x of [200,3600]) for (const y of [100,3696]) {
    const arrow=bearing(me,{x,y},336,342);
    assert.ok(arrow.edge);
    assert.equal(arrow.x>cx,x===200);
    assert.equal(arrow.y>cy,y===100);
    assert.ok(arrow.x>15 && arrow.x<321 && arrow.y>sky+15 && arrow.y<327);
  }
});

test("oracle: animation changes the frame without advancing or mutating any game state",()=>{
  const lights=new Map([[4095,1<<15]]);
  const state=Object.freeze({me,others:Object.freeze([peer]),target:peer,time:1000,lights});
  const a=fake(), b=fake(), later=fake();
  paint(a.canvas,state);
  paint(b.canvas,state);
  paint(later.canvas,{...state,time:1520});
  assert.deepEqual(a.ops,b.ops);
  assert.notDeepEqual(a.ops,later.ops);
  assert.ok(a.colors.has(hulls[0]) && a.colors.has(hulls[5]));
  assert.ok(a.colors.has("#fff3989c"),"the lit lighthouse glows across the seam");
  assert.equal(a.canvas.width,336);
  assert.equal(a.canvas.height,342);
  assert.deepEqual([...lights],[[4095,32768]]);
  a.balanced();
});

test("oracle: headings, hulls, inactive lights and a long route all paint",()=>{
  const paths=new Set();
  for (let c=0;c<hulls.length;c++) {
    const frame=fake(900,575);
    paint(frame.canvas,{me:{...me,c,h:c%4},target:{x:702,y:800}});
    assert.ok(frame.colors.has(hulls[c]));
    assert.ok(!frame.colors.has("#fff3989c"));
    paths.add(JSON.stringify(frame.ops));
    frame.balanced();
  }
  assert.equal(paths.size,4);
});

test("oracle: crowded ports aggregate nearby contacts and cull distant or duplicate players",()=>{
  const frame=fake();
  const fleet=Array.from({length:300},(_,i)=>({...peer,id:(i+100).toString(16).padStart(16,"0")}));
  const contact={...me,id:"80000000000000ff"};
  paint(frame.canvas,{me,others:[...fleet,me,contact,{...peer,x:2080}]});
  assert.deepEqual(frame.labels,["+299","+1"]);
  const empty=fake(0,0);
  paint(empty.canvas,{me});
  assert.equal(empty.ops.length,0);
  paint({getBoundingClientRect:()=>({width:344,height:321}),getContext:()=>null},{me});
});

test("oracle: three distinct, repeatable store scenes work without layout or a live world",()=>{
  assert.equal(new Set(voyageScenes).size,3);
  for (const width of [160,960]) {
    const height=width*.6, frames=new Set();
    for (const index of [0,1,2]) {
      const frame=fake(), again=fake();
      for (const out of [frame,again]) {
        const canvas={width,height,getContext:out.canvas.getContext};
        assert.equal(reachPreview(canvas,index),canvas);
        assert.equal(canvas.width,width);
        assert.equal(canvas.height,height);
        assert.ok(out.colors.size>20);
        assert.equal(out.colors.has("#fff3989c"),index>0);
        out.balanced();
      }
      assert.deepEqual(frame.ops,again.ops);
      // Compare actual hull colors, independent of viewport or animation time.
      const fleet=hulls.filter(color=>frame.colors.has(color));
      assert.equal(fleet.length,[1,4,6][index]);
      frames.add(JSON.stringify(frame.ops.filter(op=>op[0]==="fillRect")));
    }
    assert.equal(frames.size,3);
  }
  for (const invalid of [-1,3,NaN]) assert.equal(reachPreview({},invalid),null);
  assert.equal(reachPreview({getContext:()=>null}),null);
});

test("oracle: chartTarget maps sector clicks accurately, clamps edges, and returns null on zero-dim or non-finite input",()=>{
  const rect={left:10,top:20,width:256,height:256};
  // Sector origin (128, 64)
  assert.deepEqual(chartTarget(rect,10,20,135,70),{x:128,y:64});
  assert.deepEqual(chartTarget(rect,10+128,20+64,135,70),{x:160,y:80});
  // Clamps out-of-bounds clicks to [0, 63] within the sector
  assert.deepEqual(chartTarget(rect,-100,-200,135,70),{x:128,y:64});
  assert.deepEqual(chartTarget(rect,999,999,135,70),{x:191,y:127});
  // Zero-dim, negative-dim, missing rect, or non-finite coords return null (never NaN)
  for (const badRect of [
    null,
    undefined,
    {left:10,top:20,width:0,height:256},
    {left:10,top:20,width:256,height:0},
    {left:10,top:20,width:-10,height:256},
    {left:10,top:20,width:NaN,height:256},
    {left:NaN,top:20,width:256,height:256},
  ]) {
    assert.equal(chartTarget(badRect,50,50,135,70),null);
  }
  assert.equal(chartTarget(rect,NaN,50,135,70),null);
  assert.equal(chartTarget(rect,50,Infinity,135,70),null);
  assert.equal(chartTarget(rect,50,50,NaN,70),null);

  const {canvas}=fake(400,300);
  assert.equal(worldAt(canvas,{x:NaN,y:10},200,200),null);
  assert.equal(worldAt(canvas,{x:10,y:Infinity},200,200),null);
  assert.equal(worldAt(canvas,{x:-Infinity,y:10},200,200),null);
});


