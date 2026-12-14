import {colorCSS,colorPolicy,defaultAlias,displayName,personID,pickedColor,policyKey,savePolicy,shortID,trueColor,validName} from "../player/club/identity.mjs";
import {hasOverride} from "./target.mjs";

const el=(tag,text,cls)=>{
  const n=document.createElement(tag);
  if(text!=null)n.textContent=text;
  if(cls)n.className=cls;
  return n;
};
function button(text,run,cls) {
  const n=el("button",text,cls);
  n.type="button";n.onclick=run;return n;
}
const enabled=()=>document.body.hasAttribute("data-people") && !hasOverride(new URL(location.href).searchParams);
const registry=new Map();
let pending,epoch=0,refreshAt=0,policy,dialog,channel;
const fresh=id=>({id,alias:"",hue:null});
const hue=row=>pickedColor(row.id,row.hue,policy.strict);
const paint=(node,value)=>node.style.backgroundColor=colorCSS(value,policy.palette);
const reduced=id=>shortID(id);
async function command(body) {
  if(!enabled())throw Error("Profiles are available on Launchpad.");
  const res=await fetch("/try/community/profiles",{method:"POST",cache:"no-store",credentials:"same-origin",
    keepalive:body.op!=="lookup",referrerPolicy:"no-referrer",
    headers:{"content-type":"application/json"},body:JSON.stringify(body),signal:AbortSignal.timeout(12000)});
  const data=await res.json();
  if(!res.ok)throw Error(data.error||"Couldn’t load names. Try again.");
  return data;
}
function recolor(){
  policy=colorPolicy();
  for(const [node,record] of registry){
    if(!node.isConnected){registry.delete(node);continue;}
    draw(record,record.current);
  }
}
function init(){
  if(policy)return;
  policy=colorPolicy();
  window.addEventListener("storage",e=>{if(e.key===policyKey)recolor();});
  window.addEventListener("id-color-policy",recolor);
  window.addEventListener("pageshow",e=>{if(e.persisted)invalidate();});
  document.addEventListener("visibilitychange",()=>{if(!document.hidden)invalidate();});
  try {
    channel=new BroadcastChannel("launchpad-names");
    channel.onmessage=()=>invalidate();
  } catch { /* Refreshed on app return, room poll or direct inspection. */ }
}
function draw(record,row){
  const {label,dot}=record;
  record.current=row;
  label.textContent=displayName(row.id,row.alias,row.pet);
  paint(dot,hue(row));
}
function apply(data){
  const found=new Map(data.people.map(p=>[p.id,p]));
  for(const [node,r] of registry){
    if(!node.isConnected){registry.delete(node);continue;}
    const row=found.get(r.id);
    if(row)draw(r,r.viewer===undefined || r.viewer===data.viewer ? row : {...row,pet:""});
  }
}
// Coalesce visible rows into bounded, deduplicated requests. Private names
// live in the active document only. The ID is usable before a lookup returns.
function schedule(){
  if(pending||!enabled())return;
  pending=setTimeout(async()=>{
    pending=null;
    const seen=epoch;
    const ids=new Set();
    for(const [node,r] of registry) {
      if(!node.isConnected){registry.delete(node);continue;}
      if(!r.loaded)ids.add(r.id);
    }
    const queue=[...ids];
    while(queue.length && seen===epoch){
      const batch=queue.splice(0,48);
      try {
        const data=await command({op:"lookup",ids:batch});
        if(seen!==epoch)return;
        apply(data);
        for(const r of registry.values())if(batch.includes(r.id))r.loaded=true;
      } catch { /* Keep the stable name and number while offline. */ }
    }
  },30);
}
function invalidate(){
  epoch++;
  for(const r of registry.values()){
    r.loaded=false;
    if(r.current.pet)draw(r,{...r.current,pet:""});
  }
  schedule();
}
export function refreshPeople(){
  if(Date.now()<refreshAt)return;
  refreshAt=Date.now()+30000;
  for(const r of registry.values())r.loaded=false;
  if(registry.size)schedule();
}
export function personBadge(id,viewer){
  if(!personID(id)||!enabled())return el("bdi",personID(id)?reduced(id):id);
  init();
  const node=button("",()=>inspectPerson(id,viewer),"id-person");
  const dot=el("i",null,"id-swatch"),label=el("bdi"),hash=el("small",reduced(id));
  node.title=id;node.setAttribute("aria-haspopup","dialog");dot.setAttribute("aria-hidden","true");
  node.append(dot,label,hash);
  const r={id,viewer,label,dot};
  draw(r,fresh(id));
  registry.set(node,r);
  schedule();
  return node;
}

