import test from "node:test";
import assert from "node:assert/strict";
import {getHoldMode,installArcade,installHold,installThrust,isHoldCapable,setHoldMode,steerVector} from "../player/hold.mjs";
import {commandPad,commands,formatControlHint} from "../player/commands.mjs";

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

test("every sampled stick angle has one movement budget and a symmetric return",()=>{
  // Oracle: the integer vector satisfies the Roc guest's squared-distance
  // guard even with simultaneous stick and directional-button inputs.
  assert.equal(steerVector(0,0),null);
  assert.deepEqual(steerVector(0.5,0),{cap:"steer",dx:18,dy:0});
  for (let i=-48;i<=48;i++) for (let j=-48;j<=48;j++) {
    if (!i && !j) continue;
    const v=steerVector(i/24,j/24), r=steerVector(-i/24,-j/24);
    const distance=Math.hypot(v.dx,v.dy);
    const ideal=36*Math.min(1,Math.hypot(i/24,j/24));
    assert.ok(distance<=36 && distance>=ideal-Math.SQRT2);
    assert.ok(v.dx===-r.dx && v.dy===-r.dy);
  }
});

test("independent paddle controls, repeated flight actions and no repeat for board games",()=>{
  // Oracle: a manual clock yields the exact sequence sent to each guest.
  for (const [id,first,second,expected] of [
    ["paddle-ball","w","k",["w","k","w","k","k"]],
    ["space-invaders","d"," ",["d"," ","d"," "]],
    ["trio-drop","a","s",["a","s","s","s"]],
    ["bricks","a","d",["a","d"]],
    ["chess","a","d",[]],
  ]) {
    let clock;
    const win=Object.assign(new EventTarget(),{
      setInterval(fn,ms) { assert.equal(ms,25); clock=fn; return 1; },
      clearInterval() { clock=null; },
    });
    const doc=Object.assign(new EventTarget(),{hidden:false,defaultView:win});
    const button=key=>Object.assign(new EventTarget(),{dataset:{key},setPointerCapture(){}});
    const a=button(first), b=button(second);
    const pad={ownerDocument:doc,querySelectorAll:()=>[a,b],isConnected:true};
    const sent=[];
    installArcade({id,pad,surface:{focus(){}},active:()=>true,begin:()=>true,send:key=>sent.push(key)});
    function pointer(target,type,pointerId) {
      target.dispatchEvent(Object.assign(new Event(type),{button:0,pointerId}));
    }
    pointer(a,"pointerdown",1);
    pointer(b,"pointerdown",2);
    for (let i=0;i<3;i++) clock?.();
    pointer(a,"pointerup",1);
    for (let i=0;i<3;i++) clock?.();
    win.dispatchEvent(new Event("blur"));
    assert.deepEqual(sent,expected);
    assert.ok(!clock);
    assert.equal(b.dataset.held,undefined);
  }
});

test("Cave Copter thrust follows pointer ownership and always releases", () => {
  const win = new EventTarget();
  const doc = Object.assign(new EventTarget(),{defaultView:win,hidden:false});
  const button=Object.assign(new EventTarget(),{ownerDocument:doc,dataset:{},setPointerCapture(){}});
  const sent=[];
  const thrust=installThrust(button,key=>sent.push(key),()=>true);
  function pointer(type,pointerId=1) {
    button.dispatchEvent(Object.assign(new Event(type,{cancelable:true}),{button:0,pointerId}));
  }
  for (const release of ["pointerup","pointercancel","lostpointercapture"]) {
    pointer("pointerdown");
    pointer("pointerdown",2);
    pointer(release,2);
    assert.equal(sent.at(-1),"thrust-on");
    pointer(release);
    pointer("lostpointercapture");
    assert.equal(sent.at(-1),"thrust-off");
  }
  pointer("pointerdown");
  doc.hidden=true;
  doc.dispatchEvent(new Event("visibilitychange"));
  assert.equal(sent.at(-1),"thrust-off");
  doc.hidden=false;
  pointer("pointerdown");
  thrust.destroy();
  pointer("pointerdown");
  assert.deepEqual(sent,Array.from({length:5},()=>["thrust-on","thrust-off"]).flat());
});

