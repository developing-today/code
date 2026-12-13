import assert from "node:assert/strict";
import { test } from "node:test";
import { beeTrails, freshPlot, gardenMove, gardenPreview, meetupPlot,
  trailCount, trailStep } from "../player/club/garden.mjs";
import { tendPlot } from "../src/garden.mjs";

test("oracle: a full rotation visits every plot and every patch has a distinct, reachable pattern", () => {
  const seen=new Set(), openings=new Set();
  for(let day=0;day<1024;day++) {
    const utc=new Date(Date.UTC(2026,11,12+day)).toISOString().slice(0,10);
    const plot=meetupPlot(utc);
    assert.ok(Number.isInteger(plot) && plot>=0 && plot<1024);
    seen.add(plot);
    const patches=beeTrails(plot,utc);
    if(day<16) openings.add(patches[0].name);
    assert.equal(new Set(patches.map(p=>p.name)).size,16);
    const masks=new Set();
    for(const [index,p] of patches.entries()) {
      const local=[];
      assert.ok(p.cells.size>=6 && p.cells.size<=24);
      for(const i of p.cells) {
        assert.ok(Number.isInteger(i) && i>=0 && i<1024);
        assert.equal(Math.floor(i/256)*4+Math.floor(i%32/8),index);
        local.push(i%8+8*(Math.floor(i/32)%8));
      }
      masks.add(local.join(","));
    }
    assert.equal(masks.size,16);
  }
  assert.equal(seen.size,1024);
  assert.equal(openings.size,16);
});

test("oracle: guided strokes finish from soil, mixed and full plots with one shared harvest per target", () => {
  const day="2026-12-12", plot=424;
  const patches=beeTrails(plot,day);
  assert.deepEqual(beeTrails(plot,day),patches);
  for(const [index,p] of patches.entries()) {
    assert.notEqual(beeTrails(plot,"2026-12-13")[index].name,p.name);
    for(const pattern of ["0","00125678","5678"]) {
      const cells=pattern.repeat(1024/pattern.length);
      const planted=cells.replaceAll("0","").length;
      const bloomed=cells.replace(/[0-4]/g,"").length;
      let saved={day,plot,cells,harvested:"0".repeat(1024),planted,bloomed,nectar:0,revision:planted+bloomed};
      const view=Uint8Array.from(cells,Number);
      let steps=0, collections=0;
      for(;;) {
        const step=trailStep(p,view,1+index%4);
        if(!step) break;
        const {cell,tool}=step;
        assert.ok(++steps<=3*p.cells.size && p.cells.has(cell));
        view[cell]=gardenMove(view[cell],tool);
        // Tentative inputs never increment the displayed count until acknowledged.
        assert.equal(trailCount(p,saved),collections);
        saved=tendPlot(saved,[[cell,tool]]);
        if(tool===6) collections++;
        assert.equal(trailCount(p,saved),collections);
        assert.equal(tendPlot(saved,[[cell,tool]]).changed,0);
      }
      assert.equal(saved.nectar,p.cells.size);
      assert.equal(trailCount(p,saved),p.cells.size);
      assert.equal(trailCount(patches[(index+1)%16],saved),0);
    }
  }
});

test("oracle: all 78 optimistic stage/tool combinations match the Worker, including retries", () => {
  const zeros = "0".repeat(1023);
  for (let stage = 0; stage <= 12; stage++) {
    const planted = Number(stage > 0), bloomed = Number(stage > 4), nectar = Number(stage > 8);
    const plot = { plot:0, planted, bloomed, nectar, revision: planted + bloomed + nectar,
      day:"2026-12-12", cells:zeros + (stage > 8 ? stage - 4 : stage), harvested:zeros + nectar };
    for (let tool = 1; tool <= 6; tool++) {
      const next = tendPlot(plot, [[1023,tool]]);
      const projected = gardenMove(stage,tool);
      assert.equal(projected, Number(next.cells.at(-1)) + 4 * Number(next.harvested.at(-1)));
      assert.equal(gardenMove(projected,tool),projected);
    }
  }
});

test("oracle: a cached response cannot regress a move or a same-revision UTC rollover", () => {
  const old = {revision:3,day:"2026-12-12"};
  assert.equal(freshPlot({revision:2,day:"2026-12-13"},old),false);
  assert.equal(freshPlot({revision:3,day:"2026-12-11"},old),false);
  assert.equal(freshPlot({revision:3,day:"2026-12-13"},old),true);
  assert.equal(freshPlot({revision:4,day:"2026-12-12"},old),true);
});

test("oracle: three distinct flower stages can be painted in a store preview without a document or network", () => {
  const scenes = [];
  for (let frame = 0; frame < 3; frame++) {
    const colors = new Set(), noop = () => {};
    let pixels = 0, cursors = 0;
    const context = {
      save:noop, restore:noop, scale:noop, rotate:noop, translate:noop,
      strokeRect(x,y,w,h) {
        assert.ok(x>=0 && y>=0 && w>0 && h>0 && x+w<=240 && y+h<=144);
        cursors++;
      },
      fillRect(x,y,w,h) {
        assert.ok([x,y,w,h].every(Number.isFinite));
        colors.add(this.fillStyle);
        pixels++;
      },
    };
    gardenPreview({width:240,height:144,getContext:()=>context},frame);
    assert.equal(cursors,1);
    assert.ok(colors.size > 20);
    scenes.push(pixels);
  }
  assert.equal(new Set(scenes).size,3);
});
