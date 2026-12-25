// Wake Rush v1. Replay only recorded controls, starting with the first
// bay. Never restore a submitted checkpoint or execute a supplied guest.
// Bump rules when the JS simulation, command encoding or guest ABI changes.
import {createSurf,stepSurf,upgradeSurf,surfCommand} from "./surf-world.mjs";

const rules="wake-rush/60hz-wr1/v1";
const maxBays=12, maxFrames=3240;
export const maxReplayBytes=128*1024;
const hash=s=>typeof s==="string"&&/^[a-f0-9]{64}$/.test(s);
function check(ok,message="Invalid Wake Rush replay.") {
  if(!ok)throw Error(message);
}
function fields(value,keys) {
  check(value && typeof value==="object" && !Array.isArray(value) &&
    Object.keys(value).length===keys.length && keys.every(key=>Object.hasOwn(value,key)));
}

// One 13-bit quantized steering + dash sample per tick. Decimal counts
// before a sample compress held controls without changing their precision.
export function packControls(input) {
  check(typeof input==="string" && input.length>0 && input.length<=maxFrames);
  let packed="";
  for(let i=0,j;i<input.length;i=j) {
    for(j=i+1;j<input.length && input[j]===input[i];j++);
    packed+=(j-i>1?String(j-i):"")+input[i];
  }
  return packed;
}
export function unpackControls(packed) {
  check(typeof packed==="string" && packed.length>0 && packed.length<=maxFrames);
  let input="",count=0;
  for(const sample of packed) {
    if(sample>="0" && sample<="9") {
      count=count*10+Number(sample);
      check(count>0 && count<=maxFrames);
    } else {
      check(surfCommand(sample) && input.length+(count||1)<=maxFrames);
      input+=sample.repeat(count||1);
      count=0;
    }
  }
  check(!count && packControls(input)===packed);
  return input;
}

export function captureReplay(s,prefix=[]) {
  if(!prefix || prefix.length!==s.lap*3+s.stage-1 || prefix.length>=maxBays ||
    !hash(s.game.buildSha256) || s.status==="playing")return null;
  return {rules,build:s.game.buildSha256,level:s.level,seed:s.seed,
    bays:[...prefix,{controls:packControls(s.input),next:null}],end:s.game.snapshot()};
}
export function continueReplay(file,next) {
  if(!Array.isArray(file?.bays) || !file.bays.length || file.bays.length>=maxBays)return null;
  return [...file.bays.slice(0,-1),{...file.bays.at(-1),next}];
}

// game must be a fresh instance of the installed, import-free guest.
// The same cursor drives unpaced checking, visual playback and stepping.
export function replayCursor(game,file) {
  fields(file,["rules","build","level","seed","bays","end"]);
  check(file.rules===rules,"Unsupported Wake Rush rules.");
  check(hash(file.build) && file.build===game.buildSha256,"Original Wake Rush build unavailable.");
  check(typeof file.end==="string" && file.end.length<=128 &&
    Array.isArray(file.bays) && file.bays.length>0 && file.bays.length<=maxBays);
  const bays=file.bays.map((bay,i)=>{
    fields(bay,["controls","next"]);
    check(i===file.bays.length-1 ? bay.next===null :
      (i%3===2 ? bay.next==="again" : ["armor","turbo","magnet"].includes(bay.next)));
    return {input:unpackControls(bay.controls),next:bay.next};
  });
  const s=createSurf(game,{level:file.level,seed:file.seed});
  let index=0,frames=0;
  const total=bays.reduce((n,b)=>n+b.input.length,0);
  function step() {
    if(frames===total)return false;
    if(s.status!=="playing") {
      check(upgradeSurf(s,bays[index].next),"Impossible upgrade.");
      index++;
    }
    const {input}=bays[index];
    stepSurf(s,surfCommand(input[s.frame]));
    frames++;
    check((s.frame===input.length)===(s.status!=="playing"),"Replay ended early or contains extra frames.");
    if(frames===total)check(game.snapshot()===file.end,"Replay diverged from its recorded result.");
    return true;
  }
  return {s,step,total,get frames(){return frames;}};
}

export function verifyReplay(game,file,row) {
  const cursor=replayCursor(game,file);
  while(cursor.step()) {}
  const {s,frames}=cursor;
  const result={level:s.level,stage:s.stage,lap:s.lap,status:s.status,score:s.score,frames,
    stageScore:s.score-s.startScore,stageFrames:s.frame};
  if(row) {
    const full=row.stage===0;
    check(!row.practice && row.finished===(s.status!=="lost") &&
      row.level===s.level && row.lap===s.lap && (full?s.status!=="upgrade":row.stage===s.stage) &&
      row.score===(full?s.score:result.stageScore) && row.frames===(full?frames:s.frame),
      "Replay does not match this score or time.");
  }
  return result;
}
