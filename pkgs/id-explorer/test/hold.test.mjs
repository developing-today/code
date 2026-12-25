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

test("oracle: installThrust releases on pointerleave, is idempotent, and handles lostpointercapture before pointercancel", () => {
  const mkThrust = () => {
    const win = new EventTarget();
    const doc = Object.assign(new EventTarget(), {defaultView:win, hidden:false});
    const button = Object.assign(new EventTarget(), {ownerDocument:doc, dataset:{}, setPointerCapture(){}});
    const sent = [];
    const clicks = [];
    const thrust = installThrust(button, key => sent.push(key), () => true);
    // Register after installThrust so Node's EventTarget matches DOM capture order.
    button.addEventListener("click", () => clicks.push("click"));
    const pointer = (type, pointerId = 1, detail = 1) =>
      button.dispatchEvent(Object.assign(new Event(type, {cancelable:true}), {button:0, pointerId, detail}));
    return {win, doc, button, sent, clicks, thrust, pointer};
  };

  // 1. pointerleave releases active thrust once, clears held, clears handled so click passes,
  //    and subsequent release events are idempotent no-ops.
  {
    const t = mkThrust();
    t.pointer("pointerdown", 1);
    t.pointer("pointerleave", 2); // foreign pointer ignored
    assert.deepEqual(t.sent, ["thrust-on"]);
    assert.equal(t.button.dataset.held, "");
    t.pointer("pointerleave", 1);
    t.pointer("pointerup", 1);
    t.pointer("pointercancel", 1);
    t.pointer("lostpointercapture", 1);
    assert.deepEqual(t.sent, ["thrust-on", "thrust-off"]);
    assert.equal(t.button.dataset.held, undefined);
    t.pointer("click", 1, 1);
    assert.equal(t.clicks.length, 1);
    t.thrust.destroy();
  }

  // 2. lostpointercapture BEFORE pointercancel: single thrust-off, handled cleared so next click works.
  {
    const t = mkThrust();
    t.pointer("pointerdown", 1);
    t.pointer("lostpointercapture", 1);
    assert.deepEqual(t.sent, ["thrust-on", "thrust-off"]);
    assert.equal(t.button.dataset.held, undefined);
    t.pointer("pointercancel", 2); // foreign pointer must NOT clear handled
    t.pointer("pointercancel", 1);
    assert.deepEqual(t.sent, ["thrust-on", "thrust-off"]);
    t.pointer("click", 1, 1);
    assert.equal(t.clicks.length, 1);
    t.thrust.destroy();
  }

  // 3. pointercancel BEFORE lostpointercapture: single thrust-off, handled cleared so next click works.
  {
    const t = mkThrust();
    t.pointer("pointerdown", 1);
    t.pointer("pointercancel", 1);
    t.pointer("lostpointercapture", 1);
    assert.deepEqual(t.sent, ["thrust-on", "thrust-off"]);
    assert.equal(t.button.dataset.held, undefined);
    t.pointer("click", 1, 1);
    assert.equal(t.clicks.length, 1);
    t.thrust.destroy();
  }

  // 4. lostpointercapture BEFORE pointerleave: single thrust-off, handled cleared so next click works.
  {
    const t = mkThrust();
    t.pointer("pointerdown", 1);
    t.pointer("lostpointercapture", 1);
    t.pointer("pointerleave", 1);
    assert.deepEqual(t.sent, ["thrust-on", "thrust-off"]);
    t.pointer("click", 1, 1);
    assert.equal(t.clicks.length, 1);
    t.thrust.destroy();
  }

  // 5. Normal touch pointerup -> lostpointercapture -> pointerleave -> synthesized click:
  //    single thrust-off, trailing synthesized click suppressed, following click passes through.
  {
    const t = mkThrust();
    t.pointer("pointerdown", 1);
    t.pointer("pointerup", 1);
    t.pointer("lostpointercapture", 1);
    t.pointer("pointerleave", 1);
    assert.deepEqual(t.sent, ["thrust-on", "thrust-off"]);
    t.pointer("click", 1, 1); // synthesized trailing click suppressed
    assert.equal(t.clicks.length, 0);
    t.pointer("click", 1, 1); // next genuine click passes
    assert.equal(t.clicks.length, 1);
    t.thrust.destroy();
  }

  // 6. lostpointercapture -> pointerup -> pointerleave -> synthesized click:
  //    single thrust-off, trailing synthesized click suppressed, following click passes through.
  {
    const t = mkThrust();
    t.pointer("pointerdown", 1);
    t.pointer("lostpointercapture", 1);
    t.pointer("pointerup", 1);
    t.pointer("pointerleave", 1);
    assert.deepEqual(t.sent, ["thrust-on", "thrust-off"]);
    t.pointer("click", 1, 1);
    assert.equal(t.clicks.length, 0);
    t.pointer("click", 1, 1);
    assert.equal(t.clicks.length, 1);
    t.thrust.destroy();
  }

  // 7. blur/visibilitychange after lostpointercapture clears stale handled without double thrust-off.
  for (const globalCancel of [
    t => t.win.dispatchEvent(new Event("blur")),
    t => t.win.dispatchEvent(new Event("pagehide")),
    t => { t.doc.hidden = true; t.doc.dispatchEvent(new Event("visibilitychange")); t.doc.hidden = false; },
    t => t.thrust.cancel(),
  ]) {
    const t = mkThrust();
    t.pointer("pointerdown", 1);
    t.pointer("lostpointercapture", 1);
    globalCancel(t);
    assert.deepEqual(t.sent, ["thrust-on", "thrust-off"]);
    t.pointer("click", 1, 1);
    assert.equal(t.clicks.length, 1);
    t.thrust.destroy();
  }
});

