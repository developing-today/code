import "./surf-records.mjs";
import {sprint,hz,sprintTarget,ghost,countLights,nextGate,steerTo} from "./sprint.mjs";
import {mountSurf} from "./surf.mjs";
import {mountRescue} from "./rescue.mjs";
import {WebWasmApp} from "../runtime.mjs";
import {Water,meeting} from "./world.mjs";
import {validTicket} from "./mesh.mjs";
import {paint,hulls,worldAt,chartTarget} from "./sea.mjs";
import {delta,wrap,cell,sector,label,validMask} from "./protocol.mjs";
import {createVirtualStick,getPadStyle,setPadStyle} from "../player/virtual-stick.mjs";
import {startPlayerPresence} from "../community/presence.mjs";

startPlayerPresence({ appId: "aurora-reach" });

const $=id=>document.getElementById(id);
const text=(id,value)=>{ if($(id).textContent!==String(value)) $(id).textContent=String(value); };
const sea=$("sea"), chart=$("chart"), ctx=chart.getContext("2d");
const reduced=matchMedia("(prefers-reduced-motion: reduce)");
// Populated only when packaging a local HTML file.
const guest=import.meta.reachGuest;
const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const saveKey="id.reach.v1";
let game,r,water,color=0,camera,destination,held,heldPointer=null,again,courseAt=0,ticket="",visited=false;
let stickVec=null,stickDir=null,sailingStick=null,inStickEvent=false,sailingPadStyle=getPadStyle();
let ledgers=new Map(),others=[],lastChart=-1000,lastFrame=-1000;
const localLights=new Map();
const tell=message=>text("message",message);
const pos=p=>p.x+", "+p.y;
const travel=({x,y})=>"sail "+x+" "+y;

