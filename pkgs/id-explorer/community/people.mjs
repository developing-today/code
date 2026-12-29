import {accountIdSetting,accountSuffix,showAccountIds} from "../player/club/identity.mjs";
import {socialPanel} from "./social.mjs";
import {avatarPicker,presetGallery} from "./portrait-editor.mjs";
import {formatIdLink} from "./id-links.mjs";
import {avatarSide,colorCSS,colorPolicy,defaultAlias,drawAvatar,personID,pickedColor,policyKey,quickHues,savePolicy,shortID,trueColor,validAbout,validName} from "../player/club/identity.mjs";
import {conversationURL} from "./discussion.mjs";
import {hasOverride} from "./target.mjs";

// Keep Streamer Mode helpers self-contained so portable player/community
// bundles never pull store/account.mjs auth/linking code.
export const STREAMER_MODE_KEY="id.streamerMode";
export function isStreamerMode() {
  try {
    const raw=localStorage.getItem(STREAMER_MODE_KEY);
    return raw==="1" || raw==="true";
  } catch { return false; }
}
export function setStreamerMode(on) {
  const enabled=!!on;
  try { localStorage.setItem(STREAMER_MODE_KEY,enabled?"1":"0"); } catch {}
  try {
    if (typeof window!=="undefined" && typeof window.dispatchEvent==="function" && typeof CustomEvent==="function") {
      window.dispatchEvent(new CustomEvent("id-streamer-mode",{detail:{enabled}}));
    }
  } catch {}
  return enabled;
}
export function maskId(){ return ""; }
export function maskName(){ return "Player"; }
export const MAX_NICKNAMES=12;
export const KNOWN_APPS=Object.freeze(["forums","chat","pages","vault","player","super","graph","store"]);
const APP_ID_RE=/^[a-z0-9][a-z0-9._-]{0,47}$/;

