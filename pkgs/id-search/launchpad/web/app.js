import {ServerEscalator, mergeResults} from "./search-core.js";
const $=s=>document.querySelector(s), input=$("#q"), list=$("#results"), status=$("#status");
let local=[], seq=0;
// Worker with main-thread fallback (older WebViews / APK shell without worker support).
let worker=null; try{ worker=new Worker("./index-worker.js",{type:"module"}); }catch{}
let fallback=null;
async function ensureFallback(){ if(!fallback){ const m=await import("./search-core.js");
  fallback=new m.LocalIndex(); } return fallback; }
async function upsert(docs){ if(worker) worker.postMessage({type:"upsert",docs});
  else (await ensureFallback()).addAll(docs); }
function localSearch(q){ const id=++seq;
  if(worker) worker.postMessage({type:"search",id,query:q,opts:{seedIds:["app:atlas"]}});
  else ensureFallback().then(ix=>render(local=ix.search(q,{seedIds:["app:atlas"]}),"local"));
}
if(worker) worker.onmessage=e=>{ if(e.data.type==="results"&&e.data.id===seq)
  render(local=e.data.results,`local · ${e.data.size} docs`); };
function render(rows,label){ status.textContent=label;
  list.innerHTML=rows.map(r=>`<li><b>${r.title}</b> <small>${r.id} · ${r.source} ·
    ${r.provenance} · ${r.score.toFixed(2)}</small><br><small>${r.desc||""}</small></li>`).join("")
    ||"<li><small>No local hits — pause or Enter for server search.</small></li>"; }
// Server escalation: pause (400ms) or Enter only; abort+seq guard in core.
const escalator=new ServerEscalator(async(q,{signal})=>{
    const r=await fetch(`/api/search?q=${encodeURIComponent(q)}`,{signal});
    if(!r.ok) throw new Error(`server ${r.status}`); return (await r.json()).results; },
  {pauseMs:400,onResults:(server,{trigger,error})=>{
    if(error){ status.textContent=`local (server unavailable: ${error})`; return; }
    upsert(server); // server hits join the local index for next keypress
    render(mergeResults(local,server),`local+server (${trigger})`); }});
input.addEventListener("input",()=>{ localSearch(input.value); escalator.typed(input.value); });
input.addEventListener("keydown",e=>{ if(e.key==="Enter") escalator.enter(input.value); });
// Boot: SW + cached/sample catalog, then background delta refresh.
if("serviceWorker" in navigator) navigator.serviceWorker.register("./sw.js").then(async reg=>{
  try{ await reg.sync?.register("catalog-delta"); }catch{}
  navigator.serviceWorker.addEventListener("message",e=>{
    if(e.data.type==="catalog-delta-ready") loadCatalog(); }); });
async function loadCatalog(){
  try{ const r=await fetch("/api/catalog/delta"); if(r.ok){ await upsert((await r.json()).docs); return; } }catch{}
  const sample=await (await fetch("../data/sample.json")).json(); await upsert(sample.docs);
  localSearch("atlas"); input.value="atlas"; }
loadCatalog();
