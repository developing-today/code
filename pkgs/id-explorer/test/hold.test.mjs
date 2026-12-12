import test from "node:test";
import assert from "node:assert/strict";
import {installHold} from "../player/hold.mjs";

// A manual clock allows exact checks of start, repeat and cancellation
// independent of runner speed. Each fire executes one pending timer per lane.
function pad(id) {
  const pending = new Map();
  const win = Object.assign(new EventTarget(), {
    setTimeout(fn, delay) { pending.set(fn, delay); return fn; },
    clearTimeout(fn) { pending.delete(fn); },
  });
  const doc = Object.assign(new EventTarget(), {defaultView:win, hidden:false});
  const buttons = Object.fromEntries([..."wasdjlikxzb"].map(key => [key, Object.assign(new EventTarget(), {
    dataset:{key}, isConnected:true, setPointerCapture() {},
  })]));
  const controls = {ownerDocument:doc, querySelectorAll:() => Object.values(buttons)};
  const events = [];
  let ready = true;
  const cancel = installHold(controls, id, key => events.push(key), () => ready);
  for (const [key,button] of Object.entries(buttons)) button.addEventListener("click", () => events.push(key));

  function pointer(key, type, pointerId=1, detail=1) {
    buttons[key].dispatchEvent(Object.assign(new Event(type), {button:0, pointerId, detail}));
  }
  function fire() {
    const tasks = [...pending.keys()];
    pending.clear();
    for (const fn of tasks) fn();
  }
  return {events, buttons, pointer, fire, win, doc, pending, cancel, pause:() => { ready = false; }};
}

test("tap sends one direction, hold repeats, keyboard and failed capture still click", () => {
  // Oracle: one initial order, one per scheduled repeat, none on release.
  const p = pad("prism-quay");
  p.pointer("d","pointerdown");
  assert.deepEqual(p.events, ["d"]);
  assert.deepEqual([...p.pending.values()], [320]);
  p.fire();
  assert.deepEqual([...p.pending.values()], [110]);
  p.pointer("d","pointerup");
  p.pointer("d","click");
  p.fire();
  assert.deepEqual(p.events, ["d","d"]);
  p.pointer("d","click",0,0);
  p.buttons.a.setPointerCapture = () => { throw new Error("unavailable"); };
  p.pointer("a","pointerdown");
  p.pointer("a","click");
  assert.deepEqual(p.events, ["d","d","d","a"]);
  assert.equal(p.pending.size, 0);
});

test("two drivers hold independent turns, replacement and cancellation are pointer-specific", () => {
  // Oracle: last turn per driver wins. A late release from a previous
  // finger must neither resume its order nor release another driver's key.
  for (const id of ["lantern-karts","dockyard-dash"]) {
    const p = pad(id);
    p.pointer("a","pointerdown");
    p.pointer("l","pointerdown",2);
    p.fire();
    p.pointer("d","pointerdown",3);
    p.pointer("a","pointerup");
    p.pointer("d","pointercancel",1);
    p.fire();
    p.pointer("d","lostpointercapture",3);
    p.fire();
    p.pointer("l","pointercancel",2);
    p.fire();
    assert.deepEqual(p.events, ["a","l","a","l","d","l","d","l"]);
    assert.equal(p.pending.size, 0);
  }
});

test("leaving play stops all repeat timers", () => {
  // Oracle: after any stop signal, the sent sequence stays at its initial
  // length for any number of later frames, and no button remains held.
  for (const stop of [
    p => p.cancel(), p => p.pause(), p => p.win.dispatchEvent(new Event("blur")),
    p => p.win.dispatchEvent(new Event("pagehide")),
    p => p.doc.dispatchEvent(new Event("visibilitychange")),
    p => { p.doc.hidden = true; }, p => { p.buttons.a.isConnected = false; },
  ]) {
    const p = pad("switchback");
    p.pointer("a","pointerdown");
    stop(p);
    for (let i=0; i<20; i++) p.fire();
    assert.deepEqual(p.events, ["a"]);
    assert.equal(p.pending.size, 0);
    assert.equal(p.buttons.a.dataset.held, undefined);
  }
});

test("only non-consuming cursor movement and queued steering may repeat", () => {
  // Oracle: directional travel on these boards is free. Actions, turn-based
  // movement, programming and unknown games all keep ordinary click behavior.
  for (const id of ["cistern-keep","prism-quay","cairn","glass-orchard","delta-works","tide-lines"]) {
    const p = pad(id);
    for (const key of "wasd") assert.equal(p.buttons[key].dataset.hold, "");
    for (const key of "xzb") assert.equal(p.buttons[key].dataset.hold, undefined);
  }
  for (const [id, keys] of [["faultline","wasdx"], ["loomdeep","wasdzb"], ["unknown","wasd"],
    ["lantern-karts","wsikx"], ["drift-salvage","wasd"], ["switchback","wsx"]]) {
    const p = pad(id);
    for (const key of keys) {
      p.pointer(key,"pointerdown");
      p.fire();
      p.pointer(key,"pointerup");
      p.pointer(key,"click");
    }
    assert.deepEqual(p.events, [...keys]);
    assert.equal(p.pending.size, 0);
  }
});