export function resolveDisplayIdentity(profile,{appId=null,streamerMode=isStreamerMode()}={}){
  const id=typeof profile?.id==="string"?profile.id:"";
  if(streamerMode){
    const name=profile?.pet?.trim() || profile?.defaultNickname?.trim() ||
      (personID(id)?defaultAlias(trueColor(id)):"Player");
    return {name,id:"",masked:true,source:"streamer",showTrueName:false};
  }
  const pet=typeof profile?.pet==="string"?profile.pet.trim():"";
  if(pet)return {name:pet,id,masked:false,source:"pet",showTrueName:false};
  const alias=typeof profile?.alias==="string"?profile.alias.trim():"";
  const generated=personID(id)?defaultAlias(trueColor(id)):"";
  const trueName=(typeof profile?.trueName==="string" && profile.trueName.trim()) || alias || generated;
  const map=profile?.showTrueNameByApp && typeof profile.showTrueNameByApp==="object" ? profile.showTrueNameByApp : null;
  const showTrueName=Boolean(appId && map && Object.hasOwn(map,appId) && map[appId]===true);
  if(showTrueName && trueName){
    return {name:trueName,id,masked:false,source:"true-name",showTrueName:true};
  }
  const defaultNickname=typeof profile?.defaultNickname==="string"?profile.defaultNickname.trim():"";
  if(defaultNickname){
    return {name:defaultNickname,id,masked:false,source:"nickname",showTrueName:false};
  }
  if(alias)return {name:alias,id,masked:false,source:"alias",showTrueName:false};
  return {name:generated,id,masked:false,source:"generated",showTrueName:false};
}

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
const MAX_DESCRIPTION=1000;
const UNSAFE_DESC_RE=/[\p{Cc}\p{Cs}\p{Bidi_Control}\u200B\u2060\uFEFF\u2028\u2029]/u;
const LINK_RELATIONS=Object.freeze([
  ["same_person","Same person"],
  ["device","My device"],
  ["alt","Alternate account"],
  ["backup","Backup account"],
  ["supersedes","Supersedes"],
  ["superseded_by","Superseded by"],
  ["bot","Bot / automation"],
  ["org","Organization / group"],
  ["related","Related account"],
]);
function normalizeDesc(value){
  const clean=String(value??"").normalize("NFC").replaceAll("\r\n","\n").trim();
  if(clean.length>MAX_DESCRIPTION)return {ok:false,error:"Use up to "+MAX_DESCRIPTION+" characters for your description."};
  if(UNSAFE_DESC_RE.test(clean.replaceAll("\n","")))return {ok:false,error:"Remove control or hidden direction characters from your description."};
  return {ok:true,value:clean};
}
async function authRequest(body){
  const res=await fetch("/try/store/auth",{method:"POST",cache:"no-store",credentials:"same-origin",mode:"same-origin",
    redirect:"error",referrerPolicy:"same-origin",headers:{"content-type":"application/json"},
    body:JSON.stringify(body),signal:AbortSignal.timeout(12000)});
  let data={};
  try{data=await res.json();}catch{}
  if(!res.ok)throw Object.assign(Error(data.error||"Couldn’t update linked accounts."),{status:res.status,code:data.code});
  return data;
}
async function clearShellCache(){
  if(typeof caches==="undefined"||typeof caches.keys!=="function")return;
  try{
    const keys=await caches.keys();
    await Promise.all(keys.filter(k=>/^id-launchpad-shell-v\d+$/.test(k)).map(k=>caches.delete(k)));
  }catch{}
}
function notifyAuthChanged(){
  try{localStorage.setItem("id.launchpad.auth-changed",String(Date.now()));}catch{}
}
function signInLink(text){
  const link=el("a",text);
  link.href="/try/store/?account=1";
  return link;
}
const enabled=()=>document.body.hasAttribute("data-people") && !hasOverride(new URL(location.href).searchParams);
const registry=new Map();
const badgeOwners=new WeakMap();
export const badgeOwner=node=>badgeOwners.get(node);
let pending,epoch=0,refreshAt=0,policy,dialog,channel,inspector;
const fresh=id=>({id,alias:"",hue:null});
const hue=row=>pickedColor(row.id,row.hue,policy.strict);
const paint=(node,value)=>node.style.backgroundColor=colorCSS(value,policy.palette);
const reduced=id=>showAccountIds()?shortID(id):"";
async function command(body) {
  if(!enabled())throw Error("Profiles are available on Launchpad.");
  const res=await fetch("/try/community/profiles",{method:"POST",cache:"no-store",credentials:"same-origin",mode:"same-origin",redirect:"error",
    keepalive:body.op==="profile" || body.op==="pet",referrerPolicy:"no-referrer",
    headers:{"content-type":"application/json"},body:JSON.stringify(body),signal:AbortSignal.timeout(12000)});
  const data=await res.json();
  if(res.status===409 && inspector && inspector.viewer===body.owner){
    inspector.expired();
    invalidate();
  }
  if(!res.ok)throw Object.assign(Error(data.error||"Couldn’t load names. Try again."),{status:res.status});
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
  window.addEventListener("storage",e=>{
    if(e.key===policyKey)recolor();
    if(e.key===STREAMER_MODE_KEY || e.key==="id.showAccountIds" || !e.key){
      refreshPrivacy();
    }
  });
  window.addEventListener("id-color-policy",recolor);
  function refreshPrivacy(){
    recolor();
    inspector?.syncPrivacy();
  }
  window.addEventListener("id-streamer-mode",refreshPrivacy);
  window.addEventListener("id-account-ids",refreshPrivacy);
  function suspend(){
    epoch++;
    for(const r of registry.values())if(r.current.pet)draw(r,{...r.current,pet:""});
    inspector?.hide();
  }
  function resume(){
    refreshPrivacy();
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
  const {label,dot,hash,node}=record;
  record.current=row;
  const resolved=resolveDisplayIdentity(row,{appId:record.appId??null,streamerMode:isStreamerMode()});
  label.textContent=resolved.name;
  if(hash)hash.textContent=record.inline?accountSuffix(row.id):reduced(row.id);
  if(node)node.title=showAccountIds()?row.id:resolved.name;
  if(dot)drawAvatar(dot,row.id,row.avatar,hue(row),policy.palette);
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
// A name inside a button or message must never introduce a nested control.
// Use the same batched lookup, private nickname scope and live privacy updates.
export function personLabel(id,viewer,appId=null){
  if(!personID(id))return el("bdi",id==="u-"+"0".repeat(64)?"Member":id);
  if(!enabled())return el("bdi",defaultAlias(trueColor(id)));
  init();
  const node=el("span",null,"id-person-label"),label=el("bdi"),hash=el("span");
  node.append(label,hash);
  registerBadge({id,viewer,appId,node,label,hash,inline:true});
  return node;
}
export function personBadge(id,viewer,appId=null,initialAlias=""){
  if(!personID(id)||!enabled())return personLabel(id,viewer,appId);
  init();
  const node=button("",()=>inspectPerson(id,viewer,null,false,appId),"id-person");
  const dot=el("i",null,"id-swatch"),label=el("bdi"),hash=el("small",reduced(id));
  node.title=showAccountIds()?id:"";node.setAttribute("aria-haspopup","dialog");dot.setAttribute("aria-hidden","true");
  badgeOwners.set(node,id);
  node.append(dot,label,hash);
  registerBadge({id,viewer,appId,label,dot,hash,node},{...fresh(id),alias:initialAlias});
  return node;
}
function registerBadge(record,initial=fresh(record.id)){
  draw(record,initial);
  registry.set(record.node,record);
  schedule();
}
// Share the same name lookup and privacy refresh as account and chat badges.
// Linked cards stay non-interactive so they cannot discard an open editor.
function linkedBadge(id,viewer,initial={}){
  const node=el("div",null,"id-linked-head"),dot=el("i",null,"id-swatch");
  const label=el("bdi"),hash=el("small"),meta=el("div");
  meta.append(label,hash);
  node.append(dot,meta);
  registerBadge({id,viewer,node,dot,label,hash},{...fresh(id),...initial,id});
  return node;
}

function displaySettings(host,preview){
  const section=el("fieldset"),legend=el("legend","Display preferences (this device)");
  const check=el("input");check.type="checkbox";check.checked=policy.strict;
  const line=el("label",null,"id-check");line.append(check,"Always show true colors");
  const streamer=el("input");streamer.type="checkbox";streamer.checked=isStreamerMode();
  const streamerLine=el("label",null,"id-check");streamerLine.append(streamer,"Streamer mode (hide true names and IDs)");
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
  const ids=accountIdSetting();
  ids.firstChild.disabled=streamer.checked;
  ids.addEventListener("change",()=>preview?.());
  streamer.onchange=()=>{
    setStreamerMode(streamer.checked);
    ids.firstChild.disabled=streamer.checked;
    ids.firstChild.checked=showAccountIds();
    message.textContent=streamer.checked?"Streamer mode enabled.":"Streamer mode disabled.";
    preview?.();
  };
  section.append(legend,line,streamerLine,ids,label,message);
  host.append(section);
  return ()=>{
    streamer.checked=isStreamerMode();
    ids.firstChild.checked=showAccountIds();
    ids.firstChild.disabled=streamer.checked;
    message.textContent="";
    preview?.();
  };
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

export async function inspectPerson(id,expected,mount=null,expanded=false,appId=null){
  if(!enabled())return;
  init();
  if(dialog?.open)dialog.close();
  const d=el(mount?"section":"dialog",null,"id-inspector");
  const head=el("div",null,"id-sheet-head"),title=el("h2",id?"Profile":"Names & colors");
  head.append(title);
  d.append(head);
  d.setAttribute("aria-label","Names and colors");
  if(mount){inspector?.destroy?.();inspector=null;mount.replaceChildren(d);}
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
  catch(e) {wait.textContent=errorText(e);d.append(button("Retry",()=>inspectPerson(id,expected,mount,expanded,appId)));return;}
  if(!active())return;
  if(expected!==undefined && expected!==data.viewer){
    wait.textContent="Your active ID changed. Refresh this page to continue.";
    invalidate();return;
  }
  wait.remove();apply(data);
  const viewer=data.viewer,own=viewer===id;
  const scoped=typeof appId==="string" && /^[a-z0-9][a-z0-9_-]{0,47}$/.test(appId);
  title.textContent=(own?"My profile":"About this ID")+(scoped?" · "+appId:"");
  const content=el("div",null,"id-profile-content");
  d.append(content);
  const row=data.people[0],fallback=defaultAlias(trueColor(id));
  const summary=el("section",null,"id-preview"),name=el("bdi"),hash=el("code",reduced(id)),dot=el("i",null,"id-swatch");
  const text=el("div"),bio=el("p"),fullDesc=el("p",null,"id-full-description");
  bio.dir="auto";fullDesc.dir="auto";
  function preview(){
    const resolved=resolveDisplayIdentity(row,{appId,streamerMode:isStreamerMode()});
    name.textContent=resolved.name;
    hash.textContent=reduced(id);
    drawAvatar(dot,id,row.avatar,hue(row),policy.palette);
    bio.textContent=row.about||"";
    bio.hidden=!row.about;
    fullDesc.textContent=row.description||"";
    fullDesc.hidden=!row.description;
  }
  const share=el("a","Profile link");share.href=profileURL(id);
  const manual=el("input");
  manual.readOnly=true;manual.hidden=true;
  manual.setAttribute("aria-label","Link to copy");
  function copyButton(label,value){
    const control=button(label,async()=>{
      manual.hidden=true;
      try{
        await navigator.clipboard.writeText(value);
        control.textContent="Link copied";
        setTimeout(()=>{control.textContent=label;},1500);
      }catch{
        if(!showAccountIds()){control.textContent="Clipboard unavailable";return;}
        manual.value=value;manual.hidden=false;manual.focus();manual.select();
      }
    });
    return control;
  }
  text.append(name,hash);summary.append(dot,text,bio,fullDesc);preview();
  const links=el("div",null,"id-profile-links");
  links.append(share,copyButton("Copy profile link",share.href),
    copyButton("Copy ID link",formatIdLink({kind:"user",target:id})),manual);
  if(scoped){
    const listing=el("a","View "+appId+" in Store");
    listing.href="/try/store/?id="+appId;
    share.textContent="General profile";
    links.append(listing,copyButton("Copy app profile link",
      formatIdLink({kind:"user",target:id,app:appId,view:"profile"})));
  }
  const social=viewer ? socialPanel({viewer,subject:id,command,personBadge,personLabel,active,expanded,
    openProfile:(next,show=false)=>inspectPerson(next,viewer,mount,show,appId)}) : null;
  content.append(summary);
  if(social){
    content.append(social.root);
    d.addEventListener("close",social.destroy,{once:true});
  }
  content.append(links);
  const colors=el("div",null,"id-colors");
  function describe(){
    const masked=isStreamerMode();
    const shownAlias=masked?resolveDisplayIdentity(row).name:(row.alias||fallback+" (generated)");
    const hexTail=showAccountIds()?id.slice(-6):"";
    colors.replaceChildren(el("p","Public name · "+shownAlias),
      colorLine("True color · "+(showAccountIds()?trueColor(id):"hidden"),trueColor(id)%360));
    if(row.hue!==null)colors.append(colorLine("Chosen hue · "+row.hue+"°",row.hue));
    const origin=el("details"), number=trueColor(id);
    origin.append(el("summary","How is true color calculated?"),
      el("p",!showAccountIds()?"ID digits are hidden.":
        "The last six digits of this public ID are "+hexTail+" in hexadecimal. That gives "+number+" in decimal. Dividing by 360 leaves "+(number%360)+", the default hue in degrees."),
      el("p","A chosen hue or a display palette can change the shade you see. The ID and its true color stay the same."));
    colors.append(origin,el("small","Colors and names can repeat. Compare the full ID with a copy you trust to confirm who you are talking to."));
  }
  describe();
  let revealFull=showAccountIds();
  const full=el("details"),fullCode=el("code",revealFull?id:maskId(id)),copy=button("Copy ID",async()=>{
    try {await navigator.clipboard.writeText(id);copy.textContent="Copied";}
    catch {copy.textContent="Select the ID above to copy";}
  });
  const revealBtn=button(revealFull?"Hide full ID":"Reveal full ID",()=>{
    revealFull=showAccountIds()&&!revealFull;
    fullCode.textContent=revealFull?id:maskId(id);
    revealBtn.textContent=revealFull?"Hide full ID":"Reveal full ID";
  });
  full.hidden=!showAccountIds();
  full.append(el("summary","Inspect full ID"),fullCode,revealBtn,copy);
  const editor=el("section",null,"id-edit"),feedback=el("p",null,"id-feedback");
  feedback.setAttribute("role","status");
  let picker,about,descInput,chooseName,refreshPrivacy=()=>{};
  let draftNicknames=Array.isArray(row.nicknames)?[...row.nicknames]:[];
  let draftDefault=typeof row.defaultNickname==="string"?row.defaultNickname:"";
  let draftVisibility=row.showTrueNameByApp && typeof row.showTrueNameByApp==="object"?{...row.showTrueNameByApp}:{};
  let renderNicknames=null,renderVisibility=null;
  if(viewer){
    const field=el("label",own?"Public alias":"Private nickname");
    const input=el("input");input.type="text";input.autocomplete="off";input.maxLength=20;
    input.value=own?row.alias:row.pet||"";input.placeholder=own?fallback:row.alias||fallback;
    refreshPrivacy=()=>{
      if(own)input.type=isStreamerMode()?"password":"text";
      else input.placeholder=isStreamerMode()?fallback:row.alias||fallback;
    };
    refreshPrivacy();
    field.append(input);
    editor.append(field,el("small",own?"Other people see this name. Clear it to use your generated name.":
      "Only you see this nickname. Leave it blank to follow changes to their public name."));
    const swatches=el("div",null,"id-quick-hues");
    const reset=el("input"),slider=el("input"),sample=el("i",null,"id-swatch");
    function showChoice(){
      slider.disabled=reset.checked;
      for(const option of swatches.children){
        option.setAttribute("aria-pressed",String(!reset.checked && option.value===slider.value));
        paint(option,Number(option.value));
      }
      sample.parentNode.lastChild.textContent=reset.checked?"True color":"Hue "+slider.value+"°";
      paint(sample,reset.checked?trueColor(id)%360:Number(slider.value));
      const value=pickedColor(id,reset.checked?null:Number(slider.value),policy.strict);
      drawAvatar(dot,id,picker?.avatar??row.avatar,value,policy.palette);
      picker?.paint(value,policy.palette);
    }
    if(own){
      chooseName=alias=>{
        if(input.disabled)return;
        input.value=alias;
        input.focus();
        feedback.textContent="Save your public profile to keep this name.";
      };
      picker=avatarPicker(id,row.avatar,showChoice,picture);
      const aboutField=el("label","About me · public");
      about=el("textarea");about.rows=2;about.maxLength=180;about.value=row.about||"";
      about.placeholder="A little about you";aboutField.append(about);
      const descField=el("label","Description · public (multi-line)");
      descInput=el("textarea");descInput.rows=4;descInput.maxLength=MAX_DESCRIPTION;descInput.value=row.description||"";
      descInput.placeholder="Add a longer bio, links, or notes about this account";
      descField.append(descInput);
      editor.append(picker.picker,aboutField,descField);

      const nickBox=el("fieldset",null,"id-nicknames"),nickList=el("div",null,"id-nickname-list");
      const nickAddRow=el("div",null,"id-nickname-add");
      const nickInput=el("input");nickInput.type="text";nickInput.maxLength=20;nickInput.placeholder="Add nickname or up-name";
      nickInput.setAttribute("aria-label","New nickname or up-name");
      const addNick=button("Add nickname",()=>{
        const value=nickInput.value.normalize("NFC").trim();
        if(!validName(value)){feedback.textContent="Start with a letter or number. Use up to 20 letters, numbers, spaces or . _ -";return;}
        if(draftNicknames.includes(value)){feedback.textContent="That nickname is already in your list.";return;}
        if(draftNicknames.length>=MAX_NICKNAMES){feedback.textContent="Use up to "+MAX_NICKNAMES+" nicknames.";return;}
        draftNicknames.push(value);
        if(!draftDefault)draftDefault=value;
        nickInput.value="";
        feedback.textContent="Save your public profile to keep nickname changes.";
        renderNicknames();
      });
      nickAddRow.append(nickInput,addNick);
      renderNicknames=()=>{
        nickList.replaceChildren();
        if(!draftNicknames.length){
          nickList.append(el("small","No extra nicknames yet. Add up to "+MAX_NICKNAMES+" up-names."));
          return;
        }
        for(const item of draftNicknames){
          const line=el("div",null,"id-nickname-row");
          const isDefault=draftDefault===item;
          const radio=el("input");radio.type="radio";radio.name="default-nickname-"+id.slice(-8);
          radio.checked=isDefault;radio.setAttribute("aria-label","Use "+item+" as default");
          radio.onchange=()=>{draftDefault=item;renderNicknames();};
          const remove=button("Remove",()=>{
            draftNicknames=draftNicknames.filter(n=>n!==item);
            if(draftDefault===item)draftDefault=draftNicknames[0]||"";
            renderNicknames();
          });
          const label=el("label");label.append(radio,el("bdi",item),isDefault?el("small"," · Default"):"");
          line.append(label,remove);
          nickList.append(line);
        }
      };
      nickBox.append(el("legend","Nicknames & up-names"),nickList,nickAddRow);
      renderNicknames();
      editor.append(nickBox);

      const visBox=el("fieldset",null,"id-app-visibility"),visList=el("div");
      const customAppRow=el("div",null,"id-nickname-add");
      const customAppInput=el("input");customAppInput.type="text";customAppInput.maxLength=48;customAppInput.placeholder="Add app ID (e.g. atlas)";
      customAppInput.setAttribute("aria-label","App ID for true-name visibility");
      const addAppBtn=button("Add app",()=>{
        const key=customAppInput.value.trim().toLowerCase();
        if(!APP_ID_RE.test(key)){feedback.textContent="Enter a valid app ID (letters, numbers, dot, dash, underscore).";return;}
        if(!Object.hasOwn(draftVisibility,key))draftVisibility[key]=false;
        customAppInput.value="";
        renderVisibility();
      });
      customAppRow.append(customAppInput,addAppBtn);
      renderVisibility=()=>{
        visList.replaceChildren();
        const apps=[...new Set([...KNOWN_APPS,...Object.keys(draftVisibility)])];
        for(const app of apps){
          const check=el("input");check.type="checkbox";check.checked=draftVisibility[app]===true;
          check.onchange=()=>{draftVisibility[app]=check.checked;};
          const line=el("label",null,"id-check");
          line.append(check,"Show true name in "+app);
          visList.append(line);
        }
      };
      visBox.append(el("legend","True-name visibility by app"),el("small","Unchecked apps use your default nickname or alias instead."),visList,customAppRow);
      renderVisibility();
      editor.append(visBox);

      reset.type="checkbox";reset.checked=row.hue===null;
      const auto=el("label",null,"id-check");auto.append(reset,"Use my true color");
      const choice=el("div",null,"id-color-line");choice.append(sample,el("span"));
      slider.type="range";slider.min=0;slider.max=359;slider.value=row.hue??trueColor(id)%360;
      slider.setAttribute("aria-label","Choose my hue");
      for(const h of quickHues){
        const option=button("",()=>{
          if(reset.disabled)return;
          slider.value=h;reset.checked=false;showChoice();
        });
        option.value=String(h);
        option.setAttribute("aria-label","Choose hue "+h+" degrees");
        option.title=h+"°";
        swatches.append(option);
      }
      slider.oninput=reset.onchange=showChoice;showChoice();
      editor.append(auto,choice,swatches,slider);
    }
    const save=button(own?"Save public profile":"Save nickname",async()=>{
      const value=input.value.normalize("NFC").trim();
      if(value!=="" && !validName(value)){feedback.textContent="Start with a letter or number. Use up to 20 letters, numbers, spaces or . _ -";return;}
      const tagline=about?.value.trim().replace(/\s*\n\s*/g," ");
      if(own&&!validAbout(tagline)){feedback.textContent="Use up to 180 characters on one line.";return;}
      let longDesc;
      if(own){
        const checkedDesc=normalizeDesc(descInput?.value??"");
        if(!checkedDesc.ok){feedback.textContent=checkedDesc.error;return;}
        longDesc=checkedDesc.value;
      }
      if(picker?.busy){feedback.textContent="Wait for the picture to finish.";return;}
      const payload=own ? {op:"profile",owner:id,alias:value,hue:reset.checked?null:Number(slider.value),
        avatar:picker.avatar,about:tagline,description:longDesc,nicknames:draftNicknames,defaultNickname:draftDefault,
        showTrueNameByApp:draftVisibility}
        :{op:"pet",owner:viewer,subject:id,pet:value};
      input.disabled=reset.disabled=slider.disabled=save.disabled=clear.disabled=true;
      if(own){about.disabled=true;if(descInput)descInput.disabled=true;picker.disable(true);}
      feedback.textContent="Saving…";
      try {
        const saved=await command(payload);
        epoch++;
        Object.assign(row,fresh(id),{pet:"",avatar:"",about:"",description:"",nicknames:[],defaultNickname:"",showTrueNameByApp:{}},saved.people[0]);
        input.value=value;
        if(own){
          about.value=row.about;
          if(descInput)descInput.value=row.description||"";
          picker.saved();
          draftNicknames=Array.isArray(row.nicknames)?[...row.nicknames]:[];
          draftDefault=row.defaultNickname||"";
          draftVisibility=row.showTrueNameByApp?{...row.showTrueNameByApp}:{};
          renderNicknames?.();
          renderVisibility?.();
        }
        apply(saved);preview();describe();
        if(own)window.dispatchEvent(new CustomEvent("id-profile-updated",{detail:saved.people[0]}));
        channel?.postMessage("changed");
        feedback.textContent=own?"Profile saved.":value?"Private nickname saved.":"Following their public name.";
        schedule();
      } catch(e){feedback.textContent=errorText(e);}
      finally {
        input.disabled=reset.disabled=save.disabled=clear.disabled=false;
        if(own){about.disabled=false;if(descInput)descInput.disabled=false;picker.disable(false);showChoice();}
      }
    },"id-confirm");
    const clear=button(own?"Clear alias":"Use public name",()=>{input.value="";input.focus();});
    editor.append(save,clear,feedback);
  } else {
    editor.append(signInLink("Sign in to set a private nickname"));
  }
  const linkedSection=own?el("section",null,"id-linked-accounts"):null;
  if(linkedSection)linkedSection.hidden=true;
  const recent=el("section",null,"id-recent"),results=el("div");
  recent.append(el("h3",scoped?"Recent activity across apps":"Recent activity"),el("small",viewer?"Only activity you can see.":"Public activity only."),results);
  content.append(presetGallery(id,fallback,chooseName),editor,...(linkedSection?[linkedSection]:[]),recent,colors,full);
  let renderLinked=null,syncLinkedLabels=()=>{};
  if(linkedSection){
    const labelFor=idValue=>shortID(idValue);
    renderLinked=async()=>{
      let info;
      try{info=await authRequest({op:"ids",owner:id});}
      catch(e){
        if(!active())return;
        if(e?.status===401||e?.status===403){linkedSection.hidden=true;return;}
        linkedSection.hidden=false;
        const msg=el("p","Couldn’t load linked accounts right now.","id-readonly-note");
        const retry=button("Retry",()=>renderLinked());
        linkedSection.replaceChildren(el("h3","Linked accounts & relationships"),msg,retry);
        return;
      }
      if(!active())return;
      const readOnly=!!info.readOnly;
      const items=Array.isArray(info.links)?info.links:(Array.isArray(info.peers)?info.peers.map(peer=>({
        peer,relation:"same_person",note:"",supersedes:[],supersededBy:[],
      })):[]);
      linkedSection.hidden=false;
      const heading=el("h3","Linked accounts & relationships");
      const activeBadge=el("p","","id-active-badge");
      const edgesToUpdate=[];
      const sectionNodes=[heading,activeBadge];
      if(readOnly){
        sectionNodes.push(el("p","Switched to a linked account (read-only). Switch back to your primary ID to edit relationships or disconnect.","id-readonly-note"));
      }
      const listEl=el("div",null,"id-linked-list");
      const statusEl=el("p",null,"id-feedback");
      statusEl.setAttribute("role","status");
      if(readOnly && info.root && info.root!==id){
        const primaryCard=el("article",null,"id-linked-card id-linked-primary");
        const top=linkedBadge(info.root,viewer);
        const primaryLabel=el("span","Primary ID","id-edge-pill");
        const cardStatus=el("small",null,"id-linked-status");
        cardStatus.setAttribute("role","status");
        const actions=el("div",null,"id-linked-actions");
        const switchPrimary=button("Switch to this ID",async()=>{
          cardStatus.textContent="Switching…";
          try{
            await authRequest({op:"switch",owner:id,peer:info.root});
            notifyAuthChanged();
            await clearShellCache();
            location.reload();
          }catch(e){cardStatus.textContent=errorText(e);}
        });
        actions.append(switchPrimary);
        primaryCard.append(top,primaryLabel,actions,cardStatus);
        listEl.append(primaryCard);
      }
      const visibleItems=readOnly ? items.filter(item=>item.peer!==id) : items;
      if(!visibleItems.length && !(readOnly && info.root && info.root!==id)){
        listEl.append(el("small","No linked accounts yet. Link another ID to switch between accounts and track how they relate."));
      }
      for(const item of visibleItems){
        const card=el("article",null,"id-linked-card");
        card.append(linkedBadge(item.peer,viewer,{alias:item.alias||"",avatar:item.avatar||"",hue:item.hue??null}));
        const relField=el("label","Relationship");
        const relSelect=el("select");
        for(const [val,label] of LINK_RELATIONS)relSelect.add(new Option(label,val));
        relSelect.value=LINK_RELATIONS.some(([v])=>v===item.relation)?item.relation:"same_person";
        relSelect.disabled=readOnly;
        relField.append(relSelect);
        const noteField=el("label","Note");
        const noteInput=el("input");
        noteInput.type="text";noteInput.maxLength=240;noteInput.value=item.note||"";
        noteInput.placeholder="Optional note (e.g. phone, old main)";
        noteInput.disabled=readOnly;
        noteField.append(noteInput);
        const cardStatus=el("small",null,"id-linked-status");
        cardStatus.setAttribute("role","status");
        const edges=el("div",null,"id-linked-edges");
        const isSupersededByOwner=(item.supersededBy||[]).includes(id);
        const supersedesOwner=(item.supersedes||[]).includes(id);
        if((item.supersedes||[]).length){
          const node=el("span","","id-edge-pill");
          edgesToUpdate.push([node,"Supersedes: ",item.supersedes]);
          edges.append(node);
        }
        if((item.supersededBy||[]).length){
          const node=el("span","","id-edge-pill");
          edgesToUpdate.push([node,"Superseded by: ",item.supersededBy]);
          edges.append(node);
        }
        const actions=el("div",null,"id-linked-actions");
        if(!readOnly){
          const saveMeta=button("Save",async()=>{
            cardStatus.textContent="Saving…";
            saveMeta.disabled=true;
            try{
              await authRequest({op:"link-meta",owner:id,peer:item.peer,relation:relSelect.value,note:noteInput.value});
              cardStatus.textContent="Relationship saved.";
            }catch(e){cardStatus.textContent=errorText(e);}
            finally{saveMeta.disabled=false;}
          },"id-confirm");
          const supBtn=button(isSupersededByOwner?"Undo: this ID supersedes it":"Supersedes →",async()=>{
            cardStatus.textContent="Updating…";
            try{
              await authRequest({op:"link-supersede",owner:id,olderId:item.peer,newerId:id,remove:isSupersededByOwner});
              await renderLinked();
            }catch(e){cardStatus.textContent=errorText(e);}
          });
          supBtn.title="Mark that this active ID replaces the linked account";
          const subBtn=button(supersedesOwner?"Undo: superseded by it":"Superseded by ←",async()=>{
            cardStatus.textContent="Updating…";
            try{
              await authRequest({op:"link-supersede",owner:id,olderId:id,newerId:item.peer,remove:supersedesOwner});
              await renderLinked();
            }catch(e){cardStatus.textContent=errorText(e);}
          });
          subBtn.title="Mark that the linked account replaces this active ID";
          actions.append(saveMeta,supBtn,subBtn);
        }
        const switchBtn=button("Switch to this ID",async()=>{
          cardStatus.textContent="Switching…";
          try{
            await authRequest({op:"switch",owner:id,peer:item.peer});
            notifyAuthChanged();
            await clearShellCache();
            location.reload();
          }catch(e){cardStatus.textContent=errorText(e);}
        });
        actions.append(switchBtn);
        if(!readOnly){
          const disconnectBtn=button("Disconnect",async()=>{
            if(!confirm("Remove access in both directions? Both IDs keep their data."))return;
            cardStatus.textContent="Disconnecting…";
            try{
              await authRequest({op:"unlink",owner:id,peer:item.peer});
              notifyAuthChanged();
              await clearShellCache();
              await renderLinked();
            }catch(e){cardStatus.textContent=errorText(e);}
          },"id-danger");
          actions.append(disconnectBtn);
        }
        card.append(relField,noteField,edges,actions,cardStatus);
        listEl.append(card);
      }
      sectionNodes.push(listEl,statusEl);
      if(!readOnly){
        const linkMore=el("a","Link another ID","id-link-more");
        linkMore.href="/try/store/?account=1&link=1";
        sectionNodes.push(linkMore);
      }
      // Clear visible IDs synchronously, including offline. Keep draft notes intact.
      syncLinkedLabels=()=>{
        activeBadge.textContent="Active ID · "+(showAccountIds()?labelFor(info.active||id):"this account");
        for(const [node,prefix,ids] of edgesToUpdate)
          node.textContent=prefix+ids.map(x=>showAccountIds()?labelFor(x):"linked ID").join(", ");
      };
      syncLinkedLabels();
      linkedSection.replaceChildren(...sectionNodes);
    };
    renderLinked();
  }
  const syncPrivacy=displaySettings(content,()=>{
    manual.hidden=true;
    manual.value="";
    full.hidden=!showAccountIds();
    revealFull=showAccountIds();
    fullCode.textContent=revealFull?id:maskId(id);
    revealBtn.textContent=revealFull?"Hide full ID":"Reveal full ID";
    refreshPrivacy();preview();describe();
    if(own){
      editor.querySelector("input[type=range]").oninput();
      syncLinkedLabels();
    }
  });

  let token=0,reconnect;
  function hide(){
    token++;
    social?.clear();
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
        Object.assign(row,fresh(id),{pet:"",avatar:"",about:"",description:"",nicknames:[],defaultNickname:"",showTrueNameByApp:{}},check.people[0]);
        refreshPrivacy();preview();describe();
      }
      content.hidden=false;
      social?.refresh();
      load();
    }catch{
      if(active()&&attempt===token){
        reconnect=button("Reconnect to show profile",verify);
        d.append(reconnect);
      }
    }
  }
  inspector={viewer,host:d,hide,expired,verify,syncPrivacy,destroy:social?.destroy};
  if(document.hidden)hide();
  else { social?.refresh(); load(); }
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
