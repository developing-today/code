// An account comes from the same launchpad passkey session as the store.
// Alias, colour, and the last result are local preferences, never credentials.
const avatars=["Sprout","Comet","Otter","Finch","Dawn","Ember","Moth","Clover"];
const tones=["#71ebc2","#ffbd75","#9ed5ff","#ffa6c6","#d1b7ff","#f4dd85"];
const storageKey="id-player/v1/";
function read(key) {
  try { return JSON.parse(localStorage.getItem(storageKey+key)); } catch { return null; }
}
function write(key,value) {
  try { localStorage.setItem(storageKey+key,JSON.stringify(value));return true; }
  catch { return false; }
}
export function validName(name) {
  return typeof name==="string" && /^[\p{L}\p{N}][\p{L}\p{N} ._-]{0,19}$/u.test(name);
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
  for(const [i,color] of ["Mint","Apricot","Sky","Rose","Iris","Honey"].entries()) tone.add(new Option(color,i));
  form.append(alias,tone,save);
  const who=el("p"),notice=el("p"),latest=el("p");
  notice.setAttribute("role","status");
  title.append(badge);
  card.append(title,who,form,notice,latest);
  host.append(card);
  let profileKey="guest",entry,previous;
  const show=()=>{
    alias.value=entry.name;
    tone.value=String(entry.tone);
    badge.style.color=tones[entry.tone];
    badge.textContent="✦ "+entry.name;
    card.dataset.account=profileKey==="guest"?"guest":"launchpad";
  };
  function use(account) {
    profileKey=account??"guest";
    const candidate=read(profileKey);
    if(candidate&&validName(candidate.name)&&Number.isInteger(candidate.tone)&&tones[candidate.tone]) entry=candidate;
    else {
      const code=account?parseInt(account.slice(-6),16):Math.floor(Math.random()*0xffffff);
      entry={name:avatars[code%8]+" "+(code%10000),tone:code%6};
      write(profileKey,entry);
    }
    show();
    who.textContent=account?"Launchpad ID · "+account.slice(0,10)+"…"+account.slice(-6):"Guest on this device";
    previous=read(profileKey+"/"+id);
    latest.textContent=typeof previous?.summary==="string"?"Last result here · "+previous.summary:"";
    notice.textContent="Name and colour stay in this browser. Invited players can see your name.";
    if(document.body.hasAttribute("data-launchpad")){
      const link=el("a",account?"Manage ID":"Sign in with Launchpad");
      link.href=account?"/try/store/":"/try/store/?signin=1";
      link.target="_blank";link.rel="noopener";
      who.append(" · ",link);
    }
  }
  use(null);
  let active=true;
  async function refresh(){
    if(!document.body.hasAttribute("data-launchpad")) return;
    try {
      const res=await fetch("/try/player/profile",{cache:"no-store"});
      if(!res.ok) throw Error();
      const data=await res.json();
      const account=/^u-[a-f0-9]{64}$/.test(data.id)?data.id:null;
      if((account??"guest")!==profileKey) use(account);
    } catch { notice.textContent="Launchpad account unavailable. Local play remains available."; }
    finally {active=true;}
  }
  if(document.body.hasAttribute("data-launchpad")){
    active=false; refresh();
    window.addEventListener("pageshow",e=>{if(e.persisted)refresh()});
    document.addEventListener("visibilitychange",()=>{ if(!document.hidden) refresh(); });
  }
  form.onsubmit=e=>{
    e.preventDefault();
    if(!validName(alias.value.trim())){notice.textContent="Use up to 20 letters, numbers, spaces or . _ -";return;}
    entry={name:alias.value.trim(),tone:tone.selectedIndex};
    notice.textContent=write(profileKey,entry)?"Saved for every game in this browser.":"Available until you leave this page.";
    show();
  };
  window.addEventListener("storage",e=>{if(e.key===storageKey+profileKey)use(profileKey==="guest"?null:profileKey)});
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
