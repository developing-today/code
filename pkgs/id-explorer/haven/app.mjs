import { WebWasmApp } from "../runtime.mjs";
import { drawScene } from "./scene.mjs";
import { startPlayerPresence } from "../community/presence.mjs";

if (typeof OFFLINE_SITE !== "string") {
  startPlayerPresence({ appId: "sky-courier" });
}


const $=id=>document.getElementById(id);
const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const key="id.sky-courier.v1";
if (globalThis.idSaveStorage) {
  $("save-help").textContent = "Your solo voyage saves locally with private cloud backup on by default. Dock supplies stay separate.";
}
if (new URLSearchParams(location.search).get("cabinet")==="1") {
  document.body.dataset.cabinet="1";
  const saves=$("id-save-status");
  if (saves) $("save-help").after(saves);
}
const ports=["Fern","Ember","Halo"];
const names=["Food","Ore","Prism"];
const pets=["Pip","Mica","Nova"];
const format="sky-courier/v1";
let guest, bytes, art, serial=0, lastSave, broken=false;
function el(tag,text,classes) {
  const node=document.createElement(tag);
  if (text!=null) node.textContent=text;
  if (classes) node.className=classes;
  return node;
}
function command(label,cmd,disabled,style) {
  const node=el("button",label,style);
  node.type="button";
  node.dataset.command=cmd;
  node.disabled=disabled;
  node.onclick=()=>play(cmd);
  return node;
}
const used=r=>r.cargo.reduce((a,b)=>a+b,0);

