// Pure browser `IDSKY001` save codec and IndexedDB helper for `engine.mjs`;
// invokes no Wasm guest ABI exports (see `../../roc-web-wasm/ABI.md` for ABI v1).
import { WIDTH, HEIGHT, MAX_BIRDS, MAX_FLOCKS, validateConfig } from "./engine.mjs";

// IDSKY001 | CRC32 of the remaining bytes | padded JSON length | JSON | (x,y,vx,vy)*.
// All numbers outside the JSON are little-endian. The payload has four
// Float32 values per bird and no history, rendering caches or transient input.
const signature = "IDSKY001";
const header = 16;
const maxMetadata = 128 * 1024;
export const MAX_BYTES = header + maxMetadata + MAX_BIRDS * 16;
const little = new Uint8Array(new Uint16Array([1]).buffer)[0] === 1;
const crcTable = Uint32Array.from({ length: 256 }, (_, i) => {
  for (let j = 0; j < 8; j++) i = (i >>> 1) ^ ((i & 1) ? 0xedb88320 : 0);
  return i;
});

function checksum(buffer) {
  const bytes = new Uint8Array(buffer);
  let crc = -1;
  for (let i = 12; i < bytes.length; i++) crc = (crc >>> 8) ^ crcTable[(crc ^ bytes[i]) & 255];
  return ~crc >>> 0;
}

function check(ok) {
  if (!ok) throw new Error("This flight save is damaged or incomplete.");
}

const isTick = n => Number.isSafeInteger(n) && n >= 0 && n < Number.MAX_SAFE_INTEGER;
const point = ({ x, y }) => ({ x, y });

// Always rebuild the public shape. Imported fields never become host options.
function metadata(world) {
  check(Array.isArray(world?.flocks) && world.flocks.length > 0 && world.flocks.length <= MAX_FLOCKS);
  const { selected, rate, trails, guides, tick } = world;
  check(Number.isInteger(selected) && selected >= 0 && selected < world.flocks.length);
  check([0.25, 0.5, 1, 2].includes(rate) && typeof trails === "boolean" && typeof guides === "boolean" && isTick(tick));
  let total = 0;
  const flocks = world.flocks.map(f => {
    check(isTick(f?.tick));
    try { validateConfig(f.config); }
    catch { throw new Error("The flight contains invalid flock settings."); }
    const { name, color, count, seed, start, spread, centers, mode, speed,
      pull, alignment, cohesion, separation, radius } = f.config;
    total += count;
    check(total <= MAX_BIRDS && Number.isInteger(f.target) && f.target >= 0 && f.target < centers.length);
    return { tick: f.tick, target: f.target, config: {
      name, color, count, seed, start: point(start), spread, centers: centers.map(point),
      mode, speed, pull, alignment, cohesion, separation, radius,
    } };
  });
  return { flocks, selected, rate, trails, guides, tick };
}

function checkBirds(data, count) {
  check(data instanceof Float32Array && data.length === count * 4);
  for (let i = 0; i < data.length; i += 4) {
    check(data[i] >= 0 && data[i] <= WIDTH && data[i + 1] >= 0 && data[i + 1] <= HEIGHT &&
      Math.abs(data[i + 2]) <= 1000 && Math.abs(data[i + 3]) <= 1000);
  }
}

export function encode(world) {
  const meta = metadata(world);
  const json = new TextEncoder().encode(JSON.stringify(meta));
  const padded = (json.length + 3) & ~3;
  check(padded <= maxMetadata);
  let offset = header + padded;
  const size = meta.flocks.reduce((n, f) => n + f.config.count * 16, offset);
  const buffer = new ArrayBuffer(size);
  const view = new DataView(buffer);
  const bytes = new Uint8Array(buffer);
  bytes.set(new TextEncoder().encode(signature));
  view.setUint32(12, padded, true);
  bytes.set(json, header);
  bytes.fill(32, header + json.length, offset);
  for (const { data, config } of world.flocks) {
    checkBirds(data, config.count);
    if (little) new Float32Array(buffer, offset, data.length).set(data);
    else for (let i = 0; i < data.length; i++) view.setFloat32(offset + i * 4, data[i], true);
    offset += data.byteLength;
  }
  view.setUint32(8, checksum(buffer), true);
  return buffer;
}

