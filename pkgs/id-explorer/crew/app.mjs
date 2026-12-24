import {dockNumber,lastDock} from "../haven/address.mjs";
import {calendar,durations,invitation,localSlot,maxSlots,mergeReplies,openInvite,openSaved,proposal,rank,replyCode} from "./model.mjs";

const $=id=>document.getElementById(id);
function el(tag,text,cls) {
  const node=document.createElement(tag);
  if (text!==undefined) node.textContent=text;
  if (cls) node.className=cls;
  return node;
}
function button(text,fn) {
  const node=el("button",text);
  node.type="button";
  node.onclick=fn;
  return node;
}
let expiry;
function note(message) {
  clearTimeout(expiry);
  $("note").hidden=!message;
  $("note").textContent=message;
  expiry=setTimeout(()=>$("note").hidden=true,8500);
}
function guard(fn) {
  try { fn(); }
  catch (error) {
    note(error instanceof DOMException ? "Browser storage is unavailable. Keep the call open in this tab." : error.message);
  }
}
const origin=typeof OFFLINE_SITE==="string" ? OFFLINE_SITE : location.origin;
const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const localKey="id.crew.v1";
if (globalThis.idSaveStorage) {
  $("save-help").textContent = "Saving includes all replies. Launchpad backs up saved calls privately by default. Anyone using this profile can open local copies.";
  $("save").textContent = "Save call and replies";
  $("saved").querySelector("h2").textContent = "Your saved call";
}
const zone=Intl.DateTimeFormat().resolvedOptions().timeZone;
for (const node of document.querySelectorAll(".zone")) node.textContent=zone;
const fmt=new Intl.DateTimeFormat(undefined,{weekday:"short",day:"numeric",month:"short",year:"numeric",
  hour:"numeric",minute:"2-digit",timeZoneName:"short"});
const when=time=>fmt.format(time);
const stamp=ms=>{
  const date=new Date(ms);
  return new Date(ms-date.getTimezoneOffset()*60000).toISOString().slice(0,16);
};
const uid=()=>crypto.randomUUID().replaceAll("-","");
function upcoming(day) {
  const date=new Date();
  date.setDate(date.getDate()+day);
  date.setHours(19,0,0,0);
  return date.getTime();
}
for (const n of durations) $("minutes").add(new Option(n+" min",String(n)));
$("dock").add(new Option("No dock","0"));
for(let i=1;i<=lastDock;i++) $("dock").add(new Option("Drift Haven · "+i,String(i)));
function prefillDock() {
  const dock=new URLSearchParams(location.search).get("dock");
  return dockNumber(dock);
}
const sample=()=>{
  const call=proposal({id:uid(),title:"Lantern night",dock:7,minutes:60,times:[upcoming(1),upcoming(2),upcoming(3)]});
  const guests=[{name:"Fern",votes:[2,2,1]},{name:"Ash",votes:[1,2,0]},{name:"Cleo",votes:[0,2,2]}];
  return {call,guests};
};
let call,guests=[],guest=false,dirty=false;
function refreshSaved() {
  try { $("saved").hidden=saveStorage().getItem(localKey)===null; }
  catch { $("saved").hidden=true; }
}
function updateTimes() {
  const rows=[...$("times").children];
  for (const [i,row] of rows.entries()) {
    row.firstChild.setAttribute("aria-label","Start time "+(i+1));
    row.lastChild.setAttribute("aria-label","Remove time "+(i+1));
    row.lastChild.disabled=rows.length<=1;
  }
  $("add").disabled=rows.length>=maxSlots;
}
function addTime(value) {
  const row=el("div",undefined,"slot");
  const input=el("input");
  input.type="datetime-local";
  input.required=true;
  input.value=value;
  row.append(input,button("×",()=>{row.remove(); updateTimes(); $("add").focus();}));
  $("times").append(row);
  updateTimes();
  return input;
}
$("add").onclick=()=>addTime(stamp(upcoming($("times").childElementCount+1))).focus();
function changeView(isPlan) {
  $("new").hidden=isPlan;
  $("builder").hidden=!isPlan;
  $("room").hidden=isPlan;
  note("");
  window.scrollTo(0,0);
}
function build(from) {
  const dock=from?.dock ?? prefillDock();
  $("title").value=from?.title ?? (dock ? "Drift Haven game night" : "Game night");
  $("minutes").value=String(from?.minutes ?? 60);
  $("dock").value=String(dock);
  $("times").replaceChildren();
  for (const ms of from?.times ?? [upcoming(1),upcoming(2)]) addTime(stamp(ms));
  $("lead").textContent="Find a time your whole crew can make.";
  call=null;
  guests=[];
  dirty=false;
  guest=false;
  refreshSaved();
  changeView(true);
}
function leave(edit) {
  if (edit && !confirm("Changing the times creates a new invite with no replies. Keep a copy of this call first if needed. Continue?")) return;
  if (!edit && dirty && !confirm("Leave this call and discard unsaved changes?")) return;
  history.replaceState(null,"",location.pathname+location.search);
  build(edit ? call : null);
}
$("edit").onclick=()=>leave(true);
$("new").onclick=()=>leave(false);
$("example").onclick=()=>present(sample(),false,true);
$("plan").onsubmit=e=>{
  e.preventDefault();
  guard(()=>{
    const times=[...$("times").querySelectorAll("input")].map(el=>localSlot(el.value)).sort((a,b)=>a-b);
    if (times.some(time=>time<=Date.now())) throw new Error("Choose upcoming times for your call.");
    const call=proposal({id:uid(),times,title:$("title").value,dock:Number($("dock").value),minutes:Number($("minutes").value)});
    present({call,guests:[]},false,true);
  });
};

