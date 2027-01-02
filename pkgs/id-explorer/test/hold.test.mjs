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

test("MBT oracle: installHold lostpointercapture parity clears handled on thrust and repeat buttons across 400 seeded sequences", () => {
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
    const realNow = Date.now;
    Date.now = () => 10_000;
    try {
      for (let trial = 0; trial < 200; trial++) {
        const pending = new Map();
        const win = trackedTarget({
          setTimeout(fn, delay) { pending.set(fn, delay); return fn; },
          clearTimeout(fn) { pending.delete(fn); },
        });
        const doc = trackedTarget({ defaultView: win, hidden: false });
        const btn = Object.assign(new EventTarget(), { dataset: { key }, isConnected: true, setPointerCapture() {} });
        let mode = "hold";
        let isActive = true;
        let throwCapture = false;
        btn.setPointerCapture = () => {
          if (throwCapture) throw new Error("capture failed");
        };
        const sent = [];
        let clicksPassed = 0;
        const cancel = installHold(
          { ownerDocument: doc, querySelectorAll: () => [btn] },
          id,
          k => sent.push(k),
          () => isActive,
          { mode: () => mode },
        );
        btn.addEventListener("click", () => { clicksPassed++; });

        const activeOps = [
          ...ops,
          ["flush", 0], ["down_throw", 1], ["down_throw", 2],
          ["mode_tap", 0], ["mode_hold", 0],
          ["active_false", 0], ["active_true", 0],
          ["doc_hidden_true", 0], ["doc_hidden_false", 0],
        ];

        let modelPtr = null, modelClicks = 0;
        let modelSentLen = 0;
        const modelActivePtrs = new Set();
        // Independent insertion-ordered lost-pointer set (max 2) matching spec.
        const modelLostPtrs = new Set();
        // Timestamped bounded awaiting-click FIFO (max 2) matching spec.
        const modelAwaiting = [];
        let modelSuppress = 0;
        const modelClearAll = () => {
          modelActivePtrs.clear();
          modelLostPtrs.clear();
          modelAwaiting.length = 0;
          modelSuppress = 0;
        };
        const modelAddLost = (pid) => {
          if (modelLostPtrs.has(pid)) return;
          if (modelActivePtrs.size + modelLostPtrs.size + modelAwaiting.length >= modelSuppress) return;
          modelLostPtrs.add(pid);
          while (modelLostPtrs.size > 2) {
            const oldest = modelLostPtrs.values().next().value;
            modelLostPtrs.delete(oldest);
            if (modelSuppress > 0) modelSuppress--;
          }
        };
        const modelAddAwaiting = (ts = 10_000) => {
          if (modelActivePtrs.size + modelLostPtrs.size + modelAwaiting.length >= modelSuppress) return;
          modelAwaiting.push(ts);
          modelAwaiting.sort((a, b) => a - b);
          while (modelAwaiting.length > 2) {
            modelAwaiting.shift();
            if (modelSuppress > 0) modelSuppress--;
          }
        };
        const modelFinishIfIdle = () => {
          if (modelPtr === null && modelActivePtrs.size === 0 && modelSuppress === 0) modelClearAll();
        };

        const steps = 1 + nextInt(28);
        for (let s = 0; s < steps; s++) {
          const [op, pid] = activeOps[nextInt(activeOps.length)];
          if (op === "mode_tap") {
            mode = "tap";
          } else if (op === "mode_hold") {
            mode = "hold";
          } else if (op === "active_false") {
            isActive = false;
          } else if (op === "active_true") {
            isActive = true;
          } else if (op === "doc_hidden_true") {
            doc.hidden = true;
          } else if (op === "doc_hidden_false") {
            doc.hidden = false;
          } else if (op === "flush") {
            const fns = [...pending.keys()];
            pending.clear();
            for (const fn of fns) fn();
            if (isThrust) {
              if (modelPtr === null && modelActivePtrs.size === 0) modelClearAll();
            } else if (modelPtr !== null) {
              if (mode !== "hold" || doc.hidden || !isActive) {
                modelPtr = null;
                modelClearAll();
              } else {
                modelSentLen++;
              }
            } else if (modelActivePtrs.size === 0) {
              modelClearAll();
            }
          } else if (op === "pointerdown" || op === "down_throw") {
            throwCapture = op === "down_throw";
            btn.dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: pid }));
            throwCapture = false;
            const canHold = mode === "hold" && !doc.hidden && isActive;
            const keepingActive = modelPtr !== null;
            if (!keepingActive && !(canHold && (modelActivePtrs.size > 0 || modelLostPtrs.size > 0))) {
              modelClearAll();
            }
            if (!canHold) {
              // early return cleans up globals when idle
            } else if (op === "down_throw") {
              if (!keepingActive && modelActivePtrs.size === 0) modelClearAll();
            } else {
              if (modelLostPtrs.has(pid)) {
                modelLostPtrs.delete(pid);
                if (modelSuppress > 0) modelSuppress--;
              }
              if (modelActivePtrs.size === 0 && modelAwaiting.length > 0) {
                modelSuppress = Math.min(modelSuppress, modelLostPtrs.size);
                modelAwaiting.length = 0;
              }
              if (!modelActivePtrs.has(pid)) {
                modelActivePtrs.add(pid);
                modelSuppress++;
              }
              if (isThrust) {
                if (modelPtr === null) {
                  modelPtr = pid;
                  modelSentLen++;
                }
              } else {
                modelPtr = pid;
                modelSentLen++;
              }
            }
          } else if (op === "click") {
            btn.dispatchEvent(Object.assign(new Event("click", { cancelable: true }), { button: 0, detail: pid }));
            if (modelSuppress > 0 && pid > 0) {
              modelSuppress--;
              if (modelAwaiting.length > 0) modelAwaiting.shift();
              else if (modelLostPtrs.size > 0 && modelActivePtrs.size + modelLostPtrs.size > modelSuppress) {
                const oldest = modelLostPtrs.values().next().value;
                modelLostPtrs.delete(oldest);
              }
              modelFinishIfIdle();
            } else {
              modelClicks++;
            }
          } else if (op === "blur" || op === "pagehide" || op === "visibilitychange") {
            if (op === "visibilitychange") doc.dispatchEvent(new Event(op));
            else win.dispatchEvent(new Event(op));
            if (isThrust && modelPtr !== null && !doc.hidden && isActive) modelSentLen++;
            modelPtr = null;
            modelClearAll();
          } else {
            btn.dispatchEvent(Object.assign(new Event(op, { cancelable: true }), { button: 0, pointerId: pid }));
            const clear = op === "pointercancel" || op === "pointerleave";
            if (pid === modelPtr) {
              if (clear || op === "pointerup") {
                modelActivePtrs.delete(pid);
                modelLostPtrs.delete(pid);
                if (clear && modelSuppress > modelActivePtrs.size + modelLostPtrs.size + modelAwaiting.length) modelSuppress--;
                if (op === "pointerup") modelAddAwaiting();
              }
              if (op === "lostpointercapture") {
                modelActivePtrs.delete(pid);
                modelAddLost(pid);
              }
              modelPtr = null;
              if (isThrust && !doc.hidden && isActive) modelSentLen++;
              modelFinishIfIdle();
            } else if (modelLostPtrs.has(pid)) {
              // Duplicate lostpointercapture is strictly idempotent.
              if (op !== "lostpointercapture") {
                modelLostPtrs.delete(pid);
                if (clear && modelSuppress > 0) modelSuppress--;
                else if (op === "pointerup") modelAddAwaiting();
                modelFinishIfIdle();
              }
            } else if (modelActivePtrs.has(pid)) {
              modelActivePtrs.delete(pid);
              if (clear && modelSuppress > modelActivePtrs.size + modelLostPtrs.size + modelAwaiting.length) modelSuppress--;
              else if (op === "lostpointercapture") modelAddLost(pid);
              else if (op === "pointerup") modelAddAwaiting();
              modelFinishIfIdle();
            }
          }
          assert.equal(clicksPassed, modelClicks, `${id} trial ${trial} step ${s} (${op}:${pid})`);
          assert.equal(btn.dataset.held === "", modelPtr !== null, `${id} trial ${trial} step ${s} held`);
          assert.equal(sent.length, modelSentLen, `${id} trial ${trial} step ${s} send count`);
          assert.ok(modelLostPtrs.size <= 2, `${id} trial ${trial} step ${s} bounded lostPointers`);
          assert.ok(modelAwaiting.length <= 2, `${id} trial ${trial} step ${s} bounded awaitingClicks`);
          assert.ok(
            modelLostPtrs.size + modelAwaiting.length <= modelSuppress &&
            modelSuppress <= modelActivePtrs.size + modelLostPtrs.size + modelAwaiting.length,
            `${id} trial ${trial} step ${s} conservation invariant (${modelActivePtrs.size}/${modelLostPtrs.size}/${modelAwaiting.length}/${modelSuppress})`,
          );
          if (modelActivePtrs.size === 0) {
            assert.equal(
              modelLostPtrs.size + modelAwaiting.length,
              modelSuppress,
              `${id} trial ${trial} step ${s} idle conservation equality`,
            );
          }
          if (modelPtr !== null) {
            assert.equal(pending.size, isThrust ? 0 : 1, `${id} trial ${trial} step ${s} active timer invariant`);
            assert.equal(win.listenerCount("blur"), 1, `${id} trial ${trial} step ${s} dropped blur while held`);
            assert.equal(win.listenerCount("pagehide"), 1, `${id} trial ${trial} step ${s} dropped pagehide while held`);
            assert.equal(doc.listenerCount("visibilitychange"), 1, `${id} trial ${trial} step ${s} dropped visibilitychange while held`);
          } else if (modelActivePtrs.size > 0) {
            assert.equal(pending.size, 0, `${id} trial ${trial} step ${s} timer armed while secondary pointer held`);
            assert.equal(win.listenerCount("blur"), 1, `${id} trial ${trial} step ${s} dropped blur while pointer held`);
            assert.equal(win.listenerCount("pagehide"), 1, `${id} trial ${trial} step ${s} dropped pagehide while pointer held`);
            assert.equal(doc.listenerCount("visibilitychange"), 1, `${id} trial ${trial} step ${s} dropped visibilitychange while pointer held`);
          } else if (modelSuppress === 0) {
            assert.equal(pending.size, 0, `${id} trial ${trial} step ${s} stale timer when idle`);
            assert.equal(win.listenerCount("blur"), 0, `${id} trial ${trial} step ${s} leaked blur when idle`);
            assert.equal(win.listenerCount("pagehide"), 0, `${id} trial ${trial} step ${s} leaked pagehide when idle`);
            assert.equal(doc.listenerCount("visibilitychange"), 0, `${id} trial ${trial} step ${s} leaked visibilitychange when idle`);
          } else {
            assert.equal(pending.size, 1, `${id} trial ${trial} step ${s} expected fallback timer when idle with suppress=${modelSuppress}`);
            assert.equal(win.listenerCount("blur"), 1, `${id} trial ${trial} step ${s} dropped blur while awaiting click`);
            assert.equal(win.listenerCount("pagehide"), 1, `${id} trial ${trial} step ${s} dropped pagehide while awaiting click`);
            assert.equal(doc.listenerCount("visibilitychange"), 1, `${id} trial ${trial} step ${s} dropped visibilitychange while awaiting click`);
          }
        }
        cancel.destroy();
        assert.equal(win.listenerCount("blur"), 0, `${id} trial ${trial} blur leak`);
        assert.equal(win.listenerCount("pagehide"), 0, `${id} trial ${trial} pagehide leak`);
        assert.equal(doc.listenerCount("visibilitychange"), 0, `${id} trial ${trial} visibilitychange leak`);
        assert.equal(pending.size, 0, `${id} trial ${trial} timer leak`);
      }
    } finally {
      Date.now = realNow;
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

function trackedThrustRig(id = "cave-copter", key = "x") {
  const pending = new Map();
  const win = trackedTarget({
    setTimeout(fn, ms) { pending.set(fn, ms); return fn; },
    clearTimeout(fn) { pending.delete(fn); },
  });
  const doc = trackedTarget({ defaultView: win, hidden: false });
  const btn = Object.assign(new EventTarget(), { dataset: { key }, isConnected: true, setPointerCapture() {} });
  const sent = [];
  let clicks = 0;
  const cancel = installHold({ ownerDocument: doc, querySelectorAll: () => [btn] }, id, k => sent.push(k), () => true, { mode: "hold" });
  btn.addEventListener("click", () => { clicks++; });
  const ev = (type, pointerId = 1, detail = 1) =>
    btn.dispatchEvent(Object.assign(new Event(type, { cancelable: true }), { button: 0, pointerId, detail }));
  const click = (pointerId = 1, detail = 1) => {
    const before = clicks;
    ev("click", pointerId, detail);
    return clicks > before;
  };
  const flushTimers = () => {
    const fns = [...pending.keys()];
    pending.clear();
    for (const fn of fns) fn();
  };
  const counts = () => ({
    wl: win.listenerCount("blur") + win.listenerCount("pagehide"),
    dl: doc.listenerCount("visibilitychange"),
    timers: pending.size,
    clicks,
    sent: [...sent],
    held: btn.dataset.held !== undefined,
  });
  return { ev, click, flushTimers, counts, cancel, pending, win, doc };
}

test("oracle: multi-touch thrust down(1)->down(2)->cancel(1)/leave(1)->up(2) schedules fallback clear and unblocks next click", () => {
  // Oracle: after primary pointer is cancelled/left and secondary releases via
  // pointerup, the fallback 400ms timer is armed, flushing clears all global
  // listeners and pending suppression, and a subsequent genuine click passes.
  for (const drop of ["pointercancel", "pointerleave"]) {
    // Path A: no trailing click arrives; fallback timer tears down cleanly.
    const r = trackedThrustRig();
    r.ev("pointerdown", 1);
    r.ev("pointerdown", 2);
    r.ev(drop, 1);
    assert.equal(r.counts().timers, 0, `${drop}: timer must not arm while finger 2 is still held`);
    r.ev("pointerup", 2);
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 2, dl: 1, timers: 1 }, `${drop}: expected fallback timer after up(2)`);
    r.flushTimers();
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 }, `${drop}: timer flush must release globals`);
    assert.equal(r.click(99), true, `${drop}: next genuine click(99) must pass through`);
    r.cancel.destroy();

    // Path B: trailing click(2) arrives before timer; clears immediately and next click(99) passes.
    const r2 = trackedThrustRig();
    r2.ev("pointerdown", 1);
    r2.ev("pointerdown", 2);
    r2.ev(drop, 1);
    r2.ev("pointerup", 2);
    assert.equal(r2.counts().timers, 1, `${drop}: expected fallback timer`);
    assert.equal(r2.click(2), false, `${drop}: trailing click(2) must be suppressed`);
    assert.deepEqual({ wl: r2.counts().wl, dl: r2.counts().dl, timers: r2.counts().timers }, { wl: 0, dl: 0, timers: 0 }, `${drop}: click(2) must clear globals immediately`);
    assert.equal(r2.click(99), true, `${drop}: next genuine click(99) must pass through`);
    r2.cancel.destroy();
  }
});