function displaySettings(host,preview){
  const section=el("fieldset"),legend=el("legend","On this device");
  const check=el("input");check.type="checkbox";check.checked=policy.strict;
  const line=el("label",null,"id-check");line.append(check,"Always show true colors");
  const palette=el("select");
  for(const [value,text] of [["standard","Standard"],["soft","Soft"],["bold","Vivid"]])palette.add(new Option(text,value));
  palette.value=policy.palette;
  const label=el("label","Palette");label.append(palette);
  const message=el("small");
  check.onchange=palette.onchange=()=>{
    try {savePolicy({strict:check.checked,palette:palette.value});message.textContent="Saved on this device.";}
    catch {message.textContent="Device storage is unavailable.";check.checked=policy.strict;palette.value=policy.palette;}
    preview?.();
  };
  section.append(legend,line,label,message);
  host.append(section);
}
function colorLine(label,value) {
  const line=el("div",null,"id-color-line"),dot=el("i",null,"id-swatch");
  paint(dot,value);line.append(dot,label);return line;
}
function errorText(e){
  return e instanceof TypeError || e.name==="TimeoutError" || e instanceof SyntaxError
    ?"Couldn’t reach Launchpad. Check your connection and try again.":e.message;
}
export async function inspectPerson(id,expected){
  if(!enabled())return;
  init();
  if(dialog?.open)dialog.close();
  const d=dialog=el("dialog",null,"id-inspector");
  const head=el("div",null,"id-sheet-head"),title=el("h2",id?"Profile":"Names & colors");
  head.append(title,button("Done",()=>d.close()));d.append(head);
  d.setAttribute("aria-label","Names and colors");
  d.onclose=()=>d.remove();
  document.body.append(d);d.showModal();
  if(!personID(id)){
    d.append(el("p","Sign in to choose a public alias or keep private nicknames."));
    displaySettings(d);
    const sign=el("a","Sign in to Launchpad");sign.href="/try/store/?account=1";d.append(sign);
    return;
  }
  const wait=el("p","Checking profile…");d.append(wait);
  let data;
  try {data=await command({op:"lookup",ids:[id]});}
  catch(e) {wait.textContent=errorText(e);d.append(button("Retry",()=>inspectPerson(id,expected)));return;}
  if(!d.open)return;
  if(expected!==undefined && expected!==data.viewer){
    wait.textContent="Your active ID changed. Refresh this page to continue.";
    invalidate();return;
  }
  wait.remove();apply(data);
  const viewer=data.viewer,own=viewer===id;
  title.textContent=own?"My profile":"About this ID";
  const row=data.people[0],fallback=defaultAlias(trueColor(id));
  const summary=el("section",null,"id-preview"),name=el("bdi"),hash=el("code",reduced(id)),dot=el("i",null,"id-swatch");
  function preview(){
    name.textContent=displayName(id,row.alias,row.pet);
    paint(dot,hue(row));
  }
  summary.append(dot,name,hash);preview();d.append(summary);
  const colors=el("div",null,"id-colors");
  function describe(){
    colors.replaceChildren(el("p","Public name · "+(row.alias||fallback+" (generated)")),
      colorLine("True color · "+trueColor(id),trueColor(id)%360));
    if(row.hue!==null)colors.append(colorLine("Chosen hue · "+row.hue+"°",row.hue));
  }
  describe();
  const full=el("details"),copy=button("Copy ID",async()=>{
    try {await navigator.clipboard.writeText(id);copy.textContent="Copied";}
    catch {copy.textContent="Select the ID above to copy";}
  });
  full.append(el("summary","Inspect full ID"),el("code",id),copy);
  const editor=el("section",null,"id-edit"),feedback=el("p",null,"id-feedback");
  feedback.setAttribute("role","status");
  if(viewer){
    const field=el("label",own?"Public alias":"Private nickname");
    const input=el("input");input.type="text";input.autocomplete="off";input.maxLength=20;
    input.value=own?row.alias:row.pet||"";input.placeholder=own?fallback:row.alias||fallback;
    field.append(input);
    editor.append(field,el("small",own?"Other people see this name. Clear it to use your generated name.":
      "Only you see this nickname. Leave it blank to follow changes to their public name."));
    const reset=el("input"),slider=el("input"),sample=el("i",null,"id-swatch");
    function showChoice(){
      slider.disabled=reset.checked;
      sample.parentNode.lastChild.textContent=reset.checked?"True color":"Hue "+slider.value+"°";
      paint(sample,reset.checked?trueColor(id)%360:Number(slider.value));
    }
    if(own){
      reset.type="checkbox";reset.checked=row.hue===null;
      const auto=el("label",null,"id-check");auto.append(reset,"Use my true color");
      const choice=el("div",null,"id-color-line");choice.append(sample,el("span"));
      slider.type="range";slider.min=0;slider.max=359;slider.value=row.hue??trueColor(id)%360;
      slider.setAttribute("aria-label","Choose my hue");
      slider.oninput=reset.onchange=showChoice;showChoice();
      editor.append(auto,choice,slider);
    }
    const save=button(own?"Save public profile":"Save nickname",async()=>{
      const value=input.value.normalize("NFC").trim();
      if(value!=="" && !validName(value)){feedback.textContent="Start with a letter or number. Use up to 20 letters, numbers, spaces or . _ -";return;}
      const payload=own ? {op:"profile",owner:id,alias:value,hue:reset.checked?null:Number(slider.value)}
        :{op:"pet",owner:viewer,subject:id,pet:value};
      input.disabled=reset.disabled=slider.disabled=save.disabled=clear.disabled=true;
      feedback.textContent="Saving…";
      try {
        const saved=await command(payload);
        epoch++;
        Object.assign(row,fresh(id),{pet:""},saved.people[0]);
        input.value=value;
        apply(saved);preview();describe();
        window.dispatchEvent(new CustomEvent("id-profile-updated",{detail:{id,alias:row.alias,hue:row.hue}}));
        channel?.postMessage("changed");
        feedback.textContent=own?"Profile saved.":value?"Private nickname saved.":"Following their public name.";
        schedule();
      } catch(e){feedback.textContent=errorText(e);}
      finally {input.disabled=reset.disabled=save.disabled=clear.disabled=false;if(own)showChoice();}
    },"id-confirm");
    const clear=button(own?"Clear alias":"Use public name",()=>{input.value="";input.focus();});
    editor.append(save,clear,feedback);
  } else {
    const link=el("a","Sign in to set a private nickname");link.href="/try/store/?account=1";editor.append(link);
  }
  d.append(editor,colors,full);
  displaySettings(d,()=>{preview();if(own)editor.querySelector("input[type=range]").oninput();});
}

