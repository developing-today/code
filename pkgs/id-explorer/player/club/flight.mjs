// Sample held controls on the guest's clock. One event on press keeps quick
// taps responsive. Repeat rates are independent of keyboard/OS settings.
const steering = new Map([
  ["ArrowLeft","a"], ["ArrowRight","d"], ["ArrowUp","w"],
  ["a","a"], ["d","d"], ["w","w"], [" "," "],
  ["h","h"], ["r","restart"], ["restart","restart"],
]);

export function installFlight({surface, pad, pause, send, running}) {
  const held = new Map();
  const button = key => [...pad.children].find(el=>steering.get(el.dataset.key)===key);
  function release(source) {
    const key=held.get(source)?.key;
    if (!key) return;
    held.delete(source);
    if (![...held.values()].some(other=>other.key===key)) {
      const b=button(key);
      if (b) delete b.dataset.held;
    }
  }
  function cancel() {
    for (const source of held.keys()) release(source);
  }
  function press(source,key) {
    if (!key || document.hidden || held.has(source)) return;
    if (key==="restart") {
      cancel();
      send(key);
    } else if (running()) {
      held.set(source,{key,age:0});
      const b=button(key);
      if (b) b.dataset.held="";
      send(key);
    }
    surface.focus({preventScroll:true});
  }
  function sample() {
    if (!running()) return [];
    const active=new Set();
    for (const entry of held.values()) {
      entry.age++;
      const key=entry.key;
      if ((key==="a" || key==="d") && entry.age%3===0 ||
          key==="w" || key===" " && entry.age%6===0) active.add(key);
    }
    return ["a","d","w"," "].filter(k=>active.has(k));
  }

  pad.addEventListener("pointerdown",e=>{
    const b=e.target.closest("button[data-key]");
    if (!b || e.button!==0) return;
    try { b.setPointerCapture(e.pointerId); } catch { return; }
    e.preventDefault();
    press(e.pointerId,steering.get(b.dataset.key));
  });
  for (const type of ["pointerup","pointercancel","lostpointercapture"]) {
    pad.addEventListener(type,e=>release(e.pointerId));
  }
  // Handle generic clicks from assistive tech. A pointer tap was handled
  // at pointerdown and must never issue a second shot or double turn.
  pad.addEventListener("click",e=>{
    const b=e.target.closest("button[data-key]");
    if (!b) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.detail===0 || !window.PointerEvent) {
      press("click",steering.get(b.dataset.key));
      release("click");
    }
  },true);
  function code(e) {
    return e.code || e.key.toLowerCase();
  }
  window.addEventListener("keydown",e=>{
    if (e.defaultPrevented || e.isComposing || e.altKey || e.ctrlKey || e.metaKey ||
        (e.target!==surface && e.target!==document.body) || document.querySelector("dialog[open]")) return;
    const name=e.key.length===1?e.key.toLowerCase():e.key;
    if (name==="p" || name==="Escape") {
      e.preventDefault();
      if (!e.repeat && !pause.hidden) pause.click();
    } else if (steering.has(name)) {
      e.preventDefault();
      if (!e.repeat) press(code(e),steering.get(name));
    }
  });
  window.addEventListener("keyup",e=>release(code(e)));
  window.addEventListener("blur",cancel);
  window.addEventListener("pagehide",cancel);
  document.addEventListener("visibilitychange",cancel);
  return {cancel,sample};
}