test("oracle: multi-touch thrust fallback timer never clears activePointers while second finger remains held", () => {
  // Oracle: in down(1)->down(2)->up(1)->[click(1)]->450ms->up(2), no timer fires
  // while finger 2 remains held; all trailing clicks are suppressed, and globals
  // release cleanly once finger 2 lifts and clicks arrive or the post-up(2) timer flushes.
  // Case A (no click before 450ms)
  {
    const r = trackedThrustRig();
    r.ev("pointerdown", 1);
    r.ev("pointerdown", 2);
    r.ev("pointerup", 1);
    assert.equal(r.counts().timers, 0, "A: timer must not arm while finger 2 is held");
    r.flushTimers();
    assert.equal(r.counts().wl, 2, "A: globals must stay attached while finger 2 is held");
    assert.equal(r.counts().dl, 1, "A: doc listener must stay attached while finger 2 is held");
    r.ev("pointerup", 2);
    assert.equal(r.counts().timers, 1, "A: timer must arm after up(2)");
    assert.equal(r.click(1), false, "A: click(1) must be suppressed");
    assert.equal(r.click(2), false, "A: click(2) must be suppressed");
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
    assert.equal(r.click(3), true, "A: genuine click(3) must pass through");
    r.cancel.destroy();
  }
  // Case B (click(1) arrives before 450ms while finger 2 still held)
  {
    const r = trackedThrustRig();
    r.ev("pointerdown", 1);
    r.ev("pointerdown", 2);
    r.ev("pointerup", 1);
    assert.equal(r.click(1), false, "B: click(1) must be suppressed");
    assert.equal(r.counts().timers, 0, "B: timer must not arm after click(1) while finger 2 is held");
    r.flushTimers();
    r.ev("pointerup", 2);
    assert.equal(r.counts().timers, 1, "B: timer must arm after up(2)");
    assert.equal(r.click(2), false, "B: click(2) must be suppressed");
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
    assert.equal(r.click(3), true, "B: genuine click(3) must pass through");
    r.cancel.destroy();
  }
  // Case C (no clicks arrive after up(2); post-up(2) timer releases globals)
  {
    const r = trackedThrustRig();
    r.ev("pointerdown", 1);
    r.ev("pointerdown", 2);
    r.ev("pointerup", 1);
    r.flushTimers();
    r.ev("pointerup", 2);
    assert.equal(r.counts().timers, 1);
    r.flushTimers();
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
    assert.equal(r.click(99), true);
    r.cancel.destroy();
  }
});

test("oracle: thrust lostpointercapture(1)->down(2)->up(1)->up(2) preserves lostPointers and suppresses both trailing clicks", () => {
  // Oracle: a new pointerdown while an earlier pointer is still in lostPointers
  // preserves the earlier suppression count so both trailing clicks are suppressed
  // and globals release cleanly afterward (including reverse release and secondary lpc).
  for (const [label, seq] of [
    ["C1-D up(1)->up(2)", [["pointerdown", 1], ["lostpointercapture", 1], ["pointerdown", 2], ["pointerup", 1], ["pointerup", 2]]],
    ["reverse up(2)->up(1)", [["pointerdown", 1], ["lostpointercapture", 1], ["pointerdown", 2], ["pointerup", 2], ["pointerup", 1]]],
    ["both lpc then up(1)->up(2)", [["pointerdown", 1], ["lostpointercapture", 1], ["pointerdown", 2], ["lostpointercapture", 2], ["pointerup", 1], ["pointerup", 2]]],
  ]) {
    const r = trackedThrustRig();
    for (const [type, pid] of seq) r.ev(type, pid);
    assert.equal(r.counts().timers, 1, `${label}: expected fallback timer after both ups`);
    assert.equal(r.click(1), false, `${label}: click(1) must be suppressed`);
    assert.equal(r.click(2), false, `${label}: click(2) must be suppressed`);
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 }, `${label}: globals must release`);
    assert.equal(r.click(3), true, `${label}: genuine click(3) must pass through`);
    r.cancel.destroy();
  }

  // Secondary lostpointercapture followed by cancel(2) decrements suppression to 1,
  // and up(1) arms the timer for finger 1's trailing click.
  {
    const r = trackedThrustRig();
    r.ev("pointerdown", 1);
    r.ev("pointerdown", 2);
    r.ev("lostpointercapture", 2);
    r.ev("pointercancel", 2);
    r.ev("pointerup", 1);
    assert.equal(r.counts().timers, 1);
    assert.equal(r.click(1), false);
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
    assert.equal(r.click(2), true);
    r.cancel.destroy();
  }
});

test("oracle: early clicks while second thrust finger is held preserve activePointers and release globals on final up(2)", () => {
  // Oracle: if suppressClicks hits 0 while finger 2 is still in activePointers,
  // activePointers stays intact and final up(2) immediately releases globals without leaking.
  const r = trackedThrustRig();
  r.ev("pointerdown", 1);
  r.ev("pointerdown", 2);
  r.ev("pointerup", 1);
  assert.equal(r.click(1), false);
  assert.equal(r.click(2), false);
  assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 2, dl: 1, timers: 0 });
  r.ev("pointerup", 2);
  assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
  assert.equal(r.click(3), true);
  r.cancel.destroy();
});

test("oracle: thrust fresh pointerdown after completed tap clears stale suppressClicks without leaking", () => {
  // Oracle: when no pointers remain active or lost, a new pointerdown resets
  // stale suppression so the new tap only suppresses its own trailing click.
  const r = trackedThrustRig();
  r.ev("pointerdown", 1);
  r.ev("pointerup", 1);
  r.ev("pointerdown", 2);
  r.ev("pointerup", 2);
  assert.equal(r.click(2), false);
  assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
  assert.equal(r.click(3), true);
  r.cancel.destroy();
});

test("oracle: duplicate lostpointercapture is idempotent and never leaks globals (R2 Probes A, A2, F)", () => {
  // Probe A: down(1)->lpc(1)->lpc(1)->cancel(1)->click(1)
  {
    const r = trackedThrustRig();
    r.ev("pointerdown", 1);
    r.ev("lostpointercapture", 1);
    assert.equal(r.counts().timers, 1, "Probe A: idle lpc arms fallback timer");
    r.ev("lostpointercapture", 1);
    assert.equal(r.counts().timers, 1, "Probe A: duplicate lpc keeps timer armed");
    r.ev("pointercancel", 1);
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
    assert.equal(r.click(1), true, "Probe A: genuine click must pass through");
    r.cancel.destroy();
  }
  // Probe A2: down(1)->lpc(1)->lpc(1)->up(1)->flush->click(1)
  {
    const r = trackedThrustRig();
    r.ev("pointerdown", 1);
    r.ev("lostpointercapture", 1);
    r.ev("lostpointercapture", 1);
    r.ev("pointerup", 1);
    assert.equal(r.counts().timers, 1, "Probe A2: up(1) arms fallback timer");
    r.flushTimers();
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
    assert.equal(r.click(1), true, "Probe A2: genuine click after flush must pass through");
    r.cancel.destroy();
  }
  // Probe F: dup secondary lpc(2)->cancel(2)->up(1)->click(1)->click(2)
  {
    const r = trackedThrustRig();
    r.ev("pointerdown", 1);
    r.ev("pointerdown", 2);
    r.ev("lostpointercapture", 2);
    r.ev("lostpointercapture", 2);
    r.ev("pointercancel", 2);
    r.ev("pointerup", 1);
    assert.equal(r.counts().timers, 1);
    assert.equal(r.click(1), false, "Probe F: trailing click(1) suppressed");
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
    assert.equal(r.click(2), true, "Probe F: genuine click(2) passes");
    r.cancel.destroy();
  }
});

