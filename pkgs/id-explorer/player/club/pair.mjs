// Keep the public protocol imports together across stale browser caches.
import { peerLink, peerMode, publicSeat } from "./peers.mjs?v=public1";
import { gameKey } from "../midway.mjs";
import { parseTickIntervals } from "../runtime.mjs";

// Expose only public commands from the controller, never arbitrary host events,
// saved data or free-text chat. Games with private hands need a separate protocol.
const extra = new Map([
  ["connect-four",/^[0-6]$/],["tic-tac-toe",/^[0-8]$/],["mancala",/^[1-6]$/],
  ["go",/^(?:[0-8]{2}|pass)$/],["reversi",/^[0-7]{2}$/],
  ["farkle",/^(?:roll|bank|k[1-6]{1,6})$/],
  ["backgammon",/^(?:roll|(?:bar|[12]?[0-9])\/(?:off|[12]?[0-9]))$/],
  ["light-trails",/^[wasdijkl]$/],["paddle-ball",/^[wsik]$/],
]);
const second = {w:"i",a:"j",s:"k",d:"l",x:"m"};
const splitPads = new Set(["dockyard-dash","lantern-karts","crank-castle","light-trails","paddle-ball"]);
const reserved = new Set(["loomdeep","glass-orchard","tide-lines"]);
const $ = id => document.getElementById(id);
function button(label,id,parent) {
  const b = document.createElement("button");
  b.type = "button";
  b.textContent = label;
  b.id = "pair-"+id;
  parent.append(b);
  return b;
}
const nickname = s => typeof s === "string" ?
  s.replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g,"").trim().slice(0,24) : "";
const random = () => crypto.getRandomValues(new Uint32Array(1))[0];
// A divergence indicator for mixed program builds or lost moves. Never
// accept state bytes from another browser, even after a mismatch.
function stamp(app) {
  const s = app.snapshot();
  let h = 2166136261;
  for (let i=0; i<s.length; i++) h = Math.imul(h ^ s.charCodeAt(i),16777619);
  return h >>> 0;
}

function turn(id,app,last) {
  if (["lantern-boxes","morris-mill","crown-crossing","pebble-sow","cairn"].includes(id)) {
    const side = /\b([ABXO]) to (?:play|sow|move)\b/.exec(app.view())?.[1];
    return side === "A" || side === "X" ? 1 : 2;
  }
  if (id === "pairs-parlor") {
    const side = /\b(rose|teal) picks/i.exec(app.view())?.[1];
    return !side ? last : side.toLowerCase() === "rose" ? 1 : 2;
  }
  if (id === "pig-picnic") return /Player 2\b/.test(app.view()) ? 2 : 1;
  if (id === "connect-four" || id === "tic-tac-toe") return app.records().plays%2+1;
  if (extra.has(id) && !splitPads.has(id)) return app.records().turn === "O" ? 2 : 1;
  return 0;
}

// The four-seat Playhouse tables own a local CPU scheduler and may
// include concealed hands. Only their solo siblings share a controller.
export const canPair = (id,game)=>game ? !game.playhouse || game.mode==="Solo" : extra.has(id);