test("MBT oracle: installThrust strictly alternates thrust-on/thrust-off and matches state model across 500 random pointer sequences", () => {
  // Deterministic LCG PRNG
  let seed = 0x5eed2026;
  const nextInt = n => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed % n;
  };
  const ops = [
    ["pointerdown", 1], ["pointerdown", 2],
    ["pointerup", 1], ["pointerup", 2],
    ["pointercancel", 1], ["pointercancel", 2],
    ["lostpointercapture", 1], ["lostpointercapture", 2],
    ["pointerleave", 1], ["pointerleave", 2],
    ["click", 1], ["click", 0],
    ["blur", 0], ["pagehide", 0], ["hide", 0],
  ];

  for (let trial = 0; trial < 500; trial++) {
    const win = new EventTarget();
    const doc = Object.assign(new EventTarget(), {defaultView:win, hidden:false});
    const button = Object.assign(new EventTarget(), {ownerDocument:doc, dataset:{}, setPointerCapture(){}});
    const sent = [];
    let clicksPassed = 0;
    const thrust = installThrust(button, key => sent.push(key), () => true);
    // Register after installThrust so Node's EventTarget matches DOM capture order.
    button.addEventListener("click", () => { clicksPassed++; });

    // Reference model matching the pointer-ownership state machine.
    let modelPtr = null, modelLast = null, modelHandled = false, modelOn = false;
    let modelClicks = 0;
    const modelSent = [];
    const modelCancel = (clear, remember) => {
      if (clear) { modelHandled = false; modelLast = null; }
      if (modelPtr === null) return;
      const ended = modelPtr;
      modelPtr = null;
      modelLast = remember && !clear ? ended : null;
      modelOn = false;
      modelSent.push("thrust-off");
    };

    const steps = 1 + nextInt(25);
    for (let s = 0; s < steps; s++) {
      const [op, id] = ops[nextInt(ops.length)];
      if (op === "pointerdown") {
        button.dispatchEvent(Object.assign(new Event("pointerdown", {cancelable:true}), {button:0, pointerId:id}));
        if (modelPtr === null) {
          modelHandled = true;
          modelLast = null;
          modelPtr = id;
          modelOn = true;
          modelSent.push("thrust-on");
        }
      } else if (op === "click") {
        button.dispatchEvent(Object.assign(new Event("click", {cancelable:true}), {button:0, detail:id}));
        if (modelHandled && id > 0) {
          modelHandled = false;
          modelLast = null;
        } else {
          modelClicks++;
        }
      } else if (op === "blur" || op === "pagehide") {
        win.dispatchEvent(new Event(op));
        modelCancel(true, false);
      } else if (op === "hide") {
        doc.hidden = true;
        doc.dispatchEvent(new Event("visibilitychange"));
        doc.hidden = false;
        modelCancel(true, false);
      } else {
        button.dispatchEvent(Object.assign(new Event(op, {cancelable:true}), {button:0, pointerId:id}));
        const clear = op === "pointercancel" || op === "pointerleave";
        if (id === modelPtr) modelCancel(clear, op === "lostpointercapture");
        else if (id === modelLast) {
          if (clear) { modelHandled = false; modelLast = null; }
          else if (op === "pointerup") { modelLast = null; }
        }
      }

      // Invariant 1: thrust-on/thrust-off strictly alternate
      for (let i = 0; i < sent.length; i++) {
        assert.equal(sent[i], i % 2 === 0 ? "thrust-on" : "thrust-off", `trial ${trial} step ${s}`);
      }
      // Invariant 2: dataset.held matches both thrust-event parity and model state
      assert.equal(button.dataset.held === "", sent.length % 2 === 1, `trial ${trial} step ${s}`);
      assert.equal(button.dataset.held === "", modelOn, `trial ${trial} step ${s}`);
      // Invariant 3: exact parity with reference model
      assert.deepEqual(sent, modelSent, `trial ${trial} step ${s}`);
      assert.equal(clicksPassed, modelClicks, `trial ${trial} step ${s}`);
    }
    thrust.destroy();
    assert.equal(button.dataset.held, undefined, `trial ${trial} after destroy`);
    assert.equal(sent.length % 2, 0, `trial ${trial} balanced thrust events after destroy`);
  }
});

