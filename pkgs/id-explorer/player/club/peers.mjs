// One friend per invitation. No endpoint startup, persistent key, discovery
// or traffic during single-player, offline use, or opening an invite link.
const gameId = /^[a-z0-9][a-z0-9-]{0,79}$/;
const hex = /^[a-f0-9]{32}$/;
const bytes = new TextEncoder();
const maxBytes = 16384;
const randomId = () => Array.from(crypto.getRandomValues(new Uint8Array(16)),
  b => b.toString(16).padStart(2,"0")).join("");

export function peerMode(code) {
  if (typeof code !== "string" || code.length > 200) return null;
  const parts = code.split(".");
  const [prefix, game, nonce, id, relay] = parts;
  if (!gameId.test(game) || !hex.test(nonce)) return null;
  if (prefix === "l1" && parts.length === 3) return "local";
  if (prefix === "c1" && parts.length === 3) return "relay";
  if (prefix === "i1" && parts.length === 5 && /^[a-f0-9]{64}$/.test(id) && /^[0-4]$/.test(relay)) return "iroh";
  return null;
}

// Public seats are not valid private links, even when copied into #peer.
export function publicSeat(code,game) {
  return typeof code === "string" && code.length <= 200 && code.startsWith("p1.") &&
    code.endsWith(".4") && code.split(".")[1] === game && peerMode("i1"+code.slice(2)) === "iroh";
}

