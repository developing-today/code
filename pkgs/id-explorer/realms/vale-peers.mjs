// The existing LR2 connection assigns the seat. Vale shares that connection,
// not the realm clock, save, commands or replay log. Only the host runs rules.
import * as vale from "./vale-rules.mjs";

const utf8 = new TextEncoder();
const limit = 96 * 1024;
const chunk = 4096;
const number = n => Number.isSafeInteger(n) && n >= 0;
const seatOK = n => Number.isInteger(n) && n >= 2 && n <= 4;
const command = cmd => typeof cmd === "string" && /^[ -~]{1,80}$/.test(cmd);
const validView = (view, world, me) => number(view?.rev) && view.world === world && view.me === me;
const stale = "The town changed. Check the new stock and try again.";

// A JSON string can contain quotes, backslashes and multibyte characters.
// Splitting the *serialized projection* keeps a page under 16 KiB even
// after peerLink JSON-escapes it. Parse only after rejoining all pages.
function encode(view, message, error) {
  const data = JSON.stringify(view);
  if (utf8.encode(data).length > limit) throw new Error("Town view too large.");
  const note = JSON.stringify(String(message ?? "").slice(0, 256));
  return '{"view":' + data + ',"message":' + note + ',"error":' + error + '}';
}

export function hostVale(world, saved, {save, show, close}, rules = vale) {
  let state = saved ?? rules.createVale(world);
  if (!rules.validateVale(state, world, 4)) throw new Error("Invalid saved expedition town.");
  let opened = false;
  const peers = new Map();
  function drop(peer) {
    if (peers.get(peer.seat) !== peer) return;
    peers.delete(peer.seat);
    close(peer.seat);
  }

  // A slow phone gets at most one view in flight. More changes coalesce
  // into the newest view, retaining the player's own command result.
  function deliver(peer, reply = 0, message = "", error = false) {
    if (!peer.opened) return;
    if (peer.inFlight) {
      if (reply || !peer.waiting) peer.waiting = {reply, message, error};
      return;
    }
    try {
      const view = rules.projectVale(state, peer.seat);
      if (!validView(view, world, peer.seat)) return drop(peer);
      const raw = encode(view, message, error);
      const seq = ++peer.seq;
      peer.inFlight = true;
      for (let start = 0; start < raw.length; start += chunk) {
        if (!peer.send({kind:"vale-view", seq, reply, start, size:raw.length,
          text:raw.slice(start, start + chunk)})) return drop(peer);
      }
    } catch { drop(peer); }
  }

  function issue(seat, cmd, rev, reply) {
    const current = rules.projectVale(state, seat);
    function refuse(message) {
      if (seat === 1) show(current, message, true, false);
      else deliver(peers.get(seat), reply, message, true);
    }
    if (seat !== 1 && rev !== current.rev) return refuse(stale);
    let result;
    try {
      result = rules.actVale(state, seat, cmd);
    } catch (err) {
      return refuse(err.message || "That action isn't available.");
    }
    try {
      if (!rules.validateVale(result.state, world, 4)) throw new Error("Invalid result.");
      // Save before announcing success. A failed trade cannot change
      // either backpack in memory while the saved market says otherwise.
      save(result.state);
    } catch {
      return refuse("The host could not save the town. Nothing changed.");
    }
    state = result.state;
    for (const peer of peers.values()) {
      if (peer.seat === seat) deliver(peer, reply, result.message);
      else deliver(peer);
    }
    if (opened) show(rules.projectVale(state, 1), seat === 1 ? result.message : "", false, false);
  }

  return {
    open() {
      opened = true;
      show(rules.projectVale(state, 1), "", false, false);
      return true;
    },
    play(cmd) {
      if (!opened || !command(cmd)) return false;
      issue(1, cmd);
      return true;
    },
    attach(seat, send) {
      if (!seatOK(seat) || peers.has(seat) || typeof send !== "function")
        throw new Error("Choose a free guest seat.");
      peers.set(seat, {seat, send, opened:false, seq:0, last:0, since:performance.now(), count:0});
    },
    detach(seat) { peers.delete(seat); },
    receive(seat, msg) {
      const peer = peers.get(seat);
      if (!peer) return;
      if (msg?.kind === "vale-ack") {
        if (!peer.inFlight || msg.seq !== peer.seq || Object.keys(msg).length !== 2) return drop(peer);
        peer.inFlight = false;
        peer.ready = true;
        const next = peer.waiting;
        peer.waiting = null;
        if (next) deliver(peer, next.reply, next.message, next.error);
        return;
      }
      if (!number(msg?.id) || msg.id !== peer.last + 1 || peer.waiting?.reply) return drop(peer);
      const now = performance.now();
      if (now - peer.since >= 60000) {
        peer.since = now;
        peer.count = 0;
      }
      if (++peer.count > 180) return drop(peer);
      peer.last = msg.id;
      if (msg.kind === "vale-open" && Object.keys(msg).length === 2) {
        peer.opened = true;
        deliver(peer, msg.id);
      } else if (peer.ready && msg.kind === "vale-play" && Object.keys(msg).length === 4 &&
                 number(msg.rev) && command(msg.cmd)) {
        issue(seat, msg.cmd, msg.rev, msg.id);
      } else drop(peer);
    },
  };
}

export function guestVale({world, seat, send, show, close}) {
  let seq = 0, last = 0, pending = 0, ended = false, view, frame;
  function stop() {
    if (!ended) {
      ended = true;
      frame = null;
      close();
    }
    return false;
  }
  function request(msg) {
    if (ended || pending) return false;
    pending = ++last;
    return send({...msg, id:pending}) || stop();
  }
  function receive(msg) {
    if (ended) return;
    if (msg?.kind !== "vale-view" || msg.seq !== seq + 1 ||
        (!view && !pending) || (!view && !msg.reply) ||
        (msg.reply !== 0 && msg.reply !== pending) ||
        !number(msg.size) || !msg.size || msg.size > limit + 2048 ||
        typeof msg.text !== "string") return stop();
    frame ??= {size:msg.size, reply:msg.reply, text:""};
    if (frame.size !== msg.size || frame.reply !== msg.reply || msg.start !== frame.text.length ||
        msg.text.length !== Math.min(chunk, frame.size - msg.start)) return stop();
    frame.text += msg.text;
    if (frame.text.length < frame.size) return;
    let body;
    try { body = JSON.parse(frame.text); } catch { return stop(); }
    const next = body?.view;
    if (!seatOK(next?.me) || !number(next.world) || next.world < 1 || next.world > 64 ||
        !validView(next, world ?? next.world, seat ?? next.me) || (view && next.rev < view.rev) ||
        typeof body.message !== "string" || body.message.length > 256 || typeof body.error !== "boolean" ||
        utf8.encode(JSON.stringify(next)).length > limit) return stop();
    world ??= next.world;
    seat ??= next.me;
    if (frame.reply) pending = 0;
    view = next;
    frame = null;
    seq++;
    // A broadcast may arrive ahead of our response. Update the world
    // without releasing another action until our result arrives.
    show(view, body.message, body.error, !!pending);
    if (!send({kind:"vale-ack", seq})) stop();
  }
  return {
    open() { return request({kind:"vale-open"}); },
    play(cmd) {
      if (!view || !command(cmd)) return false;
      return request({kind:"vale-play", rev:view.rev, cmd});
    },
    receive,
  };
}