function trackedTarget(extra = {}) {
  const counts = new Map();
  const target = Object.assign(new EventTarget(), extra);
  const origAdd = target.addEventListener.bind(target);
  const origRemove = target.removeEventListener.bind(target);
  const dec = (type) => {
    const next = (counts.get(type) ?? 0) - 1;
    if (next <= 0) counts.delete(type);
    else counts.set(type, next);
  };
  target.addEventListener = (type, fn, opts) => {
    const signal = opts && typeof opts === "object" ? opts.signal : null;
    if (signal?.aborted) return;
    counts.set(type, (counts.get(type) ?? 0) + 1);
    const wrapped = (ev) => fn(ev);
    if (signal) {
      signal.addEventListener("abort", () => dec(type), { once: true });
    }
    return origAdd(type, wrapped, opts);
  };
  target.removeEventListener = (type, fn, opts) => {
    dec(type);
    return origRemove(type, fn, opts);
  };
  target.listenerCount = (type) => counts.get(type) ?? 0;
  return target;
}

test("oracle: installHold has zero global listener leak across repeated mount+cancel and destroy cycles", () => {
  // Oracle: after every cancel() or cancel.destroy(), win has 0 blur/pagehide
  // listeners and doc has 0 visibilitychange listeners; repeated mounts never accumulate.
  for (const [id, key] of [["cave-copter", "x"], ["prism-quay", "d"], ["switchback", "a"]]) {
    const pending = new Map();
    const win = trackedTarget({
      setTimeout(fn, delay) { pending.set(fn, delay); return fn; },
      clearTimeout(fn) { pending.delete(fn); },
    });
    const doc = trackedTarget({ defaultView: win, hidden: false });
    const btn = Object.assign(new EventTarget(), {
      dataset: { key },
      isConnected: true,
      setPointerCapture() {},
    });
    const controls = { ownerDocument: doc, querySelectorAll: () => [btn] };
    const sent = [];

    for (let cycle = 0; cycle < 25; cycle++) {
      const cancel = installHold(controls, id, k => sent.push(k), () => true, { mode: "hold" });
      assert.equal(win.listenerCount("blur"), 0, `${id} cycle ${cycle}: idle mount must not attach blur`);
      assert.equal(win.listenerCount("pagehide"), 0, `${id} cycle ${cycle}: idle mount must not attach pagehide`);
      assert.equal(doc.listenerCount("visibilitychange"), 0, `${id} cycle ${cycle}: idle mount must not attach visibilitychange`);

      if (cycle % 2 === 0) {
        btn.dispatchEvent(Object.assign(new Event("pointerdown"), { button: 0, pointerId: 1 }));
        assert.equal(win.listenerCount("blur"), 1);
        assert.equal(win.listenerCount("pagehide"), 1);
        assert.equal(doc.listenerCount("visibilitychange"), 1);
      }
      if (cycle % 3 === 0) {
        cancel.destroy();
      } else {
        cancel();
        // Calling cancel() alone keeps button listeners reusable (e.g. Hold -> Tap -> Hold toggle),
        // and pressing again attaches exactly 1 set of global listeners.
        btn.dispatchEvent(Object.assign(new Event("pointerdown"), { button: 0, pointerId: 2 }));
        assert.equal(win.listenerCount("blur"), 1);
        cancel.destroy();
      }
      assert.equal(win.listenerCount("blur"), 0, `${id} cycle ${cycle}: leaked blur`);
      assert.equal(win.listenerCount("pagehide"), 0, `${id} cycle ${cycle}: leaked pagehide`);
      assert.equal(doc.listenerCount("visibilitychange"), 0, `${id} cycle ${cycle}: leaked visibilitychange`);
      assert.equal(pending.size, 0, `${id} cycle ${cycle}: leaked timer`);
    }
  }
});

