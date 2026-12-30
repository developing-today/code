import {accountSuffix} from "../player/club/identity.mjs";
import {parseIdLink, formatIdLink, resolveIdLink} from "./id-links.mjs";
import {personID, shortID} from "../player/club/identity.mjs";

const key = "id.link.preference.v1";
const node = (tag,text) => {
  const n=document.createElement(tag);
  if (text) n.textContent=text;
  return n;
};
const profile=id=>"/try/community/?id="+encodeURIComponent(id);
const digest=/^raw-blake3-256\.[0-9a-f]{64}$/;

// Only construct routes from known identifiers. A destination from a link
// or nickname is never interpreted as an arbitrary network address.
function directory(listings,actor,link,contacts) {
  const out=listings.filter(row=>row.namespace==="id").map(item=>({
    kind:"app",id:item.id,names:[item.title],namespace:"id",title:item.title,item,
  }));
  const known=new Map(contacts.map(c=>[c.id,c.pet]));
  if (!actor.guest) known.set(actor.id,"My profile");
  const id=link.target;
  if (personID(id) && !known.has(id)) known.set(id,"Profile");
  for(const [target,name] of known) if (personID(target)) out.push({
    kind:"user",id:target,names:[name],namespace:"id",title:name+accountSuffix(target),href:profile(target),
  });
  if (/^[a-f0-9]{32}$/.test(id)) out.push({
    kind:"page",id,namespace:"id",title:"Open page · access checked on arrival",href:"/try/pages/?id="+id,
  });
  if (digest.test(id)) out.push({
    kind:link.kind==="graph"?"graph":"content",id,namespace:"id",title:"Review collection in Graph",
    href:"/try/graph/?pack="+encodeURIComponent("content/"+id),
  });
  return out;
}

export function installIDLinks({listings,actor,people,chooseListing}) {
  const trigger=document.getElementById("open-id"), dialog=node("dialog");
  dialog.id="link-resolver";
  const header=node("div"), title=node("h2","Open an ID link"), close=node("button","Close");
  title.id="link-title";
  dialog.setAttribute("aria-labelledby",title.id);
  close.onclick=()=>dialog.close();
  header.append(title,close);
  const form=node("form"), input=node("input"), submit=node("button","Find");
  input.placeholder="id:checkers";
  input.setAttribute("aria-label","ID link");
  input.autocomplete="off";
  input.spellcheck=false;
  input.autocapitalize="off";
  input.required=true;
  form.append(input,submit);
  const help=node("p","Try id:checkers or id:user/Name?app=checkers&view=profile. You choose what to open.");
  const pref=node("select"), label=node("label","When a name matches ");
  pref.add(new Option("Prefer the exact app","app"));
  pref.add(new Option("Show all matches","ask"));
  pref.setAttribute("aria-label","Match preference");
  try { if (localStorage.getItem(key)==="ask") pref.value="ask"; } catch {}
  label.append(pref);
  const look=node("button","Include my private nicknames"), status=node("p"), list=node("div");
  status.setAttribute("role","status");
  list.className="id-link-results";
  dialog.append(header,help,form,label,status,list,look);
  document.body.append(dialog);
  let epoch=0;
  const reset=()=>{
    epoch++;
    status.textContent="";
    list.replaceChildren();
    look.disabled=false;
    look.hidden=true;
  };
  function find(contacts=[],more=false) {
    reset();
    const value=input.value.trim();
    let link;
    try { link=parseIdLink(value); }
    catch (error) { status.textContent=error.message; return; }
    const candidates=directory(listings(),actor(),link,contacts);
    const apps=link.app ? candidates.filter(c=>c.kind==="app" && c.id===link.app) : [];
    const profileApps=new Set(apps.length===1 ? [link.app] : []);
    const result=resolveIdLink(value,candidates,{prefer:pref.value,profileApps});
    const rows=result.matches;
    if (result.reason) { status.textContent=result.reason; return; }
    look.hidden=!people || actor().guest || (link.kind!=="" && link.kind!=="user") || contacts.length>0;
    status.textContent=(!rows.length ? "No matching ID here. Check the spelling, namespace or revision."
      : rows.length===1 ? "Confirm the destination" : rows.length+" matches · choose a destination")
      +(more ? " Only the first 500 nicknames were checked." : "");
    for (const row of rows.slice(0,30)) {
      const context=link.app ? " · "+apps[0].title+" profile" : "";
      const box=node("div"), action=node(row.item?"button":"a",row.title+context);
      const address=formatIdLink({kind:row.kind,target:row.id,
        ...(link.ns ? {ns:link.ns} : {}),
        ...(link.rev ? {rev:link.rev} : {}),
        ...(link.app ? {app:link.app,view:link.view} : {})});
      const code=node("code",address);
      if (row.item) action.onclick=()=>{ dialog.close(); chooseListing(row.item); };
      else action.href=row.href+(link.app ? "&app="+encodeURIComponent(link.app) : "");
      const copy=node("button","Copy");
      copy.setAttribute("aria-label","Copy "+address);
      copy.onclick=async()=>{
        try { await navigator.clipboard.writeText(address); copy.textContent="Copied"; }
        catch { input.value=address; input.focus(); input.select(); }
      };
      box.append(action,copy,code);
      list.append(box);
    }
    if (rows.length>30) list.append(node("small","Showing 30 matches. Add more of the ID to narrow your search."));
  }
  look.onclick=async()=>{
    const n=++epoch, owner=actor().id;
    look.disabled=true;
    try {
      const res=await fetch("/try/community/profiles",{method:"POST",credentials:"same-origin",
        cache:"no-store",headers:{"content-type":"application/json"},signal:AbortSignal.timeout(10000),
        body:JSON.stringify({op:"contacts",owner})});
      const data=await res.json();
      if(n!==epoch || !dialog.open) return;
      if (!res.ok || owner!==actor().id || data.viewer!==owner) throw Error();
      find(data.contacts,data.more);
      if(!data.contacts.length) { look.hidden=true; status.textContent+=" You have no saved nicknames."; }
    } catch {
      if(n===epoch) { look.disabled=false; status.textContent="Couldn’t check nicknames. Confirm your active ID and try again."; }
    }
  };
  input.oninput=reset;
  form.onsubmit=event=>{event.preventDefault();find();};
  pref.onchange=()=>{
    try {localStorage.setItem(key,pref.value);} catch {}
    if(input.value) find();
  };
  function open(value="") {
    reset();
    input.value=value;
    if (!dialog.open) dialog.showModal();
    if(value) find();
    else input.focus();
  }
  function fragment(hash) {
    if(!hash.startsWith("#open=") || document.querySelector("dialog[open]"))return;
    history.replaceState(null,"",location.pathname+location.search);
    let value;
    try { value=decodeURIComponent(hash.slice(6)); parseIdLink(value); }
    catch { open(); status.textContent="Invalid or unsupported ID link. Nothing was opened."; return; }
    open(value);
  }
  // A dialog's close event can arrive after the next keyboard submission.
  dialog.onclose=()=>{ if(!dialog.open) { reset();input.value=""; } };
  document.addEventListener("visibilitychange",()=>{ if(document.hidden && dialog.open) reset(); });
  window.addEventListener("pagehide",()=>{ if(dialog.open)dialog.close(); });
  window.addEventListener("hashchange",()=>fragment(location.hash));
  trigger.hidden=false;
  trigger.onclick=()=>open();
  return {open,fragment};
}
