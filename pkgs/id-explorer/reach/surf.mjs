import {conditions,surfLayout,createSurf,stepSurf,restoreSurf,storeSurf,upgradeSurf,retrySurf} from "./surf-world.mjs";
import {captureReplay,continueReplay,verifyReplay} from "./surf-replay.mjs";
import {viewReplay,viewBay} from "./surf-viewer.mjs";
import {drawSurf} from "./surf-scene.mjs";
import {drawSprite} from "./rescue-sprites.mjs";
import {createAudio} from "./rescue-audio.mjs";
import {createMusic} from "./surf-music.mjs";

const $=id=>document.getElementById(id);
const text=(id,value)=>{const node=$(id);if(node.textContent!==String(value))node.textContent=String(value);};
const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const key="aurora.wake.v1";
const bays=["Sunbreak Bay","Ember Strait","Midnight Ice"];
const levels=["Calm","Arcade","Storm"];
const names={fox:"Pip",rabbit:"Rue",bear:"Bo"};
const colors=["Coral","Mint","Gold","Lilac","Sky","Rose"];
function profile() {
  try {
    const raw=saveStorage().getItem(key);
    if(raw&&raw.length<14000) return JSON.parse(raw)??{};
  } catch {}
  return {};
}
function control(x,y) {
  const d=Math.hypot(x,y);
  if(!Number.isFinite(d)||d<.09)return {x:0,y:0};
  return d>1?{x:x/d,y:y/d}:{x,y};
}
// Deliberately outside the private backup allowlist. Use the same owner
// namespace as scores, but never include input logs in a save or result.
const replayKey="aurora.wake.replays.v1";
function readReplays() {
  try {
    const raw=saveStorage().getItem(replayKey);
    if(raw && raw.length<=512000) {
      const entries=JSON.parse(raw);
      if(Array.isArray(entries) && entries.length<=64)return entries.filter(e=>typeof e?.id==="string" && e.file);
    }
  } catch {}
  return [];
}
export function mountSurf(game,freshGuest) {
  const root=$("surf"),board=$("surfBoard"),dialog=$("surfDialog"),stick=$("stick"),dash=$("surfDash");
  const reduce=matchMedia("(prefers-reduced-motion: reduce)");
  const audio=createAudio(),music=createMusic(),data=profile();
  const best=levels.map((_,i)=>Number.isSafeInteger(data.best?.[i])&&data.best[i]>=0&&data.best[i]<1e9?data.best[i]:0);
  let sound=data.sound!==false,paint=Number.isInteger(data.paint)&&colors[data.paint]?data.paint:0;
  let level=Number.isInteger(data.level)&&levels[data.level]?data.level:1;
  let s=restoreSurf(game,data.run);
  // A resumed legacy save lacks a verifiable prior time. Keep it playable
  // but out of the timed boards, just like an explicit checkpoint retry.
  function newLog() {
    const runId=crypto.randomUUID?.()??Array.from(crypto.getRandomValues(new Uint32Array(4)),n=>n.toString(16).padStart(8,"0")).join("");
    return {runId,attempt:1,priorFrames:0,control:"unknown",practice:false};
  }
  function logsValid(log) {
    return typeof log?.runId==="string" && /^[a-f0-9-]{32,36}$/.test(log.runId) &&
      Number.isSafeInteger(log.attempt) && log.attempt>0 &&
      Number.isSafeInteger(log.priorFrames) && log.priorFrames>=0 &&
      typeof log.practice==="boolean" &&
      ["unknown","keyboard","pointer","touch","gamepad","mixed"].includes(log.control);
  }
  let log=s&&logsValid(data.log)?data.log:{...newLog(),practice:!!s};
  const replayId=()=>[log.runId,log.attempt,s.lap,s.stage].join("/");
  let archive=readReplays(),prefix=[],recording;
  function keepReplay(next=null) {
    if(!recording)return;
    const id=replayId();
    // Prefer completed high scores, then newer runs. A full run and
    // its final split refer to one copy of the same control stream.
    const entry={id,file:recording,next,score:s.score,won:s.status==="won"};
    const previous=archive.filter(e=>e.id!==id);
    const best=levels.map((_,level)=>previous.filter(e=>e.won && e.file.level===level)
      .sort((a,b)=>b.score-a.score)[0]).filter(Boolean);
    archive=[...new Set([entry,...best,...previous])].slice(0,64);
    try {
      while(JSON.stringify(archive).length>512000)archive.pop();
      saveStorage().setItem(replayKey,JSON.stringify(archive));
    } catch {} // The result viewer and export still work in memory.
  }
  if(s && !log.practice) {
    if(s.status!=="playing")recording=archive.find(e=>e.id===replayId())?.file;
    else if(s.stage!==1 || s.lap) {
      const id=[log.runId,log.attempt,s.stage===1?s.lap-1:s.lap,s.stage===1?3:s.stage-1].join("/");
      const prev=archive.find(e=>e.id===id);
      prefix=prev?.file.build===game.buildSha256 && Array.isArray(prev.file.bays) && prev.next ?
        continueReplay(prev.file,prev.next):null;
    }
  }
  function source(input) {
    if(mode!=="playing" && mode!=="ready")return;
    log.control=log.control==="unknown"||log.control===input?input:"mixed";
  }
  function result() {
    const {stage,lap,seed,status,score,armor,magnet,turbo}=s;
    const {practice,control,runId,attempt}=log;
    return {level,stage,lap,seed,status,score,stageScore:score-s.startScore,stageFrames:s.frame,
      runFrames:log.priorFrames+s.frame,practice,control,armor,magnet,turbo,runId,attempt};
  }
  let mode=s?(s.status==="playing"?"paused":"result"):"ready";
  if(!s)s=createSurf(game,{level});
  level=s.level;
  let previous=0,accum=0,dashNext=false,pointer=null,aim=null,axis={x:0,y:0},saved=true;
  let lastHud="",lastPaint=-1000,tip="",until=0,padDash=false,padPause=false;
  const buttons=new Set(),crew=new Map();
  for(const animal of Object.keys(names)) {
    const icon=document.createElement("canvas");
    icon.width=icon.height=72;
    drawSprite(icon.getContext("2d"),animal,36,36,72,0);
    $("surfCrew").append(icon);
    crew.set(animal,icon);
  }
  function save() {
    try {saveStorage().setItem(key,JSON.stringify({sound,level,paint,best,log,run:mode==="ready"?null:storeSurf(s)}));}
    catch {saved=false;}
  }
  function announce(str,seconds=2) {tip=str;until=s.elapsed+seconds;}
  function info() {
    if(!saved) return "Saving unavailable. Keep this tab open.";
    if(mode==="result") return (log.practice?"Practice · ":"")+bays[s.stage-1]+" · "+s.safe+"/3 safe · +"+(s.score-s.startScore).toLocaleString("en-US")+" points";
    if(mode==="ready") return s.duration+"s · "+s.hull+" hearts · "+s.enemies.length+" hunter"+(s.enemies.length===1?"":"s")+". Tow three home in each of three bays.";
    if(s.elapsed<until) return tip;
    if(s.enemies.some(e=>e.mode==="aim")) return "Incoming charge! Dodge the red lane or dash through the kraken.";
    if(s.tow+s.safe===3) return "Bring them home! Steer into the glowing ring.";
    if(s.remaining<8) return "Time is short! Grab a pearl for 2 seconds and a fresh dash.";
    if(s.tow) return "Bank your tow at the lighthouse or pick up another for a bigger bonus.";
    if(s.stage===1 && !s.safe) return "Steer into a yellow ring. Use Dash to stun a kraken.";
    return "Find the next castaway. Pearls refill your dash.";
  }
  function hud(force=false) {
    const stamp=[mode,s.stage,s.frame,s.score,s.hull,s.tow,s.cooldown,s.remaining,level].join("/");
    if(!force&&stamp===lastHud) return;
    lastHud=stamp;
    // Also give a screen reader the semantic state of the canvas.
    Object.assign(root.dataset,{mode,stage:s.stage,frame:s.frame,hull:s.hull,level,score:s.score,
      practice:log.practice,attempt:log.attempt,seed:s.seed,gear:[s.turbo,s.armor,s.magnet].join("-"),
      x:Math.round(s.boat.x),y:Math.round(s.boat.y),safe:s.safe,tow:s.tow,total:s.total,lap:s.lap});
    text("surfBay",(log.practice?"Practice ":"")+(s.lap?"L"+(s.lap+1)+" · ":"")+s.stage+"/3");
    $("surfResults").hidden=mode!=="result";
    text("surfName",bays[s.stage-1]);
    text("surfTime",s.remaining.toFixed(1));
    root.classList.toggle("urgent",s.remaining<=7);
    text("surfHearts","♥".repeat(s.hull));
    $("surfHearts").setAttribute("aria-label",s.hull+" hull points");
    text("surfScore",s.score.toLocaleString("en-US"));
    text("surfBest",best[level]?best[level].toLocaleString("en-US"):"—");
    text("surfMessage",info());
    text("towStatus",s.tow+" in tow");
    text("bankValue",s.tow?"+"+[0,100,300,600][s.tow]:"");
    text("safeStatus","Rescued");
    text("safeCount",s.safe+" / 3");
    for(const friend of s.friends) {
      const icon=crew.get(friend.kind);
      icon.className=friend.state;
      icon.setAttribute("aria-label",names[friend.kind]+" "+friend.state);
    }
    if(force) for(const btn of root.querySelectorAll("[data-surf-level]"))
      btn.setAttribute("aria-pressed",String(+btn.dataset.surfLevel===level));
    $("surfChoice").hidden=mode!=="ready";
    $("surfLive").hidden=mode==="ready";
    $("surfPause").disabled=mode!=="playing";
    if(force) $("surfSound").setAttribute("aria-pressed",String(sound));
    text("dashTime",s.cooldown>0?s.cooldown.toFixed(1)+"s":"Dash");
    dash.classList.toggle("cool",s.cooldown>0);
    dash.style.setProperty("--charge",Math.round(100*(1-s.cooldown/(2.3-.6*s.turbo)))+"%");
  }
  let nubX,nubY;
  function nub(x,y) {
    if(nubX===x && nubY===y) return;
    nubX=x;nubY=y;
    const k=stick.clientWidth*.24;
    $("nub").style.transform="translate("+x*k+"px,"+y*k+"px)";
  }
  function clear() {
    buttons.clear();aim=null;pointer=null;axis={x:0,y:0};dashNext=false;nub(0,0);
  }
  function go() {
    if(mode==="playing"||s.status!=="playing")return;
    dialog.close();
    mode="playing";previous=0;accum=0;until=0;
    audio.unlock();
    if(sound) music.start(s.stage);
    audio.play("start");hud(true);save();
  }
  function ready() {
    clear();dialog.close();music.stop();
    log=newLog();prefix=[];recording=null;
    mode="ready";s=createSurf(game,{level,seed:0});until=0;
    hud(true);save();
  }
  function show(title,html) {
    clear();music.stop();
    if(mode==="playing") mode="paused";
    save();hud(true);
    dialog.innerHTML='<span class="wakeKicker">Wake Rush · '+levels[level]+(log.practice?' · Practice':'')+'</span><h2 id="surfCaption">'+title+"</h2>"+html;
    if(!dialog.open)dialog.showModal();
    dialog.scrollTop=0;
    dialog.oncancel=e=>{e.preventDefault();if(mode==="paused")go();else if(mode==="result")inspect();else dialog.close();};
    if($("surfResume"))$("surfResume").onclick=()=>mode==="paused"?go():dialog.close();
    if($("surfNew"))$("surfNew").onclick=ready;
    if($("surfRetry"))$("surfRetry").onclick=()=>{
      recording=null;prefix=null;retrySurf(s);log.practice=true;log.attempt++;go();
    };
    if($("surfOpenScores"))$("surfOpenScores").onclick=openScores;
  }
  const back=()=>'<button class="wakeGold" id="surfResume">'+(mode==="paused"?"Resume":"Back")+'</button>';
  function inspect() {
    dialog.close();
    clear();
    $("surfResults").focus({preventScroll:true});
  }
  function openScores() {
    if(mode==="playing")pause();
    const replayFor=row=>{
      const file=archive.find(e=>e.id===row.id.replace(/\/run$/,""))?.file;
      if(!file) {
        if(row.stage!==0&&row.id===replayId()&&s.status!=="playing") {
          const bay=storeSurf(s);
          return {watch:()=>viewBay(freshGuest,bay)};
        }
        return null;
      }
      return {
        watch:()=>viewReplay(freshGuest,file,row),
        review:async()=>{
          const copy=structuredClone(file);
          verifyReplay(await freshGuest(),copy,row);
          return copy;
        },
      };
    };
    const watchChecked=(file,row,receipt)=>viewReplay(freshGuest,file,row,receipt);
    window.dispatchEvent(new CustomEvent("wake-records",{
      detail:{level,stage:s.stage,lap:s.lap,practice:log.practice,replayFor,watchChecked},
    }));
  }
  function scoresButton() {
    return globalThis.wakeScoresReady?'<button id="surfOpenScores">Scores &amp; times</button>':"";
  }
  const retry='<button id="surfRetry">Retry this bay · Practice</button>';
  function forecast(stage,lap=s.lap) {
    const {enemies,rocks}=surfLayout(stage,s.seed,lap,level);
    const {speed,warning}=conditions(level,stage,lap);
    return enemies.length+" hunter"+(enemies.length===1?"":"s")+" · "+rocks.length+" reefs · "+warning.toFixed(2)+"s warning · "+Math.round(speed)+" units/s";
  }
  function pause() {
    if(s.status!=="playing" || mode==="ready")return;
    show("Paused",'<p>'+bays[s.stage-1]+' · '+s.safe+' safe · '+s.tow+' in tow · '+s.remaining.toFixed(1)+' seconds</p>'+
      back()+retry+scoresButton()+'<button id="surfGuide">How to play</button><button id="surfNew">End run</button>');
    $("surfGuide").onclick=help;
  }
  function help() {
    show("Rescue all three",
      '<p>Each bay has three castaways. Hunters swim faster and give less warning as the channels narrow.</p>'+
      bays.map((name,i)=>'<p><b>'+name+'</b><br>'+forecast(i+1)+'</p>').join("")+
      '<p>Retry restores this bay’s starting points, upgrades and clock. The rest of that run is practice.</p>'+
      '<p><b>Keep steering.</b> Drag the stick or hold a point on the sea to move. Release to brake. On a keyboard use WASD or the arrows.</p>'+
      '<p><b>Tow them home.</b> Pass close to a castaway and return to the lighthouse. One pays 100, two together pay 300 and all three pay 600.</p>'+
      '<p><b>Dash through danger.</b> A red lane warns of a charge. Dodge sideways or press Dash or Space to stun a kraken. Reefs block your boat. Hunters can dive under them.</p>'+
      '<p>Pearls refill your dash and add two seconds. Earn 150 for an undamaged crossing and 10 per whole second left. Press P or Escape to pause.</p>'+back());
  }
  function records() {
    show("Your records",scoresButton()+levels.map((k,i)=>'<div class="wakeSplit">'+k+'<b>'+best[i].toLocaleString("en-US")+'</b></div>').join("")+
      '<p>Best score reached in each difficulty on this device. A faster lap keeps your score and resets upgrades.</p>'+
      '<button id="surfImport">Open replay file</button><input hidden type="file" accept=".json,application/json" id="surfFile">'+
      '<p>Boat paint</p><div class="wakePaint"></div>'+back());
    const input=$("surfFile");
    $("surfImport").onclick=()=>input.click();
    input.onchange=()=>{
      const file=input.files[0];
      input.value="";
      if(file)viewReplay(freshGuest,file);
    };
    const box=dialog.querySelector(".wakePaint");
    colors.forEach((name,i)=>{
      const b=document.createElement("button"),c=document.createElement("canvas");
      b.type="button";
      b.setAttribute("aria-label",name);b.setAttribute("aria-pressed",String(i===paint));
      c.width=c.height=64;
      drawSprite(c.getContext("2d"),"boat",32,32,64,0,{c:i});
      b.append(c);box.append(b);
      b.onclick=()=>{
        paint=i;save();
        for(const item of box.children)item.setAttribute("aria-pressed",String(item===b));
      };
    });
  }
  function finish() {
    const lost=s.status==="lost",won=s.status==="won";
    mode="result";
    const choices=[
      ["turbo","Quick charge","Dash recharges 0.6 seconds faster."],
      ["armor","Heavy hull","An extra heart for each remaining bay."],
      ["magnet","Long line","Pick up crew and pearls from farther away."],
    ];
    const split='<div class="wakeSplit"><span>'+bays[s.stage-1]+' · '+s.safe+'/3</span><b>+'+(s.score-s.startScore).toLocaleString("en-US")+'</b></div>'+
      '<div class="wakeSplit"><span>'+s.total+' rescued · '+s.elapsed.toFixed(2)+'s here</span><b>'+s.score.toLocaleString("en-US")+' pts</b></div>';
    const nextSeconds=s.duration-(s.lap<5?2:0);
    const next=lost?"":won?'<p><b>Lap '+(s.lap+2)+' · '+nextSeconds+'s per bay</b><br>'+forecast(1,s.lap+1)+
      '. Keep your points. Upgrades reset.</p><button class="wakeGold" data-gear="again">Start lap '+(s.lap+2)+'</button>':
      '<p><b>Next · '+bays[s.stage]+'</b><br>'+forecast(s.stage+1)+'. Choose an upgrade.</p>'+
      choices.map(([id,name,note])=>'<button class="wakePerk" data-gear="'+id+'"><strong>'+name+'</strong><small>'+note+'</small></button>').join("");
    show(lost?(s.hull?"Time’s up":"Hull breached"):won?"All nine safe!":"Crew ashore!",
      '<button id="surfInspect" aria-label="Hide results to view the bay">View bay</button>'+split+
      (lost?'<p>'+(s.hull?"Grab pearls to add time, then tow two passengers at once.":"Dash through a charge to stun its hunter or shelter at the lighthouse.")+'</p>':next)+
      (recording?'<button id="surfWatch">Replay &amp; export</button>':
        '<button id="surfBayReplay">Replay this bay</button>')+
      retry+'<div class="wakeResultActions">'+scoresButton()+'<button id="surfNew">New run</button></div>');
    $("surfInspect").onclick=inspect;
    if(!recording)$("surfBayReplay").onclick=()=>viewBay(freshGuest,storeSurf(s));
    if(recording)$("surfWatch").onclick=()=>viewReplay(freshGuest,recording,
      {level,stage:s.stage,lap:s.lap,finished:!lost,practice:log.practice,score:s.score-s.startScore,frames:s.frame});
    for(const b of dialog.querySelectorAll("[data-gear]")) b.onclick=()=>{
      const elapsed=s.frame;
      keepReplay(b.dataset.gear);
      if(!upgradeSurf(s,b.dataset.gear))return;
      prefix=continueReplay(recording,b.dataset.gear);
      recording=null;
      log.priorFrames+=elapsed;
      go();
    };
  }
  function steerPointer(e) {
    const rect=e.currentTarget.getBoundingClientRect();
    if(!rect.width||!rect.height)return;
    if(e.currentTarget===board) {
      aim={x:(e.clientX-rect.left)*1100/rect.width,y:(e.clientY-rect.top)*900/rect.height};
    } else {
      const r=rect.width*.30;
      axis=control((e.clientX-rect.left-rect.width/2)/r,(e.clientY-rect.top-rect.height/2)/r);
      nub(axis.x,axis.y);
    }
  }
  for(const el of [stick,board]) {
    el.onpointerdown=e=>{
      if(e.button!==0||pointer!==null||document.querySelector("dialog[open]")||mode==="result")return;
      source(e.pointerType==="touch"?"touch":"pointer");
      e.preventDefault();
      try{el.setPointerCapture(e.pointerId);}catch{}
      pointer=e.pointerId;steerPointer(e);
      if(mode==="ready")go();
    };
    el.onpointermove=e=>{if(e.pointerId===pointer)steerPointer(e);};
    el.onlostpointercapture=el.onpointerup=el.onpointercancel=e=>{
      if(pointer!==e.pointerId)return;
      pointer=aim=null;axis={x:0,y:0};nub(0,0);
    };
    el.oncontextmenu=e=>e.preventDefault();
  }
  function boost() {
    if(document.querySelector("dialog[open]"))return;
    if(mode==="ready") go();
    if(mode==="playing")dashNext=true;
  }
  dash.oncontextmenu=e=>e.preventDefault();
  dash.onpointerdown=e=>{if(e.button===0){e.preventDefault();source(e.pointerType==="touch"?"touch":"pointer");boost();}};
  dash.onclick=e=>{if(!e.detail){source("keyboard");boost();}};
  const directions={KeyW:[0,-1],KeyS:[0,1],KeyA:[-1,0],KeyD:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1],ArrowLeft:[-1,0],ArrowRight:[1,0]};
  addEventListener("keydown",e=>{
    if(document.querySelector("dialog[open]")||e.altKey||e.metaKey||e.ctrlKey)return;
    if(mode==="result") {
      if(e.code==="Escape"&&!e.repeat){e.preventDefault();finish();}
      return;
    }
    if(e.code==="KeyP"||e.code==="Escape") {
      if(!e.repeat&&mode==="playing"){e.preventDefault();pause();}
    } else if(e.code==="Space") {e.preventDefault();if(!e.repeat){source("keyboard");boost();}}
    else if(directions[e.code]) {
      e.preventDefault();source("keyboard");buttons.add(e.code);
      if(mode==="ready")go();
    }
  });
  addEventListener("keyup",e=>buttons.delete(e.code));
  function input() {
    let x=axis.x,y=axis.y;
    if(aim) {
      const v=control((aim.x-s.boat.x)/67,(aim.y-s.boat.y)/67);
      x=v.x;y=v.y;
    }
    for(const key of buttons){x+=directions[key][0];y+=directions[key][1];}
    if(pointer===null) {
      const pad=gamepad;
      if(pad) {
        if(Math.hypot(pad.axes[0],pad.axes[1])>.2 || pad.buttons.slice(12,16).some(b=>b.pressed))source("gamepad");
        if(Math.hypot(pad.axes[0],pad.axes[1])>.2){x+=pad.axes[0];y+=pad.axes[1];}
        x+=Number(!!pad.buttons[15]?.pressed)-Number(!!pad.buttons[14]?.pressed);
        y+=Number(!!pad.buttons[13]?.pressed)-Number(!!pad.buttons[12]?.pressed);
      }
      const v=control(x,y);
      nub(v.x,v.y);
    }
    const cmd={...control(x,y),dash:dashNext};
    dashNext=false;
    return cmd;
  }
  let gamepad;
  function pollGamepad() {
    // Embedded players may have the gamepad permission disabled.
    try {gamepad=navigator.getGamepads?.()?.[0];}catch {gamepad=null;}
    if(!gamepad || gamepad.connected===false) {gamepad=null;padDash=false;padPause=false;return;}
    const fire=!!gamepad.buttons[0]?.pressed,start=!!gamepad.buttons[9]?.pressed;
    if(fire&&!padDash&&!document.querySelector("dialog[open]")){source("gamepad");boost();}
    if(start&&!padPause&&!$("wakeScores")?.open) {
      if(mode==="playing")pause();
      else if((mode==="ready"&&!dialog.open) || ($("surfResume")&&mode==="paused"))go();
    }
    padDash=fire;padPause=start;
  }
  for(const btn of root.querySelectorAll("[data-surf-level]"))btn.onclick=()=>{
    level=+btn.dataset.surfLevel;
    ready();
  };
  $("surfStart").onclick=go;
  $("surfPause").onclick=pause;
  $("surfResults").onclick=finish;
  $("surfBoards").hidden=!globalThis.wakeScoresReady;
  $("surfBoards").onclick=openScores;
  $("surfHelp").onclick=help;
  $("surfRecords").onclick=records;
  $("surfSound").onclick=()=>{
    sound=!sound;audio.enable(sound);
    if(sound){audio.unlock();audio.play("start");if(mode==="playing")music.start(s.stage);}
    else music.stop();
    hud(true);save();
  };
  function background() {
    if(mode==="playing")pause();
    clear();
  }
  addEventListener("blur",background);
  addEventListener("pagehide",background);
  document.addEventListener("visibilitychange",()=>{if(document.hidden)background();});
  function tick() {
    stepSurf(s,input());
    for(const sound of s.events) {
      if(sound==="aim") {
        if(Math.hypot(s.boat.x-s.home.x,s.boat.y-s.home.y)>92) {
          announce("Red lane! Dodge sideways or dash through the charge.",.82);
          audio.play("low");
        }
      } else {
        if(sound==="hurt")announce("Hull hit! You have a short shield. Steer clear.",1.4);
        if(sound==="star") announce(s.bursts.at(-1)?.kind==="pearl"?"Pearl! +2 seconds and your dash is ready.":"Stunned! Sail past while it recovers.",1.3);
        if(names[sound])announce(names[sound]+" in tow! "+(s.tow+s.safe===3?"Return to the lighthouse.":"Pick up another or head home."),1.75);
        if(sound==="win")announce(s.safe+" safe! Go for the next yellow ring.",1.7);
        if(sound!=="win"||s.status==="playing")audio.play(sound);
      }
    }
    if(!log.practice&&s.score>best[level])best[level]=s.score;
    if(s.status!=="playing") {
      audio.play(s.status==="won"?"complete":s.status==="lost"?"loss":"win");
      recording=log.practice?null:captureReplay(s,prefix);
      keepReplay();
      window.dispatchEvent(new CustomEvent("wake-result",{detail:{...result(),replay:recording}}));
      finish();
    } else if(s.frame%60===0||s.events.length) save();
  }
  let lastRunFrame=-1;
  function animate(now) {
    requestAnimationFrame(animate);
    // A controller Start press must not resume a paused voyage underneath the viewer.
    if(document.hidden || $("surfReplay")?.open)return;
    pollGamepad();
    if(mode==="playing") {
      if(previous)accum+=Math.min(200,Math.max(0,now-previous));
      previous=now;
      while(accum>=1000/60-.00001 && mode==="playing") {accum-=1000/60;tick();}
      if(sound) music.update(s.stage,Math.min(1,Math.max(0,1-s.remaining/13,s.tow*.20)));
      hud();
    }
    if(mode==="playing" && lastRunFrame===s.frame)return;
    if(mode!=="playing" && now-lastPaint<65)return;
    lastRunFrame=mode==="playing"?s.frame:-1;
    lastPaint=now;
    const unit=Math.min(152,Math.max(1,Math.round(board.clientWidth*Math.min(devicePixelRatio||1,2)/11)));
    if(board.width!==unit*11){board.width=unit*11;board.height=unit*9;}
    drawSurf(board,s,{time:mode==="ready"?now:s.elapsed*1000,reduced:reduce.matches,paint});
  }
  audio.enable(sound);
  hud(true);
  if(mode==="paused")pause();
  else if(mode==="result")finish();
  requestAnimationFrame(animate);
}