test("MBT oracle: installHold lostpointercapture parity clears handled on thrust and repeat buttons across 300 seeded sequences", () => {
  // Oracle: on both thrust ("cave-copter") and repeat ("prism-quay") buttons,
  // lostpointercapture followed by pointercancel/pointerleave/global-cancel MUST
  // clear handled so the next detail=1 click passes through, while
  // lostpointercapture followed by pointerup suppresses only the trailing click once.
  let seed = 0x4d324254;
  const nextInt = n => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed % n;
  };
  const ops = [
    ["pointerdown", 1], ["pointerdown", 2],
    ["pointerup", 1], ["pointerup", 2],
    ["pointercancel", 1], ["pointercancel", 2],
    ["lostpointercapture", 1], ["lostpointercapture", 2],
    ["pointerleave", 1], ["pointerleave", 2],
    ["click", 1], ["click", 0],
    ["blur", 0], ["pagehide", 0], ["visibilitychange", 0],
  ];

  for (const [id, key] of [["cave-copter", "x"], ["prism-quay", "d"]]) {
    const isThrust = id === "cave-copter";
    // Deterministic directed cases first.
    const directed = [
      { seq: [["pointerdown", 1], ["lostpointercapture", 1], ["pointercancel", 1], ["click", 1]], expectClicks: 1 },
      { seq: [["pointerdown", 1], ["lostpointercapture", 1], ["pointerleave", 1], ["click", 1]], expectClicks: 1 },
      { seq: [["pointerdown", 1], ["lostpointercapture", 1], ["pointercancel", 2], ["click", 1]], expectClicks: 0 },
      { seq: [["pointerdown", 1], ["lostpointercapture", 1], ["pointerup", 1], ["click", 1], ["click", 1]], expectClicks: 1 },
      { seq: [["pointerdown", 1], ["lostpointercapture", 1], ["blur", 0], ["click", 1]], expectClicks: 1 },
      { seq: [["pointerdown", 1], ["lostpointercapture", 1], ["pagehide", 0], ["click", 1]], expectClicks: 1 },
      { seq: [["pointerdown", 1], ["lostpointercapture", 1], ["visibilitychange", 0], ["click", 1]], expectClicks: 1 },
    ];
    for (const { seq, expectClicks } of directed) {
      const win = trackedTarget({ setTimeout: () => 1, clearTimeout() {} });
      const doc = trackedTarget({ defaultView: win, hidden: false });
      const btn = Object.assign(new EventTarget(), { dataset: { key }, isConnected: true, setPointerCapture() {} });
      let clicks = 0;
      const cancel = installHold({ ownerDocument: doc, querySelectorAll: () => [btn] }, id, () => {}, () => true, { mode: "hold" });
      btn.addEventListener("click", () => { clicks++; });
      for (const [op, pid] of seq) {
        if (op === "blur" || op === "pagehide") win.dispatchEvent(new Event(op));
        else if (op === "visibilitychange") doc.dispatchEvent(new Event(op));
        else btn.dispatchEvent(Object.assign(new Event(op, { cancelable: true }), { button: 0, pointerId: pid, detail: pid }));
      }
      assert.equal(clicks, expectClicks, `${id} directed ${JSON.stringify(seq)}`);
      cancel.destroy();
      assert.equal(win.listenerCount("blur"), 0);
      assert.equal(win.listenerCount("pagehide"), 0);
      assert.equal(doc.listenerCount("visibilitychange"), 0);
    }

    // Randomized MBT trials against exact pointer-ownership state model.
    for (let trial = 0; trial < 150; trial++) {
      const pending = new Map();
      const win = trackedTarget({
        setTimeout(fn, delay) { pending.set(fn, delay); return fn; },
        clearTimeout(fn) { pending.delete(fn); },
      });
      const doc = trackedTarget({ defaultView: win, hidden: false });
      const btn = Object.assign(new EventTarget(), { dataset: { key }, isConnected: true, setPointerCapture() {} });
      const sent = [];
      let clicksPassed = 0;
      const cancel = installHold({ ownerDocument: doc, querySelectorAll: () => [btn] }, id, k => sent.push(k), () => true, { mode: "hold" });
      btn.addEventListener("click", () => { clicksPassed++; });

      let modelPtr = null, modelLast = null, modelHandled = false, modelClicks = 0;
      const modelClear = () => { modelHandled = false; modelLast = null; };
      const modelRelease = (clear, remember) => {
        if (modelPtr === null) return;
        const ended = modelPtr;
        modelPtr = null;
        if (clear) modelClear();
        else if (remember) modelLast = ended;
      };

      const steps = 1 + nextInt(20);
      const modelActivePtrs = new Set();
      const modelLostPtrs = new Set();
      let modelSuppress = 0;
      const modelClearAll = () => {
        modelHandled = false;
        modelLast = null;
        modelActivePtrs.clear();
        modelLostPtrs.clear();
        modelSuppress = 0;
      };
      for (let s = 0; s < steps; s++) {
        const [op, pid] = ops[nextInt(ops.length)];
        if (op === "pointerdown") {
          btn.dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: pid }));
          if (isThrust) {
            if (modelPtr === null) modelClearAll();
            modelLostPtrs.delete(pid);
            if (!modelActivePtrs.has(pid)) {
              modelActivePtrs.add(pid);
              modelSuppress++;
            }
            if (modelPtr === null) modelPtr = pid;
          } else {
            // Repeat replaces current owner and clears previous handled.
            modelRelease(true, false);
            modelHandled = true;
            modelLast = null;
            modelPtr = pid;
          }
        } else if (op === "click") {
          btn.dispatchEvent(Object.assign(new Event("click", { cancelable: true }), { button: 0, detail: pid }));
          if (isThrust) {
            if (modelSuppress > 0 && pid > 0) {
              modelSuppress--;
              if (modelSuppress === 0) modelClearAll();
            } else {
              modelClicks++;
            }
          } else {
            if (modelHandled && pid > 0) modelClear();
            else modelClicks++;
          }
        } else if (op === "blur" || op === "pagehide" || op === "visibilitychange") {
          if (op === "visibilitychange") doc.dispatchEvent(new Event(op));
          else win.dispatchEvent(new Event(op));
          modelRelease(true, false);
          modelClearAll();
        } else {
          btn.dispatchEvent(Object.assign(new Event(op, { cancelable: true }), { button: 0, pointerId: pid }));
          const clear = op === "pointercancel" || op === "pointerleave";
          if (isThrust) {
            if (pid === modelPtr) {
              modelActivePtrs.delete(pid);
              modelLostPtrs.delete(pid);
              if (clear && modelSuppress > 0) modelSuppress--;
              if (op === "lostpointercapture") modelLostPtrs.add(pid);
              const clearAll = clear && modelSuppress === 0 && modelActivePtrs.size === 0;
              modelPtr = null;
              if (clearAll) modelClearAll();
            } else if (modelLostPtrs.has(pid)) {
              modelLostPtrs.delete(pid);
              if (clear && modelSuppress > 0) modelSuppress--;
              if (clear && modelSuppress === 0 && modelPtr === null) modelClearAll();
            } else if (modelActivePtrs.has(pid)) {
              modelActivePtrs.delete(pid);
              if (clear && modelSuppress > 0) modelSuppress--;
              if (clear && modelSuppress === 0 && modelPtr === null) modelClearAll();
            }
          } else {
            if (pid === modelPtr) modelRelease(clear, op === "lostpointercapture");
            else if (modelLast !== null && pid === modelLast) {
              if (clear) modelClear();
              else if (op === "pointerup") modelLast = null;
            }
          }
        }
        assert.equal(clicksPassed, modelClicks, `${id} trial ${trial} step ${s} (${op}:${pid})`);
        assert.equal(btn.dataset.held === "", modelPtr !== null, `${id} trial ${trial} step ${s} held`);
        if (isThrust) {
          assert.equal(sent.length % 2, modelPtr !== null ? 1 : 0, `${id} trial ${trial} step ${s} thrust parity`);
        }
      }
      cancel.destroy();
      assert.equal(win.listenerCount("blur"), 0, `${id} trial ${trial} blur leak`);
      assert.equal(win.listenerCount("pagehide"), 0, `${id} trial ${trial} pagehide leak`);
      assert.equal(doc.listenerCount("visibilitychange"), 0, `${id} trial ${trial} visibilitychange leak`);
      assert.equal(pending.size, 0, `${id} trial ${trial} timer leak`);
    }
  }
});

