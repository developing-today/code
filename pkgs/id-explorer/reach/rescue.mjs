import {renderChart,cellAt,keys,target,course,threat} from "./rescue-chart.mjs";
import {drawSprite} from "./rescue-sprites.mjs";
import {createAudio} from "./rescue-audio.mjs";

// Checkpoints from the independent pilot in apps/aurora-reach/test-rescue.mjs.
// Replay even the built-in challenges in Roc so a time or score is never trusted.
const pilots={
  scout:[
    "AaDDwdwwwddwwwaaasaaasaasdsdDsss|tank|AAwwwWwwddssSssdds|armor|DwDdwwawwWwaSassssssaa",
    "DdwWWdssAsssaa|armor|DDwwwWwwaassSsssaa|jets|AaAWWwdWwdSsdsssssdd",
    "AawWwwaDDsssss|jets|AAwwwWwwddssSssdds|tank|DwDdwwawwWwaSassssssaa",
    "DdwWwwdSSsaaaa|tank|DddwwwwwwwaassSsssaa|tank|AwaaawwwwdWwsdsdssssssdd",
    "aaawWwwadSdddsss|armor|AAwwwwwwwddSSssdds|armor|DwdddwwwwaWwsSAsssssaa",
    "dddwWwwdaSasssaa|jets|DDwWWwwaaSSsssaa|jets|AaAWWwdWwdSsddsSSd",
  ],
  ace:[
    "AawWWaddDddddssssaasaa|tank|AAwWwwwwddDddssdsssassaa|tank|DwdddwWwaWwsaAaasaasssdsssdd",
    "DdwWWdaaAsaaaasssdddds|tank|DDwwwwwwwaaAaassadSsdsds|tank|AwaaawWwdWwdsDddsddsssasssaa",
    "AawWwwaDDddddssssaasaa|tank|wDWwwdaAAwwsaassssssdddd|tank|ddwdddwwwwaWwsaAaasaaSsSdsdd",
    "DdwWwwdAAsaaaasssdddds|tank|wAWwwadDDwwddsssssssaaaa|tank|aawaaawwwwdWwdsDddsddSsSsaaa",
    "aaawWwwaddDddddsSAssaa|tank|AAwwwwwwwddDDssdsssassaa|tank|DwdddwwwwaWwsaAAsaasssdsssdd",
    "dddwWwwdaaAsaaaaDSsdds|tank|DDwwwwwwwaaAaassadSsdsds|tank|AwaaawwwwdWwdsDDsddsssasssaa",
  ],
};
function raceCode(level,seed) {
  const run=pilots[level][seed].split("|").flatMap((s,i)=>i%2?[s]:[...s]);
  return "LR1 "+seed+" "+run.join(" ");
}

const stageNames=["Sunbreak Bay","Coral Strait","The Midnight Teeth"];
const friends=["fox","rabbit","bear"];
const rescued={
  fox:"Pip fixed the jets. Two extra jumps!",
  rabbit:"Rue brought a reserve tank. Four extra fuel!",
  bear:"Bo patched the hull. One extra heart!",
  can:"Six more fuel. Make it count.",
  pearl:"A moon pearl! Worth 300 points.",
};
const names={fox:"Pip",rabbit:"Rue",bear:"Bo"};
const $=id=>document.getElementById(id);
const text=(id,s)=>{ $(id).textContent=s; };
const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const storage="aurora.lastRescue.v1";
function readSave() {
  try {
    const raw=saveStorage().getItem(storage);
    if(raw && raw.length<8500) return JSON.parse(raw)??{};
  } catch {}
  return {};
}
function validLog(s) {
  return typeof s==="string" && s.length<=256 && /^LR1 [0-5](?: (?:[wasdWASD.]|tank|armor|jets))*$/.test(s);
}
function restore(game,save) {
  if(!validLog(save)) return false;
  game.restore(save);
  return game.snapshot()===save;
}

