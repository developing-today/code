// One held 5-bit input mask (bits 1/2/4/8/16) for keyboard, controller,
// pointer capture, and the touch pad, feeding Plaza ABI v1 `plaza_update`
// participant events (`../../roc-world/ABI.md`). Game-specific meaning
// lives in the guest. Sample at the input cadence, independently of how
// often the browser fires repeat events or draws.
const bindings = new Map([["ArrowLeft",1],["KeyA",1],["ArrowRight",2],["KeyD",2],
  ["ArrowUp",4],["KeyW",4],["ArrowDown",8],["KeyS",8],["Space",16]]);
export function liveControls(target, action, {enabled, blur, togglePause, width=640, height=800}) {
  const keys = new Set(), pointers = new Set();
  const events = new AbortController();
  const listen = (node,type,fn) => node.addEventListener(type,fn,{signal:events.signal});
  let aim, latch=0, blocked=false;
  function clear() {
    keys.clear(); pointers.clear(); aim=null; latch=0;
  }
  function focusLost() { blocked=true; clear(); blur(); }
  listen(window,"blur",focusLost);
  listen(window,"focus",()=>{ blocked=false; });
  listen(document,"visibilitychange",()=>{
    if (document.hidden) focusLost();
    else blocked=false;
  });
  listen(window,"keydown",event=>{
    if (event.isComposing || event.ctrlKey || event.altKey || event.metaKey ||
        (typeof event.target?.matches === "function" &&
          event.target.matches("input, textarea, select, [contenteditable=true]"))) return;
    if ((event.code === "KeyP" || event.code === "Escape") && !event.repeat) {
      togglePause();
      return;
    }
    if (!enabled() || !bindings.has(event.code)) return;
    if (event.code === "Space" && event.target?.tagName === "BUTTON" && event.target !== action) return;
    event.preventDefault();
    if (!event.repeat && event.code === "Space") latch |= 16;
    keys.add(event.code);
  });
  listen(window,"keyup",event=>keys.delete(event.code));
  function capturePointer(node, pointerId) {
    try {
      node.setPointerCapture?.(pointerId);
    } catch {
      /* Synthetic or WebView pointer events may not support capture. */
    }
  }
  function drag(event) {
    const r = target.getBoundingClientRect();
    if (!r || !Number.isFinite(r.width) || !Number.isFinite(r.height) || r.width <= 0 || r.height <= 0) {
      return;
    }
    aim = {id:event.pointerId,x:width*(event.clientX-r.left)/r.width,y:height*(event.clientY-r.top)/r.height};
  }
  for (const control of [target,action]) listen(control,"contextmenu",event=>event.preventDefault());
  listen(target,"pointerdown",event=>{
    if (!enabled() || aim || event.button !== 0) return;
    capturePointer(target, event.pointerId);
    drag(event);
  });
  listen(target,"pointermove",event=>{ if (aim?.id===event.pointerId) drag(event); });
  listen(action,"pointerdown",event=>{
    if (!enabled() || event.button !== 0) return;
    capturePointer(action, event.pointerId);
    pointers.add(event.pointerId);
    latch |= 16;
  });
  listen(action,"click",event=>{ if (enabled() && !event.detail) latch |= 16; });
  for (const type of ["pointerup","pointercancel","lostpointercapture"]) {
    listen(target,type,event=>{ if (aim?.id===event.pointerId) aim=null; });
    listen(action,type,event=>pointers.delete(event.pointerId));
  }
  const axis = (x,y,dead) => (x < -dead ? 1 : x > dead ? 2 : 0) | (y < -dead ? 4 : y > dead ? 8 : 0);
  function sample(pilot) {
    if (!enabled()) return 0;
    let mask = latch;
    latch=0;
    for (const code of keys) mask |= bindings.get(code);
    if (pointers.size) mask |= 16;
    if (aim && pilot && Number.isFinite(pilot.x) && Number.isFinite(pilot.y)) {
      mask |= axis(aim.x-pilot.x,aim.y-pilot.y,18);
    }
    if (!blocked && !document.hidden) {
      try {
        const pad = Array.from(navigator.getGamepads?.() || []).find(p=>p?.connected && p.mapping==="standard");
        if (pad) {
          const ax = pad.axes?.[0], ay = pad.axes?.[1];
          if (Number.isFinite(ax) && Number.isFinite(ay)) mask |= axis(ax,ay,.28);
          for (const [i,bit] of [[14,1],[15,2],[12,4],[13,8],[0,16]]) if (pad.buttons[i]?.pressed) mask |= bit;
        }
      } catch { /* A restricted iframe can still use keys and touch. */ }
    }
    return mask;
  }
  return {sample,clear,dispose:()=>{clear(); events.abort();}};
}