test("oracle: lostPointers is bounded, expires on idle timer/TTL, retires same pointerId reuse, and drops stale awaitingClicks (R2 Probes B, B2, B3, B4, E)", () => {
  // Probe B: 5x lpc with swallowed ups -> bounded suppression (<=2) and armed timer
  {
    const r = trackedThrustRig();
    for (let i = 1; i <= 5; i++) {
      r.ev("pointerdown", i);
      r.ev("lostpointercapture", i);
    }
    assert.equal(r.counts().timers, 1, "Probe B: fallback timer must be armed");
    const passed = [1, 2, 3, 4, 5, 6].map(i => r.click(i));
    assert.deepEqual(passed, [false, false, true, true, true, true], "Probe B: lostPointers capped at 2");
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
    r.cancel.destroy();
  }
  // Probe B2: 3x lpc swallowed up -> normal tap(4) -> bounded suppression
  {
    const r = trackedThrustRig();
    for (let i = 1; i <= 3; i++) {
      r.ev("pointerdown", i);
      r.ev("lostpointercapture", i);
    }
    r.ev("pointerdown", 4);
    r.ev("pointerup", 4);
    assert.deepEqual([r.click(4), r.click(5), r.click(6), r.click(7)], [false, false, false, true], "Probe B2: bounded to 3");
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
    r.cancel.destroy();
  }
  // Probe B3: desktop mouse reusing pointerId=1 before prior up does not double-count suppressClicks
  {
    const r = trackedThrustRig();
    r.ev("pointerdown", 1);
    r.ev("lostpointercapture", 1);
    r.ev("pointerdown", 1);
    r.ev("pointerup", 1);
    assert.equal(r.click(1), false, "Probe B3: trailing click(1) suppressed");
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
    assert.equal(r.click(2), true, "Probe B3: genuine click(2) passes");
    r.cancel.destroy();
  }
  // Probe B4: lpc(1) -> fast tap(2) -> fast tap(3) drops stale awaitingClicks from tap(2)
  {
    const r = trackedThrustRig();
    r.ev("pointerdown", 1);
    r.ev("lostpointercapture", 1);
    r.ev("pointerdown", 2);
    r.ev("pointerup", 2);
    r.ev("pointerdown", 3);
    r.ev("pointerup", 3);
    assert.deepEqual([r.click(3), r.click(4), r.click(5)], [false, false, true], "Probe B4: stale awaitingClicks dropped");
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
    r.cancel.destroy();
  }
  // Probe E: down(1)->down(2)->up(1)->lpc(2) arms fallback timer and clears globals on flush
  {
    const r = trackedThrustRig();
    r.ev("pointerdown", 1);
    r.ev("pointerdown", 2);
    r.ev("pointerup", 1);
    r.ev("lostpointercapture", 2);
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 2, dl: 1, timers: 1 }, "Probe E: timer armed");
    r.flushTimers();
    assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 }, "Probe E: flush releases globals");
    r.cancel.destroy();
  }
  // TTL expiry when Date.now() advances past 400ms even if setTimeout was throttled
  {
    const origNow = Date.now;
    let now = 1000;
    Date.now = () => now;
    try {
      const r = trackedThrustRig();
      r.ev("pointerdown", 1);
      r.ev("lostpointercapture", 1);
      now += 401;
      r.ev("pointerdown", 2);
      r.ev("pointerup", 2);
      assert.equal(r.click(2), false, "TTL: trailing click(2) suppressed");
      assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 });
      assert.equal(r.click(3), true, "TTL: expired lpc(1) must not suppress click(3)");
      r.cancel.destroy();
    } finally {
      Date.now = origNow;
    }
  }
});

test("oracle: pointerdown early returns release global listeners and preserve uncaptured fallback clicks (R2 Probes C & D)", () => {
  const mkRig = (id, key) => {
    const pending = new Map();
    const win = trackedTarget({
      setTimeout(fn, ms) { pending.set(fn, ms); return fn; },
      clearTimeout(fn) { pending.delete(fn); },
    });
    const doc = trackedTarget({ defaultView: win, hidden: false });
    let shouldThrow = false;
    let mode = "hold";
    let isActive = true;
    const btn = Object.assign(new EventTarget(), {
      dataset: { key },
      isConnected: true,
      setPointerCapture() { if (shouldThrow) throw new Error("nope"); },
    });
    let clicks = 0;
    const cancel = installHold({ ownerDocument: doc, querySelectorAll: () => [btn] }, id, () => {}, () => isActive, { mode: () => mode });
    btn.addEventListener("click", () => { clicks++; });
    const ev = (type, pointerId = 1, detail = 1) =>
      btn.dispatchEvent(Object.assign(new Event(type, { cancelable: true }), { button: 0, pointerId, detail }));
    const click = (pointerId = 1) => {
      const before = clicks;
      ev("click", pointerId, 1);
      return clicks > before;
    };
    const counts = () => ({ wl: win.listenerCount("blur") + win.listenerCount("pagehide"), dl: doc.listenerCount("visibilitychange"), timers: pending.size });
    return {
      ev, click, counts, cancel,
      setMode: m => { mode = m; },
      setHidden: h => { doc.hidden = h; },
      setActive: a => { isActive = a; },
      setThrow: t => { shouldThrow = t; },
    };
  };

  // Probe C: all 6 variants across thrust and repeat release wl=0, dl=0, timers=0
  for (const [label, id, key, trigger] of [
    ["thrust mode->tap", "cave-copter", "x", r => r.setMode("tap")],
    ["thrust doc.hidden", "cave-copter", "x", r => r.setHidden(true)],
    ["thrust active->false", "cave-copter", "x", r => r.setActive(false)],
    ["thrust capture throws", "cave-copter", "x", r => r.setThrow(true)],
    ["repeat mode->tap", "prism-quay", "d", r => r.setMode("tap")],
    ["repeat capture throws", "prism-quay", "d", r => r.setThrow(true)],
  ]) {
    const r = mkRig(id, key);
    r.ev("pointerdown", 1);
    r.ev("lostpointercapture", 1);
    r.ev("pointerup", 1);
    trigger(r);
    r.ev("pointerdown", 2);
    assert.deepEqual(r.counts(), { wl: 0, dl: 0, timers: 0 }, `Probe C (${label})`);
    r.cancel.destroy();
  }

  // Probe D: lpc(1) -> throwing down(2) -> click(2) lets uncaptured fallback click pass
  {
    const r = mkRig("cave-copter", "x");
    r.ev("pointerdown", 1);
    r.ev("lostpointercapture", 1);
    r.setThrow(true);
    r.ev("pointerdown", 2);
    assert.deepEqual(r.counts(), { wl: 0, dl: 0, timers: 0 }, "Probe D: globals released");
    assert.equal(r.click(2), true, "Probe D: uncaptured fallback click(2) must pass");
    r.cancel.destroy();
  }
});

test("oracle: F18 22 newly added games are hold-capable while drift-salvage/faultline/loomdeep remain tap-only", () => {
  const added = [
    "berzerk-rooms", "bomber-arena", "centipede-trail", "defender-scroll", "night-ferryman",
    "volt-vault", "bellhop-peak", "pinwheel-pier", "crank-castle", "lemming-rescue",
    "lunar-lander", "tempest-tunnel", "snake-arena", "rogue-fov-dungeon", "sonar-hunt",
    "tide-merge", "territory", "light-trails",
    "tunnel-digger", "chomper-maze", "burrow", "colony",
  ];
  for (const id of added) {
    assert.equal(isHoldCapable(id), true, `${id} must be hold-capable`);
  }
  for (const tapOnly of ["drift-salvage", "faultline", "loomdeep"]) {
    assert.equal(isHoldCapable(tapOnly), false, `${tapOnly} must remain tap-only`);
  }

  function makeCustomPad(keys) {
    const pending = new Map();
    const win = Object.assign(new EventTarget(), {
      setTimeout(fn, delay) { pending.set(fn, delay); return fn; },
      clearTimeout(fn) { pending.delete(fn); },
    });
    const doc = Object.assign(new EventTarget(), { defaultView: win, hidden: false });
    const buttons = new Map(keys.map(key => [key, Object.assign(new EventTarget(), {
      dataset: { key }, isConnected: true, setPointerCapture() {},
    })]));
    const padEl = { ownerDocument: doc, querySelectorAll: () => [...buttons.values()] };
    const fire = (key, type, pointerId = 1) => {
      buttons.get(key).dispatchEvent(Object.assign(new Event(type), { button: 0, pointerId, detail: 1 }));
    };
    return { pad: padEl, buttons, pending, fire };
  }

  // Multi-char command keys (burrow/colony) repeat cleanly.
  const sent = [];
  const bRig = makeCustomPad(["walk-n", "dig-e", "reset"]);
  const cancelBurrow = installHold(bRig.pad, "burrow", k => sent.push(k), () => true, { mode: "hold" });
  bRig.fire("walk-n", "pointerdown", 1);
  assert.deepEqual(sent, ["walk-n"]);
  assert.equal(bRig.pending.size, 1, "multi-char burrow key must schedule hold repeat");
  cancelBurrow.destroy();
  assert.equal(bRig.pending.size, 0);

  // Territory uses 4-way cadence (320ms) and single lane for h/j/k/l.
  const tSent = [];
  const tRig = makeCustomPad(["h", "j", "k", "l"]);
  const cancelTerr = installHold(tRig.pad, "territory", k => tSent.push(k), () => true, { mode: "hold" });
  tRig.fire("j", "pointerdown", 1);
  tRig.fire("h", "pointerdown", 2);
  assert.equal(tRig.pending.size, 1, "territory j and h share single lane 1");
  assert.equal([...tRig.pending.values()][0], 320, "territory uses 4-way 320ms initial delay");
  cancelTerr.destroy();

  // Light-trails supports 4 independent simultaneous rider lanes (w, i, t, up).
  const ltSent = [];
  const ltRig = makeCustomPad(["w", "i", "t", "up"]);
  const cancelLt = installHold(ltRig.pad, "light-trails", k => ltSent.push(k), () => true, { mode: "hold" });
  ltRig.fire("w", "pointerdown", 1);
  ltRig.fire("i", "pointerdown", 2);
  ltRig.fire("t", "pointerdown", 3);
  ltRig.fire("up", "pointerdown", 4);
  assert.equal(ltRig.pending.size, 4, "light-trails must give all 4 riders independent lanes");
  cancelLt.destroy();
});

test("oracle: artillery-wind, elevator-dispatch, and orbit-arcade repeat directional keys while action keys and faultline/loomdeep/drift-salvage remain tap-only", () => {
  for (const id of ["artillery-wind", "elevator-dispatch", "orbit-arcade"]) {
    assert.equal(isHoldCapable(id), true, `${id} must be hold-capable`);
  }
  for (const tapOnly of ["faultline", "loomdeep", "drift-salvage"]) {
    assert.equal(isHoldCapable(tapOnly), false, `${tapOnly} must remain tap-only`);
  }

  function makeGamePad(id, keys) {
    const pending = new Map();
    const win = Object.assign(new EventTarget(), {
      setTimeout(fn, delay) { pending.set(fn, delay); return fn; },
      clearTimeout(fn) { pending.delete(fn); },
    });
    const doc = Object.assign(new EventTarget(), { defaultView: win, hidden: false });
    const buttons = Object.fromEntries(keys.map(key => [key, Object.assign(new EventTarget(), {
      dataset: { key }, isConnected: true, setPointerCapture() {},
    })]));
    const events = [];
    const controls = { ownerDocument: doc, querySelectorAll: () => Object.values(buttons) };
    const cancel = installHold(controls, id, key => events.push(key), () => true, { mode: "hold" });
    for (const [key, button] of Object.entries(buttons)) {
      button.addEventListener("click", () => events.push(key));
    }
    const pointer = (key, type, pointerId = 1, detail = 1) => {
      buttons[key].dispatchEvent(Object.assign(new Event(type), { button: 0, pointerId, detail }));
    };
    const fire = () => {
      const tasks = [...pending.keys()];
      pending.clear();
      for (const fn of tasks) fn();
    };
    return { events, buttons, pending, pointer, fire, cancel };
  }

  const cases = [
    { id: "artillery-wind", holdKeys: ["w", "a", "s", "d"], tapKeys: ["x"] },
    { id: "elevator-dispatch", holdKeys: ["w", "a", "s", "d"], tapKeys: ["n", "g", "e"] },
    { id: "orbit-arcade", holdKeys: ["w", "s"], tapKeys: ["x", "a", "d"] },
  ];

  for (const { id, holdKeys, tapKeys } of cases) {
    const rig = makeGamePad(id, [...holdKeys, ...tapKeys]);
    for (const key of holdKeys) {
      assert.equal(rig.buttons[key].dataset.hold, "", `${id}: directional key "${key}" must opt into hold`);
      const before = rig.events.length;
      rig.pointer(key, "pointerdown");
      assert.equal(rig.pending.size, 1, `${id}: holding "${key}" must schedule repeat timer`);
      rig.fire();
      rig.fire();
      rig.pointer(key, "pointerup");
      rig.pointer(key, "click");
      const emitted = rig.events.slice(before);
      assert.deepEqual(emitted, [key, key, key], `${id}: holding "${key}" must repeat cleanly and suppress trailing click`);
      assert.equal(rig.pending.size, 0, `${id}: releasing "${key}" must clear repeat timer`);
    }
    for (const key of tapKeys) {
      assert.equal(rig.buttons[key].dataset.hold, undefined, `${id}: non-directional/action key "${key}" must stay tap-only`);
      const before = rig.events.length;
      rig.pointer(key, "pointerdown");
      assert.equal(rig.pending.size, 0, `${id}: "${key}" must not schedule a repeat timer`);
      rig.fire();
      rig.pointer(key, "pointerup");
      rig.pointer(key, "click");
      assert.deepEqual(rig.events.slice(before), [key], `${id}: "${key}" must fire once on click only`);
    }
    rig.cancel.destroy();
  }
});

