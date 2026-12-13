// Private worlds run the same compiled Roc guest as the public service.
// Each transport is bound to ONE invited seat by the host. Requests carry
// an order, never a clock, owner, arbitrary saved state or address.
const sizes = [4, 16, 64, 256, 512];
const plans = ["FMFMBJMGFMPJ", "FMMGPJMF?FBJ", "FMVMBJMGFMPJ", "MFSMSJFGMFPJ"];
const acceptable = /^(pledge|guild [0-8]|crest ([0-9]|[1-5]\d|6[0-3])|signal [0-4]|[FMBGSPCJH?NOVD]{12}|go (0|[1-9]\d{0,3}) (0|[1-9]\d{0,3})|(aid|link) (0|[1-9]\d{0,2}))$/;
const order = value => typeof value === "string" && value.length <= 16 && acceptable.test(value);
const validSeat = n => Number.isInteger(n) && n >= 2 && n <= 4;
const validSeq = n => Number.isSafeInteger(n) && n >= 0;
const limit = 163840;
const slice = 8192;

// A replay checksum detects a different guest or divergent state. Iroh
// handles transport integrity. This is not a signature or an identity.
function check(text) {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 16777619);
  return h >>> 0;
}

export function populate(game, count) {
  if (!sizes.includes(count)) throw new Error("Choose a supported hall count.");
  // Link targets must already exist. Reserve halls 1–4 for the party.
  for (let id = 1; id <= count; id++) game.update(id, "join");
  for (let id = 5; id <= count; id++) {
    game.update(id, plans[id % plans.length]);
    game.update(id, "guild " + (1 + Math.floor((id - 5) / 4) % 8));
    game.update(id, "crest " + (id * 13 % 64));
    game.update(id, "link " + (id % 2 ? id + 1 : id - 1));
  }
  if (game.records().sites.length !== count) throw new Error("Update the realm module before hosting.");
}

// The same day and roster choose the same travelling crews on every peer.
// Bounded work even at 512 halls. Unselected crews keep executing Roc jobs.
function advance(game, days) {
  const state = game.records();
  const crews = state.sites.length - 4;
  for (let t = state.day; t < state.day + days; t++) {
    for (let i = 0; i < Math.min(8, crews); i++) {
      const offset = t * 8 + i;
      const id = 5 + offset % crews;
      const leg = Math.floor(offset / crews);
      const caravan = Math.floor((id - 5) / 4);
      const x = (state.world * 173 + caravan * 619 + leg * 317 + id % 2 * 80) % 4096;
      const y = (state.world * 263 + caravan * 337 + leg * 173 + (id % 4 < 2 ? 0 : 80)) % 4096;
      game.update(id, "go " + x + " " + y);
      if (id % 4 === 1) game.update(id, "signal " + (1 + leg % 4));
      else game.update(id, "pledge");
    }
    game.update(0, "day");
  }
}

export function restore(game, world, text) {
  if (typeof text !== "string" || text.length > limit || !text.startsWith("LR2|" + world + "|") ||
      !/^[0-9A-Z?.,:|]+$/.test(text)) throw new Error("Invalid private checkpoint.");
  game.restore(text);
  const view = game.records();
  if (game.snapshot() !== text || view.world !== world || !sizes.includes(view.sites.length))
    throw new Error("Incompatible private checkpoint.");
}

function apply(game, seat, action) {
  if (seat === 0 && [1,12].includes(action)) advance(game, action);
  else if ((seat === 1 || validSeat(seat)) && order(action)) game.update(seat, action);
  else throw new Error("Invalid party action.");
}

