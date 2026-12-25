import {personID} from "../player/club/identity.mjs";
import {inspectPerson,isStreamerMode} from "./people.mjs";
import {hasOverride} from "./target.mjs";

const mount=document.querySelector("#profile"),params=new URLSearchParams(location.search);
const appParam=params.get("app");
const appId=appParam && /^[a-z0-9][a-z0-9._-]{0,47}$/.test(appParam) ? appParam : null;
const streamerNote=document.createElement("p");
streamerNote.className="id-streamer-banner";
streamerNote.setAttribute("role","status");
function syncStreamerNote(){
  const on=isStreamerMode();
  streamerNote.hidden=!on;
  streamerNote.textContent=on?"Streamer mode is on. True names and exact IDs are hidden.":"";
}
if(mount?.parentNode){
  mount.parentNode.insertBefore(streamerNote,mount);
  syncStreamerNote();
  window.addEventListener("id-streamer-mode",syncStreamerNote);
}
async function show(){
  if(!document.body.hasAttribute("data-people") || hasOverride(params)){
    mount.textContent="Profiles are available on Launchpad.";
    return;
  }
  if(params.has("id")){
    const id=params.get("id");
    if(params.getAll("id").length!==1 || !personID(id)){
      mount.textContent="This link has an invalid ID.";
      return;
    }
    return inspectPerson(id,undefined,mount,false,appId);
  }
  try{
    const fetchProfile=async()=>{
      const res=await fetch("/try/player/profile",{credentials:"same-origin",cache:"no-store"});
      if(!res.ok)throw Error();
      return res.json();
    };
    let {id}=await fetchProfile();
    if(!id){
      try{
        const {openDeviceSession}=await import("../store/device-id.mjs");
        if(await openDeviceSession()){
          ({id}=await fetchProfile());
        }
      }catch{ /* Fall through to inspectPerson(null) if device session unavailable. */ }
    }
    return inspectPerson(id,id,mount,false,appId);
  }catch{
    const retry=document.createElement("button");
    retry.type="button";
    retry.textContent="Retry";retry.onclick=show;
    mount.replaceChildren("Couldn’t check your sign-in. ",retry);
  }
}
show();
