// Run rules belong to the Roc guest. Preferences choose a new run's initial
// input. Loading a checkpoint always keeps its own rules and seed.
const storageKey="id.pacifism.settings.v1";
const storage=()=>globalThis.idSaveStorage ?? localStorage;
const choices={
  walls:[["classic","Lethal posts"],["safe","Safe walls"]],
  hand:[["left","Left"],["right","Right"]],
  feel:[["linear","Balanced"],["fine","Precision"],["fast","Quick"]],
  backdrop:[["grid","Grid"],["plain","Plain"],["contrast","High contrast"]],
  aspect:[["auto","Auto (fit screen)"],["3:2","3:2 Classic"],["16:9","16:9 Wide"],["9:16","9:16 Phone"],["1:1","1:1 Square"]],
  scale:[["auto","Auto (fit screen)"],["compact","Compact"],["standard","Standard"],["large","Large"]],
};
export const PACIFISM_ASPECTS = ["3:2","16:9","9:16","1:1"];
export const PACIFISM_SCALES = ["compact","standard","large"];
export function pickBestAspect(width, height) {
  if (!Number.isFinite(width) || !Number.isFinite(height) || width <= 0 || height <= 0) return "3:2";
  const target = width / height;
  const presets = [["16:9", 16/9], ["3:2", 3/2], ["1:1", 1], ["9:16", 9/16]];
  let best = "3:2", bestErr = Infinity;
  for (const [label, ratio] of presets) {
    const err = Math.abs(Math.log(target / ratio));
    if (err < bestErr) { bestErr = err; best = label; }
  }
  return best;
}
export function pickBestScale(width, height) {
  if (!Number.isFinite(width) || !Number.isFinite(height) || width <= 0 || height <= 0) return "standard";
  const shortSide = Math.min(width, height);
  if (shortSide < 420) return "compact";
  if (shortSide >= 900) return "large";
  return "standard";
}
function resolveAspect(chosen) {
  if (chosen && chosen !== "auto" && PACIFISM_ASPECTS.includes(chosen)) return chosen;
  return pickBestAspect(globalThis.innerWidth, globalThis.innerHeight);
}
function resolveScale(chosen) {
  if (chosen && chosen !== "auto" && PACIFISM_SCALES.includes(chosen)) return chosen;
  return pickBestScale(globalThis.innerWidth, globalThis.innerHeight);
}
function read() {
  let saved;
  try { saved=JSON.parse(storage().getItem(storageKey)); } catch {}
  return Object.fromEntries(Object.entries(choices).map(([key,options])=>
    [key,options.some(([v])=>v===saved?.[key]) ? saved[key] : options[0][0]]));
}
export function pacifismReplay(url) {
  const seed=url.searchParams.get("seed"), walls=url.searchParams.get("walls");
  const curve=url.searchParams.get("curve");
  const rawAspect=url.searchParams.get("aspect"), rawScale=url.searchParams.get("scale");
  if (/^\d{1,20}$/.test(seed) && BigInt(seed)<=18446744073709551615n &&
      (walls==="classic" || walls==="safe") && (curve===null || curve==="ramp-v1")) {
    const out = {seed:BigInt(seed),walls,curve};
    if (rawAspect && PACIFISM_ASPECTS.includes(rawAspect)) out.aspect = rawAspect;
    if (rawScale && PACIFISM_SCALES.includes(rawScale)) out.scale = rawScale;
    return out;
  }
}

function element(tag,text) {
  const el=document.createElement(tag);
  if (text) el.textContent=text;
  return el;
}
function fullScreen(toggle,surface,cancel) {
  const root=document.documentElement, body=document.body;
  let active=false, savedY=0, entering=false;
  function show(on) {
    if (active===on) return;
    cancel();
    if (on) savedY=window.scrollY;
    active=on;
    body.toggleAttribute("data-pacifism-full",on);
    toggle.setAttribute("aria-pressed",String(on));
    toggle.textContent=on ? "Exit" : "Full screen";
    toggle.setAttribute("aria-label",on ? "Exit full screen" : "Full screen");
    window.scrollTo(0,on ? 0 : savedY);
    surface.focus({preventScroll:true});
  }
  async function exit() {
    show(false);
    try { if (document.fullscreenElement===root) await document.exitFullscreen(); } catch {}
  }
  toggle.hidden=false;
  toggle.textContent="Full screen";
  toggle.onclick=async()=>{
    if (active) return exit();
    if (entering) return;
    show(true);
    // Keep the same controls in the viewport if the embedder declines.
    entering=true;
    try {
      await root.requestFullscreen();
      if (!active && document.fullscreenElement===root) await document.exitFullscreen();
    } catch {} finally { entering=false; }
  };
  document.addEventListener("fullscreenchange",()=>{
    if (!document.fullscreenElement) show(false);
  });
  window.addEventListener("keydown",event=>{
    if (active && event.key==="Escape" && !document.querySelector("dialog[open]")) {
      event.preventDefault();
      exit();
    }
  });
  return exit;
}