export function mountRescue(game) {
  const root=$("rescue"),board=$("rescueBoard"),dialog=$("rescueDialog");
  const quiet=matchMedia("(prefers-reduced-motion: reduce)");
  const audio=createAudio(), data=readSave();
  const crew=[...root.querySelectorAll("[data-find]")];
  const pad=[...root.querySelectorAll("[data-sail]")];
  let sound=data.sound!==false;
  let paintId=Number.isInteger(data.paintId)&&data.paintId>=0&&data.paintId<6 ? data.paintId : 0;
  audio.enable(sound);
  $("soundToggle").setAttribute("aria-pressed",String(sound));
  const log=[];
  // Scores come from replayed, completed voyages. Load distinct runs only.
  if(Array.isArray(data.wins)) for(const s of data.wins.slice(0,8)) {
    if(!restore(game,s) || log.some(v=>v.save===s)) continue;
    const result=game.records();
    if(result.status==="won") log.push({...result,save:s});
  }
  log.sort((a,b)=>b.score-a.score);
  if(!restore(game,data.save)) game.update(1,"rescue 0");
  let r=game.records(),from=r,courseTimer,route=[],jet=false,focus=-1;
  let lastFrame=-100,changed=-1000,hit=false,reward="";
  let storageError=false;
  function save() {
    const snapshot=game.snapshot();
    if(r.status==="won" && !log.some(v=>v.save===snapshot)) {
      log.push({...r,save:snapshot});
      log.sort((a,b)=>b.score-a.score);
      log.splice(8);
    }
    try {
      saveStorage().setItem(storage,JSON.stringify({save:snapshot,sound,paintId,rival:rival?.snapshot,wins:log.map(v=>v.save)}));
    } catch { storageError=true; }
  }
  function say(s,warn=false) {
    text("dispatch",s);
    $("dispatch").parentElement.classList.toggle("warn",warn);
  }
  function briefing() {
    if(storageError) return say("Storage unavailable. Keep this tab open to play.",true);
    if(r.saved>=2) return say(r.saved===3?"All aboard! Bring them to the lighthouse.":
      "Two safe! Head home or go back for the third.");
    if(!r.turn && rival) return say("Beat "+rival.score+" points. The purple boat replays your rival’s route.");
    if(!r.turn && r.stage===1) return say("Tap a castaway to sail. Each move costs 1 fuel.");
    if(!r.turn) return say(r.stage===2?"Two hunters. Watch the next red squares.":"The eastern kraken hunts every turn. Use your jumps.");
    say("Red marks the next strike. Jump over it or change course.");
  }
  function stop() {
    clearTimeout(courseTimer);
    route=[];focus=-1;
  }
  function jetMode(value) {
    jet=Boolean(value && r.jumps);
    $("rJump").setAttribute("aria-pressed",String(jet));
    $("rJump").querySelector("span").textContent=jet?"Cancel":"Jump";
  }
  function hud() {
    for(const k of ["status","pos","seed","stage","turn","score","fuel","hull","jumps","total","saved"]) root.dataset[k]=r[k];
    text("rFuel",r.fuel);text("rJumps",r.jumps);
    text("hearts","♥".repeat(r.hull)||"—");$("hearts").setAttribute("aria-label",r.hull+" hull points");
    text("rScore",r.score.toLocaleString("en-US"));
    text("rRecord",rival?"":"Best ");
    text("rBest",rival?"Rival "+rival.score:log[0]?.score.toLocaleString("en-US")??"—");
    text("legN",r.stage+" / 3");text("legName",stageNames[r.stage-1]);
    text("aboard",r.saved+" / 3");
    text("objective",r.saved<2 ? "Pick up two. Return home." : r.saved===2?"Head home or save one more":"Everyone aboard. Go home!");
    const homeSteps=course(r,r.home).length;
    text("homeCost",homeSteps?" · "+homeSteps:"");
    $("rDock").title="Home by ordinary steps costs "+homeSteps+" fuel before pickups. Jump to save fuel.";
    $("rDock").classList.toggle("ready",r.saved>=2);
    $("rDock").classList.toggle("short",homeSteps>r.fuel);
    $("rTank").classList.toggle("low",r.fuel<=6);
    $("fuelTrack").style.setProperty("--remaining",Math.min(100,100*r.fuel/(22+r.stage+r.tank*5))+"%");
    $("rJump").disabled=!r.jumps;
    $("rescueUndo").disabled=!r.turn;
    for(const btn of crew) {
      const k=btn.dataset.find;
      btn.disabled=r[k]===99;
      btn.classList.toggle("safe",btn.disabled);
      btn.querySelector("small").textContent=btn.disabled?"Aboard":btn.dataset.perk;
    }
    board.setAttribute("aria-label","Boat at column "+(r.pos%11+1)+", row "+(1+Math.floor(r.pos/11))+
      ". "+r.fuel+" fuel. "+r.saved+" aboard. Tap a portrait to steer to a castaway.");
  }
  function turn(cmd,automatic=false) {
    if(r.status!=="playing") return;
    if(!automatic) stop();
    const leap=cmd!=="."&&cmd===cmd.toUpperCase();
    const p=target(r,cmd);
    if(p<0 || (leap&&!r.jumps)) {
      audio.play("rock");stop();say(leap?"Jump two spaces to open water.":"Blocked. Jump an island or steer around it.",true);return;
    }
    if(automatic && r.fuel===1 && p!==r.can && p!==r.rabbit && !(p===r.home && r.saved>=2)) {
      stop();say("Last fuel! Jump to supplies or home, or rewind a turn.",true);
      audio.play("low");return;
    }
    if(automatic && threat(r,p)) {
      stop();focus=p;
      say("Kraken ahead! Jump, detour, or steer straight through for 1 hull.",true);
      audio.play("low");return;
    }
    if(automatic && p===r.home && r.saved>=2 && route.length) {
      stop();say("Home ends this leg. Steer around it to keep exploring.");return;
    }
    hit=!leap && threat(r,p);
    reward=[...friends,"can","pearl"].find(k=>r[k]===p);
    from=r;
    game.update(1,cmd);
    r=game.records();
    jetMode(false);
    changed=performance.now();
    save();hud();
    if(r.status!=="playing") {
      stop();
      audio.play(r.status==="lost"?"loss":r.status==="won"?"complete":"win");
      finish();return;
    }
    audio.play(hit?"hurt":reward==="can"?"fuel":reward==="pearl"?"star":reward??(leap?"dash":"step"));
    if(hit) say("Hull struck! "+(reward?rescued[reward]:"Watch the red squares."),true);
    else if(reward) say(rescued[reward]+(r.saved>=2&&friends.includes(reward)?" Home is open.":""));
    else if(r.fuel<=6) {
      if(r.fuel===6) audio.play("low");
      say(r.fuel+" fuel left! "+(r.saved>=2?"Reach the lighthouse.":(r.rabbit!==99?"Rescue Rue for fuel.":r.can!==99?"Reach the fuel can.":"Use jumps to save fuel.")),true);
    } else if(automatic && route.length) say("Sailing · "+route.length+" to go. Tap the boat to stop.");
    else briefing();
  }
  function advance() {
    const leg=route.shift();
    if(!leg) return;
    turn(leg.key,true);
    if(route.length) courseTimer=setTimeout(advance,225);
  }
  function select(p) {
    stop();audio.unlock();
    if(r.status!=="playing" || p<0 || p>=99) return;
    if(p===r.pos) {jetMode(false);briefing();return;}
    if(jet) {
      const key=keys.find(k=>target(r,k.toUpperCase())===p);
      if(key) turn(key.toUpperCase());
      else say("Jump to one of the gold rings, two spaces away.",true);
      return;
    }
    if(p===r.home && r.saved<2) return say("The lighthouse opens with two aboard. Tap a portrait to sail.");
    route=course(r,p);
    if(!route.length) {audio.play("rock");say("No clear path. Use the jump jets.",true);return;}
    advance();
  }
  function steer(key,shift=false) {
    audio.unlock();
    turn(shift||jet?key.toUpperCase():key);
  }
  function toggleJump() {
    stop();jetMode(!jet);
    if(jet) say("Jump two spaces. Tap a gold ring or press a direction.");
    else briefing();
  }
  function undo() {
    if(!r.turn || r.status!=="playing") return;
    stop();const s=game.snapshot();
    game.restore(s.slice(0,s.lastIndexOf(" ")));
    resetView();say("One turn back. Choose another course.");
  }
  function resetView() {
    stop();hit=false;reward="";changed=-1000;
    r=game.records();from=r;
    jetMode(false);save();hud();briefing();
  }
  function launch(seed) {
    dialog.close();game.update(1,"rescue "+seed);audio.play("start");resetView();
  }
  function upgrade(option) {
    dialog.close();game.update(1,option);audio.play("upgrade");resetView();
  }
  // A challenge carries commands only. Recreate the rival's positions
  // and score in Roc, without trusting any supplied times or results.
  let rival;
  function ghost(snapshot) {
    if(!validLog(snapshot)) return null;
    const save=game.snapshot(),track=[[],[],[]];
    try {
      if(!restore(game,snapshot)) return null;
      const end=game.records();
      if(end.status!=="won") return null;
      const [,seed,...moves]=snapshot.split(" ");
      game.update(1,"rescue "+seed);
      const record=()=>{const s=game.records();track[s.stage-1][s.turn]=s.pos;};
      record();
      for(const cmd of moves) {game.update(1,cmd);record();}
      return {snapshot,track,seed:end.seed,score:end.score};
    } finally {game.restore(save);}
  }
  function open(kicker,title,content,required=false) {
    stop();jetMode(false);
    dialog.innerHTML='<small class="r-kicker">'+kicker+'</small><h2 id="rescueTitle">'+title+'</h2>'+content;
    dialog.oncancel=e=>{if(required)e.preventDefault();};
    if(!dialog.open) dialog.showModal();
    dialog.scrollTop=0;
    const close=dialog.querySelector("[data-close]");
    if(close) close.onclick=()=>dialog.close();
  }
  function help() {
    open("Skipper’s guide","Beat the storm",
      '<p><b>Save at least two per bay.</b> Tap a portrait or any water tile to sail. Bring everyone you picked up back to the lighthouse before the tank runs dry. A third rescue earns a 200 point bonus.</p>'+
      '<p><b>Each step costs one fuel.</b> The number on Home counts steps back without jumps. Nothing moves until you do. A yellow can gives 6 fuel. The pink shell holds a pearl worth 300 points.</p>'+
      '<p><b>Krakens follow you.</b> Red squares forecast their next strike. Trading places also hurts. Your boat stops before an automatic route would hit one. Steer manually to take the hit or wait to draw it out.</p>'+
      '<p><b>Jump two spaces</b> over an island or through a kraken without taking damage. Only the landing tile counts. Each bay refills your supplies.</p>'+
      '<p>Steer with arrows or WASD. Hold Shift to jump, press . to wait and Z to undo. Your voyage saves automatically.</p>'+
      '<button data-close class="primary">Back to the boat</button>');
  }
  function challengeShare() {
    const copy=$("copyRun");
    if(!copy) return;
    copy.onclick=async()=>{
      const code=game.snapshot();
      try {await navigator.clipboard.writeText(code);copy.textContent="Copied! Paste into a friend’s logbook.";}
      catch {
        const field=$("runCode");field.hidden=false;field.value=code;field.focus();field.select();
      }
    };
  }
  function stats() {
    return '<div class="statLine">Rescued this trip <b>'+r.total+' of 9</b></div>'+
      '<div class="statLine">Total score <b>'+r.score.toLocaleString("en-US")+'</b></div>'+
      (rival?'<div class="statLine">Rival <b>'+rival.score+'</b></div>':"");
  }
  function finish() {
    const lost=r.status==="lost",won=r.status==="won";
    const headline=lost?(r.hull?"Adrift!":"Hull breached!"):won?(r.total===9?"All nine home!":"Harbor heroes!"):"Safe at the dock";
    const tip=r.hull?"Try a shorter route or pick up the yellow fuel can. Rue also brings 4 fuel.":"Jump clear of the red squares. Bo can repair a hit.";
    const saved=friends.filter(k=>r[k]===99);
    const onboard=saved.map(k=>names[k]).join(", ");
    const note=lost?tip:won?(rival?(r.score>rival.score?"You beat the ghost crew!":r.score===rival.score?"A dead heat!":"The ghost crew finished ahead."):
      r.total===9?"Three storms. Everyone made it.":"You cleared all three bays. Can you bring all nine home?"):
      onboard+" made it back. Choose an upgrade for the rest of the voyage before "+stageNames[r.stage]+".";
    const perk=(id,name,desc)=>'<button class="perk" data-upgrade="'+id+'"><span><strong>'+name+'</strong><small>'+desc+'</small></span></button>';
    open("Bay "+r.stage+" of 3 · "+stageNames[r.stage-1],headline,
      '<div class="rescueStrip"></div><p>'+note+'</p>'+stats()+
      (lost||won?
        '<div class="endButtons"><button id="retryVoyage" class="primary">'+(lost?"Try again":"Replay")+'</button>'+
        '<button id="nextVoyage">New chart</button></div>'+
        (lost && r.stage>1?'<button class="primary" id="retryBay">Retry just this bay</button>':"")+
        (won?'<button class="quiet" id="copyRun">Copy race code</button><input id="runCode" aria-label="Race code" readonly hidden>':""):
        perk("jets","Twin turbines","2 extra jumps each bay")+
        perk("tank","Reserve tank","5 extra fuel each bay")+
        perk("armor","Reinforced hull","Survive one extra hit each bay")),true);
    const strip=dialog.querySelector(".rescueStrip");
    for(const k of lost?["kraken"]:saved) {
      const icon=document.createElement("canvas");
      icon.height=icon.width=100;
      drawSprite(icon.getContext("2d"),k,50,50,100,0);
      strip.append(icon);
    }
    for(const el of dialog.querySelectorAll("[data-upgrade]")) el.onclick=()=>upgrade(el.dataset.upgrade);
    if(won||lost) {
      $("retryVoyage").onclick=()=>launch(r.seed);
      if($("retryBay")) $("retryBay").onclick=()=>{
        // Each legal turn is one token. Keep all earlier bays and upgrades.
        game.restore(game.snapshot().split(" ").slice(0,-r.turn).join(" "));
        dialog.close();
        resetView();
      };
      $("nextVoyage").onclick=()=>{rival=null;launch((r.seed+1)%6);};
      challengeShare();
    }
  }
  function book() {
    open("Rescue station","Logbook",
      '<p>Chart '+(r.seed+1)+' of 6 · Bay '+r.stage+' of 3 · Turn '+r.turn+'</p>'+
      (log.length?'<ol>'+log.slice(0,4).map(v=>'<li>Chart '+(v.seed+1)+' · '+v.total+' saved · <b>'+v.score+' pts</b></li>').join("")+'</ol>':
        '<p>Complete all three bays to record a score. Finish a trip to share your race code.</p>')+
      '<p><b>Race a ghost</b> on this chart. Beat Scout’s score or challenge Ace, who brings all nine home.</p>'+
      '<div class="endButtons"><button id="scout">Scout</button><button id="ace">Ace</button></div>'+
      '<p>Or paste a friend’s code to race their route.</p>'+
      '<input id="opponent" aria-label="Paste race code" maxlength="256" placeholder="Paste race code" spellcheck="false">'+
      '<p id="raceNote" role="status"></p><button id="startRace">Check race code</button>'+
      (log.length?'<button id="ownRace">Race my best</button>':"")+
      '<p>Choose a hull color</p><div id="paintShop"></div>'+
      '<button id="changeChart" class="quiet">Restart on another chart</button><button data-close>Resume voyage</button>');
    const offer=snapshot=>{
      const opponent=ghost(snapshot);
      if(!opponent) {text("raceNote","That code isn’t a completed rescue run.");return;}
      text("raceNote","Chart "+(opponent.seed+1)+" · Beat "+opponent.score+" points. Starting replaces the current voyage.");
      text("startRace","Start ghost race");
      $("startRace").onclick=()=>{rival=opponent;launch(opponent.seed);};
      $("opponent").readOnly=true;
    };
    for(const level of ["scout","ace"]) $(level).onclick=()=>offer(raceCode(level,r.seed));
    for(const [i,name] of ["Coral","Mint","Gold","Lilac","Sky","Rose"].entries()) {
      const b=document.createElement("button"),canvas=document.createElement("canvas");
      b.type="button";
      canvas.width=canvas.height=72;
      b.setAttribute("aria-label",name);
      b.title=name;
      b.setAttribute("aria-pressed",String(i===paintId));
      b.append(canvas);
      drawSprite(canvas.getContext("2d"),"boat",36,36,68,0,{h:0,c:i});
      b.onclick=()=>{
        paintId=i;
        for(const button of $("paintShop").children) button.setAttribute("aria-pressed",String(button===b));
        save();
      };
      $("paintShop").append(b);
    }
    $("startRace").onclick=()=>offer($("opponent").value.trim());
    if(log.length) $("ownRace").onclick=()=>offer(log[0].save);
    $("changeChart").onclick=()=>{
      text("changeChart","Confirm new voyage");
      $("changeChart").onclick=()=>{rival=null;launch((r.seed+1)%6);};
    };
  }
  function paint(now) {
    requestAnimationFrame(paint);
    if(document.hidden || now-lastFrame<(quiet.matches?95:31)) return;
    lastFrame=now;
    const u=Math.min(148,Math.max(1,Math.round(board.clientWidth*Math.min(devicePixelRatio||1,2)/11)));
    if(board.width!==u*11){board.width=u*11;board.height=u*9;}
    const time=quiet.matches?0:now;
    renderChart(board,r,{time,route,jet,from,focus,hit,reward,
      c:paintId,ghost:rival?.track[r.stage-1][r.turn],progress:quiet.matches?1:Math.min(1,(now-changed)/220)});
    for(const btn of crew) {
      const canvas=btn.querySelector("canvas"),ctx=canvas.getContext("2d");
      ctx.clearRect(0,0,68,68);
      drawSprite(ctx,btn.dataset.find,34,34,68,time);
    }
  }
  for(const btn of crew) {
    btn.dataset.perk=btn.querySelector("small").textContent;
    btn.onclick=()=>{jetMode(false);select(r[btn.dataset.find]);};
  }
  for(const btn of pad) btn.onclick=()=>steer(btn.dataset.sail);
  $("soundToggle").onclick=()=>{
    sound=!sound;audio.enable(sound);audio.unlock();
    $("soundToggle").setAttribute("aria-pressed",String(sound));audio.play("start");save();
  };
  root.addEventListener("pointerdown",()=>audio.unlock(),{passive:true});
  $("rWait").onclick=()=>turn(".");
  $("rJump").onclick=toggleJump;
  $("rescueUndo").onclick=undo;
  $("rDock").onclick=()=>{jetMode(false);select(r.home);};
  $("logbook").onclick=book;
  $("rulesOpen").onclick=help;
  board.onclick=e=>select(cellAt(board,e));
  board.onpointermove=e=>{if(e.pointerType==="mouse")focus=cellAt(board,e);};
  board.onpointerleave=()=>{focus=-1;};
  const directions={ArrowUp:"w",ArrowRight:"d",ArrowDown:"s",ArrowLeft:"a"};
  addEventListener("keydown",e=>{
    if(dialog.open||e.altKey||e.ctrlKey||e.metaKey) return;
    const key=directions[e.key]??e.key.toLowerCase();
    if(![...keys,"z",".","escape","j","?"].includes(key)) return;
    e.preventDefault();if(e.repeat)return;
    audio.unlock();
    if(keys.includes(key)) steer(key,e.shiftKey);
    else if(key==="z") undo();
    else if(key===".") turn(".");
    else if(key==="j") toggleJump();
    else if(key==="?") help();
    else {stop();jetMode(false);briefing();}
  });
  addEventListener("pagehide",()=>{stop();save();});
  document.addEventListener("visibilitychange",()=>{if(document.hidden)stop();});
  if(validLog(data.rival)) {
    const rivalRun=ghost(data.rival);
    if(rivalRun?.seed===r.seed) rival=rivalRun;
  }
  resetView();
  if(r.status!=="playing") finish();
  requestAnimationFrame(paint);
}