// A sprint temporarily borrows the renderer and transport. It cannot
// mutate the Roc voyage or claim another player's input history.
let race, lastRun, rival, rivalPose, aim;
const raceKey="id.reach.sprint.v1";
const directionCode={w:1,d:2,s:3,a:4};
const racePosition=p=>({x:p.x0+p.u/256,y:p.y0+p.v/256,h:p.h});
function describeRun(file) {
  const verified=sprint.verify(file);
  const outcome=verified.finished()?"finish":"partial run";
  const p=verified.state;
  return label(file.seed)+" · "+countLights(p.mask)+"/16 · "+(file.tick/hz).toFixed(2)+" s · "+outcome;
}
function showRun(file) {
  const brief=describeRun(file);
  rival=file;
  text("raceCheck","Replay matched · "+brief+". Race this ghost in "+label(file.seed)+".");
}
function replayControls() {
  try {
    const saved=saveStorage().getItem(raceKey);
    if(saved && saved.length<=180000) {
      const file=JSON.parse(saved);
      showRun(file);
      lastRun=file;
    }
  } catch { text("raceCheck","Saved run unavailable. Start a new sprint."); }
  $("saveRace").disabled=!lastRun;
  $("sprint").onclick=()=>race?finishSprint():startSprint();
  $("saveRace").onclick=()=>{
    if(!lastRun) return;
    const a=document.createElement("a");
    a.href=URL.createObjectURL(new Blob([JSON.stringify(lastRun)],{type:"application/json"}));
    a.download="beacon-sprint.json";a.click();
    setTimeout(()=>URL.revokeObjectURL(a.href),30000);
  };
  $("loadRace").onchange=async event=>{
    const [file]=event.target.files;
    event.target.value="";
    if(!file) return;
    try {
      if(file.size>180000) throw Error();
      showRun(JSON.parse(await file.text()));
    } catch { rival=null; text("raceCheck","Invalid replay. The next sprint will have no ghost."); }
  };
}
function startSprint() {
  halt();
  const now=performance.now();
  race=sprint.start(r.z,now);
  if(rival) race.ghost=ghost(rival,r.z);
  text("sprint","Finish");
  $("heat").hidden=false;
  $("courseCard").hidden=true;
  $("sprintCard").hidden=false;
  $("crew").open=false;
  lastChart=-1000;
  aim=null;
  sailSprint(now);
  tell("Tag all 16 lights in 60 simulation seconds. Tap the chart or hold a direction. "+
    (race.ghost?"Your ghost has a white ring. ":"")+"The gold marker favors unlit crew beacons.");
}
function finishSprint() {
  if(!race) return;
  halt();
  const {lane,clock}=race;
  race=null;
  aim=rivalPose=null;
  $("heat").hidden=true;
  $("sprintCard").hidden=true;
  $("courseCard").hidden=false;
  text("sprint","Beacon Sprint");
  camera=null;
  read();
  if(!lane.tick) return;
  lastRun=lane.receipt();
  showRun(lastRun);
  $("saveRace").disabled=false;
  let saved=true;
  try { saveStorage().setItem(raceKey,JSON.stringify(lastRun));persist(); }
  catch { saved=false; }
  tell((lane.state.mask===65535?"All 16 lights! ":"Sprint complete. ")+describeRun(lastRun)+
    (clock.dropped?" · "+clock.dropped+" delayed ticks skipped.":"")+
    (saved?" Race your ghost next time.":" Replay available until you leave.")+" Download it in Crew & ship.");
}
function sailSprint(time) {
  const p=race.lane.state, before=p.mask;
  let cmd=0;
  if(held) cmd=directionCode[held];
  else if(stickVec && (stickVec.x || stickVec.y)) {
    const t=sprintTarget(p,Math.round(p.x+stickVec.x*8),Math.round(p.y+stickVec.y*8));
    cmd=steerTo(t.x,t.y);
  } else if(destination) cmd=steerTo(destination.x,destination.y);
  race.advance(time,cmd);
  camera=racePosition(p);
  if(destination && p.u===(destination.x&63)*256 && p.v===(destination.y&63)*256) destination=null;
  if(race.ghost) rivalPose=race.ghost(race.lane.tick);
  // Emit a crossed beacon even if this frame advanced beyond its center.
  // No per-tick socket traffic. Water coalesces ordinary movement.
  const gained=p.mask&~before;
  if(gained) {
    const i=31-Math.clz32(gained);
    water?.move({x:p.x0+8+(i%4)*16,y:p.y0+8+(i>>2)*16,h:p.h,c:color});
    lastChart=-1000;
  }
  if(water && (water.me?.x!==p.x || water.me?.y!==p.y || water.me?.h!==p.h || water.me?.c!==color)) {
    water.move({x:p.x,y:p.y,h:p.h,c:color});
  }
  if(race.lane.finished()) { finishSprint();return; }
  const crew=water?.lights.get(r.z)??0;
  if(!aim || gained || race.crew!==crew) {
    aim=nextGate(p,crew);
    race.crew=crew;
    text("sprintTarget",pos(aim));
  }
  text("position",pos(p));
  text("personal",countLights(p.mask));
  text("remaining",Math.ceil((sprint.duration-race.lane.tick)/hz));
  text("sprintClock","240 Hz · "+race.lane.tick+" ticks"+(race.clock.dropped?" · "+race.clock.dropped+" skipped":""));
}

function persist() {
  try {
    saveStorage().setItem(saveKey,JSON.stringify({save:game.snapshot(),color,visited,lights:[...localLights]}));
  } catch { tell("Storage unavailable. This voyage is only in this tab."); }
}
function restore() {
  try {
    const raw=saveStorage().getItem(saveKey);
    if(!raw || raw.length>76000) return;
    const data=JSON.parse(raw);
    if(typeof data.save!=="string" || data.save.length>128) return;
    game.restore(data.save);
    if(game.snapshot()!==data.save) return;
    color=Number.isInteger(data.color) && hulls[data.color] ? data.color : 0;
    visited=data.visited===true;
    if(Array.isArray(data.lights)) for(const row of data.lights.slice(-4096)) {
      if(Array.isArray(row) && cell(row[0]) && validMask(row[1])) localLights.set(row[0],row[1]);
    }
  } catch { game.reset(); }
}

