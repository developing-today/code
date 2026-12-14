import {avatarSide,colorCSS,colorPolicy,defaultAlias,displayName,drawAvatar,personID,pickedColor,policyKey,savePolicy,shortID,symbols,trueColor,validAbout,validName} from "../player/club/identity.mjs";
import {conversationURL} from "./discussion.mjs";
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
function signInLink(text){
  const link=el("a",text);
  link.href="/try/store/?account=1";
  if(window.top!==window){link.target="_blank";link.rel="noopener noreferrer";}
  return link;
}
const enabled=()=>document.body.hasAttribute("data-people") && !hasOverride(new URL(location.href).searchParams);
const registry=new Map();
let pending,epoch=0,refreshAt=0,policy,dialog,channel,inspector;
const fresh=id=>({id,alias:"",hue:null});
const hue=row=>pickedColor(row.id,row.hue,policy.strict);
const paint=(node,value)=>node.style.backgroundColor=colorCSS(value,policy.palette);
const reduced=id=>shortID(id);
async function command(body) {
  if(!enabled())throw Error("Profiles are available on Launchpad.");
  const res=await fetch("/try/community/profiles",{method:"POST",cache:"no-store",credentials:"same-origin",
    keepalive:body.op==="profile" || body.op==="pet",referrerPolicy:"no-referrer",
    headers:{"content-type":"application/json"},body:JSON.stringify(body),signal:AbortSignal.timeout(12000)});
  const data=await res.json();
  if(res.status===409 && inspector && inspector.viewer===body.owner){
    inspector.expired();
    invalidate();
  }
  if(!res.ok)throw Error(data.error||"Couldn’t load names. Try again.");
  return data;
}
export const lookupPeople=ids=>command({op:"lookup",ids});
export const profileURL=id=>"/try/community/?id="+encodeURIComponent(id);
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
  function suspend(){
    epoch++;
    for(const r of registry.values())if(r.current.pet)draw(r,{...r.current,pet:""});
    inspector?.hide();
  }
  function resume(){
    invalidate();
    inspector?.verify();
  }
  window.addEventListener("pagehide",suspend);
  window.addEventListener("pageshow",e=>{if(e.persisted)resume();});
  document.addEventListener("visibilitychange",()=>document.hidden?suspend():resume());
  window.addEventListener("focus",()=>{if(inspector&&!document.hidden)inspector.verify();});
  try {
    channel=new BroadcastChannel("launchpad-names");
    channel.onmessage=resume;
  } catch { /* Refreshed on app return, room poll or direct inspection. */ }
}
function draw(record,row){
  const {label,dot}=record;
  record.current=row;
  label.textContent=displayName(row.id,row.alias,row.pet);
  drawAvatar(dot,row.id,row.avatar,hue(row),policy.palette);
}
function apply(data){
  if(inspector && inspector.viewer!==data.viewer)inspector.expired();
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
        const data=await lookupPeople(batch);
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
async function picture(file){
  if(!["image/jpeg","image/png","image/webp"].includes(file.type) || file.size>5*1024*1024)
    throw Error("Choose a PNG, JPEG or WebP up to 5 MB.");
  const image=await createImageBitmap(file).catch(()=>{throw Error("Couldn’t read this picture.");});
  try{
    const {width,height}=image,side=Math.min(width,height);
    if(!side || width*height>24000000)throw Error("Choose a picture up to 24 megapixels.");
    const canvas=el("canvas");
    canvas.width=canvas.height=avatarSide;
    const g=canvas.getContext("2d");
    g.fillStyle="#162334";
    g.fillRect(0,0,avatarSide,avatarSide);
    g.imageSmoothingQuality="high";
    g.drawImage(image,(width-side)/2,(height-side)/2,side,side,0,0,avatarSide,avatarSide);
    const pixels=g.getImageData(0,0,avatarSide,avatarSide).data;
    let rgb="";
    for(let i=0;i<pixels.length;i+=4)rgb+=String.fromCharCode(pixels[i],pixels[i+1],pixels[i+2]);
    return btoa(rgb);
  }finally{image.close();}
}

function avatarPicker(initial,update){
  const picker=el("details",null,"id-picture"),options=el("div",null,"id-symbols");
  const file=el("input"),label=el("label","Upload a public picture"),message=el("small");
  file.type="file";file.accept="image/png,image/jpeg,image/webp";label.append(file);
  message.setAttribute("role","status");
  let avatar=initial||"",busy=false;
  function pick(value){
    avatar=value;
    for(const btn of options.children)btn.setAttribute("aria-pressed",String(btn.value===value));
    message.textContent=value.length===4096?"Picture ready. Save your profile to publish it.":"";
    file.value="";
    update(value);
  }
  for(const value of ["",...symbols]){
    const btn=button(value||"ID pattern",()=>pick(value));
    btn.value=value;
    btn.setAttribute("aria-pressed",String(avatar===value));options.append(btn);
  }
  file.onchange=async()=>{
    if(!file.files?.length)return;
    busy=true;disable(true);message.textContent="Preparing picture…";
    try{pick(await picture(file.files[0]));}
    catch(e){message.textContent=e.message;}
    finally{busy=false;disable(false);}
  };
  function disable(value){
    file.disabled=value;
    for(const btn of options.children)btn.disabled=value;
  }
  picker.append(el("summary","Change avatar"),options,label,
    el("small","PNG, JPEG or WebP up to 5 MB. Only the center square is shared, at 32 × 32 pixels."),message);
  return {picker,disable,saved(){message.textContent="";},get avatar(){return avatar;},get busy(){return busy;}};
}

function activityLine(item){
  const li=el("li"),stamp=el("small");
  let kind,href,description;
  if(item.kind==="page"){
    kind=item.scope+" page · "+item.verb;
    description=item.title||"Untitled";
    href="/try/pages/?id="+encodeURIComponent(item.id);
  }else if(item.kind==="group"){
    kind="Group · "+item.name;
    description=item.text||"Group post";
  }else{
    const pack=item.room==="connections";
    kind=pack?"Public collection":"Public · #"+item.room;
    description=item.text||(pack?"View collection":"View post");
    href=pack?"/try/graph/?pack="+encodeURIComponent(item.id):
      conversationURL(item.room,item.id,item.room==="forum",item.target);
  }
  const date=new Date(item.created),time=el("time",date.toLocaleString());
  time.dateTime=date.toISOString();
  stamp.append(el("bdi",kind),time);
  const text=el(href?"a":"p",description);
  text.dir="auto";
  if(href){text.href=href;text.rel="noreferrer";}
  li.append(stamp,text);
  return li;
}

export async function inspectPerson(id,expected,mount=null){
  if(!enabled())return;
  init();
  if(dialog?.open)dialog.close();
  const d=el(mount?"section":"dialog",null,"id-inspector");
  const head=el("div",null,"id-sheet-head"),title=el("h2",id?"Profile":"Names & colors");
  head.append(title);
  d.append(head);
  d.setAttribute("aria-label","Names and colors");
  if(mount)mount.replaceChildren(d);
  else{
    dialog=d;
    head.append(button("Done",()=>d.close()));
    d.onclose=()=>{
      if(inspector?.host===d)inspector=null;
      d.replaceChildren();d.remove();
    };
    document.body.append(d);d.showModal();
  }
  const active=()=>d.isConnected && (!!mount || d.open);
  if(!personID(id)){
    d.append(el("p","Sign in to choose a public alias or keep private nicknames."));
    displaySettings(d);
    d.append(signInLink("Sign in to Launchpad"));
    return;
  }
  const wait=el("p","Checking profile…");d.append(wait);
  let data;
  try {data=await lookupPeople([id]);}
  catch(e) {wait.textContent=errorText(e);d.append(button("Retry",()=>inspectPerson(id,expected,mount)));return;}
  if(!active())return;
  if(expected!==undefined && expected!==data.viewer){
    wait.textContent="Your active ID changed. Refresh this page to continue.";
    invalidate();return;
  }
  wait.remove();apply(data);
  const viewer=data.viewer,own=viewer===id;
  title.textContent=own?"My profile":"About this ID";
  const content=el("div",null,"id-profile-content");
  d.append(content);
  const row=data.people[0],fallback=defaultAlias(trueColor(id));
  const summary=el("section",null,"id-preview"),name=el("bdi"),hash=el("code",reduced(id)),dot=el("i",null,"id-swatch");
  const text=el("div"),bio=el("p");
  bio.dir="auto";
  function preview(){
    name.textContent=displayName(id,row.alias,row.pet);
    drawAvatar(dot,id,row.avatar,hue(row),policy.palette);
    bio.textContent=row.about||"";
    bio.hidden=!row.about;
  }
  const share=el("a","Profile link");share.href=profileURL(id);
  const copyLink=button("Copy profile link",async()=>{
    try{await navigator.clipboard.writeText(share.href);copyLink.textContent="Link copied";}
    catch{copyLink.textContent="Press and hold Profile link to copy";}
  });
  text.append(name,hash);summary.append(dot,text,bio);preview();
  const links=el("div",null,"id-profile-links");links.append(share,copyLink);
  content.append(summary,links);
  const colors=el("div",null,"id-colors");
  function describe(){
    colors.replaceChildren(el("p","Public name · "+(row.alias||fallback+" (generated)")),
      colorLine("True color · "+trueColor(id),trueColor(id)%360));
    if(row.hue!==null)colors.append(colorLine("Chosen hue · "+row.hue+"°",row.hue));
    colors.append(el("small","The number and pattern come from the ID. Colors and names can repeat. Check the short ID to tell people apart."));
  }
  describe();
  const full=el("details"),copy=button("Copy ID",async()=>{
    try {await navigator.clipboard.writeText(id);copy.textContent="Copied";}
    catch {copy.textContent="Select the ID above to copy";}
  });
  full.append(el("summary","Inspect full ID"),el("code",id),copy);
  const editor=el("section",null,"id-edit"),feedback=el("p",null,"id-feedback");
  feedback.setAttribute("role","status");
  let picker,about;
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
      drawAvatar(dot,id,picker?.avatar??row.avatar,pickedColor(id,reset.checked?null:Number(slider.value),policy.strict),policy.palette);
    }
    if(own){
      picker=avatarPicker(row.avatar,showChoice);
      const aboutField=el("label","About me · public");
      about=el("textarea");about.rows=2;about.maxLength=180;about.value=row.about||"";
      about.placeholder="A little about you";aboutField.append(about);
      editor.append(picker.picker,aboutField);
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
      const description=about?.value.trim().replace(/\s*\n\s*/g," ");
      if(own&&!validAbout(description)){feedback.textContent="Use up to 180 characters on one line.";return;}
      if(picker?.busy){feedback.textContent="Wait for the picture to finish.";return;}
      const payload=own ? {op:"profile",owner:id,alias:value,hue:reset.checked?null:Number(slider.value),
        avatar:picker.avatar,about:description}
        :{op:"pet",owner:viewer,subject:id,pet:value};
      input.disabled=reset.disabled=slider.disabled=save.disabled=clear.disabled=true;
      if(own){about.disabled=true;picker.disable(true);}
      feedback.textContent="Saving…";
      try {
        const saved=await command(payload);
        epoch++;
        Object.assign(row,fresh(id),{pet:"",avatar:"",about:""},saved.people[0]);
        input.value=value;
        if(own){about.value=row.about;picker.saved();}
        apply(saved);preview();describe();
        if(own)window.dispatchEvent(new CustomEvent("id-profile-updated",{detail:saved.people[0]}));
        channel?.postMessage("changed");
        feedback.textContent=own?"Profile saved.":value?"Private nickname saved.":"Following their public name.";
        schedule();
      } catch(e){feedback.textContent=errorText(e);}
      finally {
        input.disabled=reset.disabled=save.disabled=clear.disabled=false;
        if(own){about.disabled=false;picker.disable(false);showChoice();}
      }
    },"id-confirm");
    const clear=button(own?"Clear alias":"Use public name",()=>{input.value="";input.focus();});
    editor.append(save,clear,feedback);
  } else {
    editor.append(signInLink("Sign in to set a private nickname"));
  }
  const recent=el("section",null,"id-recent"),results=el("div");
  recent.append(el("h3","Recent activity"),el("small",viewer?"Only activity you can see.":"Public activity only."),results);
  content.append(editor,recent,colors,full);
  displaySettings(content,()=>{preview();if(own)editor.querySelector("input[type=range]").oninput();});

  let token=0,reconnect;
  function hide(){
    token++;
    content.hidden=true;
    results.replaceChildren();
  }
  function expired(){
    hide();
    if(inspector?.host===d)inspector=null;
    d.replaceChildren(head,el("p","Your active ID changed. Refresh to view this profile."),button("Refresh",()=>location.reload()));
  }
  async function load(){
    const attempt=++token;
    results.replaceChildren(el("p","Checking activity…"));
    try{
      const data=await command({op:"activity",owner:viewer,subject:id});
      if(!active()||attempt!==token)return;
      if(data.viewer!==viewer){expired();return;}
      const list=el("ol");
      for(const item of data.items)list.append(activityLine(item));
      results.replaceChildren(list);
      if(!list.children.length&&!data.publicUnavailable)results.append(el("p","No recent activity to show."));
      if(data.publicUnavailable)results.append(el("p","Public posts are temporarily unavailable."),button("Retry activity",load));
    }catch(e){
      if(active()&&attempt===token)results.replaceChildren(el("p",errorText(e)),button("Retry activity",load));
    }
  }
  async function verify(){
    reconnect?.remove();
    hide();
    const attempt=token;
    try{
      const check=await lookupPeople([id]);
      if(!active()||attempt!==token)return;
      if(check.viewer!==viewer){expired();return;}
      if(!own){
        const input=editor.querySelector("input");
        if(input && input.value===(row.pet||""))input.value=check.people[0].pet||"";
        Object.assign(row,fresh(id),{pet:"",avatar:"",about:""},check.people[0]);
        preview();describe();
      }
      content.hidden=false;
      load();
    }catch{
      if(active()&&attempt===token){
        reconnect=button("Reconnect to show profile",verify);
        d.append(reconnect);
      }
    }
  }
  inspector={viewer,host:d,hide,expired,verify};
  if(document.hidden)hide();
  else load();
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
  window.dispatchEvent(new CustomEvent("id-profile-updated",{detail:data.people[0]}));
  channel?.postMessage("changed");
  schedule();
}
