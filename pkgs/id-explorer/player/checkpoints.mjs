// Midway includes compact replay strings, JSON models and pipe-delimited
// worlds. Only the game can decide whether a position round-trips.
import { maxBytes, stageCopy } from "./saves.mjs";

export const slots = ["A", "B", "C"];
const validSeed = seed => typeof seed === "string" && /^\d{1,16}$/.test(seed);
const key = (meta, slot) => "id-midway/v2/"+meta.id+"/"+meta.version+"/"+slot;
const encoder = new TextEncoder();

function check(text) {
  if (typeof text !== "string" || !text || text === "{}" ||
      text.length > maxBytes || encoder.encode(text).length > maxBytes)
    throw new Error("Invalid checkpoint");
}

// One storage write keeps the original deal and the position together.
// A failed write leaves the prior durable value intact and the new one
// available here until navigation, including in file:// browsers.
export function checkpoints(meta, storage) {
  const memory = new Map();
  const legacy = "id-midway/v1/"+meta.id;
  function get(name) {
    try { return storage().getItem(name); } catch { return null; }
  }
  function exists(slot) {
    return memory.has(slot) || get(key(meta,slot)) !== null ||
      (slot === "A" && get(legacy) !== null);
  }
  async function save(slot, state, seed, instantiate, order) {
    check(state);
    if (seed != null && !validSeed(seed)) throw new Error("Invalid deal");
    const text = JSON.stringify({state, seed, order});
    check(text);
    await stageCopy(state,instantiate);
    try {
      storage().setItem(key(meta,slot),text);
      memory.delete(slot);
      return true;
    } catch {
      memory.set(slot,text);
      return false;
    }
  }
  async function load(slot, instantiate) {
    const text = memory.get(slot) ?? get(key(meta,slot));
    let state, seed, order;
    if (text !== null) {
      check(text);
      ({state, seed, order} = JSON.parse(text));
    } else if (slot === "A") {
      // Older releases kept an optional sidecar. Never borrow a seed
      // from another position, even if the current page has a seed.
      state = get(legacy);
      try {
        const info = JSON.parse(get(legacy+"/deal"));
        if (info?.save === state && validSeed(info.seed)) seed = info.seed;
      } catch {}
    }
    check(state);
    if (seed != null && !validSeed(seed)) throw new Error("Invalid deal");
    return {app:await stageCopy(state,instantiate),seed,order};
  }
  function forget(slot) {
    // Remove legacy A before the new value, so it cannot unexpectedly
    // reappear after a reload. Do not touch the other slots or open game.
    const disk = storage();
    if (slot === "A") {
      disk.removeItem(legacy+"/deal");
      disk.removeItem(legacy);
    }
    disk.removeItem(key(meta,slot));
    memory.delete(slot);
  }
  return {exists,save,load,forget};
}
