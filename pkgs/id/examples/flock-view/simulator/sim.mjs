// Pure-JS browser UI controller for `engine.mjs`/`render.mjs`/`saves.mjs`/`thread.mjs`;
// invokes no Wasm guest ABI exports (see `../../roc-web-wasm/ABI.md` for ABI v1).
import {createFlock,resetFlock,resizeFlock,stepScene,settleScene,WIDTH,HEIGHT,MAX_BIRDS,MAX_FLOCKS,MAX_CENTERS} from "./engine.mjs";
import {renderer} from "./render.mjs";
import {encode,decode,MAX_BYTES,getSave,listSaves,deleteSave,putSave} from "./saves.mjs";

const $=id=>document.getElementById(id);
const sky=$("sky"), files=$("library"), num=n=>n.toLocaleString("en-US");
const colors=["#13263d","#883f37","#224939","#59366d","#f9f1cd","#005970"];
const build=(name,index,start,centers,count,mode="route")=>createFlock({
  name, color:colors[index%colors.length], seed:137+index*733, count,
  start,centers,mode, speed:130, spread:145, radius:104,
  pull:.76, alignment:1.12, cohesion:.84, separation:1.37,
});

function initial() {
  const swifts=build("Swifts",0,{x:212,y:298},[{x:696,y:136},{x:1031,y:337},{x:305,y:451}],196);
  const terns=build("Terns",1,{x:938,y:232},[{x:590,y:349}],92,"orbit");
  terns.config.speed=99;
  terns.config.radius=140;
  return {flocks:[swifts,terns],selected:0,rate:1,trails:false,guides:true,tick:0};
}

let world=initial(), center=0, placing="", drag=null, ready=false, playing=false;
let revision=0, invalid=true, savedAt=0, lastFrame=0, lastStats=0, frames=0, debt=0;
const active=()=>world.flocks[world.selected], config=()=>active().config;
const total=()=>world.flocks.reduce((n,f)=>n+f.config.count,0);
const painter=renderer($("land"),$("birds"),sky,()=>{invalid=true;});
const baseHint="Drag a numbered center to steer. Move the flag to restart the selected flock there.";
function hint(text=baseHint) {
  $("hint").textContent=text;
  $("hint").classList.toggle("emphasis",text!==baseHint);
}
const help={
  route:"Visit numbered centers in order. With one center the flock circles nearby.",
  orbit:"Circle the centers at the chosen radius. Birds divide evenly between centers.",
  split:"Split the flock between centers. Birds bank and regroup as you move them.",
};

