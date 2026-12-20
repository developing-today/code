import test from "node:test";
import assert from "node:assert/strict";
import { midway, gameKey, gamepadEdges } from "../web/midway.mjs";

test("oracle: every labeled touch control is also a legal keyboard command",()=>{
  assert.ok(midway.size >= 38);
  assert.equal([...midway.values()].filter(g=>g.family && !g.playhouse).length,23);
  assert.equal([...midway.values()].filter(g=>g.playhouse).length,42);
  assert.ok(midway.has("loomdeep"));
  for (const [,game] of midway) {
    assert.ok(game.hint && game.keys.length);
    for (const [key,label] of game.keys) {
      assert.ok(label);
      assert.equal(gameKey(key),key);
      assert.equal(gameKey(key.toUpperCase()),key);
    }
  }
  assert.deepEqual(["ArrowLeft","ArrowUp","ArrowDown","ArrowRight","Enter"," ","Tab"].map(gameKey),
    ["a","w","s","d","x","x",null]);
});

test("oracle: Slipstream exposes both riders' three manual actions without a clock",()=>{
  const sleds = midway.get("slipstream-sleds");
  assert.deepEqual(sleds.keys, [
    ["a","P1 Coast"],["s","P1 Draft"],["d","P1 Boost"],
    ["j","P2 Coast"],["k","P2 Draft"],["l","P2 Boost"],
  ]);
  assert.deepEqual(sleds.caps, []);
  assert.match(sleds.hint, /hotseat/i);
  assert.match(sleds.hint, /both/i);
  assert.match(sleds.hint, /heat/i);
  assert.match(sleds.hint, /turn/i);
});

test("oracle: press edges fire once, each standard race controller owns distinct keys",()=>{
  const pad = button=>({mapping:"standard",buttons:{[button]:{pressed:true}}});
  const devices = [null,pad(14),pad(0)];
  const first = gamepadEdges(devices,new Set(),true);
  assert.deepEqual(first.events,["a","m"]);
  assert.deepEqual(gamepadEdges(devices,first.held,true).events,[]);
  const after = gamepadEdges([],first.held,true);
  assert.deepEqual(gamepadEdges(devices,after.held,false).events,["a"]);
});

test("Reef Rush exposes the same retry command to keyboard and touch",()=>{
  const reefRush = midway.get("reef-rush");
  assert.deepEqual(reefRush.keys.filter(([key])=>key==="r"), [["r","Retry"]]);
  assert.equal(gameKey("R"), "r");
});
