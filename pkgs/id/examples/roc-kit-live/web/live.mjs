// Live browser shell for `roc-kit-live` (`driftline.wasm`).
// Drives the `web_*` guest ABI v1 defined in `../../roc-web-wasm/ABI.md`
// via `WebWasmApp` (`../runtime.mjs`), instantiating `driftline.wasm` with
// `web_init(seed)` and stepping inputs/snapshots through `WebWasmApp`.
import { WebWasmApp } from "../runtime.mjs";
import { LiveSession, Timeline, finished, validInput, replayDigest, replayBytes, verifyLiveReplay } from "./session.mjs";
import { liveControls } from "./controls.mjs";
import { draw } from "./river.mjs";

const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const embedded = "";
const $ = id => document.getElementById(id);
const course = $("course");
const ctx = course.getContext("2d",{alpha:false});
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const cloud = !embedded && document.body.hasAttribute("data-live-cloud");
const peerCode = /^#peer=([a-z0-9.-]{1,200})$/.exec(location.hash)?.[1];
const roomCode = /^#room=([0-9a-f]{32})$/.exec(location.hash)?.[1];
const status = message => { $("status").textContent=message; };
let audio, sound=false;
function note(hz,seconds=.095) {
  if (!sound || !audio || audio.state!=="running") return;
  const tone=audio.createOscillator(),gain=audio.createGain();
  const now=audio.currentTime;
  tone.frequency.value=hz;
  tone.type="sine";
  gain.gain.setValueAtTime(.075,now);
  gain.gain.exponentialRampToValueAtTime(.0002,now+seconds);
  tone.connect(gain).connect(audio.destination);
  tone.start(); tone.stop(now+seconds);
}
$("sound").onclick=async()=>{
  try {
    audio ??= new AudioContext();
    await audio.resume();
    sound=!sound; $("sound").textContent=sound?"Sound on":"Sound off";
    $("sound").setAttribute("aria-pressed",String(sound)); note(580);
  } catch { $("sound").hidden=true; }
};
function sized() {
  const scale=Math.min(2,Math.max(.5,course.clientWidth * (devicePixelRatio||1)/640));
  course.width=Math.round(640*scale); course.height=Math.round(800*scale);
  ctx.setTransform(course.width/640,0,0,course.height/800,0,0);
}
new ResizeObserver(sized).observe(course);
sized();

// Never trust a browser peer to send arbitrary objects to the renderer.
function validFrame(p,id) {
  if (p?.t!=="frame" || p.v!==1 || typeof p.waiting!=="boolean" ||
      !Number.isSafeInteger(p.at) || p.at < 0 || !Number.isSafeInteger(p.round) ||
      ![1,2,3].includes(p.members) || ![0,1,2,3].includes(p.votes)) return false;
  const s = p.state;
  const range = (x,max) => Number.isInteger(x) && x>=0 && x<=max;
  const xy = x => range(x?.x,640) && range(x.y,800);
  return s?.app_id===id && ["running","ready","won","lost"].includes(s.phase) &&
    range(s.limit,1000000) && s.limit>0 && range(s.tick,s.limit) && range(s.goal,10000000) &&
    range(s.score,10000000) && range(s.lives,5) && range(s.combo,5) &&
    Array.isArray(s.pilots) && s.pilots.length===2 &&
    s.pilots.every(b=>xy(b) && typeof b.active==="boolean" && range(b.dash,100) && range(b.cool,200) && range(b.hit,100)) &&
    Array.isArray(s.items) && s.items.length<=32 &&
    s.items.every(o=>xy(o) && ["mote","rock"].includes(o.kind) && range(o.id,1e6));
}

