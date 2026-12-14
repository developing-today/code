import {createSurf,stepSurf,restoreSurf,storeSurf,upgradeSurf,retrySurf} from "./surf-world.mjs";
import {drawSurf} from "./surf-scene.mjs";
import {drawSprite} from "./rescue-sprites.mjs";
import {createAudio} from "./rescue-audio.mjs";
import {createMusic} from "./surf-music.mjs";

const $=id=>document.getElementById(id);
const text=(id,value)=>{const node=$(id);if(node.textContent!==String(value))node.textContent=String(value);};
const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const key="aurora.wake.v1";
const bays=["Sunbreak Bay","Coral Strait","Midnight Teeth"];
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
  if(d<.09)return {x:0,y:0};
  return d>1?{x:x/d,y:y/d}:{x,y};
}
export function mountSurf(game) {
  const root=$("surf"),board=$("surfBoard"),dialog=$("surfDialog"),stick=$("stick"),dash=$("surfDash");
  const reduce=matchMedia("(prefers-reduced-motion: reduce)");
  const audio=createAudio(),music=createMusic(),data=profile();
  const best=levels.map((_,i)=>Number.isSafeInteger(data.best?.[i])&&data.best[i]>=0&&data.best[i]<1e9?data.best[i]:0);
  let sound=data.sound!==false,paint=Number.isInteger(data.paint)&&colors[data.paint]?data.paint:0;
  let level=Number.isInteger(data.level)&&levels[data.level]?data.level:1;
  let s=restoreSurf(game,data.run);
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
    try {saveStorage().setItem(key,JSON.stringify({sound,level,paint,best,run:mode==="ready"?null:storeSurf(s)}));}
    catch {saved=false;}
  }
  function announce(str,seconds=2) {tip=str;until=s.elapsed+seconds;}
  function info() {
    if(!saved) return "Saving unavailable. Keep this tab open.";
    if(mode==="ready") return "Hold and steer to a castaway. Tow all three home before time runs out.";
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
      x:Math.round(s.boat.x),y:Math.round(s.boat.y),safe:s.safe,tow:s.tow,total:s.total,lap:s.lap});
    text("surfBay",s.lap?"Lap "+(s.lap+1)+" · "+s.stage+"/3":"0"+s.stage+" / 03");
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
    mode="ready";s=createSurf(game,{level,seed:0});until=0;
    hud(true);save();
  }
  function show(title,html) {
    clear();music.stop();
    if(mode==="playing") mode="paused";
    save();hud(true);
    dialog.innerHTML='<span class="wakeKicker">Wake Rush · '+levels[level]+'</span><h2 id="surfCaption">'+title+"</h2>"+html;
    if(!dialog.open)dialog.showModal();
    dialog.scrollTop=0;
    dialog.oncancel=e=>{e.preventDefault();if(mode==="paused")go();else if(mode==="ready")dialog.close();};
    if($("surfResume"))$("surfResume").onclick=()=>mode==="paused"?go():dialog.close();
    if($("surfNew"))$("surfNew").onclick=ready;
  }
  const back=()=>'<button class="wakeGold" id="surfResume">'+(mode==="ready"?"Back":"Resume")+'</button>';
  function pause() {
    if(s.status!=="playing" || mode==="ready")return;
    show("Paused",'<p>'+bays[s.stage-1]+' · '+s.safe+' safe · '+s.tow+' in tow · '+s.remaining.toFixed(1)+' seconds</p>'+
      back()+'<button id="surfGuide">How to play</button><button id="surfNew">End run</button>');
    $("surfGuide").onclick=help;
  }
  function help() {
    show("Rescue all three",
      '<p><b>Keep steering.</b> Drag the stick or hold a point on the sea to move. Release to brake. On a keyboard use WASD or the arrows.</p>'+
      '<p><b>Tow them home.</b> Pass close to a castaway and return to the lighthouse. One pays 100, two together pay 300 and all three pay 600.</p>'+
      '<p><b>Dash through danger.</b> A red lane warns of a charge. Dodge sideways or press Dash or Space to stun a kraken. Reefs block your boat. Hunters can dive under them.</p>'+
      '<p>Pearls refill your dash and add two seconds. Earn 150 for an undamaged crossing and 10 per whole second left. Press P or Escape to pause.</p>'+back());
  }
  function records() {
    show("Your records",levels.map((k,i)=>'<div class="wakeSplit">'+k+'<b>'+best[i].toLocaleString("en-US")+'</b></div>').join("")+
      '<p>Best score reached in each difficulty on this device. A faster lap keeps your score and resets upgrades.</p>'+
      '<p>Boat paint</p><div class="wakePaint"></div>'+back());
    const box=dialog.querySelector(".wakePaint");
    colors.forEach((name,i)=>{
      const b=document.createElement("button"),c=document.createElement("canvas");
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
    show(lost?(s.hull?"Time’s up":"Hull breached"):won?"All nine safe!":"Crew ashore!",
      '<div class="wakeSplit">'+s.total+' rescued <b>'+s.score.toLocaleString("en-US")+' points</b></div>'+
      (lost?'<p>'+(s.hull?"Pearls add time. Aim for two passengers on the first trip.":"A dash through a red lane can stun its hunter. Take shelter at the lighthouse.")+'</p><button id="surfRetry" class="wakeGold">Retry this bay</button>':
        won?'<p>Keep your points and try a faster lap on a new course. Your upgrades reset.</p><button class="wakeGold" data-gear="again">Start lap '+(s.lap+2)+'</button>':
        '<p>Choose an upgrade and launch into '+bays[s.stage]+'.</p>'+choices.map(([id,name,note])=>'<button class="wakePerk" data-gear="'+id+'"><strong>'+name+'</strong><small>'+note+'</small></button>').join(""))+
      '<button id="surfNew">New run</button>');
    if(lost)$("surfRetry").onclick=()=>{retrySurf(s);go();};
    for(const b of dialog.querySelectorAll("[data-gear]")) b.onclick=()=>{upgradeSurf(s,b.dataset.gear);go();};
  }
  function steerPointer(e) {
    const rect=e.currentTarget.getBoundingClientRect();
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
      if(e.button!==0||pointer!==null||dialog.open)return;
      e.preventDefault();el.setPointerCapture(e.pointerId);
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
    if(dialog.open)return;
    if(mode==="ready") go();
    if(mode==="playing")dashNext=true;
  }
  dash.oncontextmenu=e=>e.preventDefault();
  dash.onpointerdown=e=>{if(e.button===0){e.preventDefault();boost();}};
  dash.onclick=e=>{if(!e.detail)boost();};
  const directions={KeyW:[0,-1],KeyS:[0,1],KeyA:[-1,0],KeyD:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1],ArrowLeft:[-1,0],ArrowRight:[1,0]};
  addEventListener("keydown",e=>{
    if(dialog.open||e.altKey||e.metaKey||e.ctrlKey)return;
    if(e.code==="KeyP"||e.code==="Escape") {
      if(!e.repeat&&mode==="playing"){e.preventDefault();pause();}
    } else if(e.code==="Space") {e.preventDefault();if(!e.repeat)boost();}
    else if(directions[e.code]) {
      e.preventDefault();buttons.add(e.code);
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
    if(fire&&!padDash) boost();
    if(start&&!padPause) {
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
    if(s.score>best[level])best[level]=s.score;
    if(s.status!=="playing") {
      audio.play(s.status==="won"?"complete":s.status==="lost"?"loss":"win");
      finish();
    } else if(s.frame%60===0||s.events.length) save();
  }
  let lastRunFrame=-1;
  function animate(now) {
    requestAnimationFrame(animate);
    if(document.hidden)return;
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
