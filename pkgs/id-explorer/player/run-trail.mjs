// Projection at the local host boundary. No browser key capture, snapshots,
// DOM content, names, upload bytes, free-text arguments or peer requests.
const visual=new Set(["asteroids","pacifism","paddle-ball","bricks"]);
const eventKinds=new Set(["record","start","input","settings","tick","nextTick","restart","pause","resume","stop","seat","alarm","restore","interrupted"]);
const controls={
  asteroids:{a:"Left",d:"Right",w:"Thrust"," ":"Fire",h:"Jump"},
  pacifism:{a:"Left",d:"Right",w:"Up",s:"Down",c:"Pilot",v:"Palette"},
  bricks:{a:"Left",d:"Right"},
  "paddle-ball":{w:"A up",s:"A down",i:"B up",k:"B down"},
  "space-invaders":{a:"Left",d:"Right"," ":"Fire",Enter:"Next"},
  "trio-drop":{a:"Left",d:"Right",w:"Rotate",s:"Lower",x:"Drop"},
};
const maxEvents=4096, maxChars=1500000;
const finite=n=>Number.isFinite(n)&&Math.abs(n)<=1e12?n:0;
const between=(n,l,h)=>Number.isInteger(n)&&n>=l&&n<=h;
const tuples=(a,count)=>Array.isArray(a)?a.slice(0,64).filter(v=>
  Array.isArray(v)&&v.length>=count&&v.slice(0,count).every(Number.isFinite)
).map(v=>v.slice(0,count).map(finite)):[];

// Convert known controls immediately. A text command that happens to be
// valid elsewhere has no meaning here. Copy only bounded numeric coordinates.
export function actionFor(id,key) {
  if(typeof key!=="string"||!Object.hasOwn(controls,id))return "Action";
  if(key==="restart"||key==="reset")return "Restart";
  if(Object.hasOwn(controls[id],key))return controls[id][key];
  if(key.length<128&&key.startsWith("{")){
    try {
      const v=JSON.parse(key);
      if(id==="pacifism"&&v.cap==="steer"&&between(v.dx,-36,36)&&between(v.dy,-36,36))
        return "Steer "+v.dx+","+v.dy;
      if((id==="bricks"||id==="paddle-ball")&&v.type==="pointer"&&between(v.x,0,39)&&between(v.y,1,20))
        return "Court "+v.x+","+v.y;
    }catch{}
  }
  return "Action";
}

// Only these four games expose reviewed, public numeric geometry. A court
// stores the first paddle / ball index in each row and a 40-bit brick mask.
// Rebuild the renderer's cells from those numbers, never the original text.
export function geometry(id,state,view) {
  if(!visual.has(id)||!state)return null;
  const s={score:finite(state.score),lives:finite(state.lives)};
  if(id==="bricks"||id==="paddle-ball"){
    const source=typeof view==="string"&&view.startsWith("{")?JSON.parse(view):view;
    const lines=typeof source==="string"?source.split("\n"):source?.rows;
    if(!Array.isArray(lines)||lines.length<21)return null;
    const rows=lines.slice(1,21);
    if(rows.some(row=>typeof row!=="string"))return null;
    const ball=id==="bricks"?"o":"O";
    s.ball=rows.map(line=>line.slice(0,40).indexOf(ball));
    if(id==="bricks"){
      s.bricks_left=finite(state.bricks_left);
      s.bat=rows[19].slice(0,40).indexOf("-");
      s.wall=Array.from({length:40},(_,i)=>Number(rows[2+Math.floor(i/10)].slice(i%10*4,i%10*4+4).includes("=")));
    }else{
      s.scores={left:finite(state.scores?.left),right:finite(state.scores?.right)};
      s.bats=[1,38].map(x=>rows.findIndex(line=>line[x]==="#"));
    }
    return s;
  }
  for(const key of ["arena_w","arena_h","ticks"])s[key]=finite(state[key]);
  if(s.arena_w<=0||s.arena_h<=0)return null;
  s.phase=state.phase==="lost"?"lost":"playing";
  if(id==="asteroids"){
    for(const key of ["wave","angle","ship_x","ship_y","ship_vx","ship_vy","invuln"])s[key]=finite(state[key]);
    s.asteroids=tuples(state.asteroids,5).filter(a=>a[4]>0);
    s.shots=tuples(state.shots,4);
  }else{
    for(const key of ["px","py","multiplier","kills"])s[key]=finite(state[key]);
    s.initial={walls:state.initial?.walls==="safe"?"safe":"classic"};
    s.gates=tuples(state.gates,4);
    s.chasers=tuples(state.chasers,2);
  }
  return s;
}

