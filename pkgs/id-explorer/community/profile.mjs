import {personID} from "../player/club/identity.mjs";
import {inspectPerson} from "./people.mjs";
import {hasOverride} from "./target.mjs";

const mount=document.querySelector("#profile"),params=new URLSearchParams(location.search);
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
    return inspectPerson(id,undefined,mount);
  }
  try{
    const res=await fetch("/try/player/profile",{credentials:"same-origin",cache:"no-store"});
    if(!res.ok)throw Error();
    const {id}=await res.json();
    return inspectPerson(id,id,mount);
  }catch{
    const retry=document.createElement("button");
    retry.textContent="Retry";retry.onclick=show;
    mount.replaceChildren("Couldn’t check your sign-in. ",retry);
  }
}
show();
