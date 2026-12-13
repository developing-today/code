// The clock is local and awards personal records only. An untrusted client
// cannot mint crowns or resources by posting a fabricated lap.
const rings = [
  [[20,22],[20,19],[12,19],[12,22],[12,26],[21,26],[21,22],[16,22]],
  [[12,22],[4,22],[4,18],[9,18],[4,18],[4,25],[6,25],[6,35],[4,35],[6,25],[16,22]],
  [[27,22],[34,22],[38,22],[38,14],[38,9],[49,9],[49,22],[38,22],[27,22],[16,22]],
];
const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const names = ["Town square","Apple chase","River relay"];
const limits = [20,35,45];

export function course(index) {
  return rings[index].map(([x,y])=>({x,y}));
}

export function circuit(index) {
  const sites=course(index),limit=limits[index]*1000;
  let start, n=0, result;
  function tick(now,x,y) {
    if(result)return result;
    if(start===undefined&&x!==undefined)start=now;
    const elapsed=start===undefined?0:Math.max(0,now-start);
    if(elapsed>limit)return result={state:"late",elapsed,n};
    if(sites[n].x===x&&sites[n].y===y)n++;
    if(n===sites.length)return result={state:"won",elapsed,n};
    return {state:start===undefined?"ready":"running",n,elapsed,left:limit-elapsed};
  }
  return {sites,tick};
}

export function mountCircuit(root,world,walk,tell) {
  const $=s=>root.querySelector(s);
  const toggle=$("#vSprint"), hud=$("#vLap"), picker=$("#vCourse");
  let index=0, round, clock, approaching=false, passed=0;
  const key=()=>"id.vale.time.v1."+world+"."+index;
  const stamp=ms=>(ms/1000).toFixed(1)+"s";
  function best(){
    try {return Math.max(0,Number(saveStorage().getItem(key())))||0;} catch{return 0;}
  }
  function paintBest(){
    const score=best();
    $("#vBest").textContent=score?"Best "+stamp(score):limits[index]+"s to finish";
  }
  function cancel(){
    approaching=false;
    round=null;
    clearInterval(clock);
    walk.setTrail([]);
    hud.hidden=true;
    toggle.textContent="Firefly run";
    picker.disabled=false;
    passed=0;
    paintBest();
  }
  function step(x,y) {
    if(!round)return;
    const r=round.tick(performance.now(),x,y);
    if(r.state==="late"||r.state==="won"){
      const count=round.sites.length;
      let message="Time’s up! "+r.n+"/"+count+" lights. Try sprinting on the long paths.";
      if(r.state==="won"){
        const record=!best()||r.elapsed<best();
        message=names[index]+" · "+count+" lights in "+stamp(r.elapsed)+".";
        if(record)try{
          saveStorage().setItem(key(),String(r.elapsed));
          message+=" New personal best!";
        }catch{}
      }
      cancel();
      tell(message);
      walk.stop();
      return;
    }
    if(passed!==r.n){
      passed=r.n;
      walk.setTrail(round.sites.slice(passed));
    }
    hud.textContent=r.state==="ready"?"Move to start · chase the gold ring":
      "✦ "+r.n+"/"+round.sites.length+" · "+stamp(r.left);
  }
  function arrive(){
    if(!approaching)return false;
    approaching=false;
    round=circuit(index);
    hud.hidden=false;
    walk.setTrail(round.sites);
    step();
    clock=setInterval(()=>step(),100);
    tell("Catch the lights in order. Drag, use arrow keys or tap the ground. Hold Shift for a sprint.");
    return true;
  }
  function toggleRace(){
    if(round||approaching){
      cancel();
      walk.stop();
      tell("Run ended. Pick a trail to try again.");
      return;
    }
    picker.disabled=true;
    approaching=true;
    toggle.textContent="End run";
    tell("Meet at the campfire. Start the clock by taking a step.");
    if(!walk.go("fire"))cancel();
  }
  picker.onchange=()=>{index=Number(picker.value);paintBest();};
  paintBest();
  return {step,arrive,toggleRace,cancel,active:()=>!!round,update(v){
    picker.options[2].disabled=!v.levels.bridge;
    if(v.player.battle&&(round||approaching))cancel();
    toggle.disabled=!!v.player.battle;
  }};
}