// Envelopes on both transports use identical JSON and size bounds.
// The game-specific consumer must validate allowed moves and snapshots.
export function peerLink({game, invite, listed = false, mode = invite ? peerMode(invite) : "iroh",
  onInvite = () => {}, onOpen = () => {}, onMessage = () => {}, onClose = () => {}}) {
  let ended = false, ready = false, stop = () => {}, transmit = () => false;
  let timer;
  function close(reason = "Disconnected.") {
    if (ended) return;
    ended = true;
    clearTimeout(timer);
    stop();
    queueMicrotask(() => onClose(reason));
  }
  function deadline(ms,reason) {
    clearTimeout(timer);
    timer = setTimeout(() => close(reason),ms);
  }
  function offer(code) {
    if (ended) return;
    deadline(300000,"The unused invite expired. Create a new one.");
    onInvite(code);
  }
  function connected() {
    if (ended || ready) return;
    ready = true;
    clearTimeout(timer);
    onOpen();
  }
  function receive(line) {
    if (!ready || ended || typeof line !== "string" || line.length > maxBytes || bytes.encode(line).length > maxBytes) return;
    let value;
    try { value = JSON.parse(line); } catch { return; }
    if (value && typeof value === "object" && !Array.isArray(value)) onMessage(value);
  }
  function send(value) {
    if (!ready || ended || !value || typeof value !== "object" || Array.isArray(value)) return false;
    let line;
    try { line = JSON.stringify(value); } catch { return false; }
    return typeof line === "string" && line.length <= maxBytes && bytes.encode(line).length <= maxBytes && transmit(line);
  }

  // Same-browser mode uses an explicit second tab. Never silently switch
  // modes or expose an Iroh invitation to a shared browser channel.
  function local() {
    const code = invite || "l1."+game+"."+randomId();
    const bus = new BroadcastChannel("id/game/"+code);
    const me = randomId();
    let other;
    const post = (kind,data,to = other) => bus.postMessage({kind,from:me,to,data});
    const pulse = setInterval(() => { if (ready) post("pulse"); },8000);
    stop = () => {
      clearInterval(pulse);
      if (other) post("bye");
      bus.close();
    };
    transmit = line => { post("data",line); return true; };
    bus.onmessage = ({data:msg}) => {
      if (ended || !msg || !hex.test(msg.from) || msg.from === me) return;
      if (msg.kind === "hello" && !invite) {
        if (other) return post("busy",null,msg.from);
        other = msg.from;
        post("welcome");
      } else if (msg.to !== me) return;
      else if (msg.kind === "busy" && invite && !other) return close("That table already has two players.");
      else if (msg.kind === "welcome" && invite && !other) other = msg.from;
      else if (!other || msg.from !== other) return;
      if (msg.kind === "bye") return close("The other tab left.");
      connected();
      if (ended) return;
      deadline(75000, "The other tab stopped responding.");
      if (msg.kind === "data") receive(msg.data);
    };
    if (invite) {
      deadline(7000,"No host in this browser. Use the same browser profile or an Iroh invite.");
      post("hello");
    } else offer(code);
  }

  function internet() {
    deadline(45000,"Iroh could not reach the relay or host. Try a fresh invite.");
    // Only the dedicated module worker can connect to the relay hosts.
    // Its path is fixed by the app, never supplied by the invitation.
    const worker = new Worker(new URL("./iroh-worker.mjs?v=public1",import.meta.url),{type:"module"});
    let pending = 0, started = false;
    stop = () => {
      worker.postMessage({type:"close"});
      setTimeout(() => worker.terminate(),1000);
    };
    worker.onerror = () => close("Could not start the Iroh worker. Try another browser or a local tab.");
    worker.onmessage = ({data}) => {
      if (ended) return;
      switch (data.type) {
        // Top-level await in the WASM loader yields the worker's event
        // loop. An earlier post can arrive before its listener exists.
        case "ready":
          if (started) break;
          started = true;
          worker.postMessage({type:"start",game,listed,invite:invite || null,nonce:invite ? invite.split(".")[2] : randomId()});
          break;
        case "invite": offer(data.code); break;
        case "open": connected(); break;
        case "data": receive(data.line); break;
        case "sent": pending--; break;
        case "close": close(data.reason); break;
      }
    };
    transmit = line => {
      if (pending >= 64) {
        close("The connection fell behind. Create a new invite to resync.");
        return false;
      }
      pending++;
      worker.postMessage({type:"data",line});
      return true;
    };
  }

  function relay() {
    if (typeof WebSocket !== "function" || !/^https?:$/.test(globalThis.location?.protocol || "")) {
      return close("Cloudflare relay requires an online Launchpad session.");
    }
    const code = invite || "c1."+game+"."+randomId();
    const room = code.split(".")[2];
    const wsUrl = (location.protocol === "https:" ? "wss://" : "ws://") + location.host + "/try/pair/ws?room=" + room;
    let ws, pulse;
    const stopSocket = () => {
      clearInterval(pulse);
      pulse = undefined;
      try { ws?.close(1000); } catch { /* already closed */ }
    };
    stop = stopSocket;
    deadline(invite ? 15000 : 45000, invite ? "Could not join that relay table. Ask for a fresh invite." : "Relay unavailable. Try again.");
    try { ws = new WebSocket(wsUrl); } catch { return close("Could not connect to Launchpad relay."); }
    ws.onmessage = ({data}) => {
      if (ended || typeof data !== "string" || data.length > 24_576) return;
      let msg;
      try { msg = JSON.parse(data); } catch { return; }
      if (msg?.type === "seat") {
        if (!invite && msg.seat === 1) offer(code);
        else if (!invite) close("Relay room busy. Try again.");
        else if (msg.seat === 1) deadline(15000, "No host found for that relay invite. Create a new one.");
      } else if (msg?.type === "open") {
        connected();
        pulse = setInterval(() => {
          if (!ended && ready && ws.readyState === 1) {
            try { ws.send('{"type":"ping"}'); } catch { /* close handles failure */ }
          }
        }, 8000);
      } else if (msg?.type === "data") receive(msg.line);
      else if (msg?.type === "peer_left") close("The other player left.");
    };
    ws.onerror = () => close("Launchpad relay connection failed.");
    ws.onclose = () => close("The relay connection ended.");
    transmit = line => {
      if (!ws || ws.readyState !== 1) return false;
      try { ws.send(JSON.stringify({type:"data",line})); return true; }
      catch { return false; }
    };
  }

  queueMicrotask(() => {
    if (ended) return;
    if (typeof game !== "string" || !gameId.test(game) || !["local","iroh","relay"].includes(mode) ||
        (listed ? mode !== "iroh" || (invite && !publicSeat(invite,game)) :
          invite && (peerMode(invite) !== mode || invite.split(".")[1] !== game))) {
      return close("Invalid invite or wrong game.");
    }
    try {
      if (mode === "local") local();
      else if (mode === "relay") relay();
      else internet();
    } catch {
      close("This browser could not start multiplayer.");
    }
  });
  return {send, close:() => close()};
}