async function open() {
  const bytes=embedded ? Uint8Array.from(atob(embedded),c=>c.charCodeAt(0)) :
    await (await fetch("./driftline.wasm")).arrayBuffer();
  const module=await WebAssembly.compile(bytes);
  function guest(seed = 0n) {
    const {exports:ex}=new WebAssembly.Instance(module);
    return new WebWasmApp(ex,ex.web_init(seed));
  }
  const initial=guest().records();
  const id=initial.app_id;
  document.title=$("title").textContent=$("wordmark").textContent=initial.title;
  $("target").textContent=initial.goal.toLocaleString();
  $("network").hidden=$("home").hidden=Boolean(embedded);
  $("cloud").hidden=!cloud;
  $("start").disabled=false;
  $("start").textContent="Start solo";
  let inviteMode, peers;
  if (!embedded && peerCode && peerCode.split(".")[1]===id) {
    peers=await import("../player/club/peers.mjs");
    inviteMode=peers.peerMode(peerCode);
  } else if (roomCode && cloud) inviteMode="cloud";
  const bestKey="id.live.personal.v1."+id;
  let best=0;
  try { best=Number(saveStorage().getItem(bestKey))||0; } catch {}
  function personal() { $("best").textContent=best>0?"Solo best · "+best.toLocaleString():""; }
  personal();
  let generation=0, transport, authority, online=false, own=1, mode, paused=false, unrecordedPause=false, timeline;
  let tickTimer, pendingVote=false, latest, previous, lastSend, lastMask, sequence, lastBroadcast, lastSeen;
  // Only the machine that runs the rules has the exact command stream.
  // Keep files local and re-simulate in a fresh instance of these same bytes.
  const build = await replayDigest(bytes).catch(()=>null);
  let checking=false, recent, runTrace=[];
  const selectedSeed=()=>{
    const raw=Number($("seed")?.value??0);
    return Number.isInteger(raw) && raw>=0 && raw<=65535 ? raw : 0;
  };
  const selectedVariant=()=>$("variant")?.value==="endurance" ? "endurance" : "standard";
  const recordRunEvent=(kind,state)=>{
    if (runTrace.length<4096) runTrace.push({schema:"id.run/v1",seq:runTrace.length,kind,mode:state?.last_step_mode??"init",tick:state?.tick??0,round:state?.round??1,rev:state?.settings_rev??0,seed:state?.seed??0,offline:Boolean(embedded)});
  };
  const message = text => { $("verdict").textContent=text; };
  function auditPanel() {
    const source = mode==="menu" ? recent : authority;
    const local = mode==="menu" || !!authority;
    const record = source?.recording;
    const s = latest?.state || source?.state || initial;
    const assisted = Boolean(s.next_tick_assisted);
    const seedBlocked = (s.seed ?? 0) !== 0;
    const variantBlocked = (s.settings?.mode ?? "standard") !== "standard";
    const pauseBlocked = Boolean(source?.unrecordedPause) || (mode!=="menu" && unrecordedPause) || Boolean(s.paused) || ((s.round ?? 1) === 1 && !seedBlocked && !variantBlocked && (s.seq ?? s.tick) !== s.tick);
    const caption = mode==="cloud" ? "Cloud room · Trust the server" :
      !local ? "Guest · Trust the inviting player" :
      mode==="menu" ? "Replay and trust" : "Pure game · Replay on this device";
    if ($("audit-title").textContent!==caption) $("audit-title").textContent=caption;
    const note = mode==="cloud" ? "Cloudflare chooses the clock and accepted inputs. Your browser receives snapshots and cannot audit that history." :
      !local ? "The inviting browser runs the rules and sends snapshots. Ask the host for a replay to check those rules independently." :
      mode==="menu" ? (embedded ? "Solo runs entirely on this device." :
        "Solo runs here. The inviting player orders inputs in paired tabs and Iroh. Cloudflare runs cloud rooms. Guests receive snapshots.") :
      mode==="solo" ? "This browser records the controls applied to the game, including timing in simulation steps." :
      "You choose the clock and input order. Your guest sees snapshots. Share the replay so they can check the simulation.";
    if ($("audit-note").textContent!==note) $("audit-note").textContent=note;
    if ($("run-meta")) {
      const modeLabel = s.settings?.mode || "standard";
      const stepLabel = s.last_step_mode || "init";
      const seedLabel = s.seed ?? 0;
      const elig = s.app_result?.leaderboard_eligible ? "eligible" : (assisted ? "next_tick_assisted" : s.adjusted ? "adjusted" : "pending");
      $("run-meta").textContent = `id.run/v1 · seed ${seedLabel} · ${modeLabel} · step ${stepLabel} · events ${runTrace.length} · ${elig}`;
    }
    const limit = !build ? "This browser cannot fingerprint the game." :
      assisted ? "Next-tick single stepping marks this run assisted; standard replay export is disabled." :
      pauseBlocked ? "Pausing or resuming uses unrecorded host lifecycle controls; standard id.live.v1 replay export is disabled." :
      seedBlocked || variantBlocked ? "Custom seed or endurance mode uses unrecorded start setup; standard id.live.v1 replay export is disabled." :
      record?.full ? "The recording limit was reached. Start a new session to record again." : "";
    if ($("audit-limit").textContent!==limit) $("audit-limit").textContent=limit;
    $("audit-save").hidden = !record || record.full || assisted || pauseBlocked || seedBlocked || variantBlocked;
    $("audit-save").disabled = checking || !record?.data?.actions.length || assisted || pauseBlocked || seedBlocked || variantBlocked;
    $("audit-file").disabled = checking || !build;
  }
  async function audit(file) {
    if (checking || !build) return;
    const source = mode==="menu" ? recent : authority;
    checking=true;
    auditPanel();
    message("Replaying in a separate game…");
    try {
      if (file && file.size>replayBytes) throw new Error("The replay exceeds 512 KiB");
      const text = file ? await file.text() : await source.replay();
      const result = await verifyLiveReplay(text,build,guest);
      const state = result.state;
      const phase = finished(state) ? state.phase : "in progress";
      message("Replay matched · "+result.updates+" updates · Round "+result.rounds+
        " · "+phase+" at tick "+state.tick+" · "+state.score+" points");
      if (!file) {
        const link=document.createElement("a");
        link.href=URL.createObjectURL(new Blob([text],{type:"application/json"}));
        link.download=id+"-replay.json";
        link.click();
        setTimeout(()=>URL.revokeObjectURL(link.href),30000);
      }
    } catch (error) {
      message("Could not verify. "+error.message);
    } finally {
      checking=false;
      auditPanel();
    }
  }
  $("audit-save").onclick=()=>audit();
  $("audit-file").onchange=e=>{
    const file=e.target.files[0];
    e.target.value="";
    if (file) audit(file);
  };
  const active=()=>mode!=="menu" && !paused && latest?.state.phase==="running";
  const canInput=()=>mode!=="menu" && latest?.state.phase==="running" && (!paused || mode==="solo");
  const controls=liveControls(course,$("dash"),{
    enabled:canInput, togglePause:pause,
    blur:()=>{ if (active() && mode==="solo") pause(); else if (mode!=="menu") send(0,performance.now()); }
  });
  const label=()=>({solo:"Solo",local:"Paired tabs",cloud:"Cloud room",iroh:"Iroh peer",menu:"River slalom"})[mode];
  function render(frame,now) {
    if (!timeline.push(frame,now)) return false;
    latest=frame;
    show();
    return true;
  }
  function show() {
    const s=latest?.state || initial, pilot=s.pilots[own-1];
    const ready=mode==="menu";
    const waiting=!ready && (!latest || latest.waiting || s.phase==="ready");
    const ended=!ready && finished(s);
    const phase=ready?"ready":waiting?"waiting":paused?"paused":s.phase;
    const count=ready?0:latest?.members===3?2:1;
    document.body.dataset.scene=ready?"menu":"play";
    Object.assign(course.dataset,{phase,seat:own,tick:s.tick,x:pilot.x,y:pilot.y,dash:pilot.dash,
      cool:pilot.cool,count,score:s.score,otherX:s.pilots[2-own].x});
    $("intro").hidden=$("menu").hidden=!ready;
    $("join").hidden=!inviteMode;
    $("join").textContent="Join "+(inviteMode==="local"?"paired tab":inviteMode==="iroh"?"Iroh crew":"cloud room");
    $("leave").hidden=ready;
    $("hud").hidden=ready || waiting;
    $("mode").textContent=label();
    $("seat").textContent=ready || mode==="solo"?"":own===1?"P1 · Mint":"P2 · Coral";
    $("seat").style.color=own===1?"#54efd6":"#ff826e";
    $("invite").hidden=!waiting || !$("link").value;
    $("actions").hidden=ready || waiting || ended;
    $("pause").hidden=mode!=="solo";
    $("pause").textContent=paused?"Resume":"Pause";
    if ($("step")) $("step").hidden=mode!=="solo" || !paused || ended;
    $("overlay").hidden=ready || !(waiting || paused || ended);
    $("again").hidden=!ended;
    if (ended) {
      $("heading").textContent=s.phase==="won"?"Finish line!":s.lives===0?"Out of hearts":"Time’s up";
      $("outcome").textContent=s.score.toLocaleString()+" / "+s.goal.toLocaleString()+" points";
      $("again").disabled=pendingVote;
      $("again").textContent=pendingVote?"Waiting for crew…":"Race again";
      if (mode==="solo" && s.score>best) {
        best=s.score; personal();
        try { saveStorage().setItem(bestKey,String(best)); } catch {}
      }
    } else if (paused || waiting) {
      $("heading").textContent=paused?"Paused":$("link").value?"Waiting for a pilot":"Getting ready";
      $("outcome").textContent=paused?"Press P or Resume to continue.":$("link").value?"Send the invitation below. The clock starts when your friend joins.":"Connecting to the course…";
    }
    const left=Math.ceil((s.limit-s.tick)/25);
    $("time").textContent=Math.floor(left/60)+":"+String(left%60).padStart(2,"0");
    $("score").textContent=s.score.toLocaleString(); $("combo").textContent="×"+s.combo;
    $("progress").max=s.limit; $("progress").value=s.tick;
    $("hearts").textContent="♥".repeat(s.lives)+"♡".repeat(5-s.lives);
    $("hearts").setAttribute("aria-label",s.lives+" hearts left");
    $("leg").textContent="Current "+Math.min(3,1+Math.floor(3*s.tick/s.limit))+" / 3";
    $("dash").disabled=paused;
    $("dash").textContent=pilot.cool?"Dash · "+(pilot.cool/25).toFixed(1)+"s":"Dash";
    if (previous && s.tick>previous.tick) {
      if (s.lives < previous.lives) note(115,.23);
      else if (s.score > previous.score) note(540+80*s.combo);
      else if (pilot.dash>previous.pilots[own-1].dash) note(310);
    }
    if (s.phase==="running") pendingVote=false;
    const changed=previous?.phase!==s.phase || course.dataset.lastCount!==String(count);
    if (changed && !waiting && !ready) {
      if (ended) status(s.phase==="won"?"The crew made it home.":"Chain gold pickups for up to 180 points each.");
      else status((mode!=="solo" && count===1?"Partner left. ":"")+"Collect "+s.goal.toLocaleString()+" points and survive all three currents.");
    }
    course.dataset.lastCount=count;
    previous=s;
    auditPanel();
  }
  function leave(reason) {
    if (authority?.recording) recent = authority;
    generation++; clearInterval(tickTimer); controls.clear();
    const old=transport; transport=null; authority=null; online=false;
    old?.close();
    timeline=new Timeline(); own=1; mode="menu"; pendingVote=paused=unrecordedPause=false;
    latest=previous=null; $("link").value="";
    show();
    status(reason || (inviteMode?"A friend invited you. Join when you’re ready.":embedded?
      "Offline edition · Play on this device.":"Solo stays on this device. Invite a friend for a shared run."));
  }
  function pause() {
    if (mode!=="solo" || latest?.state.phase!=="running") return;
    paused=!paused;
    unrecordedPause=true;
    if (authority) authority.unrecordedPause=true;
    controls.clear(); authority.clock.reset(performance.now());
    authority.app.update(0, paused ? "pause" : "resume");
    authority.state = authority.app.records();
    const frame = authority.frame();
    recordRunEvent(paused ? "pause" : "resume", frame.state);
    latest = frame;
    show();
  }
  function nextTick() {
    if (mode!=="solo" || !paused || !authority || finished(latest?.state || initial)) return;
    const mask = controls.sample((latest?.state || initial).pilots[own-1]);
    authority.app.update(0, "next_tick " + mask + " 32");
    authority.state = authority.app.records();
    authority.elapsed += 1;
    const frame = authority.frame();
    recordRunEvent("next_tick", frame.state);
    if (finished(frame.state)) {
      paused=false;
      controls.clear();
      authority.clock.reset(performance.now());
    }
    render(frame, performance.now());
  }
  function offer(key,code) {
    const url=new URL(location.pathname,location.origin);
    url.hash=key+"="+code;
    $("link").value=url.href; $("copy").textContent="Copy link";
    status(mode==="local"?"Open the link in a second window of this browser. Keep both windows visible.":mode==="iroh"?
      "Use within five minutes. Keep this tab active while hosting.":"Anyone with this link can take the second seat.");
    show();
  }
  function send(mask,now) {
    if (!authority && !online) return;
    const packet={v:1,t:"input",n:sequence++ & 65535,mask,again:pendingVote};
    if (authority) authority.input(own,packet,now);
    else if (!transport.send(packet)) return;
    lastSend=now; lastMask=mask;
  }
  function pulse() {
    if (mode==="menu" || paused) return;
    const now=performance.now();
    if (online && now-lastSeen>14000) return leave("Connection lost. Start a fresh run.");
    if (now-lastSend>=(authority?0:50)) {
      const mask=controls.sample((latest?.state || initial).pilots[own-1]);
      if (mask!==lastMask || pendingVote || now-lastSend>=200) send(mask,now);
    }
    if (!authority) return;
    const changed=authority.advance(now);
    if (changed || (online && now-lastBroadcast>=1000)) {
      const frame=authority.frame();
      render(frame,now);
      if (online && now-lastBroadcast>=70) {
        if (!transport.send(frame)) return leave("Peer is too far behind. Reconnect to continue.");
        lastBroadcast=now;
      }
    }
  }
  function run() {
    if (mode==="menu") return;
    try { pulse(); } catch { leave("This run stopped. Start again to reconnect."); }
  }
  async function start(kind,joining=false) {
    leave();
    const token=generation;
    recent=null; message("");
    mode=kind; own=joining?2:1;
    lastSend=lastBroadcast=-Infinity; lastMask=sequence=0;
    const now=performance.now(); lastSeen=now;
    const current=()=>token===generation;
    runTrace=[];
    if (kind==="solo" || (kind!=="cloud" && !joining)) {
      const seed = kind==="solo" ? selectedSeed() : 0;
      const g = guest(BigInt(seed));
      if (kind==="solo" && selectedVariant()==="endurance") g.update(0,"settings mode=endurance");
      authority=new LiveSession(g,{waitFor:kind==="solo"?1:2,recordBuild:build});
      authority.join(1,now);
      const firstFrame=authority.frame();
      recordRunEvent("start", firstFrame.state);
      render(firstFrame,now);
    }
    status(kind==="solo"?"Steer to collect the gold.":"Opening "+label()+"…");
    show();
    tickTimer=setInterval(run,16);
    if (kind==="solo") return;
    const close=message=>{ if (current()) leave(message || "Your partner left."); };
    function receive(packet) {
      if (!current()) return;
      const t=performance.now();
      if (authority) {
        if (!validInput(packet)) return close("Invalid peer controls.");
        if (authority.input(2,packet,t)) lastSeen=t;
      } else if (kind==="cloud" && packet?.t==="seat" && [1,2].includes(packet.seat) && !online) {
        own=packet.seat; online=true; lastSeen=t;
        if (!joining) offer("room",key);
      } else if (online && validFrame(packet,id) && (packet.members & own)) {
        if (render(packet,t)) {
          lastSeen=t;
          if (kind==="cloud" && packet.waiting && packet.members===own && !$("link").value) {
            offer("room",key);
            status("The previous crew has left. Share this link to start a new run.");
          }
        }
      } else close("Incompatible live session.");
    }
    let key;
    try {
      if (kind==="cloud") {
        key=joining?roomCode:crypto.randomUUID().replaceAll("-","");
        const url=new URL("/try/live/ws",location.origin);
        url.protocol=location.protocol==="https:"?"wss:":"ws:";
        url.searchParams.set("room",key);
        const socket=new WebSocket(url);
        transport={close:()=>socket.close(),send(p){
          if (socket.readyState!==1 || socket.bufferedAmount>16384) return false;
          socket.send(JSON.stringify(p)); return true;
        }};
        socket.onmessage=({data})=>{
          if (typeof data!=="string" || data.length>16384) return close("Invalid room response.");
          try { receive(JSON.parse(data)); } catch { close("Invalid room response."); }
        };
        socket.onclose=e=>close(e.reason || "Room unavailable or full. Request a fresh link.");
      } else {
        peers ??= await import("../player/club/peers.mjs");
        if (!current()) return;
        transport=peers.peerLink({game:id,mode:kind,invite:joining?peerCode:undefined,
          onInvite:code=>{if(current()) offer("peer",code);},
          onOpen(){
            if (!current()) return;
            online=true; lastSeen=performance.now(); lastBroadcast=-Infinity;
            if (authority) authority.join(2,lastSeen);
          },
          onMessage:receive,onClose:close});
      }
    } catch { close("Unable to open this connection. Try another mode."); }
  }
  $("copy").onclick=async()=>{
    try { await navigator.clipboard.writeText($("link").value); $("copy").textContent="Copied"; }
    catch { $("link").focus(); $("link").select(); status("Copy the selected invitation."); }
  };
  $("again").onclick=()=>{ paused=false; controls.clear(); authority?.clock.reset(performance.now()); pendingVote=true; show(); send(0,performance.now()); };
  $("pause").onclick=pause;
  if ($("step")) $("step").onclick=nextTick;
  $("leave").onclick=()=>leave();
  $("start").onclick=()=>start("solo");
  $("join").onclick=()=>start(inviteMode,true);
  for (const name of ["local","iroh","cloud"]) $(name).onclick=()=>start(name);
  window.addEventListener("pagehide",()=>leave());
  leave();
  let drawn=-Infinity;
  function animate(now) {
    const idle=mode==="menu" || paused || latest?.waiting || finished(latest?.state || initial);
    if (!idle || now-drawn>(reduced.matches?500:50)) {
      draw(ctx,timeline.read(now)||initial,now,{seat:own,reduced:reduced.matches||paused});
      drawn=now;
    }
    requestAnimationFrame(animate);
  }
  requestAnimationFrame(animate);
}
open().catch(error=>{ status("The course could not open. Reload or update this browser."); console.error(error); });
