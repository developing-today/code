// Control mapping & gamepad edge tests for ../web/midway.mjs, whose
// normalized key commands feed `web_update` per ../ABI.md (`web_*` ABI v1).
import test from "node:test";
import assert from "node:assert/strict";
import { midway, gameKey, gamepadEdges, watchControllers } from "../web/midway.mjs";

test("oracle: every labeled touch control is also a legal keyboard command",()=>{
  assert.ok(midway.size >= 38);
  assert.equal([...midway.values()].filter(g=>g.family && !g.playhouse).length,23);
  assert.equal([...midway.values()].filter(g=>g.playhouse).length,47);
  assert.ok(midway.has("loomdeep"));
  for (const [,game] of midway) {
    assert.ok(game.hint && game.keys.length);
    for (const [key,label] of game.keys) {
      assert.ok(label);
      assert.equal(gameKey(key),key);
      if (key.length === 1) assert.equal(gameKey(key.toUpperCase()),key);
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

test("gamepadEdges tolerates null/non-iterable pads, missing buttons, and null previous", () => {
  assert.deepEqual(gamepadEdges(null, new Set(), false).events, []);
  assert.deepEqual(gamepadEdges(undefined, null, true).events, []);
  assert.deepEqual(gamepadEdges([{ mapping: "standard" }], null, false).events, []);
  const pad = { mapping: "standard", buttons: { 0: { pressed: true } } };
  const first = gamepadEdges([pad], null, false);
  assert.deepEqual(first.events, ["x"]);
  assert.equal(first.held.has("x"), true);
});

test("watchControllers avoids duplicate rAF loops on repeated focus and disposes cleanly", () => {
  const listeners = new Map();
  const surface = {
    addEventListener(type, fn) { listeners.set(type, fn); },
    removeEventListener(type, fn) { if (listeners.get(type) === fn) listeners.delete(type); },
  };
  const origNav = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  const origRaf = globalThis.requestAnimationFrame;
  const origCancel = globalThis.cancelAnimationFrame;
  let scheduled = 0;
  let cancelled = 0;
  let nextId = 1;
  Object.defineProperty(globalThis, "navigator", {
    configurable: true,
    value: { getGamepads: () => [{ mapping: "standard", buttons: { 0: { pressed: true } } }] },
  });
  globalThis.requestAnimationFrame = () => { scheduled += 1; return nextId++; };
  globalThis.cancelAnimationFrame = () => { cancelled += 1; };
  try {
    const dispose = watchControllers(surface, "ribbon-rush", () => {});
    listeners.get("focus")();
    listeners.get("focus")();
    assert.equal(scheduled, 1);
    dispose();
    assert.equal(cancelled, 1);
    assert.equal(listeners.size, 0);
  } finally {
    if (origNav) Object.defineProperty(globalThis, "navigator", origNav);
    else delete globalThis.navigator;
    globalThis.requestAnimationFrame = origRaf;
    globalThis.cancelAnimationFrame = origCancel;
  }
});