export function installPair({id,game,version,name,instantiate,paint,busy,swap,canJoin=true}) {
  if (!canJoin || !canPair(id,game)) return null;
  const root = document.createElement("details");
  root.id = "pair-box";
  const summary = document.createElement("summary");
  summary.textContent = "Play with a friend";
  const help = document.createElement("p");
  const hasRelay = () => Boolean(document.body?.hasAttribute("data-launchpad"));
  const actions = document.createElement("div");
  actions.className = "row";
  const local = button("Pair tabs","local",actions);
  const remote = button("Host Iroh β","host",actions);
  const relay = button("Host Relay","relay",actions);
  const join = button("Join invite","join",actions);
  const dismiss = button("Dismiss invite","dismiss",actions);
  const leave = button("Leave","leave",actions);
  const resume = document.createElement("div");
  const resumeHint = document.createElement("p");
  const choices = document.createElement("div");
  choices.className = "row";
  const resumeLocal = button("Resume in tabs","resume-local",choices);
  const resumeIroh = button("Resume via Iroh β","resume-iroh",choices);
  const resumeRelay = button("Resume via Relay","resume-relay",choices);
  const discard = button("Forget round","forget",choices);
  resume.append(resumeHint,choices);
  const explain = document.createElement("small");
  explain.textContent = "Pair tabs uses this browser profile. New Iroh games use relay.security.cab. Older invites use their original relay. Host Relay routes via Launchpad when relays are blocked.";
  const row = document.createElement("div");
  row.className = "row";
  const invite = document.createElement("input");
  invite.readOnly = true;
  invite.id = "pair-url";
  invite.setAttribute("aria-label","Private invitation");
  invite.onclick = () => invite.select();
  row.append(invite);
  const copy = button("Copy invite","copy",row);
  copy.onclick = async () => {
    invite.select();
    try {
      await navigator.clipboard.writeText(invite.value);
      copy.textContent = "Copied";
    } catch {
      invite.focus();
      invite.select();
      copy.textContent = "Select link";
    }
  };
  const status = document.createElement("p");
  status.id = "pair-note";
  status.setAttribute("role","status");
  root.append(summary,resume,help,actions,explain,row,status);
  // This is a separate, fresh seat. Never list private or resumed rounds.
  const directory = document.createElement("details");
  directory.id = "pair-rooms";
  const title = document.createElement("summary");
  title.textContent = "Public games";
  const info = document.createElement("p");
  info.textContent = "Anyone can take a public seat. Hosting publishes a temporary Iroh invite, game and version. Both players use guest names.";
  const source = document.createElement("select");
  source.setAttribute("aria-label","Room directory");
  source.append(new Option(location.host,""));
  source.hidden = true;
  const controls = document.createElement("div");
  controls.className = "row";
  const refresh = button("Find games","refresh",controls);
  const publish = button("Host publicly","publish",controls);
  const results = document.createElement("div");
  results.setAttribute("role","status");
  directory.append(title,info,source,controls,results);
  actions.after(directory);
  let revision = 0, expiry;
  const roomURL = () => "/try/player/rooms/v1?" + new URLSearchParams({game:id,version:String(version)});
  function clearRooms() {
    revision++;
    clearTimeout(expiry);
    results.replaceChildren();
    refresh.disabled = false;
  }
  async function browse() {
    clearRooms();
    const ticket = revision, chosen = source.value;
    publish.hidden = Boolean(chosen);
    const sent = performance.now();
    refresh.disabled = true;
    results.textContent = "Looking for open seats…";
    try {
      const path = roomURL() + (chosen ? "&source=" + encodeURIComponent(chosen) : "");
      const response = await fetch(path,{mode:"same-origin",credentials:"omit",redirect:"error",
        signal:AbortSignal.timeout(8000),cache:"no-store"});
      if (!response.ok) throw Error();
      const data = await response.json();
      if (revision !== ticket) return;
      if (data.source !== (chosen || location.origin) || data.game !== id ||
          data.version !== String(version) || !Array.isArray(data.rooms)) throw Error();
      if (!chosen) {
        source.length = 1;
        for (const host of data.peers) source.append(new Option(host,host));
        source.hidden = source.length === 1;
      }
      results.replaceChildren();
      const seats = data.rooms.slice(0,50).filter(r => publicSeat(r?.code,id) &&
        Number.isSafeInteger(r.ttlMs) && r.ttlMs>0 && r.ttlMs<=60000)
        .map(r=>({code:r.code,expires:sent+r.ttlMs}));
      function draw() {
        if (ticket !== revision) return;
        const now = performance.now();
        const live = seats.filter(r => r.expires > now && r.expires <= now+60000);
        results.replaceChildren();
        if (!live.length) { results.textContent = "No open seats for this version. Try again or host a game."; return; }
        for (const [index,seat] of live.entries()) {
          const b = button("Join · " + seat.code.split(".")[3].slice(0,8),"seat-"+index,results);
          b.onclick = () => {
            if (ticket !== revision || seat.expires <= performance.now()) return draw();
            start("iroh",seat.code,false,true);
          };
        }
        expiry = setTimeout(draw,Math.min(...live.map(r=>r.expires))-now+1);
      }
      draw();
    } catch {
      if (revision === ticket) results.textContent = "Directory unavailable. Check the selected server and try again.";
    } finally { if (revision === ticket) refresh.disabled = false; }
  }
  refresh.onclick = source.onchange = browse;
  publish.onclick = () => { if (!source.value) start("iroh",null,false,true); };
  function advertise(s,code) {
    // An older worker can only mint private invites. Never send one to the directory.
    if (!publicSeat(code,id)) return finish(s,"Update the game before hosting publicly.");
    let stopped = false, timer;
    const sendOffer = action => fetch(roomURL(),{method:"POST",mode:"same-origin",credentials:"same-origin",
      redirect:"error",headers:{"content-type":"application/json"},keepalive:true,
      body:JSON.stringify({action,code,public:true}),signal:AbortSignal.timeout(8000)});
    const remove = () => sendOffer("withdraw").catch(()=>{});
    s.withdraw = () => {
      if (stopped) return;
      stopped = true;
      clearTimeout(timer);
      remove();
    };
    async function renew() {
      try {
        const response = await sendOffer("publish");
        if (stopped) return remove();
        if (!response.ok) return finish(s,response.status===401 ? "Sign in to host publicly." :
          response.status===409 ? "You already have an open seat. Wait a minute and try again." : "Could not list this game.");
        status.textContent = "Public seat open. Keep this page open while waiting for a player.";
        timer = setTimeout(renew,25000);
      } catch { if (!stopped) finish(s,"Could not renew the public seat."); }
    }
    renew();
  }
  $("hint").after(root);
  let incoming, transport, valid, continuing;
  function readInvite() {
    const params = new URLSearchParams(location.hash.slice(1));
    incoming = params.get("peer");
    transport = peerMode(incoming);
    valid = !!transport && incoming.split(".")[1] === id;
    continuing = valid && params.get("resume") === "1";
  }
  function forgetInvite() {
    const url = new URL(location.href);
    const params = new URLSearchParams(url.hash.slice(1));
    if (!params.has("peer") || params.get("peer") !== incoming) return;
    params.delete("peer");
    params.delete("resume");
    url.hash = params.toString();
    history.replaceState(history.state,"",url);
    readInvite();
  }
  if (splitPads.has(id)) {
    for (const key of $("keys").querySelectorAll("button[data-key]")) {
      key.classList.add(Object.hasOwn(second,key.dataset.key) ? "pair-first" : "pair-second");
    }
  }
  let active, saved;
  function idle(reason) {
    directory.hidden = valid || !hasRelay();
    delete document.body.dataset.paired;
    delete root.dataset.live;
    root.removeAttribute("data-busy");
    dismiss.hidden = incoming === null;
    join.hidden = !valid;
    join.textContent = transport==="local" ? "Join in this tab" : transport==="relay" ? "Join via Relay" : "Join via Iroh β";
    help.textContent = continuing ? "This guest seat starts from the host’s shared round. Your personal game returns when you leave."
      : "Start a fresh game. Your personal game returns when you leave. Share the invite with one trusted friend. Unused invites expire in five minutes.";
    local.hidden = remote.hidden = valid;
    relay.hidden = valid || !hasRelay();
    resume.hidden = !saved || valid;
    resumeRelay.hidden = !hasRelay();
    if (saved) resumeHint.textContent = "Continue the last shared round with a fresh invite. This shares the round’s moves and clock with your next guest. Reloading or starting another shared round clears it.";
    row.hidden = leave.hidden = true;
    invite.value = "";
    summary.textContent = hasRelay() ? "Play with a friend · Public games" : "Play with a friend";
    status.textContent = reason;
    help.hidden = explain.hidden = false;
  }
  function showInvite() {
    if (active) return;
    readInvite();
    idle(continuing ? "Join to replay the host’s moves and continue their round." :
      valid ? "Join to start a new table with the host." : incoming !== null ? "Invalid invite or wrong game." : "");
    if (incoming !== null) {
      root.open = true;
      // Keep joining explicit while making the invitation visible above the fold.
      $("surface").before(root);
    }
  }
  showInvite();
  window.addEventListener("hashchange",showInvite);

  function finish(s,reason) {
    if (!s || active !== s) return;
    active = null;
    s.withdraw?.();
    clearTimeout(s.timeout);
    s.link?.close();
    if (s.undo && !s.guest && s.round) {
      saved = {...s.round,stamp:stamp(s.app)};
      root.open = true;
    } else if (s.undo && !s.guest) {
      reason += " The round exceeded the resume limit.";
    }
    s.undo?.();
    // A same-game link may have arrived while the previous table was active.
    // Offer the new invitation only after leaving, without auto-joining.
    if (new URLSearchParams(location.hash.slice(1)).get("peer") !== incoming) showInvite();
    else idle(reason);
    if (s.undo) paint();
  }
  function send(s,message) {
    if (active===s && !s.link.send(message)) finish(s,"Connection interrupted. Start a fresh game.");
  }
  function invalid(s) {
    finish(s,"The games fell out of sync. Reload both pages and start a new table.");
  }
  function roundResult(s) {
    // The game lists its own seat labels in order (X/O, A/B, rose/teal…).
    // A full board can be a draw even when the winner field is empty.
    if (!s.turn) return "";
    const result = s.app.records().app_result;
    if (result?.result_kind !== "match" || !Array.isArray(result.players) || result.players.length !== 2) return "";
    if (result.outcome === "draw") return "Draw.";
    if (!result.players.includes(result.outcome)) return "";
    return result.outcome === result.players[s.seat-1] ? "You won!" : "Your friend won.";
  }
  function render(s) {
    paint();
    s.turn = turn(id,s.app,s.turn);
    const result = roundResult(s);
    if (result !== s.result) {
      // Keep the resume notice or the history-limit warning during play.
      // The score is authoritative even when a finished round was restored.
      if (result) status.textContent = (s.resuming ? "Round restored · " : "") + result +
        (s.guest ? " The host can restart for a rematch." : " Tap Restart for a rematch.");
      else if (s.result) status.textContent = s.notice;
      s.result = result;
    }
    const desc = result ? result : splitPads.has(id) ? (s.guest ? "Use the B controls or WASD." : "Use the A controls.") :
      reserved.has(id) ? "Your seat is reserved." :
      s.turn ? (s.turn === s.seat ? "Your turn." : "Friend’s turn.") : "Shared controls.";
    const caption = "P"+s.seat+" · "+s.friend+" · "+desc;
    if (summary.textContent !== caption) summary.textContent = caption;
  }
  function reset(s,seed) {
    s.app.reset(seed);
    s.turn = 1;
    if (reserved.has(id)) {
      s.app.update(1,"p");
      s.app.update(2,"p");
    }
  }
  function mount(s) {
    if (busy()) return finish(s,"A save is busy. Finish loading and start a new table.");
    if (s.guest) forgetInvite();
    saved = null;
    s.undo = swap(s.app,s.seat);
    clearTimeout(s.timeout);
    row.hidden = help.hidden = explain.hidden = true;
    invite.value = "";
    root.dataset.live = "true";
    document.body.dataset.paired = s.guest ? "guest" : "host";
    const modeLabel = s.mode === "iroh" ? "Iroh relay" : s.mode === "relay" ? "Launchpad relay" : "Two tabs";
    s.notice = (s.resuming ? "Round restored · " : "") + modeLabel +
      (s.guest ? " · Host controls the clock and restarts." : " · You control the clock and restarts.");
    status.textContent = s.notice;
    render(s);
  }
  function keyOK(key,seat) {
    if (id==="backgammon" && typeof key==="string" && key.length<=120 &&
        /^\{"type":"pointer","event":"release","button":"primary","is_click":true,"x":(?:[0-9]|[1-3][0-9]|4[0-7]),"y":[124]\}$/.test(key)) return true;
    if (typeof key !== "string" || key.length > 30) return false;
    if (splitPads.has(id) && (seat===1 ? !Object.hasOwn(second,key) : !Object.values(second).includes(key))) return false;
    if (!game) return extra.get(id).test(key);
    if (id==="loomdeep" && /^(?:[FMBGSPCJH?NOVD]{12}|slot (?:[0-9]|1[01]))$/.test(key)) return true;
    if (id==="glass-orchard" && /^(?:[1-9]|1[0-2])[xz](?:[0-9]|1[0-9]|2[0-4])$/.test(key)) return true;
    return game.keys.some(([k])=>k===key);
  }
  function apply(s,seat,act) {
    if (!act || ![1,2].includes(seat)) return false;
    if (act.keys) {
      if ((s.turn && s.turn!==seat) || !Array.isArray(act.keys) || !act.keys.length || act.keys.length>32 ||
          !act.keys.every(k=>keyOK(k,seat))) return false;
      // Tile clicks send a short movement path. An action that could
      // yield the turn is always a single separate command.
      if (act.keys.length>1 && !act.keys.every(k=>/^[wasd]$/.test(k))) return false;
      for (const k of act.keys) s.app.update(seat,k);
    } else if (seat===1 && Number.isInteger(act.seed) && act.seed>=0 && act.seed<=4294967295) {
      reset(s,act.seed);
    } else if (seat===1 && Number.isInteger(act.ms) && parseTickIntervals(s.app.wants()).includes(act.ms)) {
      s.now += act.ms;
      s.app.sendHostEvent({cap:"time.tick",interval:act.ms,now:s.now});
    } else return false;
    return true;
  }
  // A host may re-invite after any disconnect. Only the current round's
  // accepted commands are replayable. Never serialize or import guest memory.
  const maxFrames = 1024, maxHistory = 12 * 1024;
  function newRound(s,seed) {
    s.round = {seed,now:s.now,moves:[]};
    s.size = 0;
  }
  function record(s,seat,act) {
    if (act.seed !== undefined) {
      status.textContent = s.notice;
      return newRound(s,act.seed);
    }
    if (!s.round) return;
    const move = [seat,act.keys ?? act.ms];
    // Allowed commands are ASCII. Reserve space in the 16 KiB transport
    // frame for the sequence metadata and final state check.
    s.size += JSON.stringify(move).length + 1;
    if (s.size > maxHistory || s.round.moves.length >= maxFrames) {
      s.round = null;
      status.textContent = "This round is too long to resume. You can keep playing. A restart enables resume again.";
      return;
    }
    s.round.moves.push(move);
  }
  function replay(s,round) {
    if (!Number.isInteger(round?.seed) || round.seed < 0 || round.seed > 4294967295 ||
        !Number.isSafeInteger(round.now) || round.now < 0 || !Array.isArray(round.moves) ||
        round.moves.length > maxFrames || JSON.stringify(round.moves).length > maxHistory+1) return false;
    s.now = round.now;
    reset(s,round.seed);
    s.turn = turn(id,s.app,s.turn);
    for (const move of round.moves) {
      if (!Array.isArray(move) || move.length!==2) return false;
      const [seat,payload] = move;
      if (!apply(s,seat,Array.isArray(payload) ? {keys:payload} : {ms:payload})) return false;
      s.turn = turn(id,s.app,s.turn);
    }
    return stamp(s.app) === round.stamp;
  }
  function order(s,seat,act) {
    if (s.result && act.keys) return;
    if (!apply(s,seat,act)) return;
    record(s,seat,act);
    send(s,{t:"frame",seq:++s.seq,seat,act,stamp:stamp(s.app)});
    if (active===s) render(s);
  }
  function receive(s,msg) {
    if (active!==s) return;
    if (msg.t==="hello" && !s.friend && msg.v===String(version)) {
      s.friend = nickname(msg.name) || "Friend";
      if (!s.guest) {
        if (s.resuming) {
          if (msg.resume!==1 || !replay(s,saved)) return invalid(s);
          s.round = {seed:saved.seed,now:saved.now,moves:[...saved.moves]};
          s.size = JSON.stringify(saved.moves).length - 1;
          send(s,{t:"replay",round:saved});
        } else {
          const seed = random();
          reset(s,seed);
          newRound(s,seed);
          mount(s);
          if (active===s) send(s,{t:"start",seed,stamp:stamp(s.app)});
        }
      }
    } else if (s.guest && s.friend && !s.undo && !s.resuming && msg.t==="start" && Number.isInteger(msg.seed) &&
        msg.seed>=0 && msg.seed<=4294967295) {
      reset(s,msg.seed);
      if (stamp(s.app)!==msg.stamp) return invalid(s);
      mount(s);
    } else if (s.guest && s.friend && s.resuming && !s.undo && msg.t==="replay") {
      if (!replay(s,msg.round)) return invalid(s);
      mount(s);
      send(s,{t:"restored",stamp:msg.round.stamp});
    } else if (!s.guest && s.round && s.resuming && !s.undo && msg.t==="restored" && msg.stamp===stamp(s.app)) {
      mount(s);
    } else if (s.undo && !s.guest && msg.t==="input") {
      order(s,2,{keys:msg.keys});
    } else if (s.undo && s.guest && msg.t==="frame" && msg.seq===++s.seq &&
        apply(s,msg.seat,msg.act) && stamp(s.app)===msg.stamp) render(s);
    else invalid(s);
  }
  async function start(mode,code,resuming=false,listed=false) {
    if (active || busy()) return;
    const s = {mode,resuming,guest:!!code,seat:code?2:1,seq:0,now:0};
    clearRooms();
    directory.hidden = true;
    active = s;
    resume.hidden = dismiss.hidden = local.hidden = remote.hidden = relay.hidden = join.hidden = true;
    leave.hidden = false;
    copy.textContent = "Copy invite";
    status.textContent = mode==="iroh" ? "Connecting to an Iroh relay…" :
      mode==="relay" ? "Opening a Launchpad relay…" : "Opening a local table…";
    root.dataset.busy = "true";
    try {
      s.app = await instantiate();
      if (active!==s) return;
      s.link=peerLink({
        game:id,mode,listed,invite:code,
        onInvite(value) {
          if (active!==s) return;
          if (listed) return advertise(s,value);
          const url=new URL(location.pathname,location.origin);
          url.searchParams.set("app",id);
          url.hash="peer="+value+(resuming?"&resume=1":"");
          invite.value=url.href;
          row.hidden=false;
          status.textContent=mode==="local" ? "Open this link in another tab of this browser." : "Send this link to a friend. Keep this page open.";
        },
        onOpen() {
          if (active!==s) return;
          s.withdraw?.();
          s.timeout=setTimeout(()=>invalid(s),15000);
          send(s,{t:"hello",v:String(version),name:listed ? "Guest" : nickname(name?.()),resume:resuming ? 1 : undefined});
        },
        onMessage(message) {
          try { receive(s,message); } catch { invalid(s); }
        },
        onClose(reason) {
          let note = reason;
          if (mode === "iroh" && !s.undo && hasRelay() && note && !note.includes("left")) {
            note += ' You can try "Host Relay" instead.';
          }
          finish(s, note);
        },
      });
    } catch { finish(s,"Unable to start a shared game."); }
  }
  local.onclick=()=>start("local");
  remote.onclick=()=>start("iroh");
  relay.onclick=()=>start("relay");
  join.onclick=()=>start(transport,incoming,continuing);
  dismiss.onclick=()=>{ forgetInvite(); idle("Invite dismissed."); };
  resumeLocal.onclick=()=>start("local",null,true);
  resumeIroh.onclick=()=>start("iroh",null,true);
  resumeRelay.onclick=()=>start("relay",null,true);
  discard.onclick=()=>{ saved=null; idle("Shared round forgotten."); };
  leave.onclick=()=>finish(active,"You left the table.");
  window.addEventListener("pagehide",()=>{ if (active) finish(active,"You left the table."); });
  return {
    get guest() { return !!(active?.undo && active.guest); },
    get live() { return !!active?.undo; },
    input(text) {
      const s=active;
      if (!s?.undo) return false;
      if (s.result || (s.turn && s.turn!==s.seat)) return true;
      const keys = (Array.isArray(text) ? text : [text]).map(k=>{
        if (typeof k !== "string") return "";
        if (game && id==="loomdeep" && /^[FMBGSPCJH?NOVD]{12}$/i.test(k)) return k.toUpperCase();
        if (game) k = gameKey(k) || k;
        if (splitPads.has(id) && s.guest && Object.hasOwn(second,k)) k = second[k];
        return k;
      });
      if (!keys.every(k=>keyOK(k,s.seat))) return true;
      if (s.guest) send(s,{t:"input",keys});
      else order(s,1,{keys});
      return true;
    },
    tick(ms) {
      if (!active?.undo) return false;
      if (!active.guest) order(active,1,{ms});
      return true;
    },
    restart() {
      if (!active?.undo) return false;
      if (!active.guest) order(active,1,{seed:random()});
      return true;
    },
  };
}