// Run small flocks directly. A worker can take as long as it needs for
// large flocks, while the last completed tick stays playable and saveable.
let worker, pending, spare=[];
function stepState() {
  // Even a cancelled request owns its worker buffer until the reply arrives.
  $("step").disabled=playing || !!pending;
}
function stopWorker() {
  const manual=pending?.manual && !pending.cancelled;
  worker?.terminate();
  worker=null;
  pending=null;
  stepState();
  hint(manual
    ?"Background step failed before committing. Press Step to retry with local simulation."
    :"Background simulation is unavailable. Try fewer birds if flight slows down.");
}
function startWorker() {
  try {
    // The portable build contains a bundled worker. The hosted app uses
    // only its own module URL under the Launchpad content security policy.
    const code=document.getElementById("worker-code")?.textContent;
    const src=code ? URL.createObjectURL(new Blob([code],{type:"text/javascript"})) : new URL("./thread.mjs",import.meta.url);
    worker=new Worker(src,{type:"module"});
    if(code) URL.revokeObjectURL(src);
    worker.onmessage=({data})=>{
      const job=pending;
      pending=null;
      stepState();
      if(!job) return;
      if(job.cancelled) {spare=data;return;}
      spare=world.flocks;
      for (let i=0;i<data.length;i++) data[i].config=world.flocks[i].config;
      world.flocks=data;
      world.tick+=job.steps;
      invalid=true;
      if(job.manual) changed(false,false); // save the committed frame, not the submitted one
    };
    worker.onerror=event=>{
      event.preventDefault();
      stopWorker();
    };
  } catch { worker=null; }
}
function simulate(steps,manual=false) {
  if(total()>=3000 && worker) {
    const flocks=world.flocks.map((f,i)=>{
      let data=spare[i]?.data;
      if(data?.length!==f.data.length || data===f.data) data=new Float32Array(f.data.length);
      data.set(f.data);
      return {...f,data};
    });
    pending={steps,manual,cancelled:false};
    stepState();
    spare=[];
    try {worker.postMessage({flocks,steps},flocks.map(f=>f.data.buffer));}
    catch {stopWorker();}
    return;
  }
  for(let i=0;i<steps;i++) stepScene(world.flocks);
  world.tick+=steps;
  invalid=true;
  if(manual) changed(false,false);
}
function run(value) {
  playing=value;
  if(pending) pending.cancelled=true;
  revision++;
  lastFrame=performance.now();
  debt=0;
  $("play").querySelector("span").textContent=playing?"Pause":"Play";
  $("play").querySelector("use").setAttribute("href",playing?"#pause":"#playIcon");
  stepState();
  $("perf").textContent=playing?"Flying":"Paused";
  frames=0;
  lastStats=lastFrame;
  invalid=true;
}
function clock(now) {
  if(playing && !document.hidden) {
    debt=Math.min(4,debt+Math.max(0,now-lastFrame)*world.rate*.06);
    if(!pending && debt>=1) {
      // A very large flock can exceed the frame budget. Slow simulation
      // time instead of issuing an unbounded backlog of worker messages.
      const n=Math.min(Math.floor(debt),total()>100000?1:4);
      debt-=n;
      simulate(n);
    }
  }
  lastFrame=now;
  if(invalid) {
    const count=total();
    const render=painter.paint(world,center,count);
    const sec=Math.floor(world.tick/60), stamp=String(Math.floor(sec/60)).padStart(2,"0")+":"+String(sec%60).padStart(2,"0");
    $("tick").textContent=stamp;
    $("tick").dataset.tick=world.tick;
    $("tick").title="Tick "+num(world.tick);
    const engine=worker && count>=3000 ? "Worker" : "Local";
    const legend=render+" · Shared airspace"+" · "+engine+" · "+num(count)+(count===1?" bird":" birds");
    if($("system").textContent!==legend) $("system").textContent=legend;
    if(playing && ++frames && now-lastStats>=1000) {
      $("perf").textContent=Math.round(1000*frames/(now-lastStats))+" fps";
      frames=0;
      lastStats=now;
    }
    invalid=false;
  }
  requestAnimationFrame(clock);
}

