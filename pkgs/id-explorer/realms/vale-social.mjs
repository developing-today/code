// Ephemeral party side channel. Only an attached link can speak for its
// seat. Nothing here changes a save, a command revision or a player's bag.
const prefix = "vale-social-";
const join = prefix + "join", welcome = prefix + "welcome";
const real = {
  now: () => performance.now(),
  set: (fn, ms) => setTimeout(fn, ms),
  clear: handle => clearTimeout(handle),
};
const between = (n, min, max) => Number.isInteger(n) && n >= min && n <= max;
const guestSeat = n => between(n, 2, 4);
const point = (x, y, look) => between(x, 0, 55) && between(y, 0, 39) && between(look, 0, 46655);
const token = () => Array.from(crypto.getRandomValues(new Uint8Array(12)),
  n => n.toString(16).padStart(2, "0")).join("");
const validToken = value => typeof value === "string" && /^[a-f0-9]{24}$/.test(value);
const shape = (msg, ...fields) => !!msg && typeof msg === "object" && !Array.isArray(msg) &&
  Object.keys(msg).length === fields.length && fields.every(field => Object.hasOwn(msg, field));
function sendPacket(send, packet) {
  try { return send(packet) === true; } catch { return false; }
}

// Accept general Unicode, including emoji. Render as textContent in the UI.
function message(value) {
  if (typeof value !== "string" || value.length > 360) return "";
  const text = value.trim().replace(/\s+/gu, " ");
  if (/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069\ud800-\udfff]/u.test(text) ||
      Array.from(text).length > 180) return "";
  return text;
}

// Guest commands never carry a sender. Only host notifications contain one.
function parse(msg, fromHost) {
  const fields = ["kind", "key", "seq"];
  if (fromHost) {
    if (!between(msg.seat, 1, 4)) return;
    fields.push("seat");
  }
  if (msg.kind === prefix + "move" && shape(msg, ...fields, "x", "y", "look") &&
      point(msg.x, msg.y, msg.look))
    return {kind:"move", x:msg.x, y:msg.y, look:msg.look};
  if (msg.kind === prefix + "chat" && shape(msg, ...fields, "text") &&
      msg.text && message(msg.text) === msg.text) return {kind:"chat", text:msg.text};
  if (msg.kind === prefix + "leave" && shape(msg, ...fields)) return {kind:"leave"};
}

function bucket(clock, capacity, perSecond) {
  let count = capacity, at = clock.now();
  return () => {
    const now = clock.now();
    count = Math.min(capacity, count + Math.max(0, now - at) * perSecond / 1000);
    at = now;
    if (count < 1) return false;
    count--;
    return true;
  };
}

// Latest tile wins, even when the avatar crosses several before the next
// 125ms send slot. A stationary avatar refreshes only once every 3 seconds.
function movement(clock, publish) {
  let current, timer, last = -Infinity;
  function flush() {
    if (!current) return;
    clock.clear(timer);
    last = clock.now();
    timer = clock.set(flush, 3000);
    publish(current);
  }
  return {
    move(x, y, look = 0) {
      if (!point(x, y, look)) return false;
      if (current?.x === x && current.y === y && current.look === look) return true;
      current = {kind:"move", x, y, look};
      const wait = last + 125 - clock.now();
      clock.clear(timer);
      if (wait > 0) timer = clock.set(flush, wait);
      else flush();
      return true;
    },
    flush,
    stop() {
      clock.clear(timer);
      current = null;
      last = -Infinity;
    },
  };
}

// At most three timers. Late heartbeats cannot keep a previous seat alive.
function expiry(clock, expired) {
  const timers = new Map();
  function forget(seat) {
    clock.clear(timers.get(seat));
    timers.delete(seat);
  }
  return {
    observe(event) {
      if (event.kind === "chat") return;
      const {seat} = event;
      forget(seat);
      if (event.kind === "move") timers.set(seat, clock.set(() => {
        timers.delete(seat);
        expired({kind:"leave", seat});
      }, 8000));
    },
    clear() { for (const seat of timers.keys()) forget(seat); },
  };
}