// The price and the target are always from the current Roc frame.
function tip(r) {
  if (r.won) return "Delivered! "+r.app_result.score+" points. Beat your flight count on a new route.";
  const sell=r.imported.findIndex((n,i)=>n && r.destinations[i]===r.port);
  if (sell!==-1) return "Sell your "+names[sell].toLowerCase()+" here for "+r.prices[sell]+" credits each.";
  const i=r.cargo.findIndex(n=>n);
  if (i!==-1) {
    const at=r.destinations[i];
    if (at===r.port) return "Only imports count. Fly your "+names[i].toLowerCase()+" out and back or resell it here.";
    return "Fly to "+ports[at]+" and sell "+names[i].toLowerCase()+" at "+r.market[at][i]+" each.";
  }
  const missing=r.delivered.findIndex((n,j)=>n<r.required[j]);
  const j=r.port;
  if (r.credits<r.prices[j]) return "Fly to Fern to buy cheaper food.";
  if (missing!==-1 && r.delivered[j]>=r.required[j] && missing!==j) return "For your next delivery, buy "+names[missing].toLowerCase()+" at "+ports[missing]+".";
  return "Buy "+names[j].toLowerCase()+" for "+r.prices[j]+" each. Fly to "+ports[r.destinations[j]]+" and sell for "+r.market[r.destinations[j]][j]+".";
}
function paint(flying=false) {
  const r=guest.records();
  document.body.dataset.ready="true";
  $("voyage").textContent="Solo · Voyage "+r.voyage;
  $("wallet").replaceChildren(el("b",r.credits+" cr"),el("span","Goal "+r.goal+" cr"));
  $("station").textContent=ports[r.port]+" · "+["Greenhouse","Foundry","Observatory"][r.port];
  $("flights").textContent=r.flights+" flights";
  $("coach").textContent=tip(r);
  $("request").textContent=r.won?"Voyage complete":"Market · "+ports[r.port];
  $("pack").textContent="Cargo "+used(r)+"/"+r.capacity;
  $("next").hidden=!r.won;
  $("report").textContent=r.message;
  const state=[r.port,r.pet,r.tier,r.voyage,r.flights].join("-");
  if (art!==state) {
    drawScene($("scene"),{port:r.port,pet:r.pet,tier:r.tier,decor:Math.min(3,r.voyage-1),visitors:r.tier,travel:flying});
    art=state;
  }
  $("routes").replaceChildren(...ports.map((name,i)=>{
    const b=command(name,"fly "+i,r.won||i===r.port,"route");
    b.append(el("span",r.market[i].join(" · ")),el("small",i===r.port?"Here":"Fly →"));
    b.setAttribute("aria-label",(i===r.port?"At ":"Fly to ")+name+". "+names.map((n,j)=>n+" "+r.market[i][j]).join(", "));
    return b;
  }));
  $("market").replaceChildren(...names.map((name,i)=>{
    const row=el("div",null,"goods");
    const info=el("div");
    const buy=command("Buy "+r.prices[i],"buy "+i,r.won || used(r)>=r.capacity || r.credits<r.prices[i],i===r.port?"hot":"");
    const sell=command("Sell "+r.prices[i],"sell "+i,r.won || !r.cargo[i],r.imported[i] && r.destinations[i]===r.port?"hot":"");
    buy.setAttribute("aria-label","Buy "+name+" for "+r.prices[i]);
    sell.setAttribute("aria-label","Sell "+name+" for "+r.prices[i]);
    info.append(el("b",name+" × "+r.cargo[i],"good"+i),el("span","→ "+ports[r.destinations[i]]+" "+r.delivered[i]+"/"+r.required[i]));
    row.append(info,buy,sell);
    return row;
  }));
  $("tier").textContent="Growth "+r.tier+"/3";
  $("growth").textContent=pets[r.pet]+(r.tier===3?" has unlocked all seven slots.":" expands your cargo hold every two flights.");
  $("pets").replaceChildren(...pets.map((name,i)=>{
    const b=command(name,"pet "+i,r.won);
    b.setAttribute("aria-pressed",String(i===r.pet));
    return b;
  }));
}
function serialized() {return JSON.stringify({format,snapshot:guest.snapshot()});}
function save() {
  const message=$("storage");
  try {
    if (broken || saveStorage().getItem(key)!==lastSave) throw new Error();
    lastSave=serialized();
    saveStorage().setItem(key,lastSave);
    message.textContent="Cached locally; syncs to Cloudflare when signed in on Launchpad.";
  } catch {
    message.textContent="Local cache unavailable or changed in another tab. Save a file to keep this voyage.";
    $("report").textContent+=" Save a file to keep this voyage.";
  }
}
function play(cmd) {
  if (!guest) return;
  serial++;
  const focused=document.activeElement?.dataset?.command;
  guest.update(1,cmd);
  paint(cmd.startsWith("fly "));
  save();
  if (focused) document.querySelector('[data-command="'+focused+'"]')?.focus({preventScroll:true});
}
async function decode(raw) {
  if (typeof raw!=="string" || raw.length>4096) throw new Error();
  const data=JSON.parse(raw);
  if (data?.format!==format || typeof data.snapshot!=="string" || !data.snapshot || data.snapshot.length>1024) throw new Error();
  const candidate=await WebWasmApp.instantiate(bytes);
  candidate.restore(data.snapshot);
  if (candidate.snapshot()!==data.snapshot || candidate.records()?.app_id!=="sky-courier") throw new Error();
  return candidate;
}
$("next").onclick=()=>play("next");
$("reset").onclick=()=>{if(guest && confirm("Restart this voyage and clear its cargo?")) play("reset");};
$("download").onclick=()=>{
  if (!guest) return;
  const a=el("a");
  a.href=URL.createObjectURL(new Blob([serialized()],{type:"application/json"}));
  a.download="sky-courier.json";
  a.click();
  setTimeout(()=>URL.revokeObjectURL(a.href),30000);
};
$("import").onclick=()=>$("file").click();
$("file").onchange=async()=>{
  const file=$("file").files[0];
  $("file").value="";
  if (!guest || !file) return;
  const ticket=++serial;
  try {
    if (file.size>4096) throw new Error();
    const loaded=await decode(await file.text());
    if (ticket!==serial) throw new Error();
    if(!confirm("Replace your current voyage with this one?")) return;
    guest=loaded;
    broken=false;
    paint();
    save();
  } catch { $("storage").textContent="Unable to open this voyage. Your current game is unchanged."; }
};
async function boot() {
  try {
    if (typeof SKY_COURIER_BYTES==="string") {
      bytes=Uint8Array.from(atob(SKY_COURIER_BYTES),s=>s.charCodeAt(0)).buffer;
    } else {
      const response=await fetch("../player/apps/sky-courier-web.wasm");
      if (!response.ok) throw new Error();
      bytes=await response.arrayBuffer();
    }
    guest=await WebWasmApp.instantiate(bytes);
    try {
      lastSave=saveStorage().getItem(key);
      if (lastSave!==null) guest=await decode(lastSave);
    } catch {
      broken=true;
      $("storage").textContent="Couldn’t load a browser save. Use Save to file to keep your new voyage.";
    }
    paint();
  } catch {
    $("coach").textContent="Couldn’t start the ship. Check your connection, then reload this page.";
  }
}
if (typeof OFFLINE_SITE==="string") {
  for (const [id,path] of [["social","haven/?dock=1"],["puzzle","signal/"],["planner","crew/"]]) {
    const link=$(id);
    link.href=OFFLINE_SITE+"/try/"+path;
    link.target="_blank";
    link.rel="noopener noreferrer";
  }
  $("solo").setAttribute("aria-current","page");
} else {
  import("./dock.mjs").then(({setupDock})=>setupDock(pets,names)).catch(()=>{
    $("status").textContent="The shared dock didn’t load. Check your connection and refresh.";
    function fallback() {
      const dock=location.hash==="#dock" || (!location.hash && new URLSearchParams(location.search).has("dock"));
      $("dock").hidden=!dock;
      $("fly").hidden=dock;
    }
    window.addEventListener("hashchange",fallback);
    fallback();
  });
}
boot();
