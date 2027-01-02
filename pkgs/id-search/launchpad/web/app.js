import {parseDoc,docViewHtml,dirViewHtml} from "./docview.js";
import {ServerEscalator, mergeResults} from "./search-core.js";
import {StableStack} from "./stable-stack.js";
const $=s=>document.querySelector(s), input=$("#q"), list=$("#results"), status=$("#status");
let local=[], seq=0;
// Streaming batches merge through StableStack: no reload/jump while scrolled.
// No virtualized window here, so every currently rendered item counts as seen.
let stack=new StableStack(), renderedQuery="";
function toBatch(rows){ return rows.map(r=>({id:String(r.id),score:Number(r.score??0),
  provenance:Array.isArray(r.provenance)?r.provenance:[String(r.provenance??"")].filter(Boolean)})); }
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
function render(rows,label,{merge=false}={}){ const q=input.value;
  if(!merge||q!==renderedQuery){ stack=new StableStack(); renderedQuery=q; }
  stack.markSeen(0,stack.items.length);          // everything on screen is seen
  const plan=stack.merge(toBatch(rows));         // stable merge, never a reload
  status.textContent=label+(plan.anchor_offset_adjust?` · anchor ${plan.anchor_offset_adjust}`:"");
  const docs=new Map(rows.map(r=>[String(r.id),r]));
  list.innerHTML=plan.items.map(it=>{ const r=docs.get(it.id)||{title:it.id,source:"",desc:"",score:it.score};
    return `<li><b>${r.title}</b> <small>${r.id} · ${r.source} ·
    ${(it.provenance||[]).join("+")} · ${Number(r.score||it.score||0).toFixed(2)}${it.duplicate_of?" · dup":""}</small>
    <br><small>${r.desc||""}</small></li>`; }).join("")
    ||"<li><small>No local hits — pause or Enter for server search.</small></li>"; }
// Server escalation: pause (400ms) or Enter only; abort+seq guard in core.
const escalator=new ServerEscalator(async(q,{signal})=>{
    const r=await fetch(`/api/search?q=${encodeURIComponent(q)}`,{signal});
    if(!r.ok) throw new Error(`server ${r.status}`); return (await r.json()).results; },
  {pauseMs:400,onResults:(server,{trigger,error})=>{
    if(error){ status.textContent=`local (server unavailable: ${error})`; return; }
    upsert(server); // server hits join the local index for next keypress
    render(mergeResults(local,server),`local+server (${trigger})`,{merge:true}); }});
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

// Doc viewer route (#37583): /doc/<repo>/<ref>/<path> renders in-website with
// permalinks, GitHub/diff hops, render/code, license sidebar; dirs list at ref.
async function maybeDocView(){
  const r=parseDoc(location.pathname); if(!r) return;
  const el=document.querySelector("#docview"); el.hidden=false;
  const view=new URLSearchParams(location.search).get("view");
  try{
    const res=await fetch(`/api/doc?repo=${encodeURIComponent(r.repo)}&ref=${encodeURIComponent(r.sha||r.ref)}&path=${encodeURIComponent(r.path)}`);
    if(!res.ok) throw new Error(`doc ${res.status}`);
    const d=await res.json();
    el.innerHTML=d.entries?dirViewHtml(r.repo,r.ref,r.path,d.entries,r.sha)
      :docViewHtml(r,{text:d.text||"",license:d.license||null,source:d.source||null,view});
  }catch(e){ el.innerHTML=docViewHtml(r,{text:"",view}); status.textContent=`doc unavailable: ${e.message}`; }
}
maybeDocView();