test("oracle: repeat buttons release global listeners after pointerup without click and suppress multi-pointer preemption & same-button trailing clicks (Probes A, B, C)", () => {
  function makeTrackedPad(id, keys) {
    const pending = new Map();
    const win = trackedTarget({
      setTimeout(fn, delay) { pending.set(fn, delay); return fn; },
      clearTimeout(fn) { pending.delete(fn); },
    });
    const doc = trackedTarget({ defaultView: win, hidden: false });
    const buttons = Object.fromEntries(keys.map(key => [key, Object.assign(new EventTarget(), {
      dataset: { key }, isConnected: true, setPointerCapture() {},
    })]));
    const emitted = [];
    const controls = { ownerDocument: doc, querySelectorAll: () => Object.values(buttons) };
    const cancel = installHold(controls, id, key => emitted.push({ src: "send", k: key }), () => true, { mode: "hold" });
    for (const [key, button] of Object.entries(buttons)) {
      button.addEventListener("click", () => emitted.push({ src: "click", k: key }));
    }
    const ev = (key, type, pointerId = 1, detail = 1) => {
      buttons[key].dispatchEvent(Object.assign(new Event(type, { cancelable: true }), { button: 0, pointerId, detail }));
    };
    const flush = () => {
      const fns = [...pending.keys()];
      pending.clear();
      for (const fn of fns) fn();
    };
    const globals = () => ({
      wl: win.listenerCount("blur") + win.listenerCount("pagehide"),
      dl: doc.listenerCount("visibilitychange"),
      timers: pending.size,
    });
    return { buttons, emitted, pending, ev, flush, globals, cancel };
  }

  for (const id of ["artillery-wind", "elevator-dispatch", "orbit-arcade"]) {
    // Probe A: touch pointerdown(1) -> pointerup(1) WITHOUT trailing click arms
    // 400ms click-clear fallback, releases all 3 global listeners after flush,
    // and lets subsequent genuine detail=1 clicks pass through.
    {
      const r = makeTrackedPad(id, ["w", "s"]);
      r.ev("w", "pointerdown", 1);
      assert.deepEqual(r.globals(), { wl: 2, dl: 1, timers: 1 }, `${id} Probe A: held repeat timer + globals`);
      r.ev("w", "pointerup", 1);
      assert.deepEqual(r.globals(), { wl: 2, dl: 1, timers: 1 }, `${id} Probe A: pointerup must arm fallback click-clear timer`);
      r.flush();
      assert.deepEqual(r.globals(), { wl: 0, dl: 0, timers: 0 }, `${id} Probe A: flush must release all timers and global listeners`);
      const before = r.emitted.length;
      r.ev("w", "click", 99, 1);
      assert.deepEqual(r.emitted.slice(before), [{ src: "click", k: "w" }], `${id} Probe A: subsequent genuine click must pass through`);
      assert.deepEqual(r.globals(), { wl: 0, dl: 0, timers: 0 });
      r.cancel.destroy();
    }

    // Probe B1: cross-button preemption w(p1) -> s(p2) -> pointerup(w, p1) + click(w, 1)
    // must suppress w's trailing click while s stays held & repeating, then clean up completely.
    {
      const r = makeTrackedPad(id, ["w", "s"]);
      r.ev("w", "pointerdown", 1);
      r.ev("s", "pointerdown", 2);
      assert.equal(r.buttons.w.dataset.held, undefined, `${id} Probe B1: w must not stay held after preemption`);
      assert.equal(r.buttons.s.dataset.held, "", `${id} Probe B1: s must become held`);
      assert.equal(r.pending.size, 1, `${id} Probe B1: only s repeat timer armed while p1 is still physically down on w`);
      r.ev("w", "pointerup", 1);
      r.ev("w", "click", 1, 1);
      assert.deepEqual(
        r.emitted.filter(e => e.src === "click"),
        [],
        `${id} Probe B1: preempted w trailing click must NOT leak through`,
      );
      r.flush();
      assert.deepEqual(r.emitted, [
        { src: "send", k: "w" },
        { src: "send", k: "s" },
        { src: "send", k: "s" },
      ], `${id} Probe B1: only s repeats while held`);
      r.ev("s", "pointerup", 2);
      r.flush();
      assert.deepEqual(r.globals(), { wl: 0, dl: 0, timers: 0 }, `${id} Probe B1: zero leaks after s releases + flush`);
      const before = r.emitted.length;
      r.ev("w", "click", 10, 1);
      r.ev("s", "click", 11, 1);
      assert.deepEqual(r.emitted.slice(before), [
        { src: "click", k: "w" },
        { src: "click", k: "s" },
      ], `${id} Probe B1: subsequent genuine clicks on w and s pass through`);
      r.cancel.destroy();
    }

    // Probe B2: cross-button preemption where preempted w(p1) gets pointerup (no click),
    // pointercancel, pointerleave, or lostpointercapture leaves zero leaked listeners/timers.
    for (const endType of ["pointerup", "pointercancel", "pointerleave", "lostpointercapture"]) {
      const r = makeTrackedPad(id, ["w", "s"]);
      r.ev("w", "pointerdown", 1);
      r.ev("s", "pointerdown", 2);
      r.ev("w", endType, 1);
      r.ev("s", "pointerup", 2);
      r.flush();
      assert.deepEqual(r.globals(), { wl: 0, dl: 0, timers: 0 }, `${id} Probe B2 (${endType}): zero leaks after flush`);
      const before = r.emitted.length;
      r.ev("w", "click", 20, 1);
      r.ev("s", "click", 21, 1);
      assert.deepEqual(r.emitted.slice(before), [
        { src: "click", k: "w" },
        { src: "click", k: "s" },
      ], `${id} Probe B2 (${endType}): subsequent genuine clicks pass through`);
      r.cancel.destroy();
    }

    // Probe C: same-button multi-pointer contention w(p1) -> w(p2) suppresses BOTH
    // trailing compatibility clicks (in both release orders and touch no-click flush),
    // leaves zero timers/globals, and allows a subsequent genuine detail=1 click.
    {
      // Order 1: up(1)+click(1) -> up(2)+click(2)
      const r1 = makeTrackedPad(id, ["w", "s"]);
      r1.ev("w", "pointerdown", 1);
      r1.ev("w", "pointerdown", 2);
      r1.ev("w", "pointerup", 1);
      r1.ev("w", "click", 1, 1);
      assert.equal(r1.buttons.w.dataset.held, "", `${id} Probe C1: w stays held by p2 after p1 lifts`);
      r1.ev("w", "pointerup", 2);
      r1.ev("w", "click", 2, 1);
      assert.equal(r1.buttons.w.dataset.held, undefined, `${id} Probe C1: w clears held when p2 lifts`);
      assert.deepEqual(r1.emitted.filter(e => e.src === "click"), [], `${id} Probe C1: both trailing clicks suppressed`);
      assert.deepEqual(r1.globals(), { wl: 0, dl: 0, timers: 0 }, `${id} Probe C1: zero timers/globals after both clicks`);
      const before1 = r1.emitted.length;
      r1.ev("w", "click", 3, 1);
      assert.deepEqual(r1.emitted.slice(before1), [{ src: "click", k: "w" }], `${id} Probe C1: next genuine click passes`);
      r1.cancel.destroy();

      // Order 2: up(2)+click(2) -> up(1)+click(1)
      const r2 = makeTrackedPad(id, ["w", "s"]);
      r2.ev("w", "pointerdown", 1);
      r2.ev("w", "pointerdown", 2);
      r2.ev("w", "pointerup", 2);
      assert.equal(r2.buttons.w.dataset.held, undefined, `${id} Probe C2: active pointer p2 release clears held`);
      r2.ev("w", "click", 2, 1);
      r2.ev("w", "pointerup", 1);
      r2.ev("w", "click", 1, 1);
      assert.deepEqual(r2.emitted.filter(e => e.src === "click"), [], `${id} Probe C2: both trailing clicks suppressed`);
      assert.deepEqual(r2.globals(), { wl: 0, dl: 0, timers: 0 }, `${id} Probe C2: zero timers/globals after both clicks`);
      const before2 = r2.emitted.length;
      r2.ev("w", "click", 3, 1);
      assert.deepEqual(r2.emitted.slice(before2), [{ src: "click", k: "w" }], `${id} Probe C2: next genuine click passes`);
      r2.cancel.destroy();

      // Order 3: touch no-click up(1) -> up(2) -> flush
      const r3 = makeTrackedPad(id, ["w", "s"]);
      r3.ev("w", "pointerdown", 1);
      r3.ev("w", "pointerdown", 2);
      r3.ev("w", "pointerup", 1);
      r3.ev("w", "pointerup", 2);
      assert.deepEqual(r3.globals(), { wl: 2, dl: 1, timers: 1 }, `${id} Probe C3: fallback timer armed once both pointers lift`);
      r3.flush();
      assert.deepEqual(r3.globals(), { wl: 0, dl: 0, timers: 0 }, `${id} Probe C3: flush releases timers and globals`);
      const before3 = r3.emitted.length;
      r3.ev("w", "click", 3, 1);
      assert.deepEqual(r3.emitted.slice(before3), [{ src: "click", k: "w" }], `${id} Probe C3: next genuine click passes`);
      r3.cancel.destroy();
    }
  }
});

