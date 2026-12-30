import {restoreSurf,stepSurf,surfCommand} from "./surf-world.mjs";
import {drawSurf} from "./surf-scene.mjs";
import {maxReplayBytes,replayCursor,verifyReplay} from "./surf-replay.mjs";

function node(tag,text) {
  const el=document.createElement(tag);
  if(text!==undefined)el.textContent=text;
  return el;
}
function action(label,click) {
  const b=node("button",label);
  b.onclick=click;
  return b;
}

// A synced voyage can contain this bay but lack earlier bays on this
// device. Permit local playback from the game's checkpoint only. This
// cursor is never used by the importer, verifier, uploader or signed runs.
export function bayCursor(game,saved) {
  const state=restoreSurf(game,saved);
  if(!state||state.status==="playing")throw Error("Incomplete bay.");
  const s=restoreSurf(game,{...saved,input:"",end:saved.start});
  if(!s)throw Error("Bay start unavailable.");
  const total=saved.input.length;
  let frames=0;
  return {s,total,get frames(){return frames;},step(){
    if(frames>=total)return false;
    stepSurf(s,surfCommand(saved.input[frames++]));
    return true;
  }};
}

// This viewer has its own guest, canvas and clock. It never mounts the
// game's input, audio, save, notification, result or League handlers.
export async function viewReplay(fresh,source,row,receipt) {
  return viewer(fresh,source,row,receipt);
}
export function viewBay(fresh,saved){
  return viewer(fresh,null,null,null,saved);
}
async function viewer(fresh,source,row,receipt,bay) {
  const dialog=node("dialog"),status=node("p"),title=node("h2","Wake Rush replay");
  dialog.id="surfReplay";
  dialog.setAttribute("aria-label",title.textContent);
  status.setAttribute("role","status");
  status.textContent="Checking locally…";
  dialog.append(title,status,action("Close",()=>dialog.close()));
  if(receipt) {
    const proof=node("details");
    proof.append(node("summary","Signed replay receipt"),node("code",JSON.stringify(receipt)));
    dialog.append(proof);
  }
  document.body.append(dialog);
  dialog.showModal();
  let raf;
  dialog.onclose=()=>{cancelAnimationFrame(raf);dialog.remove();};
  try {
    let file=source;
    if(source instanceof File) {
      if(source.size>maxReplayBytes)throw Error("Replay exceeds 128 KiB.");
      try {file=JSON.parse(await source.text());}
      catch {throw Error("Unreadable replay file.");}
    }
    const game=await fresh();
    if(!dialog.open)return;
    const createCursor=()=>bay?bayCursor(game,bay):replayCursor(game,file);
    const result=bay?null:verifyReplay(game,file,row);
    const outcome={won:"Lap complete",upgrade:"Bay complete",lost:"Incomplete"}[result?.status];
    status.textContent=bay?"This bay only · Earlier controls are missing on this device.":(receipt?"Signature and replay checked · ":"Locally checked · ")+outcome+" · "+["Calm","Arcade","Storm"][result.level]+
      " · "+result.score+" pts · "+(result.frames/60).toFixed(2)+"s total";
    const canvas=node("canvas"),counter=node("p"),controls=node("div");
    canvas.width=880;canvas.height=720;
    canvas.setAttribute("aria-label","Wake Rush replay");
    const reduced=matchMedia("(prefers-reduced-motion: reduce)").matches;
    let cursor=createCursor(),playing=false,last=0,elapsed=0;
    const play=action("Play",()=>{
      if(cursor.frames===cursor.total)cursor=createCursor();
      run(!playing);
    });
    const step=action("Step",()=>{run(false);cursor.step();draw();});
    const speed=node("select");
    speed.setAttribute("aria-label","Replay speed");
    for(const rate of [1,2,4,8])speed.add(new Option(rate+"×",rate));
    function draw() {
      const {s,frames,total}=cursor;
      drawSurf(canvas,s,{time:frames*1000/60,reduced});
      counter.textContent="Lap "+(s.lap+1)+" · Bay "+s.stage+" · "+s.score+" pts · "+frames+" / "+total+" frames";
      step.disabled=frames===total;
      if(step.disabled){run(false);play.textContent="Restart";}
    }
    function run(on) {
      cancelAnimationFrame(raf);
      playing=on;
      play.textContent=on?"Pause":"Play";
      last=elapsed=0;
      if(on)raf=requestAnimationFrame(tick);
    }
    function tick(now) {
      if(!dialog.open || !playing)return;
      if(last)elapsed+=Math.min(200,now-last)*60*Number(speed.value)/1000;
      last=now;
      while(elapsed>=1 && cursor.step())elapsed--;
      draw();
      if(playing)raf=requestAnimationFrame(tick);
    }
    controls.append(play,step,speed);
    if(!bay) {
    const save=action("Export JSON",()=>{
      const link=node("a");
      link.download="wake-rush-"+result.score+".json";
      link.href=URL.createObjectURL(new Blob([JSON.stringify(file)],{type:"application/json"}));
      link.click();
      setTimeout(()=>URL.revokeObjectURL(link.href),30000);
    });
    controls.append(save);
    const details=node("details");
    details.append(node("summary","Replay contents"),node("p","Steering, dash, upgrades, difficulty, seed "+
      file.seed+", terminal rules state and build. No identity. Local simulation cannot prove live play."),
      node("code",file.rules+" · SHA-256 "+file.build));
    status.after(canvas,counter,controls,details);
    } else status.after(canvas,counter,controls);
    draw();
    if(!reduced)run(true);
  } catch(error) {
    status.textContent=(receipt?"The signed replay passed verification. Playback unavailable in this edition. ":
      "Unable to verify. ")+error.message;
  }
}