function read() {
  r=game.records();
  text("score",r.score);
  text("visits",r.visits);
  text("sector",label(r.z));
  text("target",pos({x:r.tx,y:r.ty}));
  text("distance",r.distance);
  text("position",pos(r));
  // Keep the form ready before the user opens it. A delayed details
  // toggle event must never overwrite edits to the coordinate fields.
  $("x").value=r.x;
  $("y").value=r.y;
  text("visitsLabel",r.visits===1?"visit":"visits");
  tell(r.message);
  if(!camera || Math.abs(delta(r.x,camera.x))+Math.abs(delta(r.y,camera.y))>2) camera={x:r.x,y:r.y};
  water?.move({x:r.x,y:r.y,h:r.h,c:color});
  lastChart=-1000;
}
function order(line) {
  if(!game) return;
  visited=true;
  game.update(1,line);
  read();
  persist();
}
function clearHeld() {
  destination=null;
  clearInterval(again);
  if(held) document.querySelector('[data-key="'+held+'"]').classList.remove("active");
  held=null;
  heldPointer=null;
}
function halt() {
  clearHeld();
  stickVec=null;
  stickDir=null;
  if(!inStickEvent) sailingStick?.reset();
}
function hold(key) {
  clearHeld();
  held=key;
  document.querySelector('[data-key="'+key+'"]').classList.add("active");
  if(race) return;
  order(key);
  again=setInterval(()=>order(key),110);
}
function steer(p) {
  if(!p) return;
  halt();
  destination=race ? sprintTarget(race.lane.state,p.x,p.y) : p;
  courseAt=0;
}
function adjustCourse(time) {
  if(!destination || time<courseAt) return;
  const dx=delta(destination.x,r.x),dy=delta(destination.y,r.y);
  if(!dx && !dy) { destination=null; tell(r.message); return; }
  order(Math.abs(dx)>=Math.abs(dy) ? dx>0?"d":"a" : dy>0?"s":"w");
  courseAt=time+100;
  if(r.x===destination.x && r.y===destination.y) destination=null;
  else tell("Sailing to "+pos(destination)+". Tap an arrow to take the helm.");
}