test("oracle: click while lostPointer and another activePointer coexist evicts lostPointer without stealing active suppression (Defect 1 Paths 1-4)", () => {
  // Oracle: when p1 loses capture while p2 is held and p1's click arrives,
  // p1 MUST be popped from lostPointers so no subsequent cancel/leave, TTL
  // expiry, lostpointercapture flood, or pointerId reuse decrements p2's budget.
  const games = [
    ["artillery-wind", "w"],
    ["elevator-dispatch", "w"],
    ["orbit-arcade", "w"],
    ["cave-copter", "x"],
  ];

  for (const [id, key] of games) {
    // Path 1: down(1) -> down(2) -> lost(1) -> click(1) -> cancel(1)/leave(1) -> up(2) + click(2)
    for (const drop of ["pointercancel", "pointerleave"]) {
      const r = trackedThrustRig(id, key);
      r.ev("pointerdown", 1);
      r.ev("pointerdown", 2);
      r.ev("lostpointercapture", 1);
      assert.equal(r.click(1, 1), false, `${id} Path 1 (${drop}): p1 trailing click must be suppressed`);
      r.ev(drop, 1);
      r.ev("pointerup", 2);
      assert.equal(r.click(2, 1), false, `${id} Path 1 (${drop}): p2 trailing click must NOT leak`);
      assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 }, `${id} Path 1 (${drop}): zero leaks`);
      assert.equal(r.click(99, 1), true, `${id} Path 1 (${drop}): subsequent genuine click passes`);
      r.cancel.destroy();
    }

    // Path 2: down(1) -> down(2) -> lost(1) -> click(1) -> advance Date.now 500ms -> down(3) -> up(2)+click(2) -> up(3)+click(3)
    {
      const realNow = Date.now;
      let now = 10_000;
      Date.now = () => now;
      try {
        const r = trackedThrustRig(id, key);
        r.ev("pointerdown", 1);
        r.ev("pointerdown", 2);
        r.ev("lostpointercapture", 1);
        assert.equal(r.click(1, 1), false, `${id} Path 2: p1 click suppressed`);
        now += 500;
        r.ev("pointerdown", 3);
        r.ev("pointerup", 2);
        assert.equal(r.click(2, 1), false, `${id} Path 2: p2 trailing click must NOT leak`);
        r.ev("pointerup", 3);
        assert.equal(r.click(3, 1), false, `${id} Path 2: p3 trailing click must NOT leak`);
        assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 }, `${id} Path 2: zero leaks`);
        assert.equal(r.click(99, 1), true, `${id} Path 2: subsequent genuine click passes`);
        r.cancel.destroy();
      } finally {
        Date.now = realNow;
      }
    }

    // Path 3: down(1) -> down(2) -> lost(1) -> click(1) -> down(3)+lost(3) -> down(4)+lost(4) -> up(2)+click(2)
    {
      const r = trackedThrustRig(id, key);
      r.ev("pointerdown", 1);
      r.ev("pointerdown", 2);
      r.ev("lostpointercapture", 1);
      assert.equal(r.click(1, 1), false, `${id} Path 3: p1 click suppressed`);
      r.ev("pointerdown", 3);
      r.ev("lostpointercapture", 3);
      r.ev("pointerdown", 4);
      r.ev("lostpointercapture", 4);
      r.ev("pointerup", 2);
      assert.equal(r.click(2, 1), false, `${id} Path 3: p2 trailing click must NOT leak`);
      r.ev("pointerup", 3);
      assert.equal(r.click(3, 1), false, `${id} Path 3: p3 trailing click must NOT leak`);
      r.ev("pointerup", 4);
      assert.equal(r.click(4, 1), false, `${id} Path 3: p4 trailing click must NOT leak`);
      assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 }, `${id} Path 3: zero leaks`);
      assert.equal(r.click(99, 1), true, `${id} Path 3: subsequent genuine click passes`);
      r.cancel.destroy();
    }

    // Path 4: down(1) -> down(2) -> lost(1) -> click(1) -> down(1) (reuse) -> up(1)+click(1) -> up(2)+click(2)
    {
      const r = trackedThrustRig(id, key);
      r.ev("pointerdown", 1);
      r.ev("pointerdown", 2);
      r.ev("lostpointercapture", 1);
      assert.equal(r.click(1, 1), false, `${id} Path 4: p1 click suppressed`);
      r.ev("pointerdown", 1);
      r.ev("pointerup", 1);
      assert.equal(r.click(1, 1), false, `${id} Path 4: reused p1 trailing click must NOT leak`);
      r.ev("pointerup", 2);
      assert.equal(r.click(2, 1), false, `${id} Path 4: p2 trailing click must NOT leak`);
      assert.deepEqual({ wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers }, { wl: 0, dl: 0, timers: 0 }, `${id} Path 4: zero leaks`);
      assert.equal(r.click(99, 1), true, `${id} Path 4: subsequent genuine click passes`);
      r.cancel.destroy();
    }
  }
});