test("oracle: hold-mode preference toggles between hold-to-move and click-per-tick safely",()=>{
  const map = new Map();
  const db = { getItem:k=>map.get(k)??null, setItem:(k,v)=>map.set(k,v) };
  assert.equal(getHoldMode(()=>db),"hold");
  assert.equal(setHoldMode("tap",()=>db),"tap");
  assert.equal(getHoldMode(()=>db),"tap");
  assert.equal(setHoldMode("invalid",()=>db),"hold");
  assert.equal(getHoldMode(()=>{ throw new Error("blocked"); }),"hold");
  assert.ok(isHoldCapable("cave-copter"));
  assert.ok(isHoldCapable("rune-caverns"));
  assert.ok(isHoldCapable("sokoban"));

  // In tap mode, pointerdown must not repeat or swallow the normal click.
  const win = Object.assign(new EventTarget(),{ setTimeout(){ throw new Error("must not schedule"); }, clearTimeout(){} });
  const doc = Object.assign(new EventTarget(),{ defaultView:win, hidden:false });
  const btn = Object.assign(new EventTarget(),{ dataset:{key:"w"}, isConnected:true, setPointerCapture(){} });
  const events = [];
  installHold({ownerDocument:doc,querySelectorAll:()=>[btn]},"rune-caverns",k=>events.push(k),()=>true,{mode:"tap"});
  btn.addEventListener("click",()=>events.push("w"));
  btn.dispatchEvent(Object.assign(new Event("pointerdown"),{button:0,pointerId:1,detail:1}));
  btn.dispatchEvent(Object.assign(new Event("pointerup"),{button:0,pointerId:1,detail:1}));
  btn.dispatchEvent(Object.assign(new Event("click"),{button:0,pointerId:1,detail:1}));
  assert.deepEqual(events,["w"]);
});

test("oracle: cave-copter engages thrust on press and cuts it once on release",()=>{
  const win = Object.assign(new EventTarget(),{ setTimeout(){ return 1; }, clearTimeout(){} });
  const doc = Object.assign(new EventTarget(),{ defaultView:win, hidden:false });
  const btn = Object.assign(new EventTarget(),{ dataset:{key:"x"}, isConnected:true, setPointerCapture(){} });
  const events = [];
  const cancel = installHold({ownerDocument:doc,querySelectorAll:()=>[btn]},"cave-copter",k=>events.push(k),()=>true,{mode:"hold"});
  assert.equal(btn.dataset.hold,"thrust");
  btn.dispatchEvent(Object.assign(new Event("pointerdown"),{button:0,pointerId:1}));
  assert.deepEqual(events,["x"]);
  assert.equal(btn.dataset.held,"");
  btn.dispatchEvent(Object.assign(new Event("pointerup"),{button:0,pointerId:1}));
  btn.dispatchEvent(Object.assign(new Event("lostpointercapture"),{button:0,pointerId:1}));
  assert.deepEqual(events,["x","x"]);
  assert.equal(btn.dataset.held,undefined);
  btn.dispatchEvent(Object.assign(new Event("pointerdown"),{button:0,pointerId:2}));
  cancel();
  assert.deepEqual(events,["x","x","x","x"]);
});

test("oracle: sokoban exposes touch directional pad, undo, restart and touch-safe hints",()=>{
  const soko = commandPad("sokoban");
  assert.deepEqual(soko.keys.map(([k])=>k),["u","l","d","r","undo","restart"]);
  assert.deepEqual(commands("sokoban","arrowup"),["u"]);
  assert.deepEqual(commands("sokoban","arrowdown"),["d"]);
  assert.deepEqual(commands("sokoban","arrowleft"),["l"]);
  assert.deepEqual(commands("sokoban","arrowright"),["r"]);
  assert.deepEqual(commands("sokoban","undo"),["undo"]);
  assert.deepEqual(commands("sokoban","restart"),["restart"]);
  assert.deepEqual(commands("sokoban","uurd"),["uurd"]);
  assert.deepEqual(commands("sokoban","episode 2"),["episode 2"]);

  const touchHint = formatControlHint("X toggles the engine. B auto is for practice in the terminal. (Keyboard: X, V.)",true);
  assert.doesNotMatch(touchHint,/B auto|Keyboard:/);
  assert.match(touchHint,/Tap Engine to toggle thrust/);
});
