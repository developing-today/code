import assert from "node:assert/strict";
import { test } from "node:test";
import { freshPlot, gardenMove, gardenPreview } from "../player/club/garden.mjs";
import { tendPlot } from "../src/garden.mjs";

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