export function boardFor(id,s){
  const rows=Array.from({length:21},()=>Array(40).fill(" "));
  if(id==="bricks"){
    for(let i=0;i<40;i++)if(s.wall[i]===1)rows[3+Math.floor(i/10)][i%10*4]="=";
    if(between(s.bat,0,39))rows[20][s.bat]="-";
  }else if(id==="paddle-ball"){
    for(const [i,x] of [1,38].entries())if(between(s.bats[i],0,19))rows[1+s.bats[i]][x]="#";
  }
  if(id==="bricks"||id==="paddle-ball"){
    for(let j=0;j<20;j++)if(between(s.ball[j],0,39))rows[1+j][s.ball[j]]=id==="bricks"?"o":"O";
  }
  return {rows:rows.map(line=>line.join(""))};
}

// Rebuild generic actions and known game commands, never saved payloads.
// Both the one-use handoff and a durable device copy are untrusted.
function projected(id,frames) {
  if(!Array.isArray(frames)||!frames.length||frames.length>maxEvents)throw Error();
  const names=new Set(Object.hasOwn(controls,id)?["Restart","Action",...Object.values(controls[id])]:["Action"]);
  let last=0;
  return frames.map(v=>{
    if(!eventKinds.has(v.kind)||!between(v.at,last,Number.MAX_SAFE_INTEGER)||!Array.isArray(v.inputs))throw Error();
    last=v.at;
    const inputs=v.inputs.slice(0,16).map(m=>{
      if(names.has(m))return m;
      const coord=typeof m==="string"&&m.length<18&&/^(Steer|Court) (-?\d{1,2}),(-?\d{1,2})$/.exec(m);
      if(!coord)return "Action";
      const [,type,x,y]=coord;
      return actionFor(id,JSON.stringify(type==="Court"?{type:"pointer",x:+x,y:+y}:{cap:"steer",dx:+x,dy:+y}));
    });
    return {kind:v.kind,at:v.at,paused:!!v.paused,seat:between(v.seat,1,8)?v.seat:1,
      interval:between(v.interval,1,2147483647)?v.interval:0,inputs,score:finite(v.score),
      board:v.board?geometry(id,v.board,boardFor(id,v.board)):null};
  });
}

// Dedicated store. No synchronization with progress, exports, or backup queues.
// Compare-and-write inside one transaction also fences stale confirmations.
function clipStore(key,active,change) {
  return new Promise((resolve,reject)=>{
    const request=indexedDB.open("id-solo-replays",1);
    let blocked=false;
    request.onupgradeneeded=()=>request.result.createObjectStore("clips");
    request.onerror=request.onblocked=()=>{blocked=true;reject(Error())};
    request.onsuccess=()=>{
      const db=request.result;
      try{
        if(blocked||!active())throw Error();
        const tx=db.transaction("clips",change?"readwrite":"readonly");
        const rows=tx.objectStore("clips"),read=rows.get(key);
        let conflict=false;
        tx.onabort=()=>reject(Error());
        tx.oncomplete=()=>resolve(change?!conflict:read.result);
        if(change)read.onsuccess=()=>{
          if(!active()){tx.abort();return}
          if(read.result!==change.previous){conflict=true;return}
          if(change.next===undefined)rows.delete(key);
          else rows.put(change.next,key);
        };
      }catch(e){reject(e)}
      finally{db.close()}
    };
  });
}

// Only the host passes a verified, opaque player ID and the actual WASM bytes.
// An unresolved profile must never fall through to a shared "local" key.
export function deviceClips({id,account,version,bytes,verify},store=clipStore) {
  if(typeof account!=="string"||!/^u-[a-f0-9]{64}$/.test(account)||typeof id!=="string"||id==="chip8"||
      !/^[a-z0-9][a-z0-9-]{0,79}$/.test(id)||typeof version!=="string"||!version.length||
      version.length>128||!bytes?.byteLength||typeof verify!=="function")return null;
  let key;
  async function current(active) {
    if(!active()||(await verify())!==account||!active())throw Error();
  }
  async function locate(active) {
    if(!key){
      const hash=new Uint8Array(await crypto.subtle.digest("SHA-256",bytes));
      key=[account,id,version,Array.from(hash,v=>v.toString(16).padStart(2,"0")).join("")];
    }
    await current(active);
    return key;
  }
  return {
    async save(active,frames,partial){
      const slot=await locate(active);
      const data=JSON.stringify({slot,partial:partial===true,at:Date.now(),frames:projected(id,frames)});
      if(data.length>maxChars+1024)throw Error();
      return store(slot,active,{previous:undefined,next:data});
    },
    async read(active){
      const slot=await locate(active);
      const raw=await store(slot,active);
      await current(active);
      if(raw===undefined)return null;
      if(typeof raw!=="string"||raw.length>maxChars+1024)throw Error();
      const value=JSON.parse(raw);
      if(JSON.stringify(value.slot)!==JSON.stringify(slot)||!between(value.at,0,8640000000000000)||
        typeof value.partial!=="boolean")throw Error();
      return {frames:projected(id,value.frames),partial:value.partial,at:value.at};
    },
    async erase(active,approve){
      const slot=await locate(active);
      const previous=await store(slot,active);
      if(previous===undefined)return "empty";
      if(!active()||!approve())return "cancel";
      await current(active);
      return await store(slot,active,{previous})?"deleted":"changed";
    },
  };
}