test("oracle: lostpointercapture -> pointerup with no trailing click clears via fallback timer and never leaks globals", () => {
  for (const id of ["cave-copter", "prism-quay"]) {
    const key = id === "cave-copter" ? "x" : "d";
    let winListeners = 0;
    let docListeners = 0;
    const pending = new Map();
    const win = Object.assign(new EventTarget(), {
      addEventListener(t, fn, o) { winListeners++; EventTarget.prototype.addEventListener.call(win, t, fn, o); },
      removeEventListener(t, fn, o) { winListeners--; EventTarget.prototype.removeEventListener.call(win, t, fn, o); },
      setTimeout(fn, ms) { pending.set(fn, ms); return fn; },
      clearTimeout(fn) { pending.delete(fn); },
    });
    const doc = Object.assign(new EventTarget(), {
      defaultView: win,
      hidden: false,
      addEventListener(t, fn, o) { docListeners++; EventTarget.prototype.addEventListener.call(doc, t, fn, o); },
      removeEventListener(t, fn, o) { docListeners--; EventTarget.prototype.removeEventListener.call(doc, t, fn, o); },
    });
    const btn = Object.assign(new EventTarget(), { dataset: { key }, isConnected: true, setPointerCapture() {} });
    let btnClicks = 0;
    const cancel = installHold({ ownerDocument: doc, querySelectorAll: () => [btn] }, id, () => {}, () => true, { mode: "hold" });
    btn.addEventListener("click", () => btnClicks++);

    btn.dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 1 }));
    btn.dispatchEvent(Object.assign(new Event("lostpointercapture", { cancelable: true }), { button: 0, pointerId: 1 }));
    btn.dispatchEvent(Object.assign(new Event("pointerup", { cancelable: true }), { button: 0, pointerId: 1 }));
    assert.ok(pending.size > 0, `${id}: expected fallback click-clear timer after lostpointercapture->pointerup`);

    // Fire fallback timer (no synthesized click ever arrived).
    for (const fn of [...pending.keys()]) {
      pending.delete(fn);
      fn();
    }
    assert.equal(pending.size, 0);
    assert.equal(winListeners, 0, `${id}: leaked win listeners`);
    assert.equal(docListeners, 0, `${id}: leaked doc listeners`);

    // Next genuine click must NOT be swallowed.
    btn.dispatchEvent(Object.assign(new Event("click", { cancelable: true }), { button: 0, detail: 1 }));
    assert.equal(btnClicks, 1, `${id}: next real click was swallowed`);
    cancel.destroy();
  }
});

test("oracle: same-button multi-touch thrust down(1)->down(2)->up(2)->up(1) suppresses both trailing clicks", () => {
  const p = pad("cave-copter");
  let clicks = 0;
  p.buttons.x.addEventListener("click", () => clicks++);

  p.pointer("x", "pointerdown", 1);
  p.pointer("x", "pointerdown", 2);
  p.pointer("x", "pointerup", 2);
  p.pointer("x", "pointerup", 1);
  assert.deepEqual(p.events, ["x", "x"]);
  p.pointer("x", "click", 1, 1);
  p.pointer("x", "click", 2, 1);
  assert.equal(clicks, 0, "both synthesized clicks must be suppressed");
  p.pointer("x", "click", 3, 1);
  assert.equal(clicks, 1, "subsequent genuine click must pass through");
  assert.equal(p.pending.size, 0);
  p.cancel.destroy();
});