test("oracle: expired lostPointers are evicted on handleRelease and click without keeping stale timers or swallowing genuine clicks (Defect 2 Variants A, B, C)", () => {
  // Oracle: once a lostPointers entry passes the 400ms LOST_TTL_MS during a
  // multi-second hold, ending the active pointer via cancel/leave/up+click or
  // receiving a click evicts the expired entry immediately, leaving 0 timers,
  // 0 global listeners, and letting subsequent genuine detail=1 clicks pass.
  const games = [
    ["artillery-wind", "w"],
    ["elevator-dispatch", "w"],
    ["orbit-arcade", "w"],
    ["cave-copter", "x"],
  ];

  const realNow = Date.now;
  let now = 0;
  Date.now = () => now;
  try {
    for (const [id, key] of games) {
      // Variant A: t=0 down(1)+lost(1); t=100 down(2); t=5100 pointercancel(2)/pointerleave(2)
      for (const drop of ["pointercancel", "pointerleave"]) {
        now = 0;
        const r = trackedThrustRig(id, key);
        r.ev("pointerdown", 1);
        r.ev("lostpointercapture", 1);
        now = 100;
        r.ev("pointerdown", 2);
        now = 5100;
        r.ev(drop, 2);
        assert.deepEqual(
          { wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant A (${drop}): must immediately release globals and timers`,
        );
        assert.equal(r.click(99, 1), true, `${id} Variant A (${drop}): next genuine click must pass through`);
        r.cancel.destroy();
      }

      // Variant B: t=0 down(1)+lost(1); t=100 down(2); t=5100 pointerup(2) + click(2, detail=1)
      {
        now = 0;
        const r = trackedThrustRig(id, key);
        r.ev("pointerdown", 1);
        r.ev("lostpointercapture", 1);
        now = 100;
        r.ev("pointerdown", 2);
        now = 5100;
        r.ev("pointerup", 2);
        assert.equal(r.click(2, 1), false, `${id} Variant B: p2 trailing click suppressed`);
        assert.deepEqual(
          { wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant B: must immediately release globals and timers after p2 click`,
        );
        assert.equal(r.click(99, 1), true, `${id} Variant B: next genuine click must pass through`);
        r.cancel.destroy();
      }

      // Variant C: t=0 down(1)+lost(1); t=100 down(2); t=5100 pointerup(2) (no click), t=5150 click(detail=1)
      {
        now = 0;
        const r = trackedThrustRig(id, key);
        r.ev("pointerdown", 1);
        r.ev("lostpointercapture", 1);
        now = 100;
        r.ev("pointerdown", 2);
        now = 5100;
        r.ev("pointerup", 2);
        now = 5150;
        assert.equal(r.click(2, 1), false, `${id} Variant C: p2 trailing click suppressed`);
        assert.deepEqual(
          { wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant C: zero globals/timers after p2 click`,
        );
        assert.equal(r.click(99, 1), true, `${id} Variant C: next genuine click must pass through`);
        r.cancel.destroy();
      }

      // Variant C2: p1 expires BETWEEN pointerup(2) (t=350) and click(2) (t=450)
      {
        now = 0;
        const r = trackedThrustRig(id, key);
        r.ev("pointerdown", 1);
        r.ev("lostpointercapture", 1);
        now = 100;
        r.ev("pointerdown", 2);
        now = 350;
        r.ev("pointerup", 2);
        now = 450;
        assert.equal(r.click(2, 1), false, `${id} Variant C2: p2 trailing click suppressed while expired p1 evicted`);
        assert.deepEqual(
          { wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant C2: zero globals/timers immediately after click evicts expired p1`,
        );
        assert.equal(r.click(99, 1), true, `${id} Variant C2: next genuine click must pass through`);
        r.cancel.destroy();
      }

      // Variant C3: p1 expires before fallback timer fires, and genuine click arrives at t=500
      {
        now = 0;
        const r = trackedThrustRig(id, key);
        r.ev("pointerdown", 1);
        r.ev("lostpointercapture", 1);
        now = 500;
        assert.equal(r.click(99, 1), true, `${id} Variant C3: expired p1 evicted on click so genuine click passes through`);
        assert.deepEqual(
          { wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant C3: expired p1 eviction releases stale timer and global listeners`,
        );
        r.cancel.destroy();
      }
    }
  } finally {
    Date.now = realNow;
  }
});

test("oracle: awaitingClicks enforces 400ms TTL, cap <= 2, lostAt preservation, and clock regression across repeatSet and thrustKeys (Variants A-E)", () => {
  // Oracle: awaitingClicks MUST be timestamped and bounded (<= 2) with the same
  // 400ms TTL and backward-clock eviction as lostPointers, and lostpointercapture
  // -> pointerup MUST preserve the original lostAt timestamp so TTL cannot reset.
  const games = [
    ["artillery-wind", "w"],
    ["elevator-dispatch", "w"],
    ["orbit-arcade", "w"],
    ["cave-copter", "x"],
  ];

  const realNow = Date.now;
  let now = 0;
  Date.now = () => now;
  try {
    for (const [id, key] of games) {
      // Variant A: down(1) -> down(2) -> up(1) (touch no-click at t=100) -> cancel(2)/leave(2) at t=5100
      for (const drop of ["pointercancel", "pointerleave"]) {
        now = 0;
        const r = trackedThrustRig(id, key);
        r.ev("pointerdown", 1);
        now = 50;
        r.ev("pointerdown", 2);
        now = 100;
        r.ev("pointerup", 1);
        now = 5100;
        r.ev(drop, 2);
        assert.deepEqual(
          { wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant A (${drop}): expired awaitingClicks evicted with 0 globals/timers`,
        );
        assert.equal(r.click(99, 1), true, `${id} Variant A (${drop}): next genuine click passes`);
        r.cancel.destroy();
      }

      // Variant B: down(1) -> down(2) -> up(1) (t=100) -> up(2)+click(2) at t=5100
      {
        now = 0;
        const r = trackedThrustRig(id, key);
        r.ev("pointerdown", 1);
        now = 50;
        r.ev("pointerdown", 2);
        now = 100;
        r.ev("pointerup", 1);
        now = 5100;
        r.ev("pointerup", 2);
        assert.equal(r.click(2, 1), false, `${id} Variant B: p2 trailing click suppressed`);
        assert.deepEqual(
          { wl: r.counts().wl, dl: r.counts().dl, timers: r.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant B: stale p1 evicted so 0 globals/timers after p2 click`,
        );
        assert.equal(r.click(99, 1), true, `${id} Variant B: next genuine click passes`);
        r.cancel.destroy();
      }

      // Variant C: Hold p2 while 5 secondary touch taps happen within <400ms:
      // (1) before expiry cap <= 2 holds; (2) after t=6000 cancel(2) swallows 0 clicks.
      {
        // C-cap: before expiry (all within <400ms), cap <= 2 enforces at most 2 suppressed clicks
        now = 0;
        const rCap = trackedThrustRig(id, key);
        rCap.ev("pointerdown", 2);
        for (let i = 0; i < 5; i++) {
          now = 20 + i * 20;
          rCap.ev("pointerdown", 10 + i);
          now = 30 + i * 20;
          rCap.ev("pointerup", 10 + i);
        }
        now = 200;
        rCap.ev("pointercancel", 2);
        let swallowed = 0;
        for (let c = 0; c < 6; c++) {
          if (!rCap.click(100 + c, 1)) swallowed++;
        }
        assert.equal(swallowed, 2, `${id} Variant C (cap): awaitingClicks must be capped at 2 before TTL`);
        assert.deepEqual(
          { wl: rCap.counts().wl, dl: rCap.counts().dl, timers: rCap.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant C (cap): 0 globals/timers once capped clicks drain`,
        );
        rCap.cancel.destroy();

        // C-ttl: after t=6000 cancel(2), 0 clicks swallowed, 0 globals, 0 timers
        now = 0;
        const rTtl = trackedThrustRig(id, key);
        rTtl.ev("pointerdown", 2);
        for (let i = 0; i < 5; i++) {
          now = 20 + i * 20;
          rTtl.ev("pointerdown", 10 + i);
          now = 30 + i * 20;
          rTtl.ev("pointerup", 10 + i);
        }
        now = 6000;
        rTtl.ev("pointercancel", 2);
        assert.deepEqual(
          { wl: rTtl.counts().wl, dl: rTtl.counts().dl, timers: rTtl.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant C (TTL): 0 globals/timers after 6s cancel(2)`,
        );
        assert.equal(rTtl.click(200, 1), true, `${id} Variant C (TTL): 0 genuine clicks swallowed after 6s`);
        rTtl.cancel.destroy();
      }

      // Variant D: t=0 down(1)+lost(1) -> t=100 down(2) -> t=150 up(1) preserves lostAt=0
      {
        // D-399: at t=399, lostAt=0 is still <400ms old
        now = 0;
        const r399 = trackedThrustRig(id, key);
        r399.ev("pointerdown", 1);
        r399.ev("lostpointercapture", 1);
        now = 100;
        r399.ev("pointerdown", 2);
        now = 150;
        r399.ev("pointerup", 1);
        now = 399;
        r399.ev("pointercancel", 2);
        assert.equal(r399.counts().timers, 1, `${id} Variant D (t=399): lostAt=0 still live at 399ms`);
        assert.equal(r399.click(1, 1), false, `${id} Variant D (t=399): trailing click still suppressed at 399ms`);
        assert.deepEqual(
          { wl: r399.counts().wl, dl: r399.counts().dl, timers: r399.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant D (t=399): clean after trailing click`,
        );
        r399.cancel.destroy();

        // D-400: at t=400 (NOT t=550!), lostAt=0 expires proving pointerup preserved lostAt
        now = 0;
        const r400 = trackedThrustRig(id, key);
        r400.ev("pointerdown", 1);
        r400.ev("lostpointercapture", 1);
        now = 100;
        r400.ev("pointerdown", 2);
        now = 150;
        r400.ev("pointerup", 1);
        now = 400;
        r400.ev("pointercancel", 2);
        assert.deepEqual(
          { wl: r400.counts().wl, dl: r400.counts().dl, timers: r400.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant D (t=400): preserved lostAt=0 expires at exact 400ms`,
        );
        assert.equal(r400.click(99, 1), true, `${id} Variant D (t=400): genuine click passes at t=400`);
        r400.cancel.destroy();

        // D-5100: long hold until t=5100
        now = 0;
        const r5100 = trackedThrustRig(id, key);
        r5100.ev("pointerdown", 1);
        r5100.ev("lostpointercapture", 1);
        now = 100;
        r5100.ev("pointerdown", 2);
        now = 150;
        r5100.ev("pointerup", 1);
        now = 5100;
        r5100.ev("pointercancel", 2);
        assert.deepEqual(
          { wl: r5100.counts().wl, dl: r5100.counts().dl, timers: r5100.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant D (t=5100): 0 globals/timers on cancel(2)`,
        );
        assert.equal(r5100.click(99, 1), true, `${id} Variant D (t=5100): genuine click passes`);
        r5100.cancel.destroy();

        // D-sort: inserting older lostAt=0 into full awaitingClicks=[100,150] evicts oldest (0), keeping 100 & 150
        now = 0;
        const rSort = trackedThrustRig(id, key);
        rSort.ev("pointerdown", 1);
        rSort.ev("lostpointercapture", 1);
        now = 50;
        rSort.ev("pointerdown", 4);
        now = 100;
        rSort.ev("pointerdown", 2);
        rSort.ev("pointerup", 2);
        now = 150;
        rSort.ev("pointerdown", 3);
        rSort.ev("pointerup", 3);
        now = 200;
        rSort.ev("pointerup", 1); // lostAt=0 pushed, sorted to [0,100,150], oldest 0 evicted -> [100,150]
        now = 450; // 450 - 0 >= 400 (expired if kept), but 450 - 100 = 350 < 400 and 450 - 150 = 300 < 400
        rSort.ev("pointercancel", 4);
        assert.equal(rSort.click(2, 1), false, `${id} Variant D (sort): kept 100ms awaiting click suppressed at t=450`);
        assert.equal(rSort.click(3, 1), false, `${id} Variant D (sort): kept 150ms awaiting click suppressed at t=450`);
        assert.deepEqual(
          { wl: rSort.counts().wl, dl: rSort.counts().dl, timers: rSort.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant D (sort): 0 globals/timers after draining kept clicks`,
        );
        assert.equal(rSort.click(99, 1), true, `${id} Variant D (sort): 3rd click passes`);
        rSort.cancel.destroy();
      }

      // Variant E: t=0 down(1)+up(1) -> t=500 (before fallback timer fires) genuine click passes & clears timer+globals
      {
        now = 0;
        const rE = trackedThrustRig(id, key);
        rE.ev("pointerdown", 1);
        rE.ev("pointerup", 1);
        assert.equal(rE.counts().timers, 1, `${id} Variant E: fallback timer armed after pointerup`);
        now = 500;
        assert.equal(rE.click(99, 1), true, `${id} Variant E: genuine click passes at t=500 before timer fires`);
        assert.deepEqual(
          { wl: rE.counts().wl, dl: rE.counts().dl, timers: rE.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant E: stale timer and all 3 global listeners cleared immediately`,
        );
        rE.cancel.destroy();

        // Also detail=0 (keyboard) click at t=500 clears stale timer & globals
        now = 0;
        const rE0 = trackedThrustRig(id, key);
        rE0.ev("pointerdown", 1);
        rE0.ev("pointerup", 1);
        now = 500;
        assert.equal(rE0.click(99, 0), true, `${id} Variant E (detail=0): keyboard click passes at t=500`);
        assert.deepEqual(
          { wl: rE0.counts().wl, dl: rE0.counts().dl, timers: rE0.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Variant E (detail=0): stale timer and global listeners cleared`,
        );
        rE0.cancel.destroy();
      }

      // Backward clock regression on awaitingClicks (full + partial)
      {
        // Full backward jump: t=1000 down(1)+up(1) -> t=950 genuine click passes & clears timer+globals
        now = 1000;
        const rBack = trackedThrustRig(id, key);
        rBack.ev("pointerdown", 1);
        rBack.ev("pointerup", 1);
        now = 950;
        assert.equal(rBack.click(99, 1), true, `${id} Clock regression (full): regressed awaitingClick evicted so click passes`);
        assert.deepEqual(
          { wl: rBack.counts().wl, dl: rBack.counts().dl, timers: rBack.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Clock regression (full): stale timer and global listeners cleared`,
        );
        rBack.cancel.destroy();

        // Partial backward jump strictly between two awaitingClicks timestamps [10000, 10200]
        now = 10_000;
        const rPart = trackedThrustRig(id, key);
        rPart.ev("pointerdown", 2);
        rPart.ev("pointerdown", 1);
        rPart.ev("pointerup", 1); // awaiting = [10000]
        now = 10_200;
        rPart.ev("pointerdown", 3);
        rPart.ev("pointerup", 3); // awaiting = [10000, 10200]
        now = 10_100; // regresses past 10200 only; 10000 remains valid (100ms old)
        rPart.ev("pointercancel", 2);
        assert.equal(rPart.click(1, 1), false, `${id} Clock regression (partial): non-regressed 10000 entry still suppresses 1 click`);
        assert.deepEqual(
          { wl: rPart.counts().wl, dl: rPart.counts().dl, timers: rPart.counts().timers },
          { wl: 0, dl: 0, timers: 0 },
          `${id} Clock regression (partial): regressed 10200 evicted so 0 globals/timers remain`,
        );
        assert.equal(rPart.click(99, 1), true, `${id} Clock regression (partial): next genuine click passes`);
        rPart.cancel.destroy();
      }
    }
  } finally {
    Date.now = realNow;
  }
});

test("MBT oracle: clock-stepping pointer suppression enforces TTL, cap <= 2, lostAt preservation, and conservation across forward and backward Date.now jumps", () => {
  // Oracle: under arbitrary forward (0..600ms) and backward (-200..-1ms) Date.now
  // steps interleaved with multi-pointer down/up/cancel/leave/lost/click/flush/blur,
  // both lostPointers and awaitingClicks stay <= 2, preserve lostAt across lost->up,
  // obey the conservation invariant at every step, and leak 0 timers/globals when idle.
  let seed = 0x51a7e400;
  const nextInt = n => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed % n;
  };
  const ops = [
    ["pointerdown", 1], ["pointerdown", 2], ["pointerdown", 3], ["down_throw", 1],
    ["pointerup", 1], ["pointerup", 2], ["pointerup", 3],
    ["pointercancel", 1], ["pointercancel", 2], ["pointercancel", 3],
    ["lostpointercapture", 1], ["lostpointercapture", 2], ["lostpointercapture", 3],
    ["pointerleave", 1], ["pointerleave", 2],
    ["click", 1], ["click", 0], ["flush", 0], ["blur", 0],
  ];

  const realNow = Date.now;
  let now = 50_000;
  Date.now = () => now;
  try {
    for (const [id, key] of [["artillery-wind", "w"], ["cave-copter", "x"]]) {
      const isThrust = id === "cave-copter";
      for (let trial = 0; trial < 100; trial++) {
        now = 50_000;
        const pending = new Map();
        const win = trackedTarget({
          setTimeout(fn, delay) { pending.set(fn, delay); return fn; },
          clearTimeout(fn) { pending.delete(fn); },
        });
        const doc = trackedTarget({ defaultView: win, hidden: false });
        const btn = Object.assign(new EventTarget(), { dataset: { key }, isConnected: true, setPointerCapture() {} });
        let throwCapture = false;
        btn.setPointerCapture = () => { if (throwCapture) throw new Error("capture failed"); };
        let clicksPassed = 0;
        const cancel = installHold(
          { ownerDocument: doc, querySelectorAll: () => [btn] },
          id,
          () => {},
          () => true,
          { mode: "hold" },
        );
        btn.addEventListener("click", () => { clicksPassed++; });

        let modelPtr = null, modelClicks = 0, modelSuppress = 0;
        const modelActive = new Set();
        const modelLost = new Map();
        const modelAwaiting = [];
        const modelClearAll = () => {
          modelActive.clear();
          modelLost.clear();
          modelAwaiting.length = 0;
          modelSuppress = 0;
        };
        const modelEvict = (t) => {
          for (const [pid, ts] of modelLost) {
            if (t - ts >= 400 || t < ts) {
              modelLost.delete(pid);
              if (modelSuppress > 0) modelSuppress--;
            }
          }
          let write = 0;
          for (let i = 0; i < modelAwaiting.length; i++) {
            const ts = modelAwaiting[i];
            if (t - ts >= 400 || t < ts) {
              if (modelSuppress > 0) modelSuppress--;
            } else {
              modelAwaiting[write++] = ts;
            }
          }
          modelAwaiting.length = write;
        };
        const modelAddLost = (pid, t) => {
          modelEvict(t);
          if (modelLost.has(pid)) return;
          if (modelActive.size + modelLost.size + modelAwaiting.length >= modelSuppress) return;
          modelLost.set(pid, t);
          while (modelLost.size > 2) {
            const oldest = modelLost.keys().next().value;
            modelLost.delete(oldest);
            if (modelSuppress > 0) modelSuppress--;
          }
        };
        const modelAddAwaiting = (ts, t) => {
          modelEvict(t);
          if (modelActive.size + modelLost.size + modelAwaiting.length >= modelSuppress) return;
          if (t - ts >= 400 || t < ts) {
            if (modelSuppress > 0) modelSuppress--;
            return;
          }
          modelAwaiting.push(ts);
          modelAwaiting.sort((a, b) => a - b);
          while (modelAwaiting.length > 2) {
            modelAwaiting.shift();
            if (modelSuppress > 0) modelSuppress--;
          }
        };

        for (let s = 0; s < 40; s++) {
          // 15% backward jump (-200..-1ms), 85% forward step (0..600ms)
          now += nextInt(100) < 15 ? -(1 + nextInt(200)) : nextInt(601);
          const [op, pid] = ops[nextInt(ops.length)];
          if (op === "flush") {
            const fns = [...pending.keys()];
            pending.clear();
            for (const fn of fns) fn();
            if (modelPtr === null && modelActive.size === 0) modelClearAll();
          } else if (op === "blur") {
            win.dispatchEvent(new Event("blur"));
            modelPtr = null;
            modelClearAll();
          } else if (op === "pointerdown" || op === "down_throw") {
            throwCapture = op === "down_throw";
            btn.dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: pid }));
            throwCapture = false;
            const keepingActive = modelPtr !== null;
            modelEvict(now);
            if (!keepingActive && !(modelActive.size > 0 || modelLost.size > 0)) modelClearAll();
            if (op === "down_throw") {
              if (!keepingActive && modelActive.size === 0) modelClearAll();
            } else {
              if (modelLost.has(pid)) {
                modelLost.delete(pid);
                if (modelSuppress > 0) modelSuppress--;
              }
              if (modelActive.size === 0 && modelAwaiting.length > 0) {
                modelSuppress = Math.min(modelSuppress, modelLost.size);
                modelAwaiting.length = 0;
              }
              if (!modelActive.has(pid)) {
                modelActive.add(pid);
                modelSuppress++;
              }
              if (!isThrust || modelPtr === null) modelPtr = pid;
            }
          } else if (op === "click") {
            btn.dispatchEvent(Object.assign(new Event("click", { cancelable: true }), { button: 0, detail: pid }));
            modelEvict(now);
            if (modelSuppress > 0 && pid > 0) {
              modelSuppress--;
              if (modelAwaiting.length > 0) modelAwaiting.shift();
              else if (modelLost.size > 0 && modelActive.size + modelLost.size > modelSuppress) {
                const oldest = modelLost.keys().next().value;
                modelLost.delete(oldest);
              }
            } else {
              modelClicks++;
            }
          } else {
            btn.dispatchEvent(Object.assign(new Event(op, { cancelable: true }), { button: 0, pointerId: pid }));
            modelEvict(now);
            const clear = op === "pointercancel" || op === "pointerleave";
            if (pid === modelPtr) {
              if (clear) {
                modelActive.delete(pid);
                modelLost.delete(pid);
                if (modelSuppress > modelActive.size + modelLost.size + modelAwaiting.length) modelSuppress--;
              } else if (op === "pointerup") {
                modelActive.delete(pid);
                modelLost.delete(pid);
                modelAddAwaiting(now, now);
              } else if (op === "lostpointercapture") {
                modelActive.delete(pid);
                modelAddLost(pid, now);
              }
              modelPtr = null;
            } else if (modelLost.has(pid)) {
              if (op !== "lostpointercapture") {
                const lostAt = modelLost.get(pid);
                modelLost.delete(pid);
                if (clear && modelSuppress > 0) modelSuppress--;
                else if (op === "pointerup") modelAddAwaiting(lostAt, now);
              }
            } else if (modelActive.has(pid)) {
              modelActive.delete(pid);
              if (clear && modelSuppress > modelActive.size + modelLost.size + modelAwaiting.length) modelSuppress--;
              else if (op === "lostpointercapture") modelAddLost(pid, now);
              else if (op === "pointerup") modelAddAwaiting(now, now);
            }
          }
          assert.equal(clicksPassed, modelClicks, `${id} clock-MBT t${trial} s${s} (${op}:${pid})`);
          assert.ok(modelLost.size <= 2, `${id} clock-MBT t${trial} s${s} lost<=2`);
          assert.ok(modelAwaiting.length <= 2, `${id} clock-MBT t${trial} s${s} awaiting<=2`);
          assert.ok(
            modelLost.size + modelAwaiting.length <= modelSuppress &&
            modelSuppress <= modelActive.size + modelLost.size + modelAwaiting.length,
            `${id} clock-MBT t${trial} s${s} conservation`,
          );
          if (modelActive.size === 0) {
            assert.equal(modelLost.size + modelAwaiting.length, modelSuppress, `${id} clock-MBT t${trial} s${s} idle equality`);
          }
          if (modelPtr === null && modelActive.size === 0 && modelSuppress === 0) {
            assert.equal(pending.size, 0, `${id} clock-MBT t${trial} s${s} 0 timers when idle`);
            assert.equal(win.listenerCount("blur"), 0, `${id} clock-MBT t${trial} s${s} 0 blur when idle`);
            assert.equal(win.listenerCount("pagehide"), 0, `${id} clock-MBT t${trial} s${s} 0 pagehide when idle`);
            assert.equal(doc.listenerCount("visibilitychange"), 0, `${id} clock-MBT t${trial} s${s} 0 vis when idle`);
          }
        }
        cancel.destroy();
        assert.equal(pending.size, 0);
        assert.equal(win.listenerCount("blur"), 0);
        assert.equal(win.listenerCount("pagehide"), 0);
        assert.equal(doc.listenerCount("visibilitychange"), 0);
      }
    }
  } finally {
    Date.now = realNow;
  }
});

test("oracle: installArcade.destroy() removes button/stick listeners & .flight-deck, guards 0x0/NaN rect and missing buttons, and installHold cleans up on throwing/deactivating emit", () => {
  // 1. installArcade pacifism: 0x0 / NaN rect never emits NaN or breaks keyboard steering; destroy() cleans .flight-deck & listeners
  {
    const timers = new Map();
    let nextTimer = 1;
    const win = trackedTarget({
      setInterval(fn) { const id = nextTimer++; timers.set(id, fn); return id; },
      clearInterval(id) { timers.delete(id); },
    });
    const doc = trackedTarget({
      defaultView: win,
      hidden: false,
      querySelector: () => null,
      createElement(tag) {
        const node = trackedTarget({
          tagName: tag.toUpperCase(),
          className: "",
          dataset: {},
          style: {},
          children: [],
          attrs: new Map(),
          setAttribute(k, v) { this.attrs.set(k, v); },
          append(...els) { for (const el of els) { el.parentNode = this; this.children.push(el); } },
          remove() {
            if (this.parentNode) {
              this.parentNode.children = this.parentNode.children.filter(c => c !== this);
              this.parentNode = null;
            }
          },
          setPointerCapture() {},
          getBoundingClientRect() { return this._rect ?? { left: 0, top: 0, width: 100, height: 100 }; },
        });
        return node;
      },
    });
    const buttons = ["w", "a", "s", "d"].map(k => {
      const b = doc.createElement("button");
      b.dataset.key = k;
      return b;
    });
    const pad = trackedTarget({
      ownerDocument: doc,
      isConnected: true,
      children: [...buttons],
      querySelectorAll: () => buttons,
      prepend(el) { el.parentNode = this; this.children.unshift(el); },
      append(el) { el.parentNode = this; if (!this.children.includes(el)) this.children.push(el); },
    });
    const surface = { focus() {} };
    const sent = [];
    const ctrl = installArcade({
      id: "pacifism",
      pad,
      surface,
      encode: k => k,
      send: (k, rep) => sent.push({ k, rep }),
      begin: () => true,
      active: () => true,
    });
    const flightDeck = pad.children.find(c => c.className === "flight-deck");
    assert.ok(flightDeck, "pacifism creates .flight-deck");
    const stick = flightDeck.children[0];
    const knob = stick.children[0];
    stick._rect = { left: 0, top: 0, width: 0, height: 0 };
    stick.dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 1, clientX: 0, clientY: 0 }));
    stick.dispatchEvent(Object.assign(new Event("pointermove", { cancelable: true }), { button: 0, pointerId: 1, clientX: 10, clientY: 0 }));
    assert.ok(!String(knob.style.transform || "").includes("NaN"));
    assert.equal(sent.length, 0);
    // Keyboard KeyD still works while collapsed stick is held
    const kd = new Event("keydown", { cancelable: true });
    Object.defineProperty(kd, "target", { value: surface });
    Object.assign(kd, { key: "d", code: "KeyD" });
    win.dispatchEvent(kd);
    assert.equal(sent.at(-1)?.k, '{"cap":"steer","dx":36,"dy":0}');

    ctrl.destroy();
    assert.equal(pad.children.some(c => c.className === "flight-deck"), false, ".flight-deck removed on destroy()");
    assert.equal(buttons[0].listenerCount("pointerdown"), 0, "button listeners removed on destroy()");
    assert.equal(stick.listenerCount("pointerdown"), 0, "stick listeners removed on destroy()");
    assert.equal(timers.size, 0);
    const beforePost = sent.length;
    buttons[3].dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 9 }));
    assert.equal(timers.size, 0, "post-destroy press starts 0 timers");
    assert.equal(sent.length, beforePost, "post-destroy press emits 0 commands");
  }

  // 2. installArcade space-invaders with missing " " button in pad does not throw
  {
    const win = trackedTarget({ setInterval: () => 1, clearInterval() {} });
    const doc = trackedTarget({ defaultView: win, hidden: false, querySelector: () => null });
    const surface = { focus() {} };
    const sent = [];
    const ctrl = installArcade({
      id: "space-invaders",
      pad: { ownerDocument: doc, isConnected: true, querySelectorAll: () => [] },
      surface,
      encode: k => k,
      send: k => sent.push(k),
      begin: () => true,
      active: () => true,
    });
    const kd = new Event("keydown", { cancelable: true });
    Object.defineProperty(kd, "target", { value: surface });
    Object.assign(kd, { key: " ", code: "Space" });
    assert.doesNotThrow(() => win.dispatchEvent(kd));
    assert.deepEqual(sent, [" "]);
    ctrl.destroy();
  }

  // 3. installHold cleans timers and data-held when emit throws or deactivates active()
  {
    const pending = new Map();
    const win = trackedTarget({
      setTimeout(fn) { pending.set(fn, true); return fn; },
      clearTimeout(fn) { pending.delete(fn); },
    });
    const doc = trackedTarget({ defaultView: win, hidden: false });
    let capturedDown = null;
    const btn = Object.assign(new EventTarget(), {
      dataset: { key: "w" },
      isConnected: true,
      setPointerCapture() {},
    });
    const origAdd = btn.addEventListener.bind(btn);
    btn.addEventListener = (type, fn, opts) => {
      if (type === "pointerdown") capturedDown = fn;
      return origAdd(type, fn, opts);
    };
    const cancel = installHold(
      { ownerDocument: doc, querySelectorAll: () => [btn] },
      "bomber-arena",
      () => { throw new Error("emit boom"); },
      () => true,
      { mode: "hold" },
    );
    assert.throws(() => capturedDown(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 1 })), /emit boom/);
    assert.equal(pending.size, 0);
    assert.equal("held" in btn.dataset, false);
    cancel.destroy();

    let isAct = true;
    const btn2 = Object.assign(new EventTarget(), { dataset: { key: "w" }, isConnected: true, setPointerCapture() {} });
    const cancel2 = installHold(
      { ownerDocument: doc, querySelectorAll: () => [btn2] },
      "bomber-arena",
      () => { isAct = false; },
      () => isAct,
      { mode: "hold" },
    );
    btn2.dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 2 }));
    assert.equal(pending.size, 0);
    assert.equal("held" in btn2.dataset, false);
    cancel2.destroy();
  }
});