export function hostSocial({show, close, clock = real}) {
  const peers = new Map(), chat = bucket(clock, 3, 1);
  let ended = false, here = true;
  const stale = expiry(clock, broadcast);
  const steps = movement(clock, event => broadcast({...event, seat:1}));
  function drop(peer) {
    if (peers.get(peer.seat) !== peer) return;
    detach(peer.seat);
    close(peer.seat);
  }
  function broadcast(event) {
    if (ended) return;
    if (event.seat !== 1) stale.observe(event);
    if (here && (event.seat !== 1 || event.kind === "chat")) show(event);
    for (const peer of peers.values()) {
      if (!peer.active || (peer.seat === event.seat && event.kind !== "chat")) continue;
      if (!sendPacket(peer.send, {...event, kind:prefix + event.kind, key:peer.key, seq:++peer.out}))
        drop(peer);
    }
  }
  function attach(seat, send) {
    if (ended || !guestSeat(seat) || peers.has(seat) || typeof send !== "function")
      throw new Error("Choose an unoccupied guest seat.");
    peers.set(seat, {
      seat, send, key:token(), active:false, last:0, out:0,
      join:bucket(clock, 4, 2), chat:bucket(clock, 4, 1), move:bucket(clock, 16, 10),
    });
  }
  function detach(seat) {
    const peer = peers.get(seat);
    if (!peer) return;
    peers.delete(seat);
    if (peer.active) broadcast({kind:"leave", seat});
  }
  function receive(seat, msg) {
    const peer = peers.get(seat);
    if (!peer) return;
    if (msg?.kind === join) {
      if (!shape(msg, "kind", "visit") || !validToken(msg.visit)) return drop(peer);
      if (peer.join() && !sendPacket(peer.send, {kind:welcome, visit:msg.visit, key:peer.key})) drop(peer);
      return;
    }
    // Silently discard any event from a previous visit or older connection.
    if (msg?.key !== peer.key) return;
    if (!Number.isSafeInteger(msg.seq) || msg.seq < 1) return drop(peer);
    if (msg.seq <= peer.last) return;
    const event = parse(msg, false);
    if (!event) return drop(peer);
    peer.last = msg.seq;
    if (event.kind === "leave") {
      peer.active = false;
      peer.key = token();
      peer.last = peer.out = 0;
    } else {
      if (!peer[event.kind]()) return;
      peer.active = true;
    }
    broadcast({...event, seat});
  }
  return {
    attach, detach, receive,
    say(value) {
      const text = message(value);
      if (ended || !text || !chat()) return false;
      here = true;
      broadcast({kind:"chat", seat:1, text});
      return true;
    },
    move(x, y, look) {
      if (ended) return false;
      here = true;
      return steps.move(x, y, look);
    },
    leave() {
      if (!here || ended) return;
      here = false;
      steps.stop();
      broadcast({kind:"leave", seat:1});
    },
    destroy() {
      ended = true;
      steps.stop();
      stale.clear();
      peers.clear();
    },
  };
}

export function guestSocial({seat, send, show, close, clock = real}) {
  if (!guestSeat(seat)) throw new Error("A guest seat is required.");
  let visit, key, ended = false, out = 0, last = 0;
  const stale = expiry(clock, show);
  const chat = bucket(clock, 3, 1), knock = bucket(clock, 3, 1);
  const steps = movement(clock, event => {
    if (!key) request();
    else submit(event);
  });
  function reset() {
    steps.stop();
    stale.clear();
    visit = key = null;
    out = last = 0;
  }
  function fail() {
    if (!ended) {
      ended = true;
      reset();
      close();
    }
    return false;
  }
  // Neither the guest's old welcome nor a late host echo can establish
  // identity after a disconnect. The first accepted tile joins the relay.
  function request() {
    if (ended || !knock()) return;
    visit ??= token();
    if (!sendPacket(send, {kind:join, visit})) fail();
  }
  function submit(event) {
    return sendPacket(send, {...event, kind:prefix + event.kind, key, seq:++out}) || fail();
  }
  function receive(msg) {
    if (ended || !visit) return;
    if (msg?.kind === welcome) {
      if (key || msg.visit !== visit) return;
      if (!shape(msg, "kind", "visit", "key") || !validToken(msg.key)) return fail();
      key = msg.key;
      steps.flush();
      return;
    }
    if (!key || msg?.key !== key) return;
    if (!Number.isSafeInteger(msg.seq) || msg.seq < 1) return fail();
    if (msg.seq <= last) return;
    const event = parse(msg, true);
    if (!event || (msg.seat === seat && event.kind !== "chat"))
      return fail();
    last = msg.seq;
    event.seat = msg.seat;
    stale.observe(event);
    show(event);
  }
  return {
    receive,
    say(value) {
      const text = message(value);
      if (ended || !text) return false;
      if (!key) request();
      return !!key && chat() && submit({kind:"chat", text});
    },
    move(x, y, look) { return !ended && steps.move(x, y, look); },
    leave() {
      if (key && !ended) submit({kind:"leave"});
      reset();
    },
    destroy() {
      ended = true;
      reset();
    },
  };
}