// A player can switch games immediately after tapping Save. Leave a brief
// per-tab receipt so a subsequent read cannot race the in-flight POST.
// Never replay a write, render unconfirmed data or share the receipt across IDs.
const savingKey=id=>"id.profile.saving.v1/"+id;
export async function lookupPerson(id) {
  init();
  let receipt;
  try { receipt=JSON.parse(sessionStorage.getItem(savingKey(id))); } catch {}
  const read=()=>command({op:"lookup",ids:[id]});
  let data=await read();
  if(receipt && receipt.until>Date.now()){
    for(const ms of [80,180,360]){
      const row=data.people[0];
      if(data.viewer!==id || (row.alias===receipt.alias && row.hue===receipt.hue))break;
      await new Promise(done=>setTimeout(done,ms));
      data=await read();
    }
    try { sessionStorage.removeItem(savingKey(id)); } catch {}
  }
  return data;
}
export async function savePlayer(owner,alias,hue) {
  const key=savingKey(owner);
  try { sessionStorage.setItem(key,JSON.stringify({until:Date.now()+5000,alias,hue})); } catch {}
  let data;
  try { data=await command({op:"profile",owner,alias,hue}); }
  finally { try {sessionStorage.removeItem(key);} catch {} }
  epoch++;
  apply(data);
  window.dispatchEvent(new CustomEvent("id-profile-updated",{detail:{id:owner,alias,hue}}));
  channel?.postMessage("changed");
  schedule();
}