function map(boats) {
  const mask=water?.lights.get(r.z)??0;
  text("lit",mask.toString(2).replaceAll("0","").length);
  text("nearby",boats.length);
  ctx.fillStyle="#132947";
  ctx.fillRect(0,0,256,256);
  ctx.fillStyle="#244564";
  for(let i=0;i<=256;i+=32) {
    ctx.fillRect(0,i,256,1);
    ctx.fillRect(i,0,1,256);
  }
  const px=x=>(x%64)*4+2;
  function dot(x,y,radius,c) {
    ctx.fillStyle=c;
    ctx.beginPath();
    ctx.arc(px(x),px(y),radius,0,Math.PI*2);
    ctx.fill();
  }
  for(let i=0;i<16;i++) {
    const x=8+16*(i%4),y=8+16*(i>>2);
    dot(x,y,8,mask&(1<<i)?"#ffbc5c55":"#001c36");
    dot(x,y,4,mask&(1<<i)?"#ffdb83":"#6688a4");
    if(race?.lane.state.mask&(1<<i)) dot(x,y,5,"#78ffe3");
  }
  for(const p of boats) if(sector(p.x,p.y)===r.z) dot(p.x,p.y,4,hulls[p.c]);
  const {x:tx,y:ty}=aim??{x:r.tx,y:r.ty};
  if(sector(tx,ty)===r.z) {
    ctx.strokeStyle="#ffd878";ctx.lineWidth=3;
    ctx.strokeRect(px(tx)-11,px(ty)-11,22,22);
  }
  if(rivalPose) {dot(rivalPose.x,rivalPose.y,11,"#fff");dot(rivalPose.x,rivalPose.y,8,"#152948");}
  const me=race?.lane.state??r;
  dot(me.x,me.y,9,"#15162c");dot(me.x,me.y,6,"#78ffe3");
  if(destination && sector(destination.x,destination.y)===r.z) dot(destination.x,destination.y,3,"#ffffff");
}
function render(time) {
  requestAnimationFrame(render);
  if(document.hidden) return;
  if(race) sailSprint(time);
  if(time-lastFrame<1000/(reduced.matches?20:race?120:48)) return;
  const ease=reduced.matches ? 1 : 1-Math.exp(-(time-lastFrame)/46);
  lastFrame=time;
  if(!race) adjustCourse(time);
  if(!water) return;
  if(time-lastChart>135) {
    lastChart=time;
    const seen=water.nearby();
    others=seen.map(p=>({...(ledgers.get(p.id)??p),h:p.h,c:p.c,to:p}));
    // Avoid retaining previous samples through a chain of references.
    ledgers=new Map(others.map(p=>[p.id,p]));
    map(seen);
  }
  function slide(now,next,k) {
    for(const axis of ["x","y"]) now[axis]=wrap(now[axis]+delta(next[axis],now[axis])*k);
  }
  if(!race) slide(camera,r,ease);
  for(const boat of others) slide(boat,boat.to,reduced.matches?1:1-Math.pow(1-ease,.3));
  paint(sea,{me:{...camera,c:color,h:race?.lane.state.h??r.h},others,lights:water.lights,time:reduced.matches?0:time,
    target:aim??{x:r.tx,y:r.ty}});
}
function link(privateCode) {
  const url=new URL("./",guest ? "https://id-launchpad.developing-today.workers.dev/try/reach/" : location.href);
  const params=new URLSearchParams({meet:r.x+","+r.y});
  if(privateCode) params.set("invite",privateCode);
  url.hash=params;
  return url.href;
}
function switchMode(mode,invite,at) {
  finishSprint();
  halt();
  water?.close();
  water=null;
  ticket="";
  $("link").value="";
  $("copy").disabled=true;
  $("share").hidden=mode!=="cloud";
  const name={offline:"Offline",cloud:"Cloudflare",host:"Iroh"}[mode];
  text("mode",name);
  text("oceanTrust",{
    offline:"Local play. This browser keeps your chart. No crew messages leave it.",
    cloud:"Centralized. Cloudflare owns the shared chart and decides which boats are visible. It accepts reported positions and cannot verify routes.",
    host:"Decentralized. Iroh peers merge beacon sightings without a referee. Trust your crew to report positions honestly. Relays carry the traffic."
  }[mode]);
  text("status",mode==="offline"?"Sailing solo.":"Connecting…");
  for(const id of ["offline","cloud","host"]) $(id).setAttribute("aria-pressed",String(mode===id));
  if(at) order(travel(at));
  else if(mode==="cloud" && !visited) {
    // Choose one of 128 harbors for a new public voyage. Explicit links
    // and existing journeys always stay at their requested coordinates.
    const port=crypto.getRandomValues(new Uint8Array(1))[0]%128;
    order(travel({x:4+64*(port%16),y:8+64*Math.floor(port/16)}));
  }
  const session=new Water(mode,{
    ticket:code=>{
      if(water!==session) return;
      ticket=code;
      $("link").value=link(ticket);
      $("copy").disabled=false;
    },
    status:message=>{
      if(water!==session) return;
      text("status",message);
      text("mode",/full|reconnect|lost|could not|disconnected|failed/i.test(message) ? name+" · !":name);
    }
  },invite);
  water=session;
  if(mode==="offline") water.lights=localLights;
  ledgers.clear();
  read();
}
async function copy(url) {
  try {
    await navigator.clipboard.writeText(url);
    text("status","Link copied. Meet at "+pos(r)+".");
  } catch {
    $("link").value=url;
    $("link").focus();$("link").select();
    text("status","Copy the selected link manually.");
  }
}
function controls() {
  const directions={ArrowUp:"w",ArrowLeft:"a",ArrowDown:"s",ArrowRight:"d"};
  function direction(e) { return directions[e.key]??(/^[wasd]$/i.test(e.key)?e.key.toLowerCase():null); }
  addEventListener("keydown",e=>{
    if(e.key==="Escape") { halt(); $("crew").open=false; return; }
    if(e.target?.matches?.("input,textarea,select") || e.target?.isContentEditable || e.ctrlKey || e.metaKey || e.altKey) return;
    const key=direction(e);
    if(key) { e.preventDefault(); if(!e.repeat) hold(key); }
  });
  addEventListener("keyup",e=>{ if(held && direction(e)===held) halt(); });
  for(const button of document.querySelectorAll("[data-key]")) {
    button.oncontextmenu=e=>e.preventDefault();
    button.onpointerdown=e=>{
      if(!e.isPrimary || e.button!==0) return;
      try { button.setPointerCapture?.(e.pointerId); } catch {}
      hold(button.dataset.key);
      heldPointer=e.pointerId;
    };
    button.onclick=e=>{ if(!e.detail) { halt(); if(race) {
      const p=race.lane.state, key=button.dataset.key;
      steer({x:p.x+(key==="d")-(key==="a"),y:p.y+(key==="s")-(key==="w")});
    } else order(button.dataset.key); } };
    button.onpointerup=button.onpointercancel=button.onlostpointercapture=e=>{
      if(held===button.dataset.key && heldPointer!==null && e.pointerId===heldPointer) halt();
    };
  }
  const helmControls=document.querySelector("#sailingHelmControls");
  const padToggle=document.querySelector("#sailingPadToggle");
  const syncSailingPad=()=>{
    if(helmControls?.dataset) helmControls.dataset.padStyle=sailingPadStyle;
    if(padToggle) {
      padToggle.textContent=sailingPadStyle==="stick" ? "Pad: Stick" : "Pad: D-pad";
      padToggle.setAttribute?.("aria-pressed",String(sailingPadStyle==="stick"));
    }
  };
  syncSailingPad();
  if(padToggle && typeof padToggle==="object") {
    padToggle.onclick=()=>{
      halt();
      sailingPadStyle=setPadStyle(sailingPadStyle==="stick" ? "dpad" : "stick");
      syncSailingPad();
    };
  }
  const stickHost=document.querySelector("#sailingStick");
  if(stickHost && typeof stickHost.addEventListener==="function") {
    sailingStick=createVirtualStick({
      container:stickHost,
      mode:"8way",
      labels:{n:"N",w:"W",s:"S",e:"E"},
      className:"reach-stick",
      active:()=>!document.hidden && Boolean(game),
      onChange:st=>{
        inStickEvent=true;
        try {
          if(race) {
            if(st.magnitude>0) {
              destination=null;
              stickVec={x:st.x,y:st.y};
            } else {
              stickVec=null;
            }
            return;
          }
          stickVec=null;
          const nextDir=st.magnitude>0
            ? (Math.abs(st.x)>Math.abs(st.y) ? (st.x>0 ? "d" : "a") : (st.y>0 ? "s" : "w"))
            : null;
          if(nextDir===stickDir) return;
          stickDir=nextDir;
          if(nextDir) hold(nextDir);
          else clearHeld();
        } finally {
          inStickEvent=false;
        }
      },
    });
  }
  sea.onclick=e=>steer(worldAt(sea,camera,e.clientX,e.clientY));
  chart.onclick=e=>steer(chartTarget(chart.getBoundingClientRect(),e.clientX,e.clientY,r.x,r.y));
  const here=()=>location.hash.slice(1);
  const clearLink=()=>{ if(!guest) history.replaceState(null,"",location.pathname+location.search+"#free"); };
  if(guest) $("cloud").textContent="Cloudflare ↗";
  $("cloud").onclick=()=>{
    if(guest) { window.open(link(),"_blank","noopener,noreferrer"); return; }
    switchMode("cloud",null,meeting(here())); clearLink(); };
  $("offline").onclick=()=>{ switchMode("offline"); clearLink(); };
  $("host").onclick=()=>{ switchMode("host"); clearLink(); };
  $("join").onclick=()=>{
    const input=$("invite").value.trim();
    const data=input.includes("#")?input.slice(input.indexOf("#")+1):input;
    const code=new URLSearchParams(data).get("invite")??data;
    if(!validTicket(code)) { text("status","Paste an Aurora Reach invitation."); return; }
    switchMode("host",code,meeting(data));
    $("invite").value="";clearLink();
  };
  $("copy").onclick=()=>{ if(ticket) copy($("link").value=link(ticket)); };
  $("share").onclick=()=>copy(link());
  $("travel").onsubmit=e=>{
    e.preventDefault();
    const x=$("x").valueAsNumber,y=$("y").valueAsNumber;
    if(!cell(x) || !cell(y)) return;
    finishSprint();halt();order(travel({x,y}));$("crew").open=false;
  };
  $("crew").querySelector("summary").onclick=()=>{
    if(!$("crew").open) {
      halt();

      if(ticket) $("link").value=link(ticket);
    }
  };
  function tint() {
    for(const el of document.querySelectorAll("[data-hull]")) {
      el.setAttribute("aria-pressed",String(Number(el.dataset.hull)===color));
      el.onclick=()=>{color=Number(el.dataset.hull);tint();if(!race) read();persist();};
    }
  }
  tint();
  const params=new URLSearchParams(here());
  if(validTicket(params.get("invite"))) {
    $("invite").value=location.href;
    $("crew").open=true;
    text("status","Invitation ready. Choose Join to connect through Iroh.");
  } else if(meeting(here())) tell("Meeting link ready. Choose Cloudflare in Crew & ship to sail there.");
  addEventListener("pointerup",e=>{ if(heldPointer!==null && e.pointerId===heldPointer) halt(); });
  addEventListener("pointercancel",e=>{ if(heldPointer!==null && e.pointerId===heldPointer) halt(); });
  addEventListener("blur",halt);
  document.addEventListener("visibilitychange",()=>{ if(document.hidden) halt(); else race?.clock.reset(performance.now()); });
  addEventListener("pagehide",()=>{ finishSprint();halt();persist();water?.close(); });
  addEventListener("pageshow",e=>{ if(e.persisted) switchMode("offline"); });
}
const deepLink = new URLSearchParams(location.hash.slice(1));
const ocean = location.hash==="#free" || meeting(location.hash) || validTicket(deepLink.get("invite"));
const tactical=location.hash==="#rescue";
const live=!tactical&&!ocean;
if (new URLSearchParams(location.search).get("cabinet")==="1") {
  document.body.dataset.cabinet="1";
  const saves=$("id-save-status");
  if (live && saves) $("surf").append(saves);
}
$("surf").hidden=!live;
$("rescue").hidden=!tactical;
$("sailing").hidden=!ocean;
document.body.classList.toggle("campaign",tactical);
document.body.classList.toggle("surfing",live);
addEventListener("hashchange",()=>location.reload());
try {
  // Retain the installed bytes for isolated Wake Rush playback. Replays
  // cannot provide a URL or cause a second network request.
  let bytes=guest ? Uint8Array.from(atob(guest),c=>c.charCodeAt(0)) : null;
  const url="../player/apps/aurora-reach-web.wasm";
  if(live && !bytes) {
    const response=await fetch(url);
    if(!response.ok)throw Error("Unable to load Wake Rush.");
    bytes=await response.arrayBuffer();
  }
  game=bytes ? await WebWasmApp.instantiate(bytes) : await WebWasmApp.load(url);
  if(ocean) {
    document.title="Free sail · Aurora Reach";
    restore();
    read();
    switchMode("offline");
    controls();
    replayControls();
    requestAnimationFrame(render);
  } else if(tactical) {
    document.title="Last Rescue · Aurora Reach";
    mountRescue(game);
  } else mountSurf(game,()=>WebWasmApp.instantiate(bytes));
} catch (error) {
  text("surfMessage","Couldn’t load Wake Rush. Reload the game to try again.");
  text("dispatch","Unable to load the rescue boat. Reload to try again.");
  tell("Unable to load the voyage. Reload Aurora Reach to try again.");
  console.error(error);
}