export function hostWorld(game, changed, presence = () => {}) {
  let seq = 0;
  const links = new Map(), synced = new Set();
  let snapshot = game.snapshot();
  const send = (link, data) => {
    if (!link.send(data)) link.close();
  };
  // Presence is ephemeral. It must never advance the simulation, invalidate
  // an order or change a saved checkpoint.
  function roster() {
    const online = [1, ...synced].sort();
    for (const id of synced) send(links.get(id), {kind:"roster", online});
    presence(online);
  }
  function publish(seat, action) {
    apply(game, seat, action);
    const next = game.snapshot();
    if (snapshot === next) return false;
    snapshot = next;
    const event = {kind:"event", seq:++seq, seat, action, check:check(next)};
    for (const other of links.values()) send(other, event);
    changed(snapshot, seq, seat, action);
    return true;
  }
  return {
    next(days) { return publish(0, days); },
    play(action) { return publish(1, action); },
    attach(seat, link) {
      if (!validSeat(seat) || links.has(seat)) throw new Error("Choose an empty seat.");
      links.set(seat, link);
      const header = {kind:"begin", seat, seq, length:snapshot.length, check:check(snapshot)};
      send(link, header);
      for (let start = 0; start < snapshot.length; start += slice)
        send(link, {kind:"part", start, text:snapshot.slice(start,start+slice)});
      let last = 0, windowStart = performance.now(), count = 0;
      return {
        receive(msg) {
          if (links.get(seat) !== link) return;
          // A connected socket alone does not mean the friend can play.
          // Compare to the original transfer even if the host advanced.
          if (!synced.has(seat)) {
            if (msg?.kind !== "ready" || msg.seq !== header.seq || msg.check !== header.check)
              return link.close();
            synced.add(seat);
            roster();
            return;
          }
          if (msg?.kind !== "order" || !order(msg.action) || msg.number !== last + 1 ||
              !validSeq(msg.seq) || Object.keys(msg).length !== 4) return link.close();
          last++;
          const now = performance.now();
          if (now - windowStart >= 60000) {
            windowStart = now;
            count = 0;
          }
          if (++count > 30) return link.close();
          if (msg.seq !== seq) return send(link, {kind:"stale"});
          if (!publish(seat, msg.action)) send(link, {kind:"unchanged"});
        },
        detach() {
          if (links.get(seat) !== link) return;
          links.delete(seat);
          if (synced.delete(seat)) roster();
        },
      };
    },
  };
}

export function joinWorld(game, world, link, changed, refused, presence = () => {}) {
  let seat, seq, pending, header, number = 0, text = "";
  function accept(msg) {
    if (seq == null) {
      if (!header) {
        if (msg?.kind !== "begin" || !validSeat(msg.seat) || !validSeq(msg.seq) ||
            !Number.isInteger(msg.length) || msg.length < 1 || msg.length > limit) return false;
        header = msg;
        return true;
      }
      if (msg?.kind !== "part" || typeof msg.text !== "string" ||
          msg.start !== text.length || msg.text.length !== Math.min(slice, header.length - text.length)) return false;
      text += msg.text;
      if (text.length < header.length) return true;
      if (check(text) !== header.check) return false;
      restore(game, world, text);
      text = "";
      seat = header.seat;
      seq = header.seq;
      if (!link.send({kind:"ready", seq, check:header.check})) return false;
      changed(seat, seq);
      return true;
    }
    if (msg?.kind === "roster") {
      const online = msg.online;
      if (!Array.isArray(online) || online.length > 4 || online[0] !== 1 || !online.includes(seat) ||
          !online.slice(1).every(validSeat) || new Set(online).size !== online.length) return false;
      presence(online);
      return true;
    }
    if (msg?.kind === "unchanged" || msg?.kind === "stale") {
      if (!pending) return false;
      pending = null;
      refused(msg.kind);
      return true;
    }
    if (msg?.kind !== "event" || msg.seq !== seq + 1 ||
        (msg.seat === seat && (!pending || msg.action !== pending))) return false;
    apply(game, msg.seat, msg.action);
    if (check(game.snapshot()) !== msg.check) return false;
    seq++;
    if (msg.seat === seat) pending = null;
    changed(seat, seq, msg.seat, msg.action);
    return true;
  }
  return {
    play(action) {
      if (!seat || pending || !order(action)) return false;
      pending = action;
      return link.send({kind:"order", seq, action, number:++number});
    },
    receive(msg) {
      try { if (accept(msg)) return; } catch { /* Incompatible checkpoint or event. */ }
      link.close();
    },
  };
}
