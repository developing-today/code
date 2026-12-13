import {mountSurf} from "./surf.mjs";
import {mountRescue} from "./rescue.mjs";
import {WebWasmApp} from "../runtime.mjs";
import {Water,meeting} from "./world.mjs";
import {validTicket} from "./mesh.mjs";
import {paint,hulls,worldAt} from "./sea.mjs";
import {delta,wrap,cell,sector,label,validMask} from "./protocol.mjs";

const $=id=>document.getElementById(id);
const text=(id,value)=>{ if($(id).textContent!==String(value)) $(id).textContent=String(value); };
const sea=$("sea"), chart=$("chart"), ctx=chart.getContext("2d");
const reduced=matchMedia("(prefers-reduced-motion: reduce)");
// Populated only when packaging a local HTML file.
const guest=import.meta.reachGuest;
const saveKey="id.reach.v1";
let game,r,water,color=0,camera,destination,held,again,courseAt=0,ticket="",visited=false;
let ledgers=new Map(),others=[],lastChart=-1000,lastFrame=-1000;
const localLights=new Map();
const tell=message=>text("message",message);
const pos=p=>p.x+", "+p.y;
const travel=({x,y})=>"sail "+x+" "+y;

function persist() {
  try {
    localStorage.setItem(saveKey,JSON.stringify({save:game.snapshot(),color,visited,lights:[...localLights]}));
  } catch { tell("Storage unavailable. This voyage is only in this tab."); }
}
function restore() {
  try {
    const raw=localStorage.getItem(saveKey);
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
function halt() {
  destination=null;
  clearInterval(again);
  if(held) document.querySelector('[data-key="'+held+'"]').classList.remove("active");
  held=null;
}
function hold(key) {
  halt();
  held=key;
  document.querySelector('[data-key="'+key+'"]').classList.add("active");
  order(key);
  again=setInterval(()=>order(key),110);
}
function steer(p) {
  if(!p) return;
  halt();
  destination=p;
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
  const mask=water.lights.get(r.z)??0;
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
  }
  for(const p of boats) if(sector(p.x,p.y)===r.z) dot(p.x,p.y,4,hulls[p.c]);
  if(sector(r.tx,r.ty)===r.z) {
    ctx.strokeStyle="#ffd878";ctx.lineWidth=3;
    ctx.strokeRect(px(r.tx)-11,px(r.ty)-11,22,22);
  }
  dot(r.x,r.y,9,"#15162c");dot(r.x,r.y,6,"#78ffe3");
  if(destination && sector(destination.x,destination.y)===r.z) dot(destination.x,destination.y,3,"#ffffff");
}
function render(time) {
  requestAnimationFrame(render);
  if(document.hidden || time-lastFrame<1000/(reduced.matches?20:48)) return;
  const ease=reduced.matches ? 1 : 1-Math.exp(-(time-lastFrame)/46);
  lastFrame=time;
  adjustCourse(time);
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
  slide(camera,r,ease);
  for(const boat of others) slide(boat,boat.to,reduced.matches?1:1-Math.pow(1-ease,.3));
  paint(sea,{me:{...camera,c:color,h:r.h},others,lights:water.lights,time:reduced.matches?0:time,
    target:{x:r.tx,y:r.ty}});
}
function link(privateCode) {
  const url=new URL("./",guest ? "https://id-launchpad.developing-today.workers.dev/try/reach/" : location.href);
  const params=new URLSearchParams({meet:r.x+","+r.y});
  if(privateCode) params.set("invite",privateCode);
  url.hash=params;
  return url.href;
}
function switchMode(mode,invite,at) {
  halt();
  water?.close();
  water=null;
  ticket="";
  $("link").value="";
  $("copy").disabled=true;
  $("share").hidden=mode!=="cloud";
  const name={offline:"Offline",cloud:"Cloudflare",host:"Iroh"}[mode];
  text("mode",name);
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
    if(e.target.matches("input,textarea") || e.ctrlKey || e.metaKey || e.altKey) return;
    const key=direction(e);
    if(key) { e.preventDefault(); if(!e.repeat) hold(key); }
  });
  addEventListener("keyup",e=>{ if(held && direction(e)===held) halt(); });
  for(const button of document.querySelectorAll("[data-key]")) {
    button.onpointerdown=e=>{
      if(!e.isPrimary || e.button!==0) return;
      button.setPointerCapture(e.pointerId);hold(button.dataset.key);
    };
    button.onclick=e=>{ if(!e.detail) { halt(); order(button.dataset.key); } };
    button.onpointerup=button.onpointercancel=button.onlostpointercapture=()=>{ if(held===button.dataset.key) halt(); };
  }
  sea.onclick=e=>steer(worldAt(sea,camera,e.clientX,e.clientY));
  chart.onclick=e=>{
    const b=chart.getBoundingClientRect();
    const cellAt=(n,len)=>Math.max(0,Math.min(63,Math.floor(n*64/len)));
    steer({x:(r.x&~63)+cellAt(e.clientX-b.left,b.width),y:(r.y&~63)+cellAt(e.clientY-b.top,b.height)});
  };
  const here=()=>location.hash.slice(1);
  const clearLink=()=>{ if(!guest) history.replaceState(null,"",location.pathname); };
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
    halt();order(travel({x,y}));$("crew").open=false;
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
      el.onclick=()=>{color=Number(el.dataset.hull);tint();read();persist();};
    }
  }
  tint();
  const params=new URLSearchParams(here());
  if(validTicket(params.get("invite"))) {
    $("invite").value=location.href;
    $("crew").open=true;
    text("status","Invitation ready. Choose Join to connect through Iroh.");
  } else if(meeting(here())) tell("Meeting link ready. Choose Cloudflare in Crew & ship to sail there.");
  addEventListener("blur",halt);
  document.addEventListener("visibilitychange",()=>{ if(document.hidden) halt(); });
  addEventListener("pagehide",()=>{ halt();persist();water.close(); });
  addEventListener("pageshow",e=>{ if(e.persisted) switchMode("offline"); });
}
const deepLink = new URLSearchParams(location.hash.slice(1));
const ocean = location.hash==="#free" || meeting(location.hash) || validTicket(deepLink.get("invite"));
const tactical=location.hash==="#rescue";
const live=!tactical&&!ocean;
$("surf").hidden=!live;
$("rescue").hidden=!tactical;
$("sailing").hidden=!ocean;
document.body.classList.toggle("campaign",tactical);
document.body.classList.toggle("surfing",live);
addEventListener("hashchange",()=>location.reload());
try {
  game=guest ? await WebWasmApp.instantiate(Uint8Array.from(atob(guest),c=>c.charCodeAt(0))) :
    await WebWasmApp.load("../player/apps/aurora-reach-web.wasm");
  if(ocean) {
    document.title="Free sail · Aurora Reach";
    restore();
    read();
    switchMode("offline");
    controls();
    requestAnimationFrame(render);
  } else if(tactical) {
    document.title="Last Rescue · Aurora Reach";
    mountRescue(game);
  } else mountSurf(game);
} catch (error) {
  text("surfMessage","Couldn’t load Wake Rush. Reload the game to try again.");
  text("dispatch","Unable to load the rescue boat. Reload to try again.");
  tell("Unable to load the voyage. Reload Aurora Reach to try again.");
  console.error(error);
}
