import {accountSuffix} from "./identity.mjs";
// A guest's game name is local. A signed-in player can explicitly publish
// a profile. Never copy an old local alias into the public record on sign-in.
import {colorCSS,colorPolicy,defaultAlias,drawAvatar,personID,pickedColor,policyKey,shortID,trueColor,validHue,validName} from "./identity.mjs";
export {validName};
const hues=[160,32,204,335,266,48];
const storageKey="id-player/v1/";
function read(key) {
  try { return JSON.parse(localStorage.getItem(storageKey+key)); } catch { return null; }
}
function write(key,value) {
  try { localStorage.setItem(storageKey+key,JSON.stringify(value));return true; }
  catch { return false; }
}
export function identity(host,id) {
  const el=(tag,text)=>{
    const node=document.createElement(tag);
    if(text) node.textContent=text;
    return node;
  };
  const card=el("details"),title=el("summary"), badge=el("span"),form=el("form");
  card.className="player-card";
  const alias=el("input"),tone=el("select"),save=el("button","Apply");
  alias.maxLength=20; alias.required=true; alias.setAttribute("aria-label","Player name");
  tone.setAttribute("aria-label","Badge colour");
  tone.add(new Option("True color",""));
  for(const [i,color] of ["Mint","Apricot","Sky","Rose","Iris","Honey"].entries()) tone.add(new Option(color,hues[i]));
  form.append(alias,tone,save);
  const who=el("p"),notice=el("p"),latest=el("p");
  notice.setAttribute("role","status");
  title.append(badge);
  card.append(title,who,form,notice,latest);
  host.append(card);
  let profileKey="guest",avatar,entry,previous,people,active=true,epoch=0;
  const hosted=document.body.hasAttribute("data-launchpad");
  const params=new URLSearchParams(location.search);
  const fromSuper=(()=>{
    if(params.get("return")==="super")return true;
    if(window.parent!==window && params.get("cabinet")==="1")return true;
    try{
      const ref=new URL(document.referrer);
      return window.parent!==window && ref.origin===location.origin && ref.pathname.startsWith("/try/super/");
    }catch{return false;}
  })();
  if(hosted){
    const back=el("a",fromSuper?"← Super":"← Launchpad");
    back.className="player-launchpad";
    back.href=fromSuper?"/try/super/":"/try/store/";
    if(fromSuper && window.parent!==window){
      back.onclick=e=>{
        e.preventDefault();
        window.parent.postMessage({type:"id-cabinet-close"},location.origin);
      };
    }
    host.append(back);
  }
  const remote=()=>hosted && document.body.hasAttribute("data-people");
  function paint(){
    const policy=colorPolicy(),account=profileKey!=="guest";
    const color=account ? pickedColor(profileKey,entry.hue,policy.strict) : entry.hue??entry.code%360;
    if(account && remote()){
      const icon=el("i");
      icon.className="id-swatch";
      drawAvatar(icon,profileKey,avatar,color,policy.palette);
      badge.style.color="inherit";
      badge.replaceChildren(icon," "+entry.name+accountSuffix(profileKey));
    }else{
      badge.style.color=colorCSS(color,policy.palette);
      badge.textContent="✦ "+entry.name+(account?accountSuffix(profileKey):" · Local");
    }
  }
  window.addEventListener("id-account-ids",paint);
  window.addEventListener("id-streamer-mode",paint);
  function show(){
    alias.value=entry.name;
    while(tone.options.length>7)tone.remove(7);
    if(validHue(entry.hue)&&!hues.includes(entry.hue))tone.add(new Option("Hue "+entry.hue+"°",entry.hue));
    tone.value=entry.hue===null?"":String(entry.hue);
    paint();
    card.dataset.account=profileKey==="guest"?"guest":"launchpad";
  }
  function use(account,row){
    profileKey=account??"guest";
    avatar=row?.avatar;
    const candidate=read(profileKey);
    const code=account ? trueColor(account)
      : Number.isInteger(candidate?.code)?candidate.code:Math.floor(Math.random()*0x1000000);
    entry={name:defaultAlias(code),hue:null,code};
    if(row){
      entry.name=people.resolveDisplayIdentity(row,{appId:"player"}).name||entry.name;
      entry.hue=row.hue;
    }else if(candidate&&validName(candidate.name)){
      entry.name=candidate.name;
      entry.hue=validHue(candidate.hue)?candidate.hue:hues[candidate.tone]??null;
    }
    if(!account||row)write(profileKey,entry);
    show();
    who.textContent=account?"Launchpad account":"Guest (not signed in)";
    previous=read(profileKey+"/"+id);
    latest.textContent=typeof previous?.summary==="string"?"Last result here · "+previous.summary:"";
    save.textContent=account&&remote()?"Save public profile":"Apply";
    notice.textContent=account
      ?(remote()?"Your profile and linked accounts follow this ID on Cloudflare.":"Signed in. Profile details sync when online.")
      :"Sign in to sync your profile across devices.";
    if(hosted){
      const link=el("a",account?"Profile & linked accounts":"Sign in with Launchpad");
      link.href=account?"/try/community/?id="+account+(fromSuper?"&from=super":""):"/try/store/?signin=1";
      if(account&&remote())link.onclick=async e=>{
        e.preventDefault();
        const {inspectPerson}=await import("../../community/people.mjs");
        inspectPerson(account,account);
      };
      who.append(" · ",link);
    }
  }
  entry={name:"Player",hue:null,code:0};
  if(hosted){
    badge.textContent="Checking profile…";
    who.textContent="Checking your Launchpad profile…";
    notice.textContent="";
  }else{
    use(null);
  }
  async function refresh(){
    const attempt=++epoch;
    let account=null, signedOut=false;
    try {
      const res=await fetch("/try/player/profile",{cache:"no-store"});
      if(res.status===401 || res.status===403){
        signedOut=true;
        if(attempt===epoch)use(null);
        return;
      }
      if(!res.ok)throw Error("HTTP "+res.status);
      const data=await res.json();
      if(attempt!==epoch)return;
      account=personID(data.id)?data.id:null;
      if(!account){
        signedOut=true;
        use(null);
        return;
      }
      if(remote()){
        people ??= await import("../../community/people.mjs");
        const info=await people.lookupPerson(account);
        if(attempt!==epoch)return;
        if(info.viewer!==account){signedOut=true;use(null);return;}
        use(account,info.people[0]);
      }else use(account);
    }catch{
      if(attempt===epoch && !signedOut){
        if(profileKey!=="guest"){
          notice.textContent="Profile check unavailable. Showing last verified profile; syncing resumes when online.";
        }else if(account){
          use(account);
          notice.textContent="Profile check unavailable. Showing last verified profile; syncing resumes when online.";
        }else{
          use(null);
          notice.textContent="Profile check unavailable. Playing with cached profile; syncing resumes when online.";
        }
      }
    }finally{if(attempt===epoch)active=true;}
  }
  if(hosted){
    active=false;refresh();
    window.addEventListener("pageshow",e=>{if(e.persisted)refresh();});
    document.addEventListener("visibilitychange",()=>{if(!document.hidden)refresh();});
  }
  form.onsubmit=async e=>{
    e.preventDefault();
    const name=alias.value.normalize("NFC").trim(),owner=profileKey;
    if(!validName(name)){notice.textContent="Use up to 20 letters, numbers, spaces or . _ -";return;}
    const hue=tone.value===""?null:Number(tone.value);
    if(owner!=="guest"&&remote()){
      save.disabled=true;
      notice.textContent="Saving public profile…";
      try {
        // Start the keepalive POST during the submit event. A dynamic import
        // here can finish after the browser begins loading the next game.
        if(!people)throw Error("Profile service unavailable.");
        await people.savePlayer(owner,name,hue);
        if(owner===profileKey)notice.textContent="Public profile saved.";
      }catch{notice.textContent="Couldn’t save the profile. Check your sign-in and retry.";}
      finally{save.disabled=false;}
      return;
    }
    entry={...entry,name,hue};
    notice.textContent=write(profileKey,entry)?"Cached locally.":"Available until you leave this page.";
    show();
  };
  window.addEventListener("id-profile-updated",e=>{
    if(e.detail.id===profileKey){epoch++;use(profileKey,e.detail);active=true;}
  });
  window.addEventListener("id-color-policy",paint);
  window.addEventListener("storage",e=>{
    if(e.key===policyKey || e.key==="id.showAccountIds" || e.key==="id.streamerMode")paint();
    if(e.key===storageKey+profileKey && profileKey==="guest" && e.newValue) {
      const value=read(profileKey);
      if(value&&validName(value.name)){entry=value;show();}
    }
  });
  return {name:()=>entry.name,
    finished(result){
      if(!active || !result || result.app_id!==id || !result.outcome ||
        /^(in_progress|playing|active|running|ready|crossing|digging|working|gen_\d+|pending|ongoing)$/.test(result.outcome))return;
      if(typeof result.summary!=="string" || previous?.summary===result.summary)return;
      previous={summary:result.summary.slice(0,180)};
      write(profileKey+"/"+id,previous);
      latest.textContent="Last result here · "+previous.summary;
    }
  };
}