export function createTrail(id,clock=()=>performance.now()){
  let started=0,size=0,recording=false,reason="",pending=[],frames=[];
  function stop(message){recording=false;pending=[];reason=message}
  function clear(){stop("");frames=[];size=0}
  function begin(){clear();started=clock();recording=true}
  function accept(key){if(recording&&pending.length<16)pending.push(actionFor(id,key))}
  function append(kind,read,interval) {
    if(!recording||!eventKinds.has(kind))return;
    if(kind==="input"&&!pending.length)return;
    try{
      const source=read();
      const controls=["tick","nextTick","input","settings"].includes(kind)?pending:[];
      const frame={
        kind:kind==="input"&&controls.includes("Restart")?"restart":kind,
        at:Math.max(frames.at(-1)?.at??0,Math.round(clock()-started)),
        paused:!!source.paused,seat:between(source.seat,1,8)?source.seat:1,
        interval:between(interval,1,2147483647)?interval:0,
        inputs:controls,score:finite(source.state?.score),
        board:geometry(id,source.state,source.view),
      };
      if(controls===pending)pending=[];
      size+=JSON.stringify(frame).length+1;
      if(size>maxChars||frames.length===maxEvents){stop("Limit reached · partial clip");return}
      frames.push(frame);
    }catch{stop("Recording interrupted · partial clip")}
  }
  function handoff(storage,key,now){
    if(frames.at(-1)?.kind!=="restart")return;
    storage.setItem(key,JSON.stringify({at:now,frames}));
  }
  function consume(storage,key,now){
    const raw=storage.getItem(key);
    if(!raw)return;
    storage.removeItem(key);
    if(raw.length>maxChars+128)return;
    try{
      const value=JSON.parse(raw);
      if(!Number.isSafeInteger(value.at)||value.at>now||now-value.at>90000||
        !Array.isArray(value.frames)||value.frames.length>maxEvents||value.frames.at(-1)?.kind!=="restart")return;
      const clean=projected(id,value.frames);
      clear();frames=clean;stop("Previous run");
    }catch{clear()}
  }
  return {begin,stop,clear,append,accept,consume,handoff,get recording(){return recording},
    get frames(){return frames},get reason(){return reason}};
}