export function decode(buffer) {
  check(buffer instanceof ArrayBuffer && buffer.byteLength >= header && buffer.byteLength <= MAX_BYTES);
  const magic = new TextDecoder().decode(new Uint8Array(buffer, 0, 8));
  if (magic === "IDFLOCK1") throw new Error("This is a recording. Open it in the recording viewer.");
  if (magic !== signature) throw new Error("Choose a supported flight save.");
  const view = new DataView(buffer);
  const n = view.getUint32(12, true);
  check(n <= maxMetadata && n % 4 === 0 && header + n <= buffer.byteLength);
  check(view.getUint32(8, true) === checksum(buffer));
  let parsed;
  try {
    parsed = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(new Uint8Array(buffer, header, n)));
  } catch { throw new Error("The flight settings could not be read."); }
  const world = metadata(parsed);
  let offset = header + n;
  check(world.flocks.reduce((sum, f) => sum + 16 * f.config.count, offset) === buffer.byteLength);
  for (const f of world.flocks) {
    const count = f.config.count;
    // Each buffer belongs to one flock so it can be transferred independently.
    if (little) f.data = new Float32Array(buffer.slice(offset, offset + 16 * count));
    else {
      f.data = new Float32Array(4 * count);
      for (let i = 0; i < f.data.length; i++) f.data[i] = view.getFloat32(offset + 4 * i, true);
    }
    checkBirds(f.data, count);
    offset += f.data.byteLength;
  }
  return world;
}

function storageError(error) {
  return new Error(error?.name === "QuotaExceededError"
    ? "Device storage is full. Export a file or remove an older save."
    : "Local saves are unavailable. Export a file to keep this flight.");
}

// A request can succeed while the transaction still fails at commit time.
function transaction(mode, action) {
  return new Promise((resolve, reject) => {
    let open, blocked = false;
    try { open = indexedDB.open("id-flight-simulator"+(globalThis.idSaveSuffix||""), 1); }
    catch (error) { reject(storageError(error)); return; }
    open.onerror = () => reject(storageError(open.error));
    open.onblocked = () => {
      blocked = true;
      reject(new Error("Close the other simulator tabs, then try again."));
    };
    open.onupgradeneeded = () => {
      const store = open.result.createObjectStore("flights", { keyPath: "name" });
      store.createIndex("updated", "updated");
    };
    open.onsuccess = () => {
      const db = open.result;
      try {
        if (blocked) return;
        const tx = db.transaction("flights", mode);
        let result;
        tx.oncomplete = () => resolve(result);
        tx.onabort = () => reject(storageError(tx.error));
        action(tx.objectStore("flights"), value => { result = value; });
      } catch (error) { reject(storageError(error)); }
      finally { db.close(); } // close waits for active transactions
    };
  });
}

export async function putSave(name, buffer) {
  if (typeof name !== "string" || !name.trim() || name.length > 128) throw new Error("Use a save name of 1–128 characters.");
  check(buffer instanceof ArrayBuffer && buffer.byteLength >= header && buffer.byteLength <= MAX_BYTES);
  await transaction("readwrite", store => store.put({ name, buffer, updated: Date.now() }));
  globalThis.idSaveChanged?.("flight",name);
}

export async function getSave(name) {
  return transaction("readonly", (store, set) => {
    const request = store.get(name);
    request.onsuccess = () => set(request.result?.buffer ?? null);
  });
}

export async function listSaves() {
  return transaction("readonly", (store, set) => {
    // A key cursor avoids cloning megabytes of bird data just to list a slot.
    const request = store.index("updated").openKeyCursor(null, "prev");
    const names = [];
    request.onsuccess = () => {
      const cursor = request.result;
      if (!cursor) return set(names);
      names.push({ name: cursor.primaryKey, updated: cursor.key });
      cursor.continue();
    };
  });
}

export async function deleteSave(name) {
  await transaction("readwrite", store => store.delete(name));
  globalThis.idSaveChanged?.("flight",name,true);
}