const ranges=[
  ["speed","Speed",20,300,1],["radius","Turn radius",10,200,1],
  ["pull","Center attraction",0,2,.01],["cohesion","Cohesion",0,2,.01],
  ["alignment","Alignment",0,2,.01],["separation","Separation",0,2,.01],
  ["spread","Start spread",5,250,1],
];
function rangeValue(key) {
  const value=config()[key];
  $("out-"+key).textContent=key==="speed"?value+" / s":$(key).max==="2"?value.toFixed(2):value;
}
for(const [key,label,min,max,step] of ranges) {
  const row=document.createElement("div"), range=document.createElement("input");
  row.innerHTML='<div class="slider"><label for="'+key+'">'+label+'</label><output id="out-'+key+'"></output></div>';
  Object.assign(range,{id:key,type:"range",min,max,step});
  row.append(range);
  $(key==="speed" || key==="radius"?"sliders":"behavior").append(row);
  range.oninput=()=>{
    config()[key]=range.valueAsNumber;
    rangeValue(key);
    if(key==="spread") restart();
    changed();
  };
}
function fill(select,entries,current) {
  select.replaceChildren(...entries.map((name,i)=>new Option(name,String(i))));
  select.value=String(current);
}
function coords() {
  const c=config(), goal=c.centers[center];
  for(const axis of ["x","y"]) {
    $("start"+axis.toUpperCase()).value=Math.round(c.start[axis]);
    $("center"+axis.toUpperCase()).value=Math.round(goal[axis]);
  }
}
function controls() {
  const c=config(), n=total();
  center=Math.min(center,c.centers.length-1);
  $("population").textContent=num(n)+(n===1?" bird":" birds")+" · "+world.flocks.length+(world.flocks.length===1?" flock":" flocks");
  $("flockTotal").textContent=world.flocks.length;
  fill($("flock"),world.flocks.map(f=>f.config.name+" · "+num(f.config.count)),world.selected);
  fill($("center"),c.centers.map((_,i)=>"Center "+(i+1)),center);
  $("target").disabled=c.mode!=="route" || c.centers.length===1;
  $("removeCenter").disabled=c.centers.length===1;
  $("addCenter").disabled=c.centers.length>=MAX_CENTERS;
  $("newFlock").disabled=world.flocks.length>=MAX_FLOCKS || n>=MAX_BIRDS;
  $("removeFlock").disabled=world.flocks.length===1;
  $("count").max=MAX_BIRDS-n+c.count;
  for(const k of ["name","color","mode","count","seed"]) $(k).value=c[k];
  for(const [key] of ranges) {$(key).value=c[key];rangeValue(key);}
  $("modeHelp").textContent=help[c.mode];
  $("rate").value=world.rate;
  $("trails").checked=world.trails;
  $("guides").checked=world.guides;
  coords();
  invalid=true;
}
function changed(refresh=false,interrupt=true) {
  if(interrupt && pending) pending.cancelled=true;
  revision++;
  invalid=true;
  if(refresh) controls();
  scheduleSave();
}
function restart() {
  resetFlock(active());
  settleScene(world.flocks,active());
  painter.reset();
  changed();
}
function tool(id="") {
  placing=id;
  for (const key of ["placeStart","addCenter"]) $(key).setAttribute("aria-pressed",String(key===id));
  if(id) {
    world.guides=$("guides").checked=true;
    invalid=true;
  }
  hint(id==="addCenter" ? "Tap the sky to add a center for "+config().name+"." :
    id==="placeStart" ? "Tap the sky to move the start and relaunch "+config().name+"." : baseHint);
}
function selectFlock(i) {
  world.selected=i;
  center=active().target;
  tool();
  changed(true);
}
$("flock").onchange=e=>selectFlock(Number(e.target.value));
$("center").onchange=e=>{center=Number(e.target.value);coords();invalid=true;};
$("newFlock").onclick=()=>{
  const i=world.flocks.length;
  const x=120+(307*i)%910, y=135+(201*i)%360;
  world.flocks.push(build("Flock "+(i+1),i,{x,y},[{x:WIDTH-x,y:HEIGHT-y}],Math.min(120,MAX_BIRDS-total())));
  settleScene(world.flocks,world.flocks[i]);
  selectFlock(i);
  hint("Drag the new flag to change the start. Add a center to extend the flight.");
};
$("removeFlock").onclick=()=>{
  if(world.flocks.length<=1 || !confirm("Remove "+config().name+" from this flight?")) return;
  world.flocks.splice(world.selected,1);
  settleScene(world.flocks);
  selectFlock(Math.min(world.selected,world.flocks.length-1));
};
$("target").onclick=()=>{active().target=center;changed();hint("Heading to center "+(center+1)+".");};
$("removeCenter").onclick=()=>{
  const f=active(), c=config();
  if(c.centers.length===1) return;
  c.centers.splice(center,1);
  if(f.target>center) f.target--;
  f.target%=c.centers.length;
  tool();
  changed(true);
};
$("mode").onchange=e=>{config().mode=e.target.value;active().target=center;changed(true);};
$("name").onchange=e=>{config().name=e.target.value.trim()||config().name;changed(true);};
$("color").oninput=e=>{config().color=e.target.value;changed();};
function applyCount(count) {
  const limit=Number($("count").max);
  if(!Number.isInteger(count) || count<1 || count>limit) {
    hint("Choose 1 to "+num(limit)+" birds for this flock. The total limit is "+num(MAX_BIRDS)+".");
    $("count").value=config().count;
    return;
  }
  hint();
  resizeFlock(active(),count);
  settleScene(world.flocks,active());
  painter.reset();
  changed(true);
}
$("count").onchange=e=>applyCount(e.target.valueAsNumber);
for(const button of document.querySelectorAll("[data-size]")) button.onclick=()=>applyCount(Number(button.dataset.size));
$("seed").onchange=e=>{
  if(e.target.value!=="" && e.target.validity.valid) {config().seed=e.target.valueAsNumber;restart();}
  controls();
};
for(const key of ["guides","trails"]) $(key).onchange=e=>{
  world[key]=e.target.checked;
  painter.reset();tool();changed();
};
$("rate").onchange=e=>{world.rate=Number(e.target.value);changed();};
$("restart").onclick=restart;
$("restartAll").onclick=()=>{
  for(const f of world.flocks) resetFlock(f);
  settleScene(world.flocks);
  world.tick=0;
  painter.reset();
  changed();
};
$("play").onclick=()=>run(!playing);
$("step").onclick=()=>{
  if(playing || !ready || pending) return;
  simulate(1,true);
};
$("fullscreen").onclick=()=>{
  const open=document.body.classList.toggle("expanded");
  $("fullscreen").setAttribute("aria-pressed",String(open));
  $("fullscreen").setAttribute("aria-label",open?"Shrink sky":"Expand sky");
};
for(const key of ["addCenter","placeStart"]) $(key).onclick=()=>tool(placing===key?"":key);
for(const kind of ["start","center"]) for(const axis of ["x","y"]) {
  $(kind+axis.toUpperCase()).onchange=e=>{
    if(e.target.value!=="" && e.target.validity.valid) {
      (kind==="start"?config().start:config().centers[center])[axis]=e.target.valueAsNumber;
      if(kind==="start") restart();
      changed();
    }
    coords();
  };
}
document.addEventListener("keydown",event=>{
  if(files.open || event.ctrlKey || event.metaKey || event.altKey) return;
  if(event.key==="Escape") {
    if(placing) tool();
    else if(document.body.classList.contains("expanded")) $("fullscreen").click();
  }
  if(event.target.closest("input,select,button,summary")) {
    if(event.key==="Enter" && event.target.matches("input[type=number],input[type=text]")) event.target.blur();
    return;
  }
  if(event.key===" ") {event.preventDefault(); if(!event.repeat) run(!playing);}
  if(event.target!==sky) return;
  const dir={ArrowUp:[0,-1],ArrowDown:[0,1],ArrowLeft:[-1,0],ArrowRight:[1,0]}[event.key];
  if(!dir) return;
  event.preventDefault();
  const p=config().centers[center], dist=event.shiftKey?20:5;
  p.x=clamp(p.x+dir[0]*dist,WIDTH);
  p.y=clamp(p.y+dir[1]*dist,HEIGHT);
  coords();changed();
});
const clamp=(v,max)=>Math.min(max,Math.max(v,0));
function pointer(e) {
  const b=sky.getBoundingClientRect();
  return {x:clamp((e.clientX-b.left)*WIDTH/b.width,WIDTH),y:clamp((e.clientY-b.top)*HEIGHT/b.height,HEIGHT)};
}
sky.oncontextmenu=e=>e.preventDefault();
sky.onpointerdown=e=>{
  if(drag || e.button!==0 || !ready) return;
  e.preventDefault();
  sky.focus({preventScroll:true});
  const p=pointer(e), c=config();
  if(placing==="addCenter") {
    if(c.centers.length<MAX_CENTERS) {
      center=c.centers.push(p)-1;
      if(c.mode==="route") active().target=center;
    }
  } else if(placing==="placeStart") {
    c.start=p;
    restart();
    tool();changed(true);return;
  } else {
    let d=WIDTH/sky.clientWidth*(e.pointerType==="touch"?27:20), best=null;
    if(world.guides) for(const [i,pt] of [c.start,...c.centers].entries()) {
      const distance=Math.hypot(p.x-pt.x,p.y-pt.y);
      if(distance<=d) {d=distance;best=i-1;}
    }
    if(best===-1) {
      drag={id:e.pointerId,start:true};
    } else {
      if(best!==null) center=best;
      else c.centers[center]=p;
      if(c.mode==="route") active().target=center;
    }
  }
  drag??={id:e.pointerId,start:false};
  sky.setPointerCapture(e.pointerId);
  sky.classList.add("dragging");
  tool();
  changed(true);
};
sky.onpointermove=e=>{
  if(drag?.id!==e.pointerId) return;
  const p=pointer(e);
  if(drag.start) config().start=p;
  else config().centers[center]=p;
  coords();
  // Let the current step finish while a finger tracks a center. The
  // next step uses the newest settings, even if the drag is continuous.
  changed(false,false);
};
function release(e) {
  if(drag?.id!==e.pointerId) return;
  if(drag.start) restart();
  drag=null;
  sky.classList.remove("dragging");
  changed(true);
}
sky.onpointerup=sky.onpointercancel=sky.onlostpointercapture=release;