test("oracle: throwing send() rolls back installArcade/installHold/installThrust cleanly, captured resets on cancel/click/blur, and pacifism stick handles omitted pointerId", () => {
  const trackedTarget = (extra = {}) => {
    const counts = new Map();
    const t = Object.assign(new EventTarget(), extra);
    const origAdd = t.addEventListener.bind(t);
    const origRem = t.removeEventListener.bind(t);
    const entries = [];
    t.addEventListener = (type, fn, opts) => {
      const cap = typeof opts === "boolean" ? opts : Boolean(opts?.capture);
      counts.set(type, (counts.get(type) ?? 0) + 1);
      let active = true;
      const dec = () => {
        if (!active) return;
        active = false;
        counts.set(type, Math.max(0, (counts.get(type) ?? 1) - 1));
      };
      entries.push({ type, fn, cap, dec });
      if (opts && typeof opts === "object" && opts.signal) {
        if (opts.signal.aborted) { dec(); return; }
        opts.signal.addEventListener("abort", dec, { once: true });
      }
      return origAdd(type, fn, opts);
    };
    t.removeEventListener = (type, fn, opts) => {
      const cap = typeof opts === "boolean" ? opts : Boolean(opts?.capture);
      const hit = entries.find(e => e.type === type && e.fn === fn && e.cap === cap);
      if (hit) hit.dec();
      return origRem(type, fn, opts);
    };
    t.listenerCount = type => {
      if (type) return counts.get(type) ?? 0;
      let total = 0;
      for (const v of counts.values()) total += v;
      return total;
    };
    return t;
  };

  // 1. installArcade (bricks) throwing send() rolls back data-held and leaves 0 timers
  {
    const timers = new Map();
    let tid = 1;
    const win = trackedTarget({
      setInterval(fn) { const id = tid++; timers.set(id, fn); return id; },
      clearInterval(id) { timers.delete(id); },
    });
    const doc = trackedTarget({ defaultView: win, hidden: false, querySelector: () => null });
    const btnA = trackedTarget({ dataset: { key: "a" }, setPointerCapture() {} });
    const btnD = trackedTarget({ dataset: { key: "d" }, setPointerCapture() {} });
    let downFn = null;
    const origAdd = btnA.addEventListener;
    btnA.addEventListener = (type, fn, opts) => {
      if (type === "pointerdown") downFn = fn;
      return origAdd(type, fn, opts);
    };
    const ctrl = installArcade({
      id: "bricks",
      pad: { ownerDocument: doc, isConnected: true, querySelectorAll: () => [btnA, btnD] },
      surface: { focus() {} },
      encode: k => k,
      send: () => { throw new Error("arcade send boom"); },
      begin: () => true,
      active: () => true,
    });
    assert.throws(() => downFn(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 1 })), /arcade send boom/);
    assert.equal(timers.size, 0, "throwing bricks send() must leave 0 pending timers");
    assert.equal("held" in btnA.dataset, false, "throwing bricks send() must clear data-held");
    ctrl.destroy();
  }

  // 2. installArcade (pacifism) throwing send() on thumbstick rolls back stick state & leaves 0 timers; omitted pointerId survives unrelated key release
  {
    const timers = new Map();
    let tid = 1;
    const win = trackedTarget({
      setInterval(fn) { const id = tid++; timers.set(id, fn); return id; },
      clearInterval(id) { timers.delete(id); },
    });
    let stickDown = null;
    const doc2 = trackedTarget({
      defaultView: win,
      hidden: false,
      querySelector: () => null,
      createElement(tag) {
        const node = trackedTarget({
          tagName: tag.toUpperCase(),
          className: "",
          dataset: {},
          style: {},
          children: [],
          setAttribute() {},
          append(...els) { for (const el of els) { el.parentNode = this; this.children.push(el); } },
          remove() { if (this.parentNode) { this.parentNode.children = this.parentNode.children.filter(c => c !== this); this.parentNode = null; } },
          setPointerCapture() {},
          getBoundingClientRect: () => ({ left: 0, top: 0, width: 100, height: 100 }),
        });
        const add = node.addEventListener;
        node.addEventListener = (type, fn, opts) => {
          if (type === "pointerdown" && node.className === "thumbstick") stickDown = fn;
          return add(type, fn, opts);
        };
        return node;
      },
    });
    const surface = { focus() {} };
    const btns2 = ["w", "a", "s", "d"].map(k => { const b = doc2.createElement("button"); b.dataset.key = k; return b; });
    const pad2 = trackedTarget({
      ownerDocument: doc2,
      isConnected: true,
      children: [...btns2],
      querySelectorAll: () => btns2,
      prepend(el) { el.parentNode = this; this.children.unshift(el); },
      append(el) { el.parentNode = this; if (!this.children.includes(el)) this.children.push(el); },
    });
    let failSend = true;
    const ctrl2 = installArcade({
      id: "pacifism",
      pad: pad2,
      surface,
      encode: k => k,
      send: () => { if (failSend) throw new Error("pacifism boom"); },
      begin: () => true,
      active: () => true,
    });
    const fStick = pad2.children.find(c => c.className === "flight-deck").children[0];
    assert.ok(stickDown);
    assert.throws(() => stickDown(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 1, clientX: 95, clientY: 50 })), /pacifism boom/);
    assert.equal(timers.size, 0, "throwing pacifism sample() must leave 0 pending timers");
    assert.equal("held" in fStick.dataset, false, "throwing pacifism sample() must clear stick data-held");

    // Omitted pointerId (undefined) on pacifism stick must survive unrelated keyboard key release
    failSend = false;
    fStick.dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, clientX: 95, clientY: 50 }));
    assert.equal(timers.size, 1, "stick with omitted pointerId starts interval");
    const kd = Object.assign(new Event("keydown", { cancelable: true }), { key: "d", code: "KeyD" });
    Object.defineProperty(kd, "target", { value: surface });
    win.dispatchEvent(kd);
    const ku = Object.assign(new Event("keyup", { cancelable: true }), { key: "d", code: "KeyD" });
    win.dispatchEvent(ku);
    assert.equal(timers.size, 1, "unrelated keyboard release must NOT stop pacifism stick with omitted pointerId");
    fStick.dispatchEvent(Object.assign(new Event("pointerup", { cancelable: true }), {}));
    assert.equal(timers.size, 0, "stick pointerup with omitted pointerId stops interval cleanly");
    ctrl2.destroy();
  }

  // 3. installHold (cave-copter thrust) & installThrust throwing send() in pointerdown and destroy()
  {
    const win = trackedTarget({ setTimeout: () => 1, clearTimeout() {} });
    const doc = trackedTarget({ defaultView: win, hidden: false });
    const btn = trackedTarget({ dataset: { key: "x" }, isConnected: true, setPointerCapture() {} });
    let failOnRelease = false;
    let failOnDown = true;
    let downFn = null;
    const origAdd = btn.addEventListener;
    btn.addEventListener = (type, fn, opts) => {
      if (type === "pointerdown") downFn = fn;
      return origAdd(type, fn, opts);
    };
    const cancel = installHold(
      { ownerDocument: doc, querySelectorAll: () => [btn] },
      "cave-copter",
      () => {
        if (failOnDown) throw new Error("thrust down boom");
        if (failOnRelease) throw new Error("thrust off boom");
      },
      () => true,
      { mode: "hold" },
    );
    assert.throws(() => downFn(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 1 })), /thrust down boom/);
    assert.equal("held" in btn.dataset, false, "throwing thrust pointerdown clears data-held");
    assert.equal(win.listenerCount(), 0, "throwing thrust pointerdown releases global listeners");

    failOnDown = false;
    downFn(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 2 }));
    assert.equal("held" in btn.dataset, true);
    failOnRelease = true;
    assert.throws(() => cancel.destroy(), /thrust off boom/);
    assert.equal(win.listenerCount(), 0, "cancel.destroy() releases window listeners even when thrust send() throws");
    assert.equal(doc.listenerCount(), 0, "cancel.destroy() releases document listeners even when thrust send() throws");
    assert.equal(btn.listenerCount(), 0, "cancel.destroy() aborts button listeners even when thrust send() throws");

    // installThrust.destroy() with throwing send('thrust-off')
    const btnT = trackedTarget({ ownerDocument: doc, dataset: {}, isConnected: true, setPointerCapture() {} });
    let failT = false;
    const ctrlT = installThrust(btnT, cmd => { if (failT && cmd === "thrust-off") throw new Error("thrust-off boom"); }, () => true, { doc, win });
    btnT.dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 1 }));
    failT = true;
    assert.throws(() => ctrlT.destroy(), /thrust-off boom/);
    assert.equal(win.listenerCount(), 0, "installThrust.destroy() aborts window listeners in finally");
    assert.equal(doc.listenerCount(), 0, "installThrust.destroy() aborts document listeners in finally");
    assert.equal(btnT.listenerCount(), 0, "installThrust.destroy() aborts button listeners in finally");
  }

  // 4. installArcade sticky captured flag resets on pointercancel, mid-hold lostpointercapture, blur, and consumed click, while keeping normal tap dedup
  {
    const win = trackedTarget({ setInterval: () => 1, clearInterval() {} });
    const doc = trackedTarget({ defaultView: win, hidden: false, querySelector: () => null });
    const btnA = trackedTarget({ dataset: { key: "a" }, setPointerCapture() {} });
    const btnD = trackedTarget({ dataset: { key: "d" }, setPointerCapture() {} });
    const ctrl = installArcade({
      id: "bricks",
      pad: { ownerDocument: doc, isConnected: true, querySelectorAll: () => [btnA, btnD] },
      surface: { focus() {} },
      encode: k => k,
      send: () => {},
      begin: () => true,
      active: () => true,
    });
    const delivered = [];
    // Bubble click listener registered after installArcade simulates capture-before-bubble order
    btnA.addEventListener("click", () => delivered.push("click"));

    // pointerdown -> pointercancel -> click({detail:1}) MUST NOT be swallowed
    btnA.dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 1 }));
    btnA.dispatchEvent(Object.assign(new Event("pointercancel", { cancelable: true }), { pointerId: 1 }));
    btnA.dispatchEvent(Object.assign(new Event("click", { cancelable: true }), { detail: 1 }));
    assert.deepEqual(delivered, ["click"], "post-pointercancel click must not be swallowed");

    // pointerdown -> mid-hold lostpointercapture -> click({detail:1}) MUST NOT be swallowed
    btnA.dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 2 }));
    btnA.dispatchEvent(Object.assign(new Event("lostpointercapture", { cancelable: true }), { pointerId: 2 }));
    btnA.dispatchEvent(Object.assign(new Event("click", { cancelable: true }), { detail: 1 }));
    assert.deepEqual(delivered, ["click", "click"], "post-lostpointercapture click must not be swallowed");

    // Normal tap: pointerdown -> pointerup -> browser lostpointercapture -> click({detail:1}) deduplicates ONCE, then next click passes
    btnA.dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 3 }));
    btnA.dispatchEvent(Object.assign(new Event("pointerup", { cancelable: true }), { pointerId: 3 }));
    btnA.dispatchEvent(Object.assign(new Event("lostpointercapture", { cancelable: true }), { pointerId: 3 }));
    btnA.dispatchEvent(Object.assign(new Event("click", { cancelable: true }), { detail: 1 }));
    assert.deepEqual(delivered, ["click", "click"], "normal tap compatibility click must be deduplicated");
    btnA.dispatchEvent(Object.assign(new Event("click", { cancelable: true }), { detail: 1 }));
    assert.deepEqual(delivered, ["click", "click", "click"], "second click after consumed tap click must not be swallowed");

    // pointerdown -> blur -> click({detail:1}) MUST NOT be swallowed
    btnA.dispatchEvent(Object.assign(new Event("pointerdown", { cancelable: true }), { button: 0, pointerId: 4 }));
    win.dispatchEvent(new Event("blur"));
    btnA.dispatchEvent(Object.assign(new Event("click", { cancelable: true }), { detail: 1 }));
    assert.deepEqual(delivered, ["click", "click", "click", "click"], "post-blur click must not be swallowed");

    ctrl.destroy();
  }
});

test("oracle: M2 F5 newly added midway/commands directional games are hold-capable while faultline/loomdeep/drift-salvage stay tap-only", () => {
  const added = [
    "morris-mill", "crown-crossing", "pairs-parlor", "tidal-abbey", "emberhold",
    "domino-docks", "brass-darts", "vault-dice", "lantern-lanes", "ice-crown",
    "bubble-keep", "orbit",
  ];
  for (const id of added) {
    assert.equal(isHoldCapable(id), true, `${id} should be hold-capable`);
  }
  for (const tapOnly of ["faultline", "loomdeep", "drift-salvage"]) {
    assert.equal(isHoldCapable(tapOnly), false, `${tapOnly} stays tap-only`);
  }
});






