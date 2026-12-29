import * as retro from "./retro.mjs";

// Sample held controls on the guest's clock. One event on press keeps quick
// taps responsive. Repeat rates are independent of keyboard/OS settings.
const steering = new Map([
  ["ArrowLeft","a"], ["ArrowRight","d"], ["ArrowUp","w"],
  ["a","a"], ["d","d"], ["w","w"], [" "," "],
  ["h","h"], ["r","restart"], ["restart","restart"],
]);

// The guest represents bearings clockwise from east in sixteenths of a turn.
// The inner ring aims without acceleration. Push to the rim for thrust.
export function stickCommand(x,y,angle,pulse=0) {
  const radius=Math.hypot(x,y);
  if (!Number.isFinite(radius) || radius<.16) return [];
  const target=Math.round(Math.atan2(y,x)*8/Math.PI);
  const delta=(target-angle+32)%16;
  const keys=delta===0?[]:[delta<=8?"d":"a"];
  // A half throw turns without burning. At the rim every tick thrusts.
  // Intermediate throws apply the exact same guest key at a lower cadence.
  const period=radius>=.86 ? 1 : radius>=.69 ? 2 : radius>=.55 ? 4 : 0;
  if (period && pulse%period===0 && (delta<=1 || delta===15)) keys.push("w");
  return keys;
}

export function installFlight({surface, pad, pause, send, running, begin=running, vertical=()=>false}) {
  const stick=document.createElement("div");
  stick.className="thumbstick flight-stick";
  stick.setAttribute("aria-hidden","true");
  const knob=document.createElement("span");
  stick.append(knob);
  const meter=document.createElement("div");
  meter.className="flight-meter";
  const guide=document.createElement("div");
  guide.className="flight-guide";
  guide.textContent="Tap field to fire · Drag to track · Stick to fly";
  let pointer, x=0, y=0, angle=0, pulse=0;
  // A quick tap survives the turn to its bearing. Holding re-aims from
  // the moving ship. All shots and turns use the ordinary guest inputs.
  let ship,aim;
  function clearAim() {
    if (aim) delete aim.canvas.rockTarget;
    aim=undefined;
  }
  const pointAt=(canvas,event)=>retro.rockPoint?.(canvas.getBoundingClientRect(),event.clientX,event.clientY,vertical());
  surface.addEventListener("pointerdown",event=>{
    const canvas=event.target;
    if (event.button!==0 || !canvas.matches("canvas.atlas-art") || ship?.phase!=="playing" ||
        aim?.held || document.hidden) return;
    const target=pointAt(canvas,event);
    if (!target || !begin()) return;
    event.preventDefault();
    try { canvas.setPointerCapture(event.pointerId); } catch { return; }
    clearAim();
    aim={canvas,id:event.pointerId,held:true,fired:false,remaining:12};
    canvas.rockTarget=target;
    surface.focus({preventScroll:true});
  });
  surface.addEventListener("pointermove",event=>{
    if (!aim?.held || aim.id!==event.pointerId) return;
    const target=pointAt(aim.canvas,event);
    if (target) aim.canvas.rockTarget=target;
    else clearAim();
  });
  surface.addEventListener("pointerup",event=>{
    if (aim?.id!==event.pointerId) return;
    if (aim.fired) clearAim();
    else aim.held=false;
  });
  for (const type of ["pointercancel","lostpointercapture"]) {
    surface.addEventListener(type,event=>{
      if (aim?.held && aim.id===event.pointerId) clearAim();
    });
  }
  surface.addEventListener("contextmenu",event=>{
    if (event.target.matches("canvas.atlas-art")) event.preventDefault();
  });
  function aimCommand() {
    const point=aim.canvas.rockTarget;
    if (!point || !aim.canvas.isConnected || (!aim.held && --aim.remaining<0)) {
      clearAim();
      return [];
    }
    const dx=point.u*ship.arena_w-ship.ship_x,dy=point.v*ship.arena_h-ship.ship_y;
    const bearing=Math.round(Math.atan2(dy,dx)*8/Math.PI);
    const delta=(bearing-ship.angle+32)%16;
    if (Math.hypot(dx,dy)>45 && delta!==0) return [delta<=8?"d":"a"];
    if (ship.cooldown>0 || ship.shots.length>=4) return [];
    aim.fired=true;
    if (!aim.held) clearAim();
    return [" "];
  }
  function report(state) {
    ship=state;
    if (state.phase!=="playing") clearAim();
    angle=((state.angle??0)+(vertical()?12:0))%16;
    const speed=Math.round(Math.hypot(state.ship_vx??0,state.ship_vy??0));
    const bearing=(angle*22.5+90)%360;
    const reading="Heading "+bearing+"°   ·   Speed "+speed+" / tick";
    if (meter.textContent!==reading) meter.textContent=reading;
  }
  function center() {
    pointer=undefined;
    x=y=pulse=0;
    knob.style.transform="";
    delete stick.dataset.held;
  }
  function mount() {
    cancel();
    pad.classList.add("flight-controls");
    const retry=pad.querySelector('[data-key="restart"]');
    if (retry) retry.textContent="Play again";
    pad.append(meter,stick,guide);
  }
  function steer(event) {
    if (event.pointerId!==pointer) return;
    const rect=stick.getBoundingClientRect();
    const radius=Math.max(1,rect.width/2);
    x=(event.clientX-rect.left-radius)/radius;
    y=(event.clientY-rect.top-radius)/radius;
    const scale=radius*.62/Math.max(1,Math.hypot(x,y));
    knob.style.transform="translate("+x*scale+"px,"+y*scale+"px)";
  }
  stick.addEventListener("pointerdown",event=>{
    if (event.button!==0 || pointer!==undefined || document.hidden || !begin()) return;
    event.preventDefault();
    try { stick.setPointerCapture(event.pointerId); } catch { return; }
    clearAim();
    pointer=event.pointerId;
    stick.dataset.held="";
    steer(event);
    for(const key of stickCommand(x,y,angle)) send(key);
    surface.focus({preventScroll:true});
  });
  stick.addEventListener("pointermove",steer);
  for(const type of ["pointerup","pointercancel","lostpointercapture"]) {
    stick.addEventListener(type,event=>{if(event.pointerId===pointer) center();});
  }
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
    clearAim();
    center();
    for (const source of held.keys()) release(source);
  }
  function press(source,key) {
    if (!key || document.hidden || held.has(source)) return;
    if (key==="restart") {
      cancel();
      send(key);
    } else if (begin()) {
      if (key==="a" || key==="d" || key==="h") clearAim();
      held.set(source,{key,age:0});
      const b=button(key);
      if (b) b.dataset.held="";
      send(key);
    }
    surface.focus({preventScroll:true});
  }
  function sample() {
    if (!running()) return [];
    const active=new Set(aim ? aimCommand() : stickCommand(x,y,angle,++pulse));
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
  window.addEventListener("resize",clearAim);
  window.addEventListener("blur",cancel);
  window.addEventListener("pagehide",cancel);
  document.addEventListener("visibilitychange",cancel);
  mount();
  return {cancel,sample,report,mount};
}