export function mountTrail({id,after,source,scope,illustrate,suspend,device}){
  if(id==="chip8")return;
  const clip=createTrail(id);
  const shelf=device&&deviceClips({...device,id});
  const storageKey="id-game-restart/v2/"+scope+"/"+id;
  const canCarry=typeof scope==="string"&&!scope.startsWith("unverified");
  if(canCarry)try{clip.consume(sessionStorage,storageKey,Date.now())}catch{}
  const node=(parent,name,text)=>{
    const el=document.createElement(name);
    if(text!==undefined)el.textContent=text;
    parent.append(el);
    return el;
  };
  const button=(parent,text,fn)=>{
    const b=node(parent,"button",text);
    b.type="button";b.onclick=fn;
    return b;
  };
  const host=document.createElement("details");
  host.id="game-trail";
  after.after(host);
  const title=node(host,"summary");
  node(host,"p",(visual.has(id)?"Replay board positions and controls. ":"Review a timeline of actions and clock events. ")+
    "Solo play only. Record in this tab. Restart keeps a clip briefly across reload. No uploads or typed messages.");
  const controls=node(host,"div");
  controls.className="row";
  const toggle=button(controls,"Record",()=>{
    if(clip.recording){stop("stop");return}
    const current=source();
    if(!current.available)return;
    owner=current.app;
    lastPaused=current.paused;
    fresh=current.awaitingStart;
    clip.begin();
    frame(current.paused?"record":"start");
    refresh();
  });
  const review=button(controls,"Review",()=>show());
  const remove=button(controls,"Clear clip",clear);
  const note=node(host,"small");
  let epoch=0,busy=false,save,watch,erase,notice;
  if(shelf){
    node(host,"p","Keep one replay on this device for this ID and game build. Other people using this browser profile may see it. Clear clip leaves the saved replay intact.");
    const library=node(host,"div");
    library.className="row";
    save=button(library,"Save to device",()=>libraryAction("save"));
    watch=button(library,"Watch saved",()=>libraryAction("watch"));
    erase=button(library,"Delete saved",()=>libraryAction("delete"));
    notice=node(host,"div");
    notice.setAttribute("role","status");
    document.addEventListener("visibilitychange",()=>{if(document.hidden)invalidate()});
    window.addEventListener("pagehide",invalidate);
  }
  const dialog=node(host,"dialog");
  dialog.style.cssText="width:min(94vw,590px);max-height:90dvh;overflow:auto;border:1px solid #6076a4;border-radius:14px;padding:14px;background:#112239;color:#ffeec9";
  dialog.setAttribute("aria-label","Game replay");
  let owner,lastPaused,fresh,cancel=()=>{};
  function refresh(){
    title.textContent=clip.recording?"● Recording · Game replay":"Game replay";
    toggle.textContent=clip.recording?"Stop":clip.frames.length?"Replace clip":"Record";
    toggle.disabled=busy;
    review.disabled=busy||!clip.frames.length;
    if(shelf){
      watch.disabled=erase.disabled=busy||clip.recording;
      // A previous page's one-time restart data has no authenticated
      // binary fingerprint. Never attribute it to this build.
      save.disabled=watch.disabled||!clip.frames.length||clip.reason==="Previous run";
    }
    remove.disabled=busy||(!clip.recording&&!clip.frames.length);
    note.textContent=[clip.reason==="Previous run"?"Previous run · temporary":clip.reason,clip.frames.length?clip.frames.length+" events":"",clip.recording?"4,096 events or 1.5 MB maximum":""].filter(Boolean).join(" · ");
  }
  function invalidate(){
    epoch++;busy=false;
    if(notice)notice.textContent="";
    if(dialog.open)dialog.close();
    cancel();
    refresh();
  }
  async function libraryAction(op){
    if(busy||clip.recording||dialog.open)return;
    const token=++epoch,app=source().app;
    const active=()=>token===epoch&&!document.hidden&&!host.hidden&&source().available&&app===source().app;
    if(!active()||(op==="save"&&save.disabled))return;
    busy=true;refresh();
    notice.textContent="Checking ID…";
    try{
      let message;
      if(op==="save"){
        const saved=await shelf.save(active,clip.frames,clip.reason.includes("partial"));
        message=saved?"Saved on this device.":"A replay is already saved. Delete it first to keep another.";
      }else if(op==="watch"){
        const copy=await shelf.read(active);
        if(!active())return;
        message=copy?"Saved "+new Date(copy.at).toLocaleString():"No replay saved for this build.";
        if(copy)show(copy.frames,copy.partial?"Saved replay · partial clip":"Saved replay");
      }else{
        const status=await shelf.erase(active,()=>window.confirm("Delete the saved replay for this ID and game build? The current clip will stay in this tab."));
        message={deleted:"Saved replay deleted.",empty:"No replay saved for this build.",cancel:"Kept saved replay.",changed:"Another tab changed the replay. Review it before deleting."}[status];
      }
      if(active())notice.textContent=message;
    }catch{
      if(active())notice.textContent="Replay unavailable. Check your ID and browser storage. Your current clip is unchanged.";
    }finally{
      if(token===epoch){
        if(!active())notice.textContent="";
        busy=false;refresh();
      }
    }
  }
  function clear(){
    invalidate();
    clip.clear();owner=null;
    if(canCarry)try{sessionStorage.removeItem(storageKey)}catch{}
    refresh();
  }
  function read(){
    const {app,seat,paused}=source();
    return {seat,paused,state:visual.has(id)?app.records():null,
      view:id==="bricks"||id==="paddle-ball"?app.view():null};
  }
  function frame(kind,ms){
    if(!clip.recording)return;
    const current=source();
    if(kind!=="restore"&&(!current.available||owner!==current.app)){
      clip.stop("Game changed · partial clip");owner=null;refresh();return;
    }
    if(kind==="restore")clip.append(kind,()=>({paused:true,seat:current.seat}));
    else clip.append(kind,read,ms);
    if(!clip.recording||clip.frames.length%10===0)refresh();
  }
  function stop(kind){
    if(!clip.recording)return;
    frame(kind);
    if(clip.recording)clip.stop(kind==="stop"?"Stopped":kind==="restart"?"Previous run":"Game changed · partial clip");
    owner=null;refresh();
  }
  function clock(paused,waiting){
    if(!clip.recording)return;
    if(paused!==lastPaused)frame(paused?"pause":fresh?"start":"resume");
    lastPaused=paused;
    fresh=waiting;
  }
  function restart(){
    if(!clip.recording)return;
    stop("restart");
    if(canCarry)try{clip.handoff(sessionStorage,storageKey,Date.now())}catch{}
  }
  function show(saved,heading="Game replay"){
    if(!source().available||!(saved||clip.frames.length)||dialog.open)return;
    stop("stop");
    suspend(true);
    const rows=saved??clip.frames;
    let i=0,timer,playing=false,closed=false;
    cancel=()=>{
      if(closed)return;
      closed=true;
      clearTimeout(timer);
      dialog.replaceChildren();
      suspend(false);
    };
    dialog.onclose=cancel;
    try{
      button(dialog,"Close",()=>dialog.close());
      node(dialog,"h3",heading);
      const stage=node(dialog,"div");
      const info=node(dialog,"p");
      const range=node(dialog,"input");
      range.type="range";range.min="0";range.max=String(rows.length-1);range.value="0";
      range.setAttribute("aria-label","Game event");
      range.style.width="100%";
      const bar=node(dialog,"div");
      bar.className="row";
      const prev=button(bar,"Previous",()=>seek(i-1));
      const play=button(bar,"Play",()=>{
        if(playing){pause();return}
        if(i===rows.length-1)i=0;
        playing=true;play.textContent="Pause";advance();
      });
      const next=button(bar,"Next event",()=>seek(i+1));
      const timeline=node(dialog,"canvas");
      timeline.width=520;timeline.height=64;
      timeline.style.cssText="width:100%;margin-top:12px;background:#0a192d";
      timeline.setAttribute("aria-label","Event timeline");
      node(dialog,"small","Mint actions · blue clock ticks · gold manual steps. Long gaps are shortened.");
      const paint=visual.has(id)?illustrate(id):null;
      function draw(){
        const ev=rows[i];
        prev.disabled=i===0;next.disabled=i===rows.length-1;
        range.value=String(i);
        info.textContent=[(i+1)+"/"+rows.length,(ev.at/1000).toFixed(2)+" s",
          ev.kind==="nextTick"?"Manual step":ev.kind,ev.interval?ev.interval+" ms":"",
          "P"+ev.seat,...ev.inputs,ev.paused?"Paused":""].filter(Boolean).join(" · ");
        const art=ev.board&&paint?.(boardFor(id,ev.board),ev.board,1);
        if(art){
          art.style.cssText="display:block;width:100%;max-height:42dvh;object-fit:contain";
          if(stage.firstChild!==art)stage.replaceChildren(art);
        }else stage.replaceChildren();
        const c=timeline.getContext("2d");
        if(!c)return;
        c.clearRect(0,0,520,64);
        const x=j=>Math.round(516*j/Math.max(1,rows.length-1));
        for(let j=0;j<rows.length;j++){
          const type=rows[j].kind;
          c.fillStyle=type==="tick"?"#66a0d9":type==="nextTick"?"#ffcb6b":"#5eecbe";
          c.fillRect(x(j),type==="tick"?36:16,3,type==="tick"?18:38);
        }
        c.fillStyle="white";c.fillRect(x(i),2,4,60);
      }
      function pause(){clearTimeout(timer);playing=false;play.textContent="Play"}
      function seek(index){pause();i=Math.min(rows.length-1,Math.max(index,0));draw()}
      function advance(){
        draw();
        if(i===rows.length-1)return pause();
        timer=setTimeout(()=>{i++;advance()},Math.max(16,Math.min(1000,rows[i+1].at-rows[i].at)));
      }
      range.oninput=()=>seek(Number(range.value));
      draw();
      dialog.showModal();
    }catch{
      cancel();
      note.textContent="Replay unavailable in this browser.";
    }
  }
  refresh();
  return {
    get recording(){return clip.recording},
    frame,clock,restart,clear,accept:clip.accept,
    sourceChanged(app){if(clip.recording&&owner!==app)stop("restore")},
    paired(on){if(on){invalidate();stop("interrupted")}host.hidden=on},
  };
}