export function installPacifism({current,suspend,play,redraw,cancel,replay,canLink}) {
  const byId=id=>document.getElementById(id);
  const settings=element("button","Settings");
  const dialog=element("dialog");
  const heading=element("h2","Pacifism settings");
  heading.id="pacifism-title";
  dialog.id="pacifism-settings";
  dialog.setAttribute("aria-labelledby",heading.id);
  settings.id="pacifism-options";
  settings.setAttribute("aria-haspopup","dialog");
  byId("focus-game").before(settings);
  const exit=fullScreen(byId("focus-game"),byId("surface"),cancel);
  document.body.append(dialog);

  const controls={};
  function field(key,title) {
    const label=element("label",title);
    const select=element("select");
    select.name=key;
    for (const [v,name] of choices[key]) select.add(new Option(name,v));
    label.append(select);
    controls[key]=select;
    return label;
  }
  const description=element("p");
  const link=element("button","Copy starting link");
  link.hidden=!canLink;
  const address=element("input");
  address.readOnly=true;
  address.hidden=true;
  address.setAttribute("aria-label","Starting link");
  const accept=element("button","Apply");
  accept.className="primary";
  const close=element("button","Cancel");
  const actions=element("div");
  actions.append(close,accept);
  dialog.append(heading,field("walls","Wall contact"),description,
    field("hand","Stick side"),field("feel","Stick response"),field("backdrop","Arena"),
    field("aspect","Aspect ratio"),field("scale","Arena scale"),
    link,address,actions);
  let options=read();
  const curve=replay ? replay.curve : "ramp-v1";
  const event=(walls,profile=curve,aspect=resolveAspect(options.aspect),scale=resolveScale(options.scale))=>
    JSON.stringify({
      action:"pacifism.start",
      walls,
      aspect,
      scale,
      format: replay ? "quarter" : "endless",
      ...(profile ? {curve:profile} : {}),
      ...(replay ? {replay:true} : {}),
    });
  const reflect=()=>{
    document.body.dataset.stickSide=options.hand;
    document.body.dataset.pacifismAspect=resolveAspect(options.aspect);
    document.body.dataset.pacifismScale=resolveScale(options.scale);
  };
  reflect();
  const activeAspect=()=>current()?.initial?.aspect ?? current()?.aspect ?? resolveAspect(options.aspect);
  const activeScale=()=>current()?.initial?.scale ?? current()?.scale ?? resolveScale(options.scale);
  function hasRuleChange(nextWalls, nextAspect, nextScale) {
    return nextWalls!==current().initial.walls ||
      resolveAspect(nextAspect)!==activeAspect() ||
      resolveScale(nextScale)!==activeScale();
  }
  function describe() {
    const safe=controls.walls.value==="safe";
    const changed=hasRuleChange(controls.walls.value,controls.aspect.value,controls.scale.value);
    description.textContent=(safe
      ? "Mint gate posts are safe. Cross the gold beam to score. Chasers still end the run."
      : "Red gate posts and chasers end the run. Fly between the posts to score.")+
      " The outer edge stops you safely."+
      (changed ? " Changing the rule, aspect ratio, or scale resets the score and keeps your pilot." : "");
    accept.textContent=changed ? "Start new run" : "Apply";
    link.textContent="Copy starting link";
    address.hidden=true;
  }
  controls.walls.onchange=describe;
  controls.aspect.onchange=describe;
  controls.scale.onchange=describe;
  settings.onclick=()=>{
    suspend(true);
    const chosen={...options,walls:current().initial.walls};
    for (const [key,control] of Object.entries(controls)) control.value=chosen[key];
    describe();
    dialog.showModal();
  };
  link.onclick=async()=>{
    // Link only the reproducible starting conditions, never an ID, an
    // invitation, the skin or any input from an in-progress checkpoint.
    const url=new URL(location.pathname,location.origin);
    url.searchParams.set("app","pacifism");
    url.searchParams.set("seed",current().seed);
    url.searchParams.set("walls",controls.walls.value);
    url.searchParams.set("aspect",resolveAspect(controls.aspect.value));
    url.searchParams.set("scale",resolveScale(controls.scale.value));
    const profile=current().initial.curve;
    if (profile==="ramp-v1") url.searchParams.set("curve",profile);
    try {
      await navigator.clipboard.writeText(url.href);
      link.textContent="Link copied";
    } catch {
      address.value=url.href;
      address.hidden=false;
      address.select();
    }
  };
  close.onclick=()=>dialog.close();
  dialog.onclose=()=>suspend(false);
  accept.onclick=()=>{
    const next=Object.fromEntries(Object.entries(controls).map(([k,el])=>[k,el.value]));
    const wallsChanged=next.walls!==current().initial.walls;
    const changed=hasRuleChange(next.walls,next.aspect,next.scale);
    // Viewing an imported run must not silently replace a saved default.
    if (!wallsChanged) next.walls=options.walls;
    options=next;
    reflect();
    try { storage().setItem(storageKey,JSON.stringify(next)); }
    catch { byId("hint").textContent="These preferences apply until you leave this page."; }
    dialog.close();
    if (changed) play(event(wallsChanged ? options.walls : current().initial.walls, curve, resolveAspect(options.aspect), resolveScale(options.scale)));
    else redraw();
  };
  window.addEventListener("id-saves-restored",e=>{
    if (e.detail?.kind!=="app" || !e.detail.names?.includes(storageKey)) return;
    options=read();
    reflect();
    // A delayed backup is never allowed to reset a run.
    redraw();
  });
  return {
    initial:event(replay?.walls ?? options.walls, curve, replay?.aspect ?? resolveAspect(options.aspect), replay?.scale ?? resolveScale(options.scale)),
    newEvent:()=>event(current().initial.walls, curve, resolveAspect(options.aspect), resolveScale(options.scale)),
    response:()=>options.feel,
    backdrop:()=>options.backdrop,
    aspect:()=>resolveAspect(options.aspect),
    scale:()=>resolveScale(options.scale),
    close(){ if (dialog.open) dialog.close(); exit(); },
  };
}