// Keep a recovery point separate from deliberately named saves. Serialize
// writes so a slower transaction can never roll back a newer edit.
let resume=false, timer, queue=Promise.resolve(), lastAuto="", librarySession=0;
function write(name,bytes) {
  const op=queue.then(()=>putSave(name,bytes));
  queue=op.catch(()=>{});
  return op;
}
function scheduleSave() {
  if(!ready) return;
  clearTimeout(timer);
  timer=setTimeout(autosave,500);
}
async function autosave() {
  if(!ready) return;
  const key=revision+":"+world.tick;
  if(lastAuto===key) return;
  lastAuto=key;
  try {
    await write("@auto",encode(world));
    savedAt=Date.now();
    $("saveState").textContent="Saved on device";
  } catch {
    if(lastAuto===key) lastAuto="";
    $("saveState").textContent="Export to keep";
    if(!files.open) hint("Local storage is unavailable. Use Flights → Export file to keep a copy.");
  }
}
async function refreshFiles(name) {
  const list=await listSaves();
  const select=$("saved");
  select.replaceChildren(...list.map(s=>new Option((s.name==="@auto"?"Autosave":s.name)+" · "+new Date(s.updated).toLocaleString(),s.name)));
  if(name && list.some(s=>s.name===name)) select.value=name;
  if(!list.length) select.append(new Option("No saved flights",""));
  $("load").disabled=!list.length;
  $("delete").disabled=!list.length || select.value==="@auto";
}
if (globalThis.idSaveStorage) {
  document.querySelector('label[for="saveName"]').textContent="Save a private flight";
  window.addEventListener("id-saves-restored",e=>{
    if (e.detail.kind!=="flight") return;
    if (files.open) refreshFiles($("saved").value).catch(()=>{});
    if (e.detail.names.includes("@auto")) {
      // The default scene starts moving before a remote autosave arrives.
      // Never let that scene replace a real flight on the first timer tick.
      if (!files.open && ready && revision<=1 && !lastAuto) {
        getSave("@auto").then(buffer=>{
          if (!buffer || revision>1 || lastAuto || files.open) return;
          run(false);restore(buffer);
        }).catch(()=>hint("Open Flights to check the recovered autosave."));
      } else hint("Autosave recovered. Open Flights to load it.");
    }
  });
}
$("saved").onchange=()=>{$("delete").disabled=$("saved").value==="@auto";};
async function openFiles() {
  if(!ready || files.open) return;
  resume=playing;
  run(false);
  librarySession++;
  $("fileStatus").textContent="";
  $("load").disabled=$("delete").disabled=true;
  files.showModal();
  try {await refreshFiles();}
  catch(error){$("fileStatus").textContent=error.message;}
}
$("files").onclick=openFiles;
$("quickSave").onclick=()=>{
  openFiles();
  $("saveName").focus();
  $("saveName").select();
};
$("closeFiles").onclick=()=>files.close();
// The browser queues close after the dialog disappears. A paused pilot
// can request Step before that event arrives. Do not cancel the new frame
// by pausing a second time, or resume over a newer dialog or manual step.
files.onclose=()=>{
  if(files.open) return;
  librarySession++;
  if(resume && !playing && !(pending?.manual && !pending.cancelled)) run(true);
};
function action(id,fn) {
  const element=$(id);
  const handle=async ()=>{
    const session=librarySession;
    $("fileStatus").textContent="";
    element.disabled=true;
    try {await fn(()=>session===librarySession && files.open);}
    catch(error) { $("fileStatus").textContent=error.message; }
    finally {
      element.disabled=false;
      if(id==="importFile") element.value="";
      if(id==="delete") $("delete").disabled=!$("saved").value || $("saved").value==="@auto";
    }
  };
  if(id==="importFile") element.onchange=handle;
  else element.onclick=handle;
}
action("saveNow",async current=>{
  const name=$("saveName").value.trim();
  if(!name || name==="@auto") throw Error("Enter a name for this flight.");
  const list=await listSaves();
  if(!current() || (list.some(s=>s.name===name) && !confirm("Replace the saved flight “"+name+"”?"))) return;
  await write(name,encode(world));
  if(!current()) return;
  await refreshFiles(name);
  $("fileStatus").textContent="Saved “"+name+"” on this device.";
});
$("saveName").onkeydown=e=>{if(e.key==="Enter") $("saveNow").click();};
action("delete",async()=>{
  const name=$("saved").value;
  const target=globalThis.idSaveStorage ? " and its private backup?" : " from this device?";
  if(!name || name==="@auto" || !confirm("Delete “"+name+"”"+target)) return;
  await deleteSave(name);
  await refreshFiles();
});
function restore(buffer) {
  const restored=decode(buffer);
  settleScene(restored.flocks);
  world=restored;
  resume=false;
  painter.reset();
  selectFlock(restored.selected);
  files.close();
  hint("Flight restored and paused. Press Play to continue.");
}
action("load",async current=>{
  const name=$("saved").value, buffer=await getSave(name);
  if(!current()) return;
  if(!buffer) throw Error("That save is unavailable.");
  restore(buffer);
  $("saveName").value=name==="@auto"?"":name;
});
$("import").onclick=()=>$("importFile").click();
action("importFile",async current=>{
  const file=$("importFile").files[0];
  if(!file) return;
  if(file.size>MAX_BYTES) throw Error("This file is too large to be a flight save.");
  const buffer=await file.arrayBuffer();
  if(current()) {restore(buffer);$("saveName").value="";}
});
action("export",()=>{
  const link=document.createElement("a");
  link.download=($("saveName").value.trim()||"Flight-"+world.tick)+".idsky";
  link.href=URL.createObjectURL(new Blob([encode(world)],{type:"application/octet-stream"}));
  link.click();
  setTimeout(()=>URL.revokeObjectURL(link.href),30000);
  $("fileStatus").textContent="Keep the .idsky file to resume this flight on another device.";
});
if(/IDLaunchpadAndroid\//.test(navigator.userAgent)){
  $("export").hidden=true;
  $("export").style.display="none";
  $("export").parentNode.insertAdjacentText("afterbegin","Use Save for this app.");
}
document.addEventListener("visibilitychange",()=>{
  if(document.hidden && ready) {run(false);autosave();}
});
window.addEventListener("pagehide",autosave);
setInterval(()=>{
  if(playing && !document.hidden && Date.now()-savedAt>=12000) autosave();
},15000);
async function start() {
  $("play").disabled=true;
  document.querySelector("main").inert=true;
  hint();
  try {
    const bytes=await getSave("@auto");
    if(bytes) {
      world=decode(bytes);
      center=active().target;
      hint("Resumed your last flight. Drag a center to steer, or move the flag to restart.");
    }
  } catch(error) {hint(error.message);}
  settleScene(world.flocks);
  ready=true;
  savedAt=Date.now();
  document.querySelector("main").inert=false;
  $("play").disabled=false;
  startWorker();
  controls();
  run(!document.hidden && !matchMedia("(prefers-reduced-motion: reduce)").matches);
  requestAnimationFrame(clock);
}
start();