function download(index) {
  guard(()=>{
    const text=calendar(call,index,origin);
    const link=document.createElement("a");
    link.href=URL.createObjectURL(new Blob([text],{type:"text/calendar;charset=utf-8"}));
    link.download="crew-call-"+(index+1)+".ics";
    link.click();
    setTimeout(()=>URL.revokeObjectURL(link.href),30000);
  });
}
const labels=["No","Maybe","Yes"];
function options(call,guests) {
  const cards=rank(call,guests).map(({time,index,yes,maybe},i)=>{
    const best=i===0 && (yes>0||maybe>0);
    const box=el("article",undefined,best?"option best":"option");
    if (best) box.append(el("span","Best fit","tag"));
    box.append(el("h3",when(time)));
    if (guests.length) {
      box.append(el("strong",yes+" yes · "+maybe+" maybe · "+(guests.length-yes-maybe)+" no"));
      const names=guests.map(g=>g.name+" ("+labels[g.votes[index]]+")").join(" · ");
      box.append(el("p",names,"muted"));
    }
    const btn=button("Calendar (.ics)",()=>download(index));
    btn.setAttribute("aria-label","Calendar for "+when(time));
    box.append(btn);
    return box;
  });
  return cards;
}
const demo=sample();
for (const box of options(demo.call,demo.guests).slice(0,2)) {
  box.querySelector("button").remove();
  box.querySelector("p").remove();
  $("example-times").append(box);
}
function results() {
  $("count").textContent=guests.length+" "+(guests.length===1?"reply":"replies")+" of 32";
  $("rule").textContent="Most Yes votes wins. Ties favor more Maybe votes, then the earliest time. Tell your guests which time you pick.";
  $("results").replaceChildren(...options(call,guests));
  $("people").replaceChildren();
  if (guests.length) $("people").append(el("h3","Guest list"));
  for (const person of guests) {
    const row=el("div",undefined,"person");
    row.append(el("span",person.name),button("Remove",()=>{
      guests=guests.filter(x=>x!==person);
      dirty=true;
      results();
      note("Removed "+person.name+". Save again to keep this change.");
    }));
    $("people").append(row);
  }
}
function present(data,isGuest,unsaved) {
  call=data.call;
  guests=data.guests;
  guest=isGuest;
  dirty=unsaved;
  $("organizer").hidden=guest;
  $("guest-calendar").hidden=!guest;
  $("tools").classList.toggle("guest",guest);
  $("lead").textContent=guest?"You’re invited. Which times work for you?":"Bring the crew together.";
  $("role").textContent=guest?"Invitation":"Your call";
  $("event").textContent=call.title;
  $("duration").textContent=call.minutes+" minutes";
  $("visit").hidden=!call.dock;
  $("visit").href=(typeof OFFLINE_SITE==="string" ? OFFLINE_SITE : "")+"/try/haven/?dock="+call.dock;
  $("visit").textContent="Open Drift Haven · Dock "+call.dock+" ↗";
  $("invite").value=origin+"/try/crew/"+invitation(call);
  $("reply-tip").textContent=guest?"Send the reply code back to your organizer in your chat. It includes your name, answers and invitation.":"Save your choices alongside those of your crew.";
  $("send").textContent=guest?"Copy my reply":"Add my vote";
  for (const id of ["reply","codes","name"]) $(id).value="";
  $("reply-out").hidden=true;
  $("ballot").replaceChildren();
  $("people").replaceChildren();
  $("results").replaceChildren();
  $("dates").replaceChildren();
  for (const [i,time] of call.times.entries()) {
    const set=el("fieldset");
    set.append(el("legend",when(time)));
    const choices=el("div",undefined,"choices");
    for (const value of [2,1,0]) {
      const label=el("label");
      const radio=el("input");
      radio.type="radio";
      radio.value=String(value);
      radio.name="answer"+i;
      radio.required=true;
      label.append(radio,el("span",labels[value]));
      choices.append(label);
    }
    set.append(choices);
    $("ballot").append(set);
  }
  if (guest) $("dates").append(...options(call,[]));
  else results();
  changeView(false);
}

async function copy(id,success) {
  try {
    await navigator.clipboard.writeText($(id).value);
    note(success);
  } catch {
    $(id).focus();
    $(id).select();
    note("Text selected. Copy it manually to share.");
  }
}
$("copy").onclick=()=>copy("invite","Invitation copied. Send the link to your guests.");
$("reply-copy").onclick=()=>copy("reply","Reply copied. Send it to your organizer.");
function accept(raw) {
  const {next,changed}=mergeReplies(call,guests,raw);
  if (changed.length && !confirm("Replace earlier votes for "+changed.join(", ")+"?")) return false;
  guests=next;
  dirty=true;
  results();
  note("Votes counted. Save here to keep your updated list.");
  return true;
}
$("merge").onclick=()=>guard(()=>{
  if (accept($("codes").value)) $("codes").value="";
});
$("respond").oninput=()=>{
  $("reply-out").hidden=true;
  $("reply").value="";
};
$("respond").onsubmit=e=>{
  e.preventDefault();
  guard(()=>{
    const votes=[...$("ballot").querySelectorAll(":checked")].map(x=>Number(x.value));
    const code=replyCode(call,{name:$("name").value,votes});
    if (!guest) { accept(code); return; }
    $("reply-out").hidden=false;
    $("reply").value=code;
    copy("reply","Reply copied. Send it to your organizer.");
  });
};
$("save").onclick=()=>guard(()=>{
  if (saveStorage().getItem(localKey)!==null && !confirm("Replace the one call saved in this browser?")) return;
  saveStorage().setItem(localKey,JSON.stringify({call,guests}));
  dirty=false;
  note("Call and replies cached locally; syncs privately to Cloudflare when opened on Launchpad while signed in.");
});
$("load").onclick=()=>guard(()=>present(openSaved(saveStorage().getItem(localKey)),false,false));
$("forget").onclick=()=>guard(()=>{
  if (!confirm(globalThis.idSaveStorage
    ? "Remove your saved call and replies? Removal syncs when backup is on."
    : "Remove the saved call and all its replies from this browser?")) return;
  saveStorage().removeItem(localKey);
  refreshSaved();
  note("Saved call removed.");
});
function navigate() {
  if (!location.hash) { build(); return; }
  try { present({call:openInvite(location.hash),guests:[]},true,false); }
  catch (error) {
    history.replaceState(null,"",location.pathname+location.search);
    build();
    note(error.message);
  }
}
window.addEventListener("storage",refreshSaved);
window.addEventListener("hashchange",()=>{
  if (dirty && !confirm("Open this link and discard the unsaved call?")) {
    history.replaceState(null,"",location.pathname+location.search);
    return;
  }
  navigate();
});
navigate();
