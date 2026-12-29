// No DOM, transport or system clock. Both browser and Durable Object own
// exactly one WebWasmApp (`../ABI.md` / `../../roc-world/ABI.md`), driving
// it through participant-0 `update`, `records`, and `snapshot` calls. A
// player's only authority is a 5-bit control mask (0..31).
const uint = (n, max) => Number.isInteger(n) && n >= 0 && n <= max;
export function newer(previous, incoming) {
  if (!uint(incoming,65535)) return false;
  if (previous === null) return true;
  const gap = (incoming - previous) & 65535;
  return gap > 0 && gap < 32768;
}
export function validInput(p) {
  return p !== null && typeof p === "object" && !Array.isArray(p) &&
    p.t === "input" && p.v === 1 && uint(p.mask,31) && uint(p.n,65535) &&
    typeof p.again === "boolean" && Object.keys(p).length === 5;
}
export const finished = state => state.phase === "won" || state.phase === "lost";

// Tokenized time in thousandths of a tick, matching live.Frame. Discard
// entire past-due ticks on suspension, never the fraction of the next tick.
export class Stepper {
  constructor(hz = 25, budget = 5) {
    if (!uint(hz,1000) || !hz || !uint(budget,100) || !budget) throw new RangeError("Invalid cadence");
    this.hz = hz;
    this.budget = budget;
    this.dropped = 0;
    this.reset(null);
  }
  reset(now) {
    if (now === null || now === undefined) {
      this.last = null;
    } else {
      const floor = Math.floor(now);
      this.last = Number.isSafeInteger(floor) && floor >= 0 ? floor : null;
    }
    this.carry = 0;
  }
  advance(now) {
    now = Math.floor(now);
    if (!Number.isSafeInteger(now) || now < 0 || now < this.last) return 0;
    if (this.last === null) { this.reset(now); return 0; }
    const elapsed = now - this.last;
    this.last = now;
    const units = (elapsed % 1000) * this.hz + this.carry;
    const due = Math.floor(elapsed / 1000) * this.hz + Math.floor(units / 1000);
    this.carry = units % 1000;
    this.dropped += Math.max(0, due - this.budget);
    return Math.min(this.budget, due);
  }
}

// Record only accepted guest calls, after the host has sampled the controls.
// No socket messages, account data or executable code enter the replay.
// A digest catches damaged files. Anyone can generate a new digest. It
// neither authenticates the pilots nor proves the clock, votes or ordering.
export const replayBytes = 512 * 1024;
const replayLimit = 4096, stride = 64, maxCheck = 2048;
const hashPattern = /^[0-9a-f]{64}$/;
const utf8 = new TextEncoder();
export async function replayDigest(data) {
  const bytes = typeof data === "string" ? utf8.encode(data) : data;
  const hash = await crypto.subtle.digest("SHA-256",bytes);
  return Array.from(new Uint8Array(hash),v=>v.toString(16).padStart(2,"0")).join("");
}
const checkpoint = (index,command) => index % stride === 0 || command === "restart";
const validSnapshot = s => typeof s === "string" && s.length > 0 && s.length <= maxCheck;

class Recording {
  constructor(app,build,hz) {
    if (typeof build !== "string" || !hashPattern.test(build)) throw new Error("Missing replay build");
    this.data = {format:"id.live.v1",build,hz,actions:[],checks:[]};
    this.size = 0;
    this.check(app);
  }
  get full() { return !this.data; }
  check(app) {
    // Losing a recording must never stop a run.
    try {
      const value = app.snapshot();
      if (!validSnapshot(value)) { this.data = null; return; }
      this.size += utf8.encode(JSON.stringify(value)).length + 1;
      if (this.size > replayBytes / 2) { this.data = null; return; }
      this.data.checks.push(value);
    } catch { this.data = null; }
  }
  push(app,command) {
    if (this.full) return;
    const {actions} = this.data;
    if (actions.length >= replayLimit) { this.data = null; return; }
    actions.push(command);
    if (checkpoint(actions.length,command)) this.check(app);
  }
  async export(app) {
    if (!this.data?.actions.length) throw new Error("No complete recording");
    const end = app.snapshot();
    if (!validSnapshot(end)) throw new Error("Missing final checkpoint");
    // Freeze the exact cut before yielding to another simulation tick.
    const content = JSON.stringify({...this.data,end});
    const sha256 = await replayDigest(content);
    const text = '{"sha256":"' + sha256 + '","run":' + content + '}';
    if (utf8.encode(text).length > replayBytes) throw new Error("Replay too large");
    return text;
  }
}

// The caller supplies the pinned guest factory and its actual Wasm digest.
// Never restore the file's snapshots. Compare them against a new simulation.
export async function verifyLiveReplay(text,build,createGuest,hz=25) {
  const invalid = () => { throw new Error("Invalid or incomplete replay"); };
  if (typeof text !== "string" || text.length > replayBytes || utf8.encode(text).length > replayBytes) invalid();
  let file;
  try { file = JSON.parse(text); } catch { invalid(); }
  const run = file?.run;
  if (run?.format !== "id.live.v1" || typeof file.sha256 !== "string" || !hashPattern.test(file.sha256) ||
      typeof run.build !== "string" || !hashPattern.test(run.build) || !uint(run.hz,1000) || !run.hz ||
      !Array.isArray(run.actions) || !run.actions.length || run.actions.length > replayLimit ||
      !Array.isArray(run.checks) || run.checks.length > 2*run.actions.length+1 ||
      !run.checks.every(validSnapshot) || !validSnapshot(run.end)) invalid();
  if (run.build !== build || run.hz !== hz) throw new Error("This replay needs its original game build and clock");
  let count = 1;
  for (const [i,command] of run.actions.entries()) {
    if (typeof command !== "string" || !/^(?:restart|frame (?:[0-9]|[12][0-9]|3[0-2]) (?:[0-9]|[12][0-9]|3[0-2]) [1-5])$/.test(command) ||
        command.startsWith("frame 32 32 ")) invalid();
    if (checkpoint(i+1,command)) count++;
    if (command==="restart") count++;
  }
  // Refuse extra fields, duplicate keys and ambiguous encodings as well as
  // a missing or reordered command. Only serialize the validated shape.
  const {format,actions,checks,end} = run;
  const data = {format,build,hz,actions,checks,end};
  if (checks.length !== count || JSON.stringify({sha256:file.sha256,run:data}) !== text ||
      await replayDigest(JSON.stringify(data)) !== file.sha256) invalid();
  const app = await createGuest();
  let c = 0, rounds = 1;
  function compare(expected,index) {
    if (app.snapshot() !== expected) throw new Error("State diverged at update " + index);
  }
  compare(checks[c++],0);
  for (const [i,command] of actions.entries()) {
    if ((command === "restart") !== finished(app.records())) invalid();
    if (command === "restart") { compare(checks[c++],i); rounds++; }
    app.update(0,command);
    if (checkpoint(i+1,command)) compare(checks[c++],i+1);
    if ((i+1) % stride === 0) await new Promise(resolve=>setTimeout(resolve,0));
  }
  compare(end,actions.length);
  return {updates:actions.length,rounds,state:app.records()};
}

export class LiveSession {
  constructor(app, {waitFor = 1, hz = 25, timeout = 400, recordBuild} = {}) {
    if (![1,2].includes(waitFor) || !uint(timeout,10000) || !timeout) throw new RangeError("Invalid session options");
    this.app = app;
    this.clock = new Stepper(hz);
    this.timeout = timeout;
    this.waitFor = waitFor;
    this.players = new Map();
    this.n = 0;
    this.round = 1;
    this.elapsed = 0;
    this.state = app.records();
    this.started = false;
    if (recordBuild) this.recording = new Recording(app,recordBuild,hz);
  }
  apply(command) {
    if (command==="restart" && this.recording?.data) this.recording.check(this.app);
    this.app.update(0,command);
    this.recording?.push(this.app,command);
  }
  async replay() {
    if (!this.recording) throw new Error("No recording for this session");
    return this.recording.export(this.app);
  }
  join(seat, now) {
    if ((seat !== 1 && seat !== 2) || this.players.has(seat)) return false;
    this.players.set(seat,{mask:0, tap:0, n:null, at:now, again:false});
    if (!this.started && this.players.size >= this.waitFor) {
      this.started = true;
      this.clock.reset(now);
    }
    return true;
  }
  leave(seat) { this.players.delete(seat); }
  input(seat, packet, now) {
    const player = this.players.get(seat);
    if (!player || !validInput(packet) || !newer(player.n,packet.n)) return false;
    player.tap |= (packet.mask & ~player.mask & 16);
    player.mask = packet.mask;
    player.n = packet.n;
    player.at = now;
    if (finished(this.state) && packet.again) player.again = true;
    return true;
  }
  advance(now) {
    if (!this.started || !this.players.size) return false;
    if (finished(this.state)) {
      if (![...this.players.values()].every(p => p.again)) return false;
      this.apply("restart");
      for (const p of this.players.values()) { p.mask = p.tap = 0; p.again = false; }
      this.clock.reset(now);
      this.elapsed = 0;
      this.round++;
    } else {
      const ticks = this.clock.advance(now);
      if (!ticks) return false;
      const samples = [1,2].map(seat => {
        const p = this.players.get(seat);
        if (!p) return [32,32];
        if (now - p.at >= this.timeout) p.mask = p.tap = 0;
        const down = p.mask | p.tap;
        p.tap = 0;
        return [down,p.mask];
      });
      // Consume a between-tick tap only on the first tick of a late batch.
      const step = (i,n) => this.apply("frame "+samples[0][i]+" "+samples[1][i]+" "+n);
      if (ticks > 1 && samples.some(([a,b]) => a !== b)) {
        step(0,1);
        if (!finished(this.app.records())) step(1,ticks-1);
      } else step(0,ticks);
      this.elapsed += ticks;
    }
    this.state = this.app.records();
    if (!this.state) throw new Error("Invalid live records");
    return true;
  }
  frame() {
    const n = this.n;
    this.n = (n + 1) & 65535;
    const members = [...this.players.keys()].reduce((m,s) => m | s,0);
    const votes = [...this.players.entries()].reduce((m,[s,p]) => p.again ? m | s : m,0);
    return {v:1,t:"frame",n,round:this.round,at:Math.floor(this.elapsed*1000/this.clock.hz),
      members,votes,waiting:!this.started,state:this.state};
  }
}

// Retain only the last two samples. Never extrapolate a collision or blend
// across rounds. The view owns these clones, the simulator owns its records.
export class Timeline {
  push(frame, now) {
    if (!Number.isFinite(now)) return false;
    if (!newer(this.latest?.n ?? null,frame.n)) return false;
    const old = this.latest;
    this.previous = (old && old.round === frame.round && frame.at > old.at &&
      frame.at-old.at <= 200 && old.state.phase === frame.state.phase) ? old : null;
    this.latest = frame;
    this.received = now;
    return true;
  }
  read(now) {
    if (!this.latest) return null;
    const {state,at} = this.latest;
    if (!this.previous || !Number.isFinite(now) || !Number.isFinite(this.received)) return state;
    const span = at - this.previous.at;
    if (!Number.isFinite(span) || span <= 0) return state;
    const a = Math.max(0, (now - this.received) / span);
    if (!Number.isFinite(a) || a >= 1) return state;
    const before = this.previous.state;
    const blend = (p,q) => !p || p.active !== q.active ? q :
      {...q,x:p.x + (q.x-p.x)*a,y:p.y + (q.y-p.y)*a};
    const prior = new Map(before.items.map(item=>[item.id,item]));
    return {...state,pilots:state.pilots.map((p,i)=>blend(before.pilots[i],p)),
      items:state.items.map(item=>blend(prior.get(item.id),item))};
  }
}

// ============================================================================
// Canonical id.run/v1 Universal Run Logger, Verifier, Adapters & Export Codecs
// ============================================================================

export const RUN_FORMAT = "id.run/v1";
export const RUN_EXPORT_FORMAT = "id.run.export/v1";
export const RUN_PACK_FORMAT = "id.run-pack/v1";
export const RUN_MAX_FRAMES = 32768;
export const RUN_MAX_BYTES = 16 * 1024 * 1024;
export const RUN_MAX_FRAME_BYTES = 1024 * 1024;
export const RUN_CHECKPOINT_STRIDE = 64;
export const RUN_FRAME_KINDS = Object.freeze([
  "start",
  "pause",
  "resume",
  "restart",
  "input",
  "tick",
  "setting",
  "host_event",
  "checkpoint",
  "end",
]);

const RUN_MODES = new Set(["play", "next_tick"]);
const U64_MAX = (1n << 64n) - 1n;

const SHA256_K = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);

const SHA256_H0 = new Uint32Array([
  0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
  0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
]);

function toByteView(data) {
  if (typeof data === "string") return utf8.encode(data);
  if (ArrayBuffer.isView(data)) {
    return new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
  }
  if (data instanceof ArrayBuffer) return new Uint8Array(data);
  throw new TypeError("Expected string or BufferSource for SHA-256");
}

/**
 * Synchronous standard FIPS 180-4 SHA-256 matching `crypto.subtle.digest("SHA-256", ...)`.
 * Zero external dependencies and safe in browsers, Node, and Cloudflare Workers.
 * @param {string | BufferSource} data
 * @returns {string}
 */
export function sha256HexSync(data) {
  const bytes = toByteView(data);
  const len = bytes.length;
  const totalLen = Math.ceil((len + 9) / 64) * 64;
  const padded = new Uint8Array(totalLen);
  padded.set(bytes, 0);
  padded[len] = 0x80;
  const bitLenHi = Math.floor(len / 0x20000000) >>> 0;
  const bitLenLo = (len << 3) >>> 0;
  const view = new DataView(padded.buffer);
  view.setUint32(totalLen - 8, bitLenHi, false);
  view.setUint32(totalLen - 4, bitLenLo, false);

  const H = new Uint32Array(SHA256_H0);
  const W = new Uint32Array(64);

  for (let offset = 0; offset < totalLen; offset += 64) {
    for (let t = 0; t < 16; t++) {
      W[t] = view.getUint32(offset + t * 4, false);
    }
    for (let t = 16; t < 64; t++) {
      const s0 = ((W[t - 15] >>> 7) | (W[t - 15] << 25)) ^ ((W[t - 15] >>> 18) | (W[t - 15] << 14)) ^ (W[t - 15] >>> 3);
      const s1 = ((W[t - 2] >>> 17) | (W[t - 2] << 15)) ^ ((W[t - 2] >>> 19) | (W[t - 2] << 13)) ^ (W[t - 2] >>> 10);
      W[t] = (W[t - 16] + s0 + W[t - 7] + s1) | 0;
    }
    let a = H[0], b = H[1], c = H[2], d = H[3];
    let e = H[4], f = H[5], g = H[6], h = H[7];
    for (let t = 0; t < 64; t++) {
      const S1 = ((e >>> 6) | (e << 26)) ^ ((e >>> 11) | (e << 21)) ^ ((e >>> 25) | (e << 7));
      const ch = (e & f) ^ (~e & g);
      const temp1 = (h + S1 + ch + SHA256_K[t] + W[t]) | 0;
      const S0 = ((a >>> 2) | (a << 30)) ^ ((a >>> 13) | (a << 19)) ^ ((a >>> 22) | (a << 10));
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const temp2 = (S0 + maj) | 0;
      h = g; g = f; f = e; e = (d + temp1) | 0;
      d = c; c = b; b = a; a = (temp1 + temp2) | 0;
    }
    H[0] = (H[0] + a) | 0;
    H[1] = (H[1] + b) | 0;
    H[2] = (H[2] + c) | 0;
    H[3] = (H[3] + d) | 0;
    H[4] = (H[4] + e) | 0;
    H[5] = (H[5] + f) | 0;
    H[6] = (H[6] + g) | 0;
    H[7] = (H[7] + h) | 0;
  }
  let hex = "";
  for (let i = 0; i < 8; i++) {
    hex += (H[i] >>> 0).toString(16).padStart(8, "0");
  }
  return hex;
}

const FORBIDDEN_JSON_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const isPlainObj = (v) =>
  v !== null && typeof v === "object" && !Array.isArray(v) && [Object.prototype, null].includes(Object.getPrototypeOf(v));

function checkRun(ok, reason) {
  if (!ok) throw new Error(reason);
}

function assertNoUnsafeKeys(root) {
  const stack = [{ v: root, depth: 0 }];
  let budget = 500000;
  while (stack.length) {
    const { v, depth } = stack.pop();
    checkRun(depth < 32 && --budget > 0, "JSON value too complex");
    if (v === null || typeof v === "boolean" || typeof v === "string") continue;
    if (typeof v === "number") {
      checkRun(Number.isFinite(v), "Expected finite JSON number");
      continue;
    }
    if (Array.isArray(v)) {
      checkRun(v.length <= budget, "Array too large");
      for (let i = 0; i < v.length; i++) {
        checkRun(Object.hasOwn(v, i) && v[i] !== undefined, "Expected dense JSON array");
        if (v[i] !== null && typeof v[i] === "object") stack.push({ v: v[i], depth: depth + 1 });
        else if (typeof v[i] === "number") checkRun(Number.isFinite(v[i]), "Expected finite JSON number");
      }
      continue;
    }
    checkRun(isPlainObj(v), "Expected plain JSON data");
    for (const k of Object.getOwnPropertyNames(v)) {
      checkRun(!FORBIDDEN_JSON_KEYS.has(k), `Forbidden JSON key "${k}"`);
      const child = v[k];
      checkRun(child !== undefined, `Expected defined JSON value for "${k}"`);
      if (child !== null && typeof child === "object") stack.push({ v: child, depth: depth + 1 });
      else if (typeof child === "number") checkRun(Number.isFinite(child), "Expected finite JSON number");
    }
  }
}

/**
 * Canonical deterministic JSON serializer matching `super/sdk.mjs`:
 * sorted keys, depth < 32, plain objects only, finite numbers only, bounded node budget.
 * @param {unknown} value
 * @returns {string}
 */
export function canonicalRunJson(value) {
  return canonicalAtDepth(value, 0);
}

function canonicalAtDepth(value, initialDepth) {
  let budget = 500000;
  function visit(v, depth) {
    checkRun(depth < 32 && --budget > 0, "JSON value too complex");
    if (v === null || typeof v === "boolean") return v;
    if (typeof v === "number") {
      checkRun(Number.isFinite(v), "Expected finite JSON number");
      return v;
    }
    if (typeof v === "string") {
      checkRun(v.length <= 1048576, "String too large");
      return v;
    }
    if (Array.isArray(v)) {
      checkRun(v.length <= budget, "Array too large");
      const arr = new Array(v.length);
      for (let i = 0; i < v.length; i++) {
        checkRun(Object.hasOwn(v, i) && v[i] !== undefined, "Expected dense JSON array");
        arr[i] = visit(v[i], depth + 1);
      }
      return arr;
    }
    checkRun(isPlainObj(v), "Expected plain JSON data");
    const out = Object.create(null);
    for (const k of Object.getOwnPropertyNames(v).sort()) {
      checkRun(!FORBIDDEN_JSON_KEYS.has(k), `Forbidden JSON key "${k}"`);
      const prop = v[k];
      checkRun(prop !== undefined, `Expected defined JSON value for "${k}"`);
      out[k] = visit(prop, depth + 1);
    }
    return out;
  }
  return JSON.stringify(visit(value, initialDepth));
}

const canonicalClone = (v) => JSON.parse(canonicalRunJson(v));

/**
 * Normalize a `u64` seed (bigint, safe non-negative integer, or decimal string) into canonical decimal string.
 * @param {number | bigint | string} seed
 * @returns {string}
 */
export function canonicalSeed(seed = 0n) {
  if (typeof seed === "bigint") {
    checkRun(seed >= 0n && seed <= U64_MAX, "Seed out of u64 range");
    return seed.toString(10);
  }
  if (typeof seed === "number") {
    checkRun(Number.isSafeInteger(seed) && seed >= 0, "Numeric seed must be a non-negative safe integer");
    return String(seed);
  }
  if (typeof seed === "string") {
    const trimmed = seed.trim();
    checkRun(/^\d{1,20}$/.test(trimmed), "String seed must be canonical u64 decimal digits");
    const n = BigInt(trimmed);
    checkRun(n <= U64_MAX, "Seed out of u64 range");
    return n.toString(10);
  }
  throw new Error("Invalid u64 seed");
}

export function hashSettingsSync(settings = {}) {
  checkRun(isPlainObj(settings), "Settings must be a plain object");
  return sha256HexSync(canonicalRunJson(settings));
}

const validIdToken = (v, max = 128) => typeof v === "string" && /^[a-zA-Z0-9][a-zA-Z0-9_.:/-]{0,127}$/.test(v) && v.length <= max;

const HEADER_ALLOWED_KEYS = new Set([
  "format",
  "runId",
  "appId",
  "appVersion",
  "buildSha256",
  "modeRoot",
  "worldId",
  "cabinetId",
  "instanceId",
  "seed",
  "settings",
  "settingsHash",
  "startedAt",
  "participants",
  "offline",
  "consent",
]);
const PARTICIPANT_ALLOWED_KEYS = new Set(["seat", "playerId", "name", "actorType", "aiMode"]);
const CONSENT_ALLOWED_KEYS = new Set(["privateArchive", "publicGraph", "replicate"]);

function normalizeParticipants(list, strict = false) {
  if (list === undefined) return [{ seat: 1, playerId: "local" }];
  checkRun(Array.isArray(list) && list.length >= 1 && list.length <= 16, "Participants must be 1..16 entries");
  const seen = new Set();
  return list.map((p) => {
    checkRun(isPlainObj(p) && Number.isInteger(p.seat) && p.seat >= 1 && p.seat <= 16, "Invalid participant seat");
    if (strict) {
      checkRun(Object.getOwnPropertyNames(p).every((k) => PARTICIPANT_ALLOWED_KEYS.has(k)), "Unexpected participant field");
    }
    checkRun(!seen.has(p.seat), "Duplicate participant seat");
    seen.add(p.seat);
    const out = { seat: p.seat };
    if (p.playerId !== undefined && p.playerId !== null) {
      checkRun(typeof p.playerId === "string" && p.playerId.length > 0 && p.playerId.length <= 128, "Invalid playerId");
      out.playerId = p.playerId;
    }
    if (p.name !== undefined && p.name !== null) out.name = String(p.name).slice(0, 64);
    if (p.actorType !== undefined) out.actorType = String(p.actorType);
    if (p.aiMode !== undefined) out.aiMode = String(p.aiMode);
    return out;
  });
}

function normalizeHeader(opts, { strict = false } = {}) {
  checkRun(isPlainObj(opts), "Run header must be an object");
  if (opts.consent !== undefined) {
    checkRun(isPlainObj(opts.consent), "Header consent must be a plain object");
    if (opts.consent.privateArchive !== undefined) {
      checkRun(typeof opts.consent.privateArchive === "boolean", "Invalid consent.privateArchive");
    }
    if (opts.consent.publicGraph !== undefined) {
      checkRun(typeof opts.consent.publicGraph === "boolean", "Invalid consent.publicGraph");
    }
    if (opts.consent.replicate !== undefined) {
      checkRun(typeof opts.consent.replicate === "boolean", "Invalid consent.replicate");
    }
  }
  if (strict) {
    checkRun(opts.runId != null && opts.startedAt != null, "Missing run identity or start time");
    checkRun(opts.format === RUN_FORMAT, "Expected id.run/v1 header");
    checkRun(Object.getOwnPropertyNames(opts).every((k) => HEADER_ALLOWED_KEYS.has(k)), "Unexpected run header field");
    if (opts.consent !== undefined) {
      checkRun(
        Object.getOwnPropertyNames(opts.consent).every((k) => CONSENT_ALLOWED_KEYS.has(k)),
        "Unexpected header consent field",
      );
    }
    if (opts.offline !== undefined) checkRun(typeof opts.offline === "boolean", "Invalid header offline flag");
  }
  const runId = opts.runId ?? (globalThis.crypto?.randomUUID ? globalThis.crypto.randomUUID() : "run-" + Math.random().toString(36).slice(2, 14));
  checkRun(validIdToken(runId, 128), "Invalid runId");
  checkRun(typeof opts.appId === "string" && /^[a-z0-9][a-z0-9_-]{0,79}$/.test(opts.appId), "Invalid appId");
  const buildSha256 = opts.buildSha256 ?? "unpinned";
  checkRun(typeof buildSha256 === "string" && buildSha256.length >= 1 && buildSha256.length <= 128, "Invalid buildSha256");
  const modeRoot = opts.modeRoot ?? "player";
  checkRun(typeof modeRoot === "string" && /^[a-z0-9_-]{1,32}$/.test(modeRoot), "Invalid modeRoot");
  const settings = canonicalClone(opts.settings ?? {});
  checkRun(isPlainObj(settings), "Settings must be a plain object");
  const settingsHash = hashSettingsSync(settings);
  if (opts.settingsHash !== undefined) {
    checkRun(opts.settingsHash === settingsHash, "settingsHash mismatch");
  }
  const startedAt = opts.startedAt ?? Date.now();
  checkRun(Number.isSafeInteger(startedAt) && startedAt >= 0, "Invalid startedAt timestamp");
  const poolExcluded = (() => {
    const raw = String(opts.appId ?? "").normalize("NFKC").toLowerCase().replace(/[\s_./\\:\-+]+/g, "-").replace(/^-+|-+$/g, "");
    const flat = raw.replace(/-/g, "");
    const ids = [
      "pool",
      "super-backroom-pool",
      "backroom-pool",
      "super-pool",
      "pool-table",
      "backroom-pool-table",
      "super-pool-table",
      "super-backroom-pool-table",
    ];
    return ids.includes(raw) || ids.some((id) => id.replace(/-/g, "") === flat);
  })();
  const privateArchive = opts.consent?.privateArchive !== false;
  const publicGraph = privateArchive && !poolExcluded && opts.consent?.publicGraph !== false;
  const header = {
    format: RUN_FORMAT,
    runId,
    appId: opts.appId,
    appVersion: String(opts.appVersion ?? "1"),
    buildSha256,
    modeRoot,
    ...(opts.worldId != null ? { worldId: String(opts.worldId) } : {}),
    ...(opts.cabinetId != null ? { cabinetId: String(opts.cabinetId) } : {}),
    ...(opts.instanceId != null ? { instanceId: String(opts.instanceId) } : {}),
    seed: canonicalSeed(opts.seed ?? 0n),
    settings,
    settingsHash,
    startedAt,
    participants: normalizeParticipants(opts.participants, strict),
    offline: Boolean(opts.offline),
    consent: {
      privateArchive,
      publicGraph,
      ...(opts.consent?.replicate !== undefined ? { replicate: opts.consent.replicate } : {}),
    },
  };
  return canonicalClone(header);
}

/**
 * Adapt either a `WebWasmApp`-shaped guest or a `super/sdk.mjs` pure JS reducer
 * into a uniform synchronous guest interface for `RunSession` & `verifyRunTranscript`.
 */
export function adaptRunGuest(target, seed = 0n, settings = {}) {
  if (!target) return null;
  if (typeof target.update === "function" && typeof target.snapshot === "function") {
    return target;
  }
  if (typeof target.init === "function" && typeof target.step === "function") {
    let curSeed = Number(BigInt.asUintN(53, BigInt(seed)));
    let curSettings = canonicalClone(settings ?? {});
    let curInput = {};
    let state = target.init(curSeed, canonicalClone(curSettings));
    return {
      _sdkObjectInput: true,
      update(_seat, text) {
        let parsed = text;
        if (typeof text === "string") {
          try { parsed = JSON.parse(text); } catch { /* keep string */ }
        }
        if (isPlainObj(parsed)) {
          if (target.validInput) checkRun(target.validInput(canonicalClone(parsed)) === true, "Invalid control");
          curInput = parsed;
        } else if (target.validInput) {
          checkRun(false, "Invalid control");
        }
      },
      sendHostEvent(ev) {
        if (ev?.cap === "time.tick") {
          if (target.finished?.(canonicalClone(state))) return;
          state = target.step(canonicalClone(state), canonicalClone(curInput), canonicalClone(curSettings));
        }
      },
      configure(nextSettings) {
        curSettings = canonicalClone(nextSettings);
        if (target.validSettings) checkRun(target.validSettings(canonicalClone(curSettings)) === true, "Invalid settings");
        if (target.configure) state = target.configure(canonicalClone(state), canonicalClone(curSettings));
      },
      reset(nextSeed) {
        curSeed = Number(BigInt.asUintN(53, BigInt(nextSeed)));
        curInput = {};
        state = target.init(curSeed, canonicalClone(curSettings));
      },
      snapshot() {
        return canonicalRunJson(state);
      },
      records() {
        return canonicalClone(state);
      },
    };
  }
  throw new TypeError("Unsupported guest shape for id.run/v1");
}

// A guest publishes outstanding requests in wants(). The host may dispatch
// only after issueEffects() has returned. No live handler is held by the
// verifier. The same request may survive several ticks before a reply.
function guestWants(guest) {
  const wants = typeof guest?.wantsRaw === "function" ? JSON.parse(guest.wantsRaw()) : guest?.wants?.();
  if (wants === undefined && typeof guest?.wants !== "function") return {};
  checkRun(isPlainObj(wants), "Invalid guest wants");
  return wants;
}

function outstanding(wants) {
  const requests = wants.requests === undefined ? [] : wants.requests;
  checkRun(Array.isArray(requests) && requests.length <= 256, "Invalid outstanding requests");
  const ids = new Set();
  for (const r of requests) {
    checkRun(isPlainObj(r) && validIdToken(r.id) && validIdToken(r.cap) && !ids.has(r.id),
      "Invalid or duplicate guest request");
    ids.add(r.id);
  }
  return requests;
}

function effectMark(op, request, tick, order) {
  return { op, stream: request.cap, id: request.id, tick, order,
    ...(op === "issue" ? { request } : {}) };
}

function resultEvent(op, id, value) {
  checkRun(["resolve", "reject", "cancel"].includes(op), "Unknown effect completion");
  return { cap: "result", id, ok: op === "resolve", value: op === "cancel" ? { cancelled: true } : value };
}

const sameJson = (a, b) => canonicalRunJson(a) === canonicalRunJson(b);

// Consume one frame before applying it. Each request must appear in guest
// order at its first host boundary, even if it will deliver much later.
// Never use recorded data to decide which capability to invoke.
class ReplayEffects {
  pending = new Map();
  alarms = new Set();
  order = 0;

  consume(frame, guest, ticks, strict, parseTickIntervals) {
    const { kind, payload } = frame;
    const mark = kind === "host_event" || kind === "checkpoint" ? payload?.effect : undefined;
    const event = kind === "host_event" ? payload?.event ?? payload : undefined;
    if (kind === "start" || kind === "restart") {
      checkRun(!payload?.bootstrap?.some(b => b?.hostEvent && (strict || b.hostEvent.cap === "result")),
        "Unmatched bootstrap event");
    }
    if (kind === "start") return;
    const wants = guestWants(guest);
    // Opt in for Wasm players only. Legacy reducers have no subscription ABI.
    // Sample before preInputs, matching the timer that triggered the host callback.
    if (parseTickIntervals && kind === "tick") {
      const active = [...new Set(parseTickIntervals(wants))].slice(0, 8);
      checkRun(active.includes(payload?.interval) && typeof guest.sendHostEvent === "function",
        "Tick interval is not subscribed");
    }
    if (parseTickIntervals && event?.cap === "time.tick") {
      throw Error("Timer events require a tick frame");
    }
    const requests = outstanding(wants);
    const current = new Map(requests.map(r => [r.id, r]));
    for (const [id, r] of this.pending) {
      checkRun(current.has(id) && sameJson(current.get(id), r), "Pending request changed or disappeared");
    }
    const next = requests.find(r => !this.pending.has(r.id));
    if (next) {
      checkRun(kind === "checkpoint" && mark && sameJson(mark, effectMark("issue", next, ticks, this.order++)),
        "Missing or mismatched effect issue");
      this.pending.set(next.id, canonicalClone(next));
    } else if (mark !== undefined || event?.cap === "result") {
      const r = this.pending.get(mark?.id);
      checkRun(kind === "host_event" && r && event?.cap === "result" && Object.hasOwn(event, "value") &&
        sameJson(mark, effectMark(mark.op, r, ticks, this.order++)) &&
        sameJson(event, resultEvent(mark.op, r.id, event.value)) && typeof guest.sendHostEvent === "function",
        "Missing or mismatched effect completion");
      this.pending.delete(r.id);
      if (event.ok && r.cap === "schedule.at") this.alarms.add(r.args?.id);
      if (event.ok && r.cap === "schedule.cancel") this.alarms.delete(r.args?.id);
    }
    if (kind === "restart") this.alarms.clear();
    if (event?.cap === "schedule") {
      checkRun(event.event === "fired" && typeof event.id === "string" && this.alarms.delete(event.id),
        "Unmatched alarm");
    } else if (strict && kind === "host_event" && !mark) {
      checkRun(validIdToken(event?.cap) && guest.wants?.().subscribe?.includes(event.cap) === true &&
        typeof guest.sendHostEvent === "function", "Unsubscribed host event");
    }
    if (kind === "tick") this.order = 0;
    if (kind === "end" || kind === "restart") checkRun(!this.pending.size, "Pending effects at run boundary");
  }
}

/**
 * Stateful deterministic full-lifecycle recorder for `id.run/v1`.
 */
export class RunSession {
  constructor(options = {}) {
    this._clock = typeof options.clock === "function" ? options.clock : () => Date.now();
    this._isOffline = typeof options.isOffline === "function"
      ? () => Boolean(options.isOffline())
      : () => Boolean(options.offline) || (typeof navigator !== "undefined" && navigator.onLine === false);
    this._maxFrames = Number.isInteger(options.maxFrames) && options.maxFrames > 0 ? options.maxFrames : RUN_MAX_FRAMES;
    this._maxBytes = Number.isInteger(options.maxBytes) && options.maxBytes > 0 ? options.maxBytes : RUN_MAX_BYTES;
    this._maxFrameBytes = Number.isInteger(options.maxFrameBytes) && options.maxFrameBytes > 0 ? options.maxFrameBytes : RUN_MAX_FRAME_BYTES;
    this._checkpointStride = Number.isInteger(options.checkpointStride) && options.checkpointStride > 0 ? options.checkpointStride : RUN_CHECKPOINT_STRIDE;
    this._overflow = options.overflow === "ring" ? "ring" : "seal";
    this._getSnapshot = typeof options.getSnapshot === "function" ? options.getSnapshot : null;
    this._getRecords = typeof options.getRecords === "function" ? options.getRecords : null;
    this._guest = options.guest ? adaptRunGuest(options.guest, options.seed ?? 0n, options.settings ?? {}) : null;

    this._explicitStartedAt = options.startedAt !== undefined;
    const initialHeader = normalizeHeader({
      ...options,
      buildSha256: options.buildSha256 ?? this._guest?.buildSha256 ?? "unpinned",
      seed: options.seed ?? this._guest?.seed ?? 0n,
      startedAt: options.startedAt ?? this._clock(),
      offline: this._isOffline(),
    });
    this._header = initialHeader;
    this._frames = [];
    this._frameByteSizes = [];
    this._headerBytes = utf8.encode(canonicalRunJson(this._header)).length;
    this._totalBytes = this._headerBytes;
    this._lastAtMs = initialHeader.startedAt;
    this._lifecycle = "awaiting_start";
    this._nextSeq = 1;
    this._updates = 0;
    this._ticks = 0;
    this._pending = new Map();
    this._effectOrder = 0;
    this._rounds = 1;
    this._currentSeed = initialHeader.seed;
    this._currentSettings = canonicalClone(initialHeader.settings);
    this._currentSettingsHash = initialHeader.settingsHash;
    this._nextTickAssisted = false;
    this._settingsChanged = false;
    this._restarted = false;
    this._offline = Boolean(initialHeader.offline);
    this._truncated = false;
    this._truncationReason = null;
    this._firstRetainedSeq = 1;
    this._droppedCount = 0;
    this._endedAt = null;
    this._finalStateHash = null;
    this._finalRecords = null;
    this._listeners = new Set();
  }

  recordsGuest(app) { return this._guest === app && this._lifecycle !== "ended"; }
  get lifecycle() { return this._lifecycle; }
  get runId() { return this._header.runId; }
  get lastAtMs() { return this._lastAtMs; }
  get nextTickAssisted() { return this._nextTickAssisted; }
  get settingsChanged() { return this._settingsChanged; }
  get restarted() { return this._restarted; }
  get offline() { return this._offline; }
  get truncated() { return this._truncated; }
  get header() {
    return canonicalClone({ ...this._header, offline: this._offline });
  }
  get frames() {
    return canonicalClone(this._frames);
  }
  get summary() {
    return {
      format: RUN_FORMAT,
      runId: this._header.runId,
      appId: this._header.appId,
      buildSha256: this._header.buildSha256,
      seed: this._currentSeed,
      initialSeed: this._header.seed,
      settingsHash: this._currentSettingsHash,
      startedAt: this._header.startedAt,
      endedAt: this._endedAt,
      lifecycle: this._lifecycle,
      frameCount: this._frames.length,
      totalBytes: this._totalBytes,
      updates: this._updates,
      ticks: this._ticks,
      rounds: this._rounds,
      nextTickAssisted: this._nextTickAssisted,
      settingsChanged: this._settingsChanged,
      restarted: this._restarted,
      offline: this._offline,
      truncated: this._truncated,
      firstRetainedSeq: this._firstRetainedSeq,
      droppedCount: this._droppedCount,
      truncationReason: this._truncationReason ?? null,
      truncationBlockedOfficial: this._truncated,
      finalStateHash: this._finalStateHash ?? null,
      records: this._finalRecords ? canonicalClone(this._finalRecords) : this._readRecords(),
    };
  }

  watch(fn) {
    this._listeners.add(fn);
    return () => this._listeners.delete(fn);
  }

  _readStateHash() {
    let snap = null;
    if (this._getSnapshot) {
      snap = this._getSnapshot();
    } else if (this._guest && typeof this._guest.snapshot === "function") {
      snap = this._guest.snapshot();
    }
    if (snap === null || snap === undefined) return undefined;
    const text = typeof snap === "string" ? snap : canonicalRunJson(snap);
    return sha256HexSync(text);
  }

  _readRecords() {
    try {
      if (this._getRecords) return canonicalClone(this._getRecords());
      if (this._guest && typeof this._guest.records === "function") {
        const rec = this._guest.records();
        return rec === null || rec === undefined ? null : canonicalClone(rec);
      }
    } catch { /* ignore readback errors */ }
    return null;
  }

  _appendFrame(kind, { mode, dtMs, nowMs, seat = 0, playerId, payload = {}, stateHash, commit, hashAfter } = {}) {
    const seq = this._nextSeq;
    const offline = this._isOffline();
    const frame = {
      seq,
      kind,
      ...(mode !== undefined ? { mode } : {}),
      dtMs,
      ...(nowMs !== undefined ? { nowMs } : {}),
      seat,
      ...(playerId !== undefined && playerId !== null ? { playerId: String(playerId) } : {}),
      offline,
      payload: canonicalClone(payload ?? {}),
      ...(stateHash !== undefined ? { stateHash } : {}),
    };
    // Validate at the depth used by {frames:[frame]} before dispatching
    // any guest input. A post-update SHA-256 is always 64 ASCII bytes.
    const reserveHash = hashAfter && (this._getSnapshot || this._guest?.snapshot);
    if (reserveHash) frame.stateHash = "0".repeat(64);
    let size = utf8.encode(canonicalAtDepth(frame, 2)).length;
    if (size > this._maxFrameBytes) {
      this._truncated = true;
      this._truncationReason = "frame_byte_limit";
      throw new Error("Run frame exceeds 1 MiB byte cap");
    }
    commit?.();
    if (reserveHash) {
      const hash = this._readStateHash();
      if (hash !== undefined) frame.stateHash = hash;
      else {
        delete frame.stateHash;
        size = utf8.encode(canonicalAtDepth(frame, 2)).length;
      }
    }
    if (offline) this._offline = true;
    if (this._overflow === "seal") {
      if (this._frames.length >= this._maxFrames || this._totalBytes + size > this._maxBytes) {
        this._truncated = true;
        this._truncationReason = this._frames.length >= this._maxFrames ? "frame_limit" : "byte_limit";
        return { accepted: false, truncated: true, reason: this._truncationReason, firstRetainedSeq: this._firstRetainedSeq };
      }
    } else {
      while (
        this._frames.length > 0 &&
        (this._frames.length >= this._maxFrames || this._totalBytes + size > this._maxBytes)
      ) {
        this._frames.shift();
        const evictedSize = this._frameByteSizes.shift();
        this._totalBytes -= evictedSize;
        this._droppedCount++;
        this._truncated = true;
        this._truncationReason = this._frames.length >= this._maxFrames ? "frame_limit" : "byte_limit";
      }
      if (this._frames.length) this._firstRetainedSeq = this._frames[0].seq;
      else this._firstRetainedSeq = seq;
    }
    this._nextSeq++;
    this._frames.push(frame);
    this._frameByteSizes.push(size);
    this._totalBytes += size;
    for (const fn of [...this._listeners]) {
      try { fn(canonicalClone(frame), this.summary); } catch { /* isolate watcher */ }
    }
    return { accepted: true, truncated: this._truncated, frame: canonicalClone(frame) };
  }

  _previewClock(nowMs) {
    const rawNow = nowMs ?? this._clock();
    checkRun(Number.isSafeInteger(rawNow) && rawNow >= 0, "Invalid clock timestamp");
    const clampedNow = Math.max(this._lastAtMs, rawNow);
    const dtMs = clampedNow - this._lastAtMs;
    return { dtMs, nowMs: clampedNow };
  }

  _advanceClock(nowMs) {
    const time = this._previewClock(nowMs);
    this._lastAtMs = time.nowMs;
    return time;
  }

  start({ paused = false, bootstrap = undefined, seat = 0, playerId = undefined, nowMs = undefined, payload = undefined } = {}) {
    checkRun(this._lifecycle === "awaiting_start", "Run already started");
    const ts = nowMs ?? this._header.startedAt;
    checkRun(Number.isSafeInteger(ts) && ts >= 0, "Invalid start timestamp");
    // A null nowMs means "use the clock", exactly like an omitted one.
    const changeStart = nowMs != null && !this._explicitStartedAt;
    if (!changeStart) checkRun(ts === this._header.startedAt, "Start frame nowMs must match header.startedAt");
    const nextHeaderBytes = changeStart
      ? utf8.encode(canonicalRunJson({ ...this._header, startedAt: ts })).length : this._headerBytes;
    const stateHash = this._readStateHash();
    const res = this._appendFrame("start", {
      commit: () => {
        this._header.startedAt = ts;
        this._totalBytes += nextHeaderBytes - this._headerBytes;
        this._headerBytes = nextHeaderBytes;
        this._lastAtMs = ts;
        this._lifecycle = paused ? "paused" : "playing";
      },
      dtMs: 0,
      nowMs: ts,
      seat,
      playerId,
      payload: {
        ...(isPlainObj(payload) ? payload : {}),
        paused: Boolean(paused),
        ...(Array.isArray(bootstrap) && bootstrap.length ? { bootstrap } : {}),
        seed: this._currentSeed,
        settings: this._currentSettings,
        settingsHash: this._currentSettingsHash,
      },
      stateHash,
    });
    return res.frame ?? null;
  }

  pause({ seat = 1, playerId = undefined, reason = undefined, nowMs = undefined } = {}) {
    checkRun(this._lifecycle === "playing", "Cannot pause unless playing");
    const { dtMs, nowMs: ts } = this._previewClock(nowMs);
    const stateHash = this._readStateHash();
    return this._appendFrame("pause", {
      commit: () => {
        this._lastAtMs = ts;
        this._lifecycle = "paused";
      },
      dtMs,
      nowMs: ts,
      seat,
      playerId,
      payload: reason ? { reason: String(reason) } : {},
      stateHash,
    }).frame ?? null;
  }

  resume({ seat = 1, playerId = undefined, reason = undefined, nowMs = undefined } = {}) {
    checkRun(this._lifecycle === "paused", "Cannot resume unless paused");
    const { dtMs, nowMs: ts } = this._previewClock(nowMs);
    const stateHash = this._readStateHash();
    return this._appendFrame("resume", {
      commit: () => {
        this._lastAtMs = ts;
        this._lifecycle = "playing";
      },
      dtMs,
      nowMs: ts,
      seat,
      playerId,
      payload: reason ? { reason: String(reason) } : {},
      stateHash,
    }).frame ?? null;
  }

  input(data, { seat = 1, playerId = undefined, actorType = undefined, aiMode = undefined, apply = true, nowMs = undefined } = {}) {
    checkRun(this._lifecycle === "playing" || this._lifecycle === "paused", "Run has not started or has ended");
    checkRun(Number.isInteger(seat) && seat >= 1 && seat <= 16, "Invalid input seat");
    const clonedData = canonicalClone(data);
    const rawNow = nowMs ?? this._clock();
    checkRun(Number.isSafeInteger(rawNow) && rawNow >= 0, "Invalid clock timestamp");
    if (nowMs != null) {
      checkRun(rawNow >= this._lastAtMs, "Non-monotonic clock timestamp");
    }
    const actorTypeStr = actorType ? String(actorType) : undefined;
    const aiModeStr = aiMode ? String(aiMode) : undefined;
    const isSdkObj = Boolean(this._guest?._sdkObjectInput);
    const isNonSdkTextObj = !isSdkObj && isPlainObj(clonedData) && !Object.hasOwn(clonedData, "__idRunRaw") && typeof clonedData.text === "string";
    const { dtMs, nowMs: ts } = this._previewClock(rawNow);
    const hasActorMeta = Boolean(actorTypeStr || aiModeStr);
    let basePayload;
    if (typeof clonedData === "string") {
      basePayload = isSdkObj ? { __idRunRaw: "string", text: clonedData } : { text: clonedData };
    } else if (isPlainObj(clonedData)) {
      basePayload = Object.hasOwn(clonedData, "__idRunRaw") || (hasActorMeta && !isNonSdkTextObj)
        ? { __idRunRaw: "object", value: { ...clonedData } }
        : { ...clonedData };
    } else {
      basePayload = { __idRunRaw: "value", value: clonedData };
    }
    if (actorTypeStr) basePayload.actorType = actorTypeStr;
    if (aiModeStr) basePayload.aiMode = aiModeStr;
    return this._appendFrame("input", {
      dtMs,
      nowMs: ts,
      seat,
      playerId,
      payload: basePayload,
      hashAfter: (this._updates + 1) % this._checkpointStride === 0,
      commit: () => {
        if (apply && this._guest) {
          if (isSdkObj) this._guest.update(seat, canonicalClone(clonedData));
          else if (typeof clonedData === "string") this._guest.update(seat, clonedData);
          else if (isNonSdkTextObj) this._guest.update(seat, clonedData.text);
          else this._guest.update(seat, canonicalClone(clonedData));
        }
        this._updates++;
        this._lastAtMs = ts;
      },
    }).frame ?? null;
  }

  tick({ interval = 16, mode = "play", now = undefined, preInputs = undefined, apply = true, seat = 0, playerId = undefined } = {}) {
    checkRun(RUN_MODES.has(mode), "Invalid tick mode: " + mode);
    if (mode === "play") {
      checkRun(this._lifecycle === "playing", "Cannot emit play tick while paused; use next_tick");
    } else {
      checkRun(this._lifecycle === "paused", "next_tick requires paused state");
    }
    checkRun(Number.isSafeInteger(interval) && interval > 0 && interval <= 3600000, "Invalid tick interval");
    const rawHostNow = now ?? this._clock();
    checkRun(Number.isSafeInteger(rawHostNow) && rawHostNow >= 0, "Invalid host tick timestamp");
    const effectiveNow = Math.max(this._lastAtMs, rawHostNow);
    const { dtMs, nowMs: ts } = this._previewClock(effectiveNow);
    return this._appendFrame("tick", {
      mode,
      dtMs,
      nowMs: ts,
      seat,
      playerId,
      payload: {
        interval,
        now: ts,
        ...(Array.isArray(preInputs) && preInputs.length ? { preInputs } : {}),
      },
      hashAfter: mode === "next_tick" || (this._updates + 1) % this._checkpointStride === 0,
      commit: () => {
        if (apply && this._guest) {
          if (Array.isArray(preInputs)) {
            for (const p of preInputs) {
              this._guest.update(p.seat ?? 1, p.text);
            }
          }
          if (typeof this._guest.sendHostEvent === "function") {
            this._guest.sendHostEvent({ cap: "time.tick", interval, now: effectiveNow });
          }
        }
        this._updates++;
        this._ticks++;
        this._effectOrder = 0;
        if (mode === "next_tick") this._nextTickAssisted = true;
        this._lastAtMs = ts;
      },
    }).frame ?? null;
  }

  nextTick(options = {}) {
    return this.tick({ ...options, mode: "next_tick" });
  }

  /**
   * Capture permitted requests before contacting any service. Dispatch
   * these handles in parallel and settle once at the actual delivery point.
   * The caller selects public-safe data. Never pass credentials, exception
   * objects, or private storage contents to the recorder. A skipped request
   * cannot be verified. Use separate sessions for separate guest instances.
   */
  issueEffects(allow) {
    checkRun(this._lifecycle === "playing" || this._lifecycle === "paused", "Run is not active");
    checkRun(typeof allow === "function" && typeof this._guest?.sendHostEvent === "function",
      "Effect capture requires a guest and explicit permission filter");
    const handles = [];
    for (const r of outstanding(guestWants(this._guest))) {
      if (this._pending.has(r.id)) {
        checkRun(sameJson(this._pending.get(r.id), r), "Pending request changed");
        continue;
      }
      if (allow(canonicalClone(r)) !== true) continue;
      const request = canonicalClone(r);
      const issue = effectMark("issue", request, this._ticks, this._effectOrder++);
      this._pending.set(request.id, request);
      this._appendFrame("checkpoint", {
        ...this._advanceClock(), payload: { effect: issue }, stateHash: this._readStateHash(),
      });
      const settle = (op, value) => {
        checkRun(this._pending.get(request.id) === request && this._lifecycle !== "ended",
          "Stale or duplicate effect completion");
        const live = outstanding(guestWants(this._guest)).find(item => item.id === request.id);
        checkRun(live && sameJson(live, request), "Pending request changed or disappeared");
        const event = canonicalClone(resultEvent(op, request.id, value));
        this._pending.delete(request.id);
        const effect = effectMark(op, request, this._ticks, this._effectOrder++);
        return this.hostEvent(event, { effect });
      };
      handles.push({
        request: canonicalClone(request),
        // False once a restart, an ending or a reply has retired this call.
        waiting: () => this._pending.get(request.id) === request && this._lifecycle !== "ended",
        resolve: value => settle("resolve", value),
        reject: error => settle("reject", error),
        cancel: () => settle("cancel"),
      });
    }
    return handles;
  }

  hostEvent(eventObj, { apply = true, seat = 0, playerId = undefined, nowMs = undefined, effect = undefined } = {}) {
    checkRun(this._lifecycle === "playing" || this._lifecycle === "paused", "Run has not started or has ended");
    checkRun(isPlainObj(eventObj), "Host event must be a plain object");
    if (apply && this._guest && typeof this._guest.sendHostEvent === "function") {
      this._guest.sendHostEvent(eventObj);
    }
    this._updates++;
    const { dtMs, nowMs: ts } = this._advanceClock(nowMs);
    const stateHash = this._updates % this._checkpointStride === 0 ? this._readStateHash() : undefined;
    return this._appendFrame("host_event", {
      dtMs,
      nowMs: ts,
      seat,
      playerId,
      payload: { event: canonicalClone(eventObj), ...(effect ? { effect } : {}) },
      stateHash,
    }).frame ?? null;
  }

  setting(nextOrDelta, { delta = undefined, merge = false, seat = 1, playerId = undefined, apply = true, nowMs = undefined } = {}) {
    checkRun(this._lifecycle === "playing" || this._lifecycle === "paused", "Run has not started or has ended");
    checkRun(isPlainObj(nextOrDelta), "Settings change must be a plain object");
    const nextSettings = merge
      ? canonicalClone({ ...this._currentSettings, ...nextOrDelta })
      : canonicalClone(nextOrDelta);
    const deltaObj = delta !== undefined ? canonicalClone(delta) : canonicalClone(nextOrDelta);
    if (apply && this._guest && typeof this._guest.configure === "function") {
      this._guest.configure(nextSettings);
    }
    this._currentSettings = nextSettings;
    this._currentSettingsHash = hashSettingsSync(nextSettings);
    this._settingsChanged = true;
    const { dtMs, nowMs: ts } = this._advanceClock(nowMs);
    const stateHash = this._readStateHash();
    return this._appendFrame("setting", {
      dtMs,
      nowMs: ts,
      seat,
      playerId,
      payload: {
        delta: deltaObj,
        settings: this._currentSettings,
        settingsHash: this._currentSettingsHash,
      },
      stateHash,
    }).frame ?? null;
  }

  restart({
    seed = undefined,
    settings = undefined,
    paused = false,
    mode = "reinit",
    text = undefined,
    bootstrap = undefined,
    trigger = "restart",
    seat = 1,
    playerId = undefined,
    apply = true,
    nowMs = undefined,
  } = {}) {
    checkRun(this._lifecycle === "playing" || this._lifecycle === "paused", "Cannot restart before start or after end");
    const nextSeed = seed !== undefined ? canonicalSeed(seed) : this._currentSeed;
    if (settings !== undefined) {
      checkRun(isPlainObj(settings), "Restart settings must be a plain object");
      this._currentSettings = canonicalClone(settings);
      this._currentSettingsHash = hashSettingsSync(this._currentSettings);
      this._settingsChanged = true;
    }
    if (apply && this._guest) {
      if (mode === "event" && typeof text === "string") {
        this._guest.update(seat, text);
      } else {
        checkRun(typeof this._guest.reset === "function", "Guest does not support reset() for reinit restart");
        this._guest.reset(BigInt(nextSeed));
        if (Array.isArray(bootstrap)) {
          for (const b of bootstrap) {
            if (b?.hostEvent && typeof this._guest.sendHostEvent === "function") this._guest.sendHostEvent(b.hostEvent);
            else if (b?.text !== undefined) this._guest.update(b.seat ?? 1, b.text);
          }
        }
      }
    }
    this._pending.clear();
    this._currentSeed = nextSeed;
    this._rounds++;
    this._restarted = true;
    this._lifecycle = paused ? "paused" : "playing";
    const { dtMs, nowMs: ts } = this._advanceClock(nowMs);
    const stateHash = this._readStateHash();
    return this._appendFrame("restart", {
      dtMs,
      nowMs: ts,
      seat,
      playerId,
      payload: {
        seed: this._currentSeed,
        mode,
        paused: Boolean(paused),
        trigger: String(trigger),
        ...(text !== undefined ? { text } : {}),
        ...(Array.isArray(bootstrap) && bootstrap.length ? { bootstrap } : {}),
        settings: this._currentSettings,
        settingsHash: this._currentSettingsHash,
      },
      stateHash,
    }).frame ?? null;
  }

  checkpoint({ seat = 0, playerId = undefined, label = undefined, nowMs = undefined } = {}) {
    checkRun(this._lifecycle === "playing" || this._lifecycle === "paused", "Cannot checkpoint before start or after end");
    const { dtMs, nowMs: ts } = this._advanceClock(nowMs);
    const stateHash = this._readStateHash();
    return this._appendFrame("checkpoint", {
      dtMs,
      nowMs: ts,
      seat,
      playerId,
      payload: label ? { label: String(label) } : {},
      stateHash,
    }).frame ?? null;
  }

  end({ reason = "finished", seat = 0, playerId = undefined, nowMs = undefined } = {}) {
    checkRun(this._lifecycle === "playing" || this._lifecycle === "paused", "Cannot end before start or after end");
    const { dtMs, nowMs: ts } = this._previewClock(nowMs);
    const records = this._readRecords();
    const stateHash = this._readStateHash();
    return this._appendFrame("end", {
      dtMs,
      nowMs: ts,
      seat,
      playerId,
      payload: {
        reason: String(reason),
        ...(records?.app_result ? { app_result: records.app_result } : {}),
      },
      stateHash,
      commit: () => {
        this._lastAtMs = ts;
        this._lifecycle = "ended";
        this._endedAt = ts;
        this._finalRecords = records;
        this._finalStateHash = stateHash ?? null;
      },
    }).frame ?? null;
  }

  exportBundle() {
    return {
      format: RUN_FORMAT,
      header: this.header,
      frames: this.frames,
      summary: this.summary,
    };
  }
}

/**
 * Validate and deterministically re-simulate an `id.run/v1` transcript from scratch.
 * Never calls `restore()` on untrusted transcript snapshot payloads!
 */
export async function verifyRunTranscript(bundle, options = {}) {
  const maxSteps = Number.isInteger(options.maxSteps) && options.maxSteps > 0 ? options.maxSteps : RUN_MAX_FRAMES;
  const maxCpuMs = typeof options.maxCpuMs === "number" && options.maxCpuMs > 0 ? options.maxCpuMs : Infinity;
  const yieldStride = Number.isInteger(options.yieldStride) && options.yieldStride > 0 ? options.yieldStride : RUN_CHECKPOINT_STRIDE;
  const fail = (status, error, extra = {}) => {
    const out = { ok: false, verified: false, status, error, ...extra };
    if (options.throwOnError) throw new Error(error);
    return out;
  };
  const diverge = (updateIdx, seq, expectedHash, actualHash) => {
    const msg = "State diverged at update " + updateIdx;
    const out = {
      ok: false,
      verified: false,
      status: "diverged",
      divergedAtUpdate: updateIdx,
      divergedAtSeq: seq,
      expectedHash,
      actualHash,
      error: msg,
    };
    if (options.throwOnDiverge || options.throwOnError) throw new Error(msg);
    return out;
  };

  let header, frames;
  try {
    checkRun(isPlainObj(bundle), "Run bundle must be an object");
    assertNoUnsafeKeys(bundle);
    if (bundle.truncated === true || bundle.summary?.truncated === true) {
      return fail("truncated", "Run transcript is truncated and cannot verify as complete");
    }
    checkRun(bundle.header?.format === RUN_FORMAT, "Expected id.run/v1 header");
    header = normalizeHeader(bundle.header, { strict: true });
    checkRun(Array.isArray(bundle.frames) && bundle.frames.length >= 1 && bundle.frames.length <= RUN_MAX_FRAMES, "Invalid frame count");
    frames = bundle.frames;
  } catch (err) {
    return fail("invalid_schema", err.message);
  }

  if (options.expectedBuildSha256 && header.buildSha256 !== options.expectedBuildSha256) {
    return fail("build_mismatch", "Build SHA-256 mismatch", {
      expectedBuildSha256: options.expectedBuildSha256,
      actualBuildSha256: header.buildSha256,
    });
  }

  const hasCreateGuest = typeof options.createGuest === "function";
  const requireCheckpoints = hasCreateGuest && options.requireCheckpoints !== false && options.allowUnhashed !== true;
  const restoredFromSnapshot = Boolean(frames[0]?.payload?.restoredFromSnapshot);

  let totalBytes = utf8.encode(canonicalRunJson(header)).length;
  let lifecycle = "awaiting_start";
  let nextTickAssisted = false;
  let settingsChanged = false;
  let restarted = false;
  let offline = Boolean(header.offline);
  let lastNowMs = null;
  let sawMissingNowMs = false;

  for (let i = 0; i < frames.length; i++) {
    const f = frames[i];
    if (!isPlainObj(f)) return fail("invalid_frame", "Frame must be an object", { seq: i + 1 });
    if (f.seq !== i + 1) return fail("seq_mismatch", "Non-contiguous frame seq", { expectedSeq: i + 1, actualSeq: f.seq });
    if (!RUN_FRAME_KINDS.includes(f.kind)) return fail("invalid_kind", "Unknown frame kind", { seq: f.seq });
    if (!Number.isSafeInteger(f.dtMs) || f.dtMs < 0) return fail("invalid_time", "Invalid frame dtMs", { seq: f.seq });
    if (i === 0 && f.dtMs !== 0) return fail("clock_mismatch", "Start frame must have dtMs === 0", { seq: f.seq });
    if (i === 0 && f.nowMs !== undefined && f.nowMs !== header.startedAt) {
      return fail("clock_mismatch", "Start frame nowMs must match header.startedAt", { seq: f.seq });
    }
    if (f.nowMs === undefined) {
      if (requireCheckpoints || lastNowMs !== null || (hasCreateGuest && f.dtMs > 0)) {
        return fail("clock_mismatch", "Frame missing nowMs timestamp", { seq: f.seq });
      }
      sawMissingNowMs = true;
    } else {
      if (sawMissingNowMs) {
        return fail("clock_mismatch", "Mixed frame nowMs presence", { seq: f.seq });
      }
      if (!Number.isSafeInteger(f.nowMs) || f.nowMs < 0 || (lastNowMs !== null && f.nowMs < lastNowMs)) {
        return fail("invalid_time", "Non-monotonic frame nowMs", { seq: f.seq });
      }
      if (i > 0 && lastNowMs !== null && f.nowMs - lastNowMs !== f.dtMs) {
        return fail("clock_mismatch", "Frame dtMs does not match nowMs delta", { seq: f.seq });
      }
      lastNowMs = f.nowMs;
    }
    if (!Number.isInteger(f.seat) || f.seat < 0 || f.seat > 16) return fail("invalid_seat", "Invalid frame seat", { seq: f.seq });
    if (typeof f.offline !== "boolean") return fail("invalid_frame", "Frame offline must be boolean", { seq: f.seq });
    if (f.offline) offline = true;
    if (f.stateHash !== undefined && !hashPattern.test(f.stateHash)) {
      return fail("invalid_hash", "Invalid frame stateHash", { seq: f.seq });
    }
    let frameSize;
    try {
      frameSize = utf8.encode(canonicalRunJson(f)).length;
    } catch (err) {
      return fail("invalid_frame", err.message, { seq: f.seq });
    }
    if (frameSize > RUN_MAX_FRAME_BYTES || totalBytes + frameSize > RUN_MAX_BYTES) {
      return fail("byte_limit", "Run transcript exceeds byte cap", { seq: f.seq });
    }
    totalBytes += frameSize;

    // Lifecycle MBT state transitions
    if (i === 0) {
      if (f.kind !== "start") return fail("invalid_lifecycle", "First frame must be start", { seq: f.seq });
      lifecycle = f.payload?.paused ? "paused" : "playing";
    } else {
      if (lifecycle === "ended") return fail("invalid_lifecycle", "Frame present after end", { seq: f.seq });
      if (f.kind === "start") return fail("invalid_lifecycle", "Duplicate start frame", { seq: f.seq });
      if (f.kind === "pause") {
        if (lifecycle !== "playing") return fail("invalid_lifecycle", "pause requires playing state", { seq: f.seq });
        lifecycle = "paused";
      } else if (f.kind === "resume") {
        if (lifecycle !== "paused") return fail("invalid_lifecycle", "resume requires paused state", { seq: f.seq });
        lifecycle = "playing";
      } else if (f.kind === "tick") {
        if (!RUN_MODES.has(f.mode)) return fail("invalid_mode", "tick frame requires mode play or next_tick", { seq: f.seq });
        if (f.mode === "play") {
          if (lifecycle !== "playing") {
            return fail("invalid_mode", "Cannot disguise next_tick as play while paused", { seq: f.seq });
          }
        } else {
          if (lifecycle !== "paused") {
            return fail("invalid_mode", "next_tick requires paused state", { seq: f.seq });
          }
          nextTickAssisted = true;
        }
        if (f.payload?.interval !== undefined && (!Number.isSafeInteger(f.payload.interval) || f.payload.interval <= 0 || f.payload.interval > 3600000)) {
          return fail("clock_mismatch", "Invalid tick payload.interval", { seq: f.seq });
        }
        if (f.payload?.now === undefined) {
          if (requireCheckpoints) {
            return fail("clock_mismatch", "Tick frame missing numeric payload.now", { seq: f.seq });
          }
        } else {
          if (typeof f.payload.now !== "number" || !Number.isFinite(f.payload.now) || !Number.isSafeInteger(f.payload.now) || f.payload.now < 0) {
            return fail("clock_mismatch", "Invalid tick payload.now", { seq: f.seq });
          }
          if (f.nowMs !== undefined && f.nowMs !== f.payload.now) {
            return fail("clock_mismatch", "Frame nowMs does not match tick payload.now", { seq: f.seq });
          }
        }
      } else if (f.kind === "host_event") {
        if (f.payload?.event?.now !== undefined) {
          if (typeof f.payload.event.now !== "number" || !Number.isFinite(f.payload.event.now) || !Number.isSafeInteger(f.payload.event.now) || f.payload.event.now < 0) {
            return fail("clock_mismatch", "Invalid host_event now", { seq: f.seq });
          }
          if (f.nowMs !== undefined && f.nowMs !== f.payload.event.now) {
            return fail("clock_mismatch", "Frame nowMs does not match host_event now", { seq: f.seq });
          }
        }
      } else if (f.kind === "setting") {
        settingsChanged = true;
        if (!isPlainObj(f.payload?.settings) || typeof f.payload?.settingsHash !== "string" || !hashPattern.test(f.payload.settingsHash)) {
          return fail("settings_hash_mismatch", "Setting frame missing valid settingsHash at frame " + f.seq, { seq: f.seq });
        }
        if (hashSettingsSync(f.payload.settings) !== f.payload.settingsHash) {
          return fail("settings_hash_mismatch", "Settings hash mismatch at frame " + f.seq, { seq: f.seq });
        }
        if (requireCheckpoints && !restoredFromSnapshot && f.stateHash === undefined && f.snapshot === undefined) {
          return fail("missing_checkpoint", "Setting frame missing stateHash checkpoint at frame " + f.seq, { seq: f.seq });
        }
      } else if (f.kind === "input") {
        if (!isPlainObj(f.payload)) {
          return fail("invalid_payload", "Input frame payload must be a plain object", { seq: f.seq });
        }
        try {
          validateRawInputPayload(f.payload);
        } catch (err) {
          return fail("invalid_payload", err.message, { seq: f.seq });
        }
      } else if (f.kind === "restart") {
        restarted = true;
        lifecycle = f.payload?.paused ? "paused" : "playing";
      } else if (f.kind === "end") {
        lifecycle = "ended";
        if (requireCheckpoints && !restoredFromSnapshot && f.stateHash === undefined && f.snapshot === undefined) {
          return fail("missing_checkpoint", "End frame must carry stateHash", { seq: f.seq });
        }
      }
    }
  }

  if (!hasCreateGuest) {
    return {
      ok: true,
      verified: false,
      replayed: false,
      status: "structure_ok",
      updates: 0,
      ticks: frames.filter((f) => f.kind === "tick").length,
      rounds: 1 + frames.filter((f) => f.kind === "restart").length,
      ended: lifecycle === "ended",
      nextTickAssisted,
      settingsChanged,
      restarted,
      offline,
    };
  }

  if (restoredFromSnapshot) {
    return {
      ok: true,
      verified: false,
      replayed: false,
      status: "restored_snapshot_continuation",
      updates: frames.filter((f) => f.kind === "input" || f.kind === "tick" || f.kind === "host_event").length,
      ticks: frames.filter((f) => f.kind === "tick").length,
      rounds: 1 + frames.filter((f) => f.kind === "restart").length,
      ended: lifecycle === "ended",
      nextTickAssisted,
      settingsChanged: true,
      restarted,
      offline,
    };
  }

  let currentSettings = canonicalClone(header.settings);
  let guest;
  try {
    guest = adaptRunGuest(await options.createGuest(BigInt(header.seed), header, bundle), BigInt(header.seed), currentSettings);
  } catch (err) {
    return fail("guest_error", err?.message || "Failed initializing guest for replay");
  }
  let updates = 0;
  let ticks = 0;
  let rounds = 1;
  let checkedCount = 0;
  let lastUpdateVerified = true;
  const effects = new ReplayEffects();
  const startedCpu = Number.isFinite(maxCpuMs) ? performance.now() : null;
  let lastSnap = null;
  let lastHash = null;

  const verifyCheckpoint = (f, updateIdx) => {
    if (f.stateHash === undefined && f.snapshot === undefined) return null;
    const rawSnap = guest.snapshot();
    lastSnap = rawSnap;
    const actualHash = sha256HexSync(typeof rawSnap === "string" ? rawSnap : canonicalRunJson(rawSnap));
    lastHash = actualHash;
    if (f.stateHash !== undefined && actualHash !== f.stateHash) {
      return diverge(updateIdx, f.seq, f.stateHash, actualHash);
    }
    if (f.snapshot !== undefined && rawSnap !== f.snapshot) {
      return diverge(updateIdx, f.seq, sha256HexSync(f.snapshot), actualHash);
    }
    checkedCount++;
    lastUpdateVerified = true;
    return null;
  };

  for (let i = 0; i < frames.length; i++) {
    const f = frames[i];
    if (updates >= maxSteps || (i > 0 && i % 16 === 0 && startedCpu !== null && performance.now() - startedCpu > maxCpuMs)) {
      return {
        ok: true,
        verified: false,
        replayed: false,
        status: "partial_budget",
        verifiedUpToSeq: i,
        updates,
        ticks,
        rounds,
        nextTickAssisted,
        settingsChanged,
        restarted,
        offline,
        reason: "step_or_cpu_budget_exceeded",
      };
    }

    try {
      effects.consume(f, guest, ticks, options.requireEffects === true, options.parseTickIntervals);
    } catch (err) {
      return fail("effect_mismatch", err.message, { seq: f.seq });
    }
    try {
      if (f.kind === "start") {
        if (Array.isArray(f.payload?.bootstrap)) {
          for (const b of f.payload.bootstrap) {
            if (b?.hostEvent) {
              if (typeof guest.sendHostEvent === "function") guest.sendHostEvent(b.hostEvent);
            } else if (b?.text !== undefined) {
              guest.update(b.seat ?? 1, b.text);
            }
          }
        }
      } else if (f.kind === "input") {
        const p = f.payload;
        if (isPlainObj(p) && p.__idRunRaw === "value" && Object.hasOwn(p, "value")) {
          guest.update(f.seat || 1, p.value);
        } else if (isPlainObj(p) && p.__idRunRaw === "string" && typeof p.text === "string") {
          guest.update(f.seat || 1, p.text);
        } else if (isPlainObj(p) && p.__idRunRaw === "object" && isPlainObj(p.value)) {
          guest.update(f.seat || 1, p.value);
        } else if (guest._sdkObjectInput) {
          guest.update(f.seat || 1, p);
        } else if (isPlainObj(p) && typeof p.text === "string") {
          guest.update(f.seat || 1, p.text);
        } else {
          guest.update(f.seat || 1, p);
        }
        updates++;
        lastUpdateVerified = false;
      } else if (f.kind === "host_event") {
        if (typeof guest.sendHostEvent === "function") guest.sendHostEvent(f.payload?.event ?? f.payload);
        updates++;
        lastUpdateVerified = false;
      } else if (f.kind === "tick") {
        if (Array.isArray(f.payload?.preInputs)) {
          for (const p of f.payload.preInputs) {
            guest.update(p.seat ?? 1, p.text);
          }
        }
        const interval = f.payload?.interval ?? 16;
        const now = f.payload?.now ?? f.nowMs ?? 0;
        if (typeof guest.sendHostEvent === "function") guest.sendHostEvent({ cap: "time.tick", interval, now });
        updates++;
        ticks++;
        lastUpdateVerified = false;
      } else if (f.kind === "setting") {
        currentSettings = canonicalClone(f.payload?.settings ?? currentSettings);
        if (typeof guest.configure === "function") guest.configure(currentSettings);
        lastUpdateVerified = false;
      } else if (f.kind === "restart") {
        rounds++;
        lastUpdateVerified = false;
        const nextSeed = canonicalSeed(f.payload?.seed ?? header.seed);
        if (f.payload?.settings) currentSettings = canonicalClone(f.payload.settings);
        if (f.payload?.mode === "event" && typeof f.payload?.text === "string") {
          guest.update(f.seat || 1, f.payload.text);
        } else if (typeof options.createGuest === "function" && f.payload?.mode !== "event") {
          guest = adaptRunGuest(
            await options.createGuest(BigInt(nextSeed), { ...header, seed: nextSeed, settings: currentSettings }, bundle),
            BigInt(nextSeed),
            currentSettings,
          );
          if (Array.isArray(f.payload?.bootstrap)) {
            for (const b of f.payload.bootstrap) {
              if (b?.hostEvent) {
                if (typeof guest.sendHostEvent === "function") guest.sendHostEvent(b.hostEvent);
              } else if (b?.text !== undefined) {
                guest.update(b.seat ?? 1, b.text);
              }
            }
          }
        } else if (typeof guest.reset === "function") {
          guest.reset(BigInt(nextSeed));
        }
      }
    } catch (err) {
      return fail("guest_error", err?.message || "Guest execution error", { seq: f.seq });
    }

    let bad;
    try {
      bad = verifyCheckpoint(f, updates);
    } catch (err) {
      return fail("guest_error", err?.message || "Guest snapshot error", { seq: f.seq });
    }
    if (bad) return bad;

    if (typeof options.onFrameVerified === "function") {
      options.onFrameVerified({ frame: f, update: updates, guest });
    }
    if ((i + 1) % yieldStride === 0 && options.yieldAsync !== false) {
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
  }

  if (effects.pending.size) return fail("effect_mismatch", "Unfinished effect calls");
  if (requireCheckpoints && updates > 0 && checkedCount === 0) {
    return fail("missing_checkpoint", "Run transcript has updates without any verified stateHash checkpoint");
  }
  if (requireCheckpoints && lifecycle !== "ended" && updates > 0 && !lastUpdateVerified) {
    return fail("missing_checkpoint", "Unended transcript has uncheckpointed updates");
  }

  let records = null;
  try {
    if (lastHash === null) {
      const rawSnap = guest.snapshot();
      lastSnap = rawSnap;
      lastHash = sha256HexSync(typeof rawSnap === "string" ? rawSnap : canonicalRunJson(rawSnap));
    }
    records = typeof guest.records === "function" ? guest.records() : null;
  } catch (err) {
    return fail("guest_error", err?.message || "Guest readback error");
  }
  if (requireCheckpoints && lifecycle !== "ended") {
    return {
      ok: true,
      verified: false,
      replayed: false,
      status: "incomplete",
      updates,
      ticks,
      rounds,
      ended: false,
      nextTickAssisted,
      settingsChanged,
      restarted,
      offline,
      finalStateHash: lastHash,
      finalSnapshot: lastSnap,
      records,
    };
  }
  return {
    ok: true,
    verified: true,
    replayed: true,
    status: "verified",
    updates,
    ticks,
    rounds,
    ended: lifecycle === "ended",
    nextTickAssisted,
    settingsChanged,
    restarted,
    offline,
    finalStateHash: lastHash,
    finalSnapshot: lastSnap,
    records,
  };
}

// ============================================================================
// Adapters: id.live.v1 <-> id.run/v1 and super/sdk.mjs v1 <-> id.run/v1
// ============================================================================

export function fromLiveV1(liveInput, meta = {}) {
  const file = typeof liveInput === "string" ? JSON.parse(liveInput) : liveInput;
  const run = file?.run ?? file;
  checkRun(run?.format === "id.live.v1", "Expected id.live.v1 replay");
  const dtMs = Math.max(1, Math.round(1000 / run.hz));
  const startedAt = meta.startedAt ?? 0;
  const header = normalizeHeader({
    runId: meta.runId ?? "live-" + run.build.slice(0, 12),
    appId: meta.appId ?? "driftline",
    buildSha256: run.build,
    modeRoot: meta.modeRoot ?? "live",
    seed: meta.seed ?? 0n,
    settings: { hz: run.hz },
    startedAt,
    participants: meta.participants ?? [{ seat: 1, playerId: "p1" }],
    offline: Boolean(meta.offline),
    consent: meta.consent,
  });
  const frames = [];
  let c = 0;
  let seq = 1;
  frames.push({
    seq: seq++,
    kind: "start",
    dtMs: 0,
    nowMs: startedAt,
    seat: 0,
    offline: header.offline,
    payload: { paused: false, seed: header.seed, settings: header.settings, settingsHash: header.settingsHash },
    stateHash: sha256HexSync(run.checks[c++]),
  });
  for (let i = 0; i < run.actions.length; i++) {
    const cmd = run.actions[i];
    const prevNowMs = startedAt + i * dtMs;
    const nowMs = startedAt + (i + 1) * dtMs;
    if (cmd === "restart") {
      const preHash = sha256HexSync(run.checks[c++]);
      frames.push({
        seq: seq++,
        kind: "checkpoint",
        dtMs: 0,
        nowMs: prevNowMs,
        seat: 0,
        offline: header.offline,
        payload: { reason: "pre_restart" },
        stateHash: preHash,
      });
      const postHash = sha256HexSync(run.checks[c++]);
      frames.push({
        seq: seq++,
        kind: "restart",
        dtMs,
        nowMs,
        seat: 0,
        offline: header.offline,
        payload: { seed: header.seed, mode: "event", text: "restart", paused: false },
        stateHash: postHash,
      });
    } else {
      const hasCheck = (i + 1) % stride === 0;
      frames.push({
        seq: seq++,
        kind: "input",
        dtMs,
        nowMs,
        seat: 1,
        offline: header.offline,
        payload: { text: cmd },
        ...(hasCheck ? { stateHash: sha256HexSync(run.checks[c++]) } : {}),
      });
    }
  }
  frames.push({
    seq: seq++,
    kind: "end",
    dtMs: 0,
    nowMs: startedAt + run.actions.length * dtMs,
    seat: 0,
    offline: header.offline,
    payload: { reason: "live_export" },
    stateHash: sha256HexSync(run.end),
  });
  return { format: RUN_FORMAT, header, frames };
}

export function toLiveV1(bundle, snapshotResolver) {
  checkRun(bundle?.header?.format === RUN_FORMAT, "Expected id.run/v1 bundle");
  const hz = bundle.header.settings?.hz;
  checkRun(Number.isInteger(hz) && hz > 0 && hz <= 1000, "id.live.v1 requires integer hz in settings");
  const actions = [];
  const checks = [];
  let end = null;
  for (const f of bundle.frames) {
    checkRun(!(f.kind === "tick" && f.mode === "next_tick"), "Cannot convert next_tick-assisted run to id.live.v1");
    checkRun(f.kind !== "setting", "Cannot convert mid-run setting change to id.live.v1");
    const snap = typeof snapshotResolver === "function" ? snapshotResolver(f) : f.snapshot;
    if (f.kind === "start") {
      if (snap !== undefined) checks.push(snap);
    } else if (f.kind === "input") {
      const cmd = f.payload?.text;
      checkRun(typeof cmd === "string", "Live input frame missing command text");
      actions.push(cmd);
      if (actions.length % stride === 0 && snap !== undefined) checks.push(snap);
    } else if (f.kind === "checkpoint" && snap !== undefined) {
      checks.push(snap);
    } else if (f.kind === "restart") {
      actions.push("restart");
      if (snap !== undefined) checks.push(snap);
    } else if (f.kind === "end") {
      end = snap ?? checks.at(-1) ?? "";
    }
  }
  return {
    format: "id.live.v1",
    build: bundle.header.buildSha256,
    hz,
    actions,
    checks,
    end,
  };
}

export function fromSuperSdkV1(sdkRecord, extra = {}) {
  checkRun(isPlainObj(sdkRecord) && isPlainObj(sdkRecord.head) && Array.isArray(sdkRecord.frames), "Invalid super/sdk record");
  const { head, frames: rawFrames } = sdkRecord;
  checkRun(head.protocol === 1 && rawFrames.length >= 1, "Unsupported super/sdk protocol");
  const header = normalizeHeader({
    runId: head.id,
    appId: head.game,
    appVersion: String(head.version ?? 1),
    buildSha256: head.build,
    modeRoot: extra.modeRoot ?? "super",
    worldId: extra.worldId,
    cabinetId: extra.cabinetId,
    instanceId: extra.instanceId,
    seed: head.seed,
    settings: head.settings ?? {},
    startedAt: head.started,
    participants: extra.participants ?? [{ seat: 1, playerId: "local" }],
    offline: rawFrames.some((f) => f.offline === true),
    consent: extra.consent,
  });
  let prevAt = 0;
  const frames = rawFrames.map((f, idx) => {
    checkRun(f.seq === idx, "Non-contiguous super/sdk seq");
    const dtMs = Math.max(0, (f.at ?? 0) - prevAt);
    prevAt = f.at ?? 0;
    const nowMs = head.started + prevAt;
    const stateHash = sha256HexSync(canonicalRunJson(f.state));
    let kind = f.type;
    let mode;
    let payload = {};
    if (f.type === "nextTick") {
      kind = "tick";
      mode = "next_tick";
      payload = { interval: extra.tickMs ?? 16, now: nowMs };
    } else if (f.type === "tick") {
      kind = "tick";
      mode = "play";
      payload = { interval: extra.tickMs ?? 16, now: nowMs };
    } else if (f.type === "settings") {
      kind = "setting";
      payload = {
        delta: f.data ?? {},
        settings: f.settings ?? {},
        settingsHash: hashSettingsSync(f.settings ?? {}),
      };
    } else if (f.type === "restart") {
      kind = "restart";
      payload = {
        seed: canonicalSeed(f.data ?? f.seed ?? head.seed),
        mode: "reinit",
        paused: false,
        settings: f.settings ?? {},
        settingsHash: hashSettingsSync(f.settings ?? {}),
      };
    } else if (f.type === "input") {
      kind = "input";
      if (typeof f.data === "string") payload = { __idRunRaw: "string", text: f.data };
      else if (isPlainObj(f.data)) {
        payload = Object.hasOwn(f.data, "__idRunRaw") ? { __idRunRaw: "object", value: f.data } : f.data;
      } else payload = { __idRunRaw: "value", value: f.data };
    } else if (f.type === "start") {
      kind = "start";
      payload = { paused: false, seed: header.seed, settings: header.settings, settingsHash: header.settingsHash };
    } else {
      payload = {};
    }
    return {
      seq: idx + 1,
      kind,
      ...(mode ? { mode } : {}),
      dtMs,
      nowMs,
      seat: kind === "input" || kind === "setting" || kind === "pause" || kind === "resume" ? 1 : 0,
      offline: Boolean(f.offline),
      payload,
      stateHash,
    };
  });
  return { format: RUN_FORMAT, header, frames };
}

// A super/sdk frame carries the value the game received. The id.run/v1
// __idRunRaw wrapper, with its actorType and aiMode notes, is unwrapped, so
// fromSuperSdkV1 rebuilds the same game input rather than wrapping it twice.
function sdkInputData(payload) {
  const p = canonicalClone(payload ?? {});
  if (!isPlainObj(p) || !Object.hasOwn(p, "__idRunRaw")) return p;
  return p.__idRunRaw === "string" ? p.text : p.value;
}

export function toSuperSdkV1(bundle, stateResolver) {
  checkRun(bundle?.header?.format === RUN_FORMAT && Array.isArray(bundle.frames), "Expected id.run/v1 bundle");
  const { header } = bundle;
  const seedNum = Number(header.seed);
  checkRun(Number.isSafeInteger(seedNum), "Seed exceeds JS safe integer for super/sdk v1");
  const head = {
    protocol: 1,
    game: header.appId,
    build: header.buildSha256,
    version: Number(header.appVersion) || 1,
    id: header.runId,
    seed: seedNum,
    settings: canonicalClone(header.settings),
    started: header.startedAt,
  };
  let at = 0, round = 0, tick = 0, rev = 0, mode = "playing", seed = seedNum;
  let settings = canonicalClone(header.settings), input = {};
  const frames = [];
  for (let i = 0; i < bundle.frames.length; i++) {
    const f = bundle.frames[i];
    if (i > 0) at += f.dtMs;
    let type = f.kind, data = null;
    if (f.kind === "start") {
      data = null;
      mode = f.payload?.paused ? "paused" : "playing";
    } else if (f.kind === "tick") {
      type = f.mode === "next_tick" ? "nextTick" : "tick";
      tick++;
    } else if (f.kind === "setting") {
      type = "settings";
      rev++;
      settings = canonicalClone(f.payload?.settings ?? settings);
      data = settings;
    } else if (f.kind === "input") {
      input = sdkInputData(f.payload);
      data = input;
    } else if (f.kind === "pause") {
      mode = "paused";
    } else if (f.kind === "resume") {
      mode = "playing";
    } else if (f.kind === "restart") {
      round++;
      tick = 0;
      if (f.payload?.seed !== undefined) {
        const nextSeedNum = Number(canonicalSeed(f.payload.seed));
        checkRun(Number.isSafeInteger(nextSeedNum), "Restart seed exceeds JS safe integer for super/sdk v1");
        seed = nextSeedNum;
      }
      mode = f.payload?.paused ? "paused" : "playing";
      input = {};
      data = seed;
    } else if (f.kind === "end") {
      mode = "ended";
    }
    frames.push({
      seq: f.seq - 1,
      type,
      at,
      offline: Boolean(f.offline),
      data,
      round,
      tick,
      rev,
      seed,
      mode,
      settings: canonicalClone(settings),
      input: canonicalClone(input),
      state: typeof stateResolver === "function" ? stateResolver(f) : { stateHash: f.stateHash ?? null },
    });
  }
  return { head, frames };
}

// ============================================================================
// Offline Single-File Export & Re-Import Codecs (.idrun.json, .idpack, bundle.html)
// ============================================================================

const FRAME_ALLOWED_KEYS = new Set([
  "seq",
  "kind",
  "mode",
  "dtMs",
  "nowMs",
  "seat",
  "playerId",
  "offline",
  "payload",
  "stateHash",
  "snapshot",
]);
const EXPORT_ROOT_KEYS = new Set(["envelope", "format", "sha256", "header", "frames", "summary"]);
const RAW_ROOT_KEYS = new Set(["format", "owner", "header", "frames", "summary"]);
const isExactPoolGuard = (v) =>
  isPlainObj(v) && Object.keys(v).length === 2 && v.disabled === true && v.reason === "pool_has_no_score";
const PACK_MANIFEST_KEYS = new Set(["envelope", "format", "runId", "appId", "totalBytes", "totalSha256", "chunks"]);
const PACK_CHUNK_KEYS = new Set(["index", "byteLength", "sha256"]);
const PACK_CORE_KEYS = new Set(["header", "frames", "summary"]);
const SUMMARY_ALLOWED_KEYS = new Set([
  "format",
  "runId",
  "owner",
  "appId",
  "appVersion",
  "buildSha256",
  "modeRoot",
  "worldId",
  "cabinetId",
  "instanceId",
  "seed",
  "initialSeed",
  "settingsHash",
  "startedAt",
  "endedAt",
  "lifecycle",
  "status",
  "frameCount",
  "totalBytes",
  "updates",
  "ticks",
  "rounds",
  "nextTickAssisted",
  "settingsChanged",
  "restarted",
  "offline",
  "truncated",
  "firstRetainedSeq",
  "droppedCount",
  "truncationReason",
  "truncationBlockedOfficial",
  "trust",
  "replayed",
  "receipt",
  "receiptObjectId",
  "score",
  "metric",
  "finalStateHash",
  "graphActionId",
  "leaderboard",
  "records",
]);

const RAW_VALUE_ALLOWED_KEYS = new Set(["__idRunRaw", "value", "actorType", "aiMode"]);
const RAW_STRING_ALLOWED_KEYS = new Set(["__idRunRaw", "text", "actorType", "aiMode"]);

/**
 * Validate an `input` frame payload carrying the `__idRunRaw` wrapper tag.
 * Rejects unknown tags, extra keys, wrong nested value types, non-string actor metadata,
 * and forbidden JSON keys.
 */
export function validateRawInputPayload(payload) {
  if (!isPlainObj(payload) || !Object.hasOwn(payload, "__idRunRaw")) return;
  assertNoUnsafeKeys(payload);
  const keys = Object.getOwnPropertyNames(payload);
  const tag = payload.__idRunRaw;
  if (tag === "value" || tag === "object") {
    checkRun(keys.every((k) => RAW_VALUE_ALLOWED_KEYS.has(k)) && Object.hasOwn(payload, "value"), "Invalid __idRunRaw input wrapper");
    if (tag === "object") checkRun(isPlainObj(payload.value), "Invalid __idRunRaw object value");
    // The standalone check holds the value to the same plain-JSON rule as the
    // wire codecs, so a bigint, function or symbol fails here too.
    canonicalRunJson(payload.value);
  } else if (tag === "string") {
    checkRun(keys.every((k) => RAW_STRING_ALLOWED_KEYS.has(k)) && typeof payload.text === "string", "Invalid __idRunRaw string wrapper");
  } else {
    checkRun(false, "Invalid __idRunRaw input tag");
  }
  if (payload.actorType !== undefined) checkRun(typeof payload.actorType === "string", "Invalid __idRunRaw actorType");
  if (payload.aiMode !== undefined) checkRun(typeof payload.aiMode === "string", "Invalid __idRunRaw aiMode");
}

function validateImportedFrames(frames, header = null) {
  checkRun(Array.isArray(frames) && frames.length >= 1 && frames.length <= RUN_MAX_FRAMES, "Frames must be a non-empty array");
  let lastNowMs = null;
  let sawMissingNow = false;
  let lifecycle = "awaiting_start";
  for (let i = 0; i < frames.length; i++) {
    const f = frames[i];
    checkRun(isPlainObj(f), "Frame must be a plain object");
    checkRun(Object.getOwnPropertyNames(f).every((k) => FRAME_ALLOWED_KEYS.has(k)), "Unexpected frame field");
    checkRun(f.seq === i + 1, "Non-contiguous frame seq");
    checkRun(RUN_FRAME_KINDS.includes(f.kind), "Unknown frame kind");
    if (f.kind === "tick") {
      checkRun(RUN_MODES.has(f.mode), "Tick frame requires valid mode");
    } else {
      checkRun(f.mode === undefined, "Unexpected mode on non-tick frame");
    }
    checkRun(Number.isSafeInteger(f.dtMs) && f.dtMs >= 0, "Invalid frame dtMs");
    if (i === 0) {
      checkRun(f.dtMs === 0, "Start frame must have dtMs === 0");
      if (header && f.nowMs !== undefined) {
        checkRun(f.nowMs === header.startedAt, "Start frame nowMs must match header.startedAt");
      }
    }
    if (f.nowMs === undefined) {
      checkRun(lastNowMs === null, "Frame missing nowMs timestamp");
      sawMissingNow = true;
    } else {
      checkRun(!sawMissingNow, "Mixed frame nowMs presence");
      checkRun(Number.isSafeInteger(f.nowMs) && f.nowMs >= 0, "Invalid frame nowMs");
      if (lastNowMs !== null) {
        checkRun(f.nowMs >= lastNowMs, "Non-monotonic frame nowMs");
        checkRun(f.nowMs - lastNowMs === f.dtMs, "Frame dtMs does not match nowMs delta");
      }
      lastNowMs = f.nowMs;
    }
    checkRun(Number.isInteger(f.seat) && f.seat >= 0 && f.seat <= 16, "Invalid frame seat");
    if (f.playerId !== undefined) checkRun(typeof f.playerId === "string" && f.playerId.length <= 128, "Invalid frame playerId");
    checkRun(typeof f.offline === "boolean", "Frame offline must be boolean");
    checkRun(isPlainObj(f.payload), "Frame payload must be a plain object");
    if (f.stateHash !== undefined) checkRun(typeof f.stateHash === "string" && hashPattern.test(f.stateHash), "Invalid frame stateHash");
    if (f.snapshot !== undefined) checkRun(typeof f.snapshot === "string", "Invalid frame snapshot");
    if (i === 0) {
      checkRun(f.kind === "start", "First frame must be start");
      lifecycle = f.payload?.paused ? "paused" : "playing";
    } else {
      checkRun(lifecycle !== "ended" && f.kind !== "start", "Invalid frame lifecycle ordering");
      if (f.kind === "pause") { checkRun(lifecycle === "playing", "pause requires playing state"); lifecycle = "paused"; }
      else if (f.kind === "resume") { checkRun(lifecycle === "paused", "resume requires paused state"); lifecycle = "playing"; }
      else if (f.kind === "tick") {
        if (f.mode === "play") checkRun(lifecycle === "playing", "play tick requires playing state");
        else checkRun(lifecycle === "paused", "next_tick requires paused state");
        if (f.payload?.interval !== undefined) {
          checkRun(Number.isSafeInteger(f.payload.interval) && f.payload.interval > 0 && f.payload.interval <= 3600000, "Invalid tick interval");
        }
        if (f.payload?.now !== undefined) {
          checkRun(typeof f.payload.now === "number" && Number.isSafeInteger(f.payload.now) && f.payload.now >= 0, "Invalid tick payload.now");
          if (f.nowMs !== undefined) checkRun(f.nowMs === f.payload.now, "Frame nowMs does not match tick payload.now");
        }
      } else if (f.kind === "host_event") {
        if (f.payload?.event?.now !== undefined) {
          checkRun(typeof f.payload.event.now === "number" && Number.isSafeInteger(f.payload.event.now) && f.payload.event.now >= 0, "Invalid host_event now");
          if (f.nowMs !== undefined) checkRun(f.nowMs === f.payload.event.now, "Frame nowMs does not match host_event now");
        }
      } else if (f.kind === "setting") {
        checkRun(isPlainObj(f.payload?.settings) && typeof f.payload?.settingsHash === "string" && hashPattern.test(f.payload.settingsHash), "Invalid setting frame");
        checkRun(hashSettingsSync(f.payload.settings) === f.payload.settingsHash, "Setting hash mismatch");
      } else if (f.kind === "restart") {
        lifecycle = f.payload?.paused ? "paused" : "playing";
      } else if (f.kind === "input") {
        validateRawInputPayload(f.payload);
      } else if (f.kind === "end") {
        lifecycle = "ended";
      }
    }
  }
}

function validateBundleSummary(header, frames, summary, { allowServerClaims = false } = {}) {
  checkRun(isPlainObj(summary), "Summary must be a plain object");
  checkRun(Object.getOwnPropertyNames(summary).every((k) => SUMMARY_ALLOWED_KEYS.has(k)), "Unexpected summary field");
  // Preserve signed evidence as untrusted data. Only a caller with an
  // independently selected trust anchor can authenticate it.
  if (summary.receiptObjectId !== undefined) {
    checkRun(typeof summary.receiptObjectId === "string" && hashPattern.test(summary.receiptObjectId) &&
      isPlainObj(summary.receipt), "Invalid receiptObjectId");
  }
  if (summary.receipt != null) {
    checkRun(isPlainObj(summary.receipt) && utf8.encode(canonicalRunJson(summary.receipt)).length <= 64 * 1024,
      "Invalid or oversized receipt");
  }
  if (summary.format !== undefined) checkRun(summary.format === RUN_FORMAT, "Summary format mismatch");
  if (summary.runId !== undefined) checkRun(summary.runId === header.runId, "Summary runId mismatch");
  if (summary.appId !== undefined) checkRun(summary.appId === header.appId, "Summary appId mismatch");
  if (summary.buildSha256 !== undefined) checkRun(summary.buildSha256 === header.buildSha256, "Summary buildSha256 mismatch");
  if (summary.startedAt !== undefined) checkRun(summary.startedAt === header.startedAt, "Summary startedAt mismatch");
  if (summary.initialSeed !== undefined) checkRun(summary.initialSeed === header.seed, "Summary initialSeed mismatch");

  let updates = 0;
  let ticks = 0;
  let rounds = 1;
  let nextTickAssisted = false;
  let hasSetting = false;
  let hasRestart = false;
  let anySettingsDelta = false;
  let offline = Boolean(header.offline);
  let curSeed = header.seed;
  let curSettingsHash = header.settingsHash;
  let finalStateHash = null;
  let endedAt = null;
  let lastLifecycle = "awaiting_start";
  let frameBytes = 0;
  for (const f of frames) {
    frameBytes += utf8.encode(canonicalRunJson(f)).length;
    if (f.offline) offline = true;
    if (f.stateHash) finalStateHash = f.stateHash;
    if (f.kind === "start") {
      lastLifecycle = f.payload?.paused ? "paused" : "playing";
    } else if (f.kind === "pause") {
      lastLifecycle = "paused";
    } else if (f.kind === "resume") {
      lastLifecycle = "playing";
    } else if (f.kind === "input" || f.kind === "host_event") {
      updates++;
    } else if (f.kind === "tick") {
      updates++;
      ticks++;
      if (f.mode === "next_tick") nextTickAssisted = true;
    } else if (f.kind === "setting") {
      hasSetting = true;
      anySettingsDelta = true;
      if (typeof f.payload?.settingsHash === "string") curSettingsHash = f.payload.settingsHash;
    } else if (f.kind === "restart") {
      hasRestart = true;
      rounds++;
      lastLifecycle = f.payload?.paused ? "paused" : "playing";
      if (f.payload?.seed !== undefined) curSeed = canonicalSeed(f.payload.seed);
      if (typeof f.payload?.settingsHash === "string" && f.payload.settingsHash !== curSettingsHash) {
        anySettingsDelta = true;
        curSettingsHash = f.payload.settingsHash;
      }
    } else if (f.kind === "end") {
      lastLifecycle = "ended";
      endedAt = f.nowMs ?? null;
    }
  }
  const ended = lastLifecycle === "ended";
  const expectedTotalBytes = utf8.encode(canonicalRunJson(header)).length + frameBytes;
  if (summary.frameCount !== undefined) checkRun(summary.frameCount === frames.length, "Summary frameCount mismatch");
  if (summary.totalBytes !== undefined) {
    checkRun(
      Number.isSafeInteger(summary.totalBytes) &&
        summary.totalBytes >= expectedTotalBytes &&
        summary.totalBytes <= expectedTotalBytes + 2 * frames.length,
      "Summary totalBytes mismatch",
    );
  }
  if (summary.lifecycle !== undefined) checkRun(summary.lifecycle === lastLifecycle, "Summary lifecycle mismatch");
  if (summary.status !== undefined) {
    checkRun(summary.status === (ended ? "ended" : "active"), "Summary status mismatch");
  }
  if (summary.updates !== undefined) checkRun(summary.updates === updates, "Summary updates mismatch");
  if (summary.ticks !== undefined) checkRun(summary.ticks === ticks, "Summary ticks mismatch");
  if (summary.rounds !== undefined) checkRun(summary.rounds === rounds, "Summary rounds mismatch");
  if (summary.nextTickAssisted !== undefined) checkRun(summary.nextTickAssisted === nextTickAssisted, "Summary nextTickAssisted mismatch");
  if (summary.restarted !== undefined) checkRun(summary.restarted === hasRestart, "Summary restarted mismatch");
  if (summary.offline !== undefined) checkRun(summary.offline === offline, "Summary offline mismatch");
  if (summary.seed !== undefined) checkRun(summary.seed === curSeed, "Summary seed mismatch");
  if (summary.settingsHash !== undefined) checkRun(summary.settingsHash === curSettingsHash, "Summary settingsHash mismatch");
  if (summary.settingsChanged !== undefined) {
    if (hasSetting || anySettingsDelta) checkRun(summary.settingsChanged === true, "Summary settingsChanged mismatch");
    else if (!hasRestart) checkRun(summary.settingsChanged === false, "Summary settingsChanged mismatch");
  }
  if (summary.finalStateHash !== undefined) {
    if (ended) checkRun(summary.finalStateHash === finalStateHash, "Summary finalStateHash mismatch");
    else checkRun(summary.finalStateHash === null || summary.finalStateHash === finalStateHash, "Summary finalStateHash mismatch");
  }
  if (summary.endedAt !== undefined) {
    if (!ended) checkRun(summary.endedAt === null, "Summary endedAt must be null when run has not ended");
    else if (endedAt !== null) checkRun(summary.endedAt === endedAt, "Summary endedAt mismatch");
    else checkRun(summary.endedAt === null || (Number.isSafeInteger(summary.endedAt) && summary.endedAt >= header.startedAt), "Invalid summary endedAt");
  }
  if (!allowServerClaims) {
    checkRun(summary.replayed !== true, "Imported bundle cannot self-assert replayed: true");
    checkRun(summary.trust !== "verified" && summary.trust !== "audited", "Imported bundle cannot self-assert trust: verified or audited");
  } else if (summary.replayed === true) {
    checkRun(ended, "Summary replayed cannot be true before end");
  }
  const isPool = header.appId === "pool" || header.appId === "super-backroom-pool";
  if (summary.leaderboard !== undefined) {
    checkRun(isPool && isExactPoolGuard(summary.leaderboard), "Unexpected summary leaderboard field");
  }
  const endScore = ended ? frames.at(-1)?.payload?.app_result?.score : undefined;
  const endMetric = ended ? frames.at(-1)?.payload?.app_result?.metric : undefined;
  if (isPool && summary.score !== undefined) checkRun(summary.score === null, "Pool cannot carry summary score");
  if (isPool && summary.metric !== undefined) checkRun(summary.metric === null, "Pool cannot carry summary metric");
  if (summary.records !== undefined && summary.records !== null) {
    checkRun(isPlainObj(summary.records), "Summary records must be a plain object");
    const recAppScore = summary.records?.app_result?.score;
    if (recAppScore !== undefined && recAppScore !== null) {
      if (isPool) checkRun(false, "Pool cannot carry summary records score");
      checkRun(Number.isFinite(recAppScore), "Invalid summary records score");
      checkRun(endScore !== undefined && recAppScore === endScore, "Summary records score mismatch");
    }
    const recScore = summary.records?.score;
    if (recScore !== undefined && recScore !== null) {
      if (isPool) checkRun(false, "Pool cannot carry summary records score");
      checkRun(Number.isFinite(recScore), "Invalid summary records score");
      checkRun(endScore !== undefined && recScore === endScore, "Summary records score mismatch");
    }
    const recMetric = summary.records?.metric;
    if (recMetric !== undefined && recMetric !== null) {
      if (isPool) checkRun(false, "Pool cannot carry summary records metric");
      checkRun(typeof recMetric === "string", "Invalid summary records metric");
      if (!allowServerClaims) {
        checkRun(endMetric !== undefined && recMetric === endMetric, "Summary records metric mismatch");
      } else if (endMetric !== undefined) {
        checkRun(recMetric === endMetric, "Summary records metric mismatch");
      }
    }
    const recAppMetric = summary.records?.app_result?.metric;
    if (recAppMetric !== undefined && recAppMetric !== null) {
      if (isPool) checkRun(false, "Pool cannot carry summary records metric");
      checkRun(typeof recAppMetric === "string", "Invalid summary records metric");
      if (!allowServerClaims) {
        checkRun(endMetric !== undefined && recAppMetric === endMetric, "Summary records metric mismatch");
      } else if (endMetric !== undefined) {
        checkRun(recAppMetric === endMetric, "Summary records metric mismatch");
      }
    }
  }
  if (summary.score !== undefined && summary.score !== null) {
    checkRun(typeof summary.score === "number" && Number.isFinite(summary.score), "Invalid summary score");
    checkRun(endScore !== undefined && summary.score === endScore, "Summary score mismatch");
    if (summary.records?.score !== undefined) {
      checkRun(summary.score === summary.records.score, "Summary score mismatch");
    }
  }
  if (summary.metric !== undefined && summary.metric !== null) {
    checkRun(typeof summary.metric === "string", "Invalid summary metric");
    if (!allowServerClaims) {
      checkRun(endMetric !== undefined && summary.metric === endMetric, "Summary metric mismatch");
    } else if (endMetric !== undefined) {
      checkRun(summary.metric === endMetric, "Summary metric mismatch");
    }
  }
}

function sanitizeExportSummary(summary, frames) {
  const clean = canonicalClone(summary);
  if (clean.replayed === true) clean.replayed = false;
  if (clean.trust === "verified" || clean.trust === "audited") clean.trust = clean.offline ? "offline" : "self_reported";
  const endRes = frames.at(-1)?.kind === "end" ? frames.at(-1)?.payload?.app_result : undefined;
  if (clean.score !== undefined && clean.score !== null && endRes?.score === undefined) {
    delete clean.score;
  }
  if (clean.metric !== undefined && clean.metric !== null && endRes?.metric === undefined) {
    delete clean.metric;
  }
  if (isPlainObj(clean.records)) {
    if (clean.records.score !== undefined && clean.records.score !== null && endRes?.score === undefined) {
      delete clean.records.score;
    }
    if (clean.records.metric !== undefined && clean.records.metric !== null && endRes?.metric === undefined) {
      delete clean.records.metric;
    }
    if (isPlainObj(clean.records.app_result)) {
      if (clean.records.app_result.score !== undefined && clean.records.app_result.score !== null && endRes?.score === undefined) {
        delete clean.records.app_result.score;
      }
      if (clean.records.app_result.metric !== undefined && clean.records.app_result.metric !== null && endRes?.metric === undefined) {
        delete clean.records.app_result.metric;
      }
    }
  }
  return clean;
}

export function exportRunJson(bundle) {
  checkRun(isPlainObj(bundle) && bundle.header?.format === RUN_FORMAT && Array.isArray(bundle.frames), "Expected id.run/v1 bundle");
  assertNoUnsafeKeys(bundle);
  const header = normalizeHeader(bundle.header, { strict: true });
  const frames = canonicalClone(bundle.frames);
  validateImportedFrames(frames, header);
  const core = {
    header,
    frames,
    ...(bundle.summary !== undefined ? { summary: sanitizeExportSummary(bundle.summary, frames) } : {}),
  };
  if (core.summary !== undefined) validateBundleSummary(header, frames, core.summary, { allowServerClaims: false });
  const sha256 = sha256HexSync(canonicalRunJson(core));
  return JSON.stringify({
    envelope: RUN_EXPORT_FORMAT,
    format: RUN_FORMAT,
    sha256,
    header: core.header,
    frames: core.frames,
    ...(core.summary !== undefined ? { summary: core.summary } : {}),
  });
}

export function exportRunPack(bundle, { chunkSize = 65536 } = {}) {
  checkRun(isPlainObj(bundle) && bundle.header?.format === RUN_FORMAT && Array.isArray(bundle.frames), "Expected id.run/v1 bundle");
  assertNoUnsafeKeys(bundle);
  checkRun(Number.isInteger(chunkSize) && chunkSize >= 256 && chunkSize <= 1048576, "Invalid pack chunkSize");
  const header = normalizeHeader(bundle.header, { strict: true });
  const frames = canonicalClone(bundle.frames);
  validateImportedFrames(frames, header);
  const core = {
    header,
    frames,
    ...(bundle.summary !== undefined ? { summary: sanitizeExportSummary(bundle.summary, frames) } : {}),
  };
  if (core.summary !== undefined) validateBundleSummary(header, frames, core.summary, { allowServerClaims: false });
  const payloadText = canonicalRunJson(core);
  const payloadBytes = utf8.encode(payloadText);
  const totalSha256 = sha256HexSync(payloadBytes);
  const chunks = [];
  for (let off = 0; off < payloadBytes.length; off += chunkSize) {
    const slice = payloadBytes.subarray(off, Math.min(off + chunkSize, payloadBytes.length));
    chunks.push({
      index: chunks.length,
      byteLength: slice.length,
      sha256: sha256HexSync(slice),
      data: slice,
    });
  }
  const manifest = {
    envelope: RUN_PACK_FORMAT,
    format: RUN_FORMAT,
    runId: core.header.runId,
    appId: core.header.appId,
    totalBytes: payloadBytes.length,
    totalSha256,
    chunks: chunks.map((c) => ({ index: c.index, byteLength: c.byteLength, sha256: c.sha256 })),
  };
  const manifestBytes = utf8.encode("IDRUNPK1\n" + canonicalRunJson(manifest) + "\n");
  const totalLen = manifestBytes.length + payloadBytes.length;
  const out = new Uint8Array(totalLen);
  out.set(manifestBytes, 0);
  out.set(payloadBytes, manifestBytes.length);
  return out;
}

function escapeHtmlText(str) {
  return String(str)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function escapeInlineJsonScript(jsonText) {
  return jsonText
    .replaceAll("<", "\\u003c")
    .replaceAll(">", "\\u003e")
    .replaceAll("&", "\\u0026")
    .replaceAll("\u2028", "\\u2028")
    .replaceAll("\u2029", "\\u2029");
}

export function exportStandaloneReplayHtml(bundle, options = {}) {
  const envelopeText = exportRunJson(bundle);
  const parsed = JSON.parse(envelopeText);
  const { header, frames, sha256 } = parsed;
  const title = escapeHtmlText(options.title ?? `${header.appId} · Replay ${header.runId}`);
  const safeJson = escapeInlineJsonScript(envelopeText);
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data:; form-action 'none'; base-uri 'none'" />
<title>${title}</title>
<style>
:root{color-scheme:dark;font-family:system-ui,sans-serif;--bg:#0b111c;--s:#151e2c;--t:#edf4ff;--m:#abbbd2;--a:#80f1c6;--b:#314054}
body{margin:0;background:var(--bg);color:var(--t);padding:16px}
main{max-width:900px;margin:auto;display:grid;gap:12px}
.card{background:var(--s);border:1px solid var(--b);border-radius:10px;padding:12px}
.row{display:flex;flex-wrap:wrap;gap:8px;align-items:center}
button,select,input{min-height:44px;font:inherit;color:var(--t);background:#1b293c;border:1px solid var(--b);border-radius:8px;padding:8px 12px}
input[type="range"]{width:100%;padding:0}
pre{overflow:auto;max-height:240px;font-size:12px;margin:0}
.muted{color:var(--m);font-size:0.9rem}
</style>
</head>
<body>
<main data-standalone-replay="1">
  <h1>${title}</h1>
  <div class="card">
    <div class="row">
      <button id="play" type="button">Play</button>
      <button id="step" type="button">Next Tick</button>
      <label>Speed <select id="speed"><option value="0.25">0.25x</option><option value="0.5">0.5x</option><option value="1" selected>1x</option><option value="2">2x</option><option value="4">4x</option><option value="8">8x</option></select></label>
      <span id="meta" class="muted">SHA-256 ${escapeHtmlText(sha256.slice(0, 12))}… · ${frames.length} frames</span>
    </div>
    <input id="scrub" type="range" min="0" max="${Math.max(0, frames.length - 1)}" value="0" aria-label="Frame scrubber" />
    <p id="status" class="muted"></p>
  </div>
  <div class="card"><pre id="frame"></pre></div>
  <script type="application/json" id="id-run-bundle">${safeJson}</script>
  <script>
  (() => {
    const raw = JSON.parse(document.getElementById("id-run-bundle").textContent);
    const frames = raw.frames || [];
    const scrub = document.getElementById("scrub");
    const status = document.getElementById("status");
    const frameOut = document.getElementById("frame");
    const playBtn = document.getElementById("play");
    const stepBtn = document.getElementById("step");
    const speedSel = document.getElementById("speed");
    let idx = 0, playing = false, timer = null;
    function render() {
      const f = frames[idx];
      scrub.value = String(idx);
      status.textContent = f ? ("#" + f.seq + " · " + f.kind + (f.mode ? " (" + f.mode + ")" : "") + (f.offline ? " · Offline *" : "") + " · seat " + f.seat) : "Empty";
      frameOut.textContent = JSON.stringify(f, null, 2);
    }
    function pause() { clearTimeout(timer); timer = null; playing = false; playBtn.textContent = "Play"; }
    function schedule() {
      if (!playing || idx >= frames.length - 1) return pause();
      const sp = Number(speedSel.value) || 1;
      const dt = Math.max(16, Math.min(2000, Math.round((frames[idx + 1].dtMs || 16) / sp)));
      timer = setTimeout(() => { idx++; render(); schedule(); }, dt);
    }
    playBtn.onclick = () => {
      if (playing) return pause();
      if (idx >= frames.length - 1) idx = 0;
      playing = true; playBtn.textContent = "Pause"; schedule();
    };
    stepBtn.onclick = () => { pause(); if (idx < frames.length - 1) idx++; render(); };
    scrub.oninput = () => { pause(); idx = Number(scrub.value) || 0; render(); };
    render();
  })();
  </script>
</main>
</body>
</html>`;
}

export function reimportRunBundle(input) {
  let bytes = null;
  let text = null;
  if (typeof input === "string") {
    text = input;
  } else if (ArrayBuffer.isView(input) || input instanceof ArrayBuffer) {
    bytes = ArrayBuffer.isView(input)
      ? new Uint8Array(input.buffer, input.byteOffset, input.byteLength)
      : new Uint8Array(input);
  } else if (isPlainObj(input)) {
    assertNoUnsafeKeys(input);
    text = JSON.stringify(input);
  } else {
    throw new Error("Unsupported replay bundle input");
  }

  // Binary id.run-pack/v1 envelope check
  if (bytes) {
    const magic = "IDRUNPK1\n";
    const headStr = new TextDecoder("utf-8", { fatal: false }).decode(bytes.subarray(0, magic.length));
    if (headStr === magic) {
      const nl2 = bytes.indexOf(10, magic.length);
      checkRun(nl2 > magic.length, "Malformed .idpack manifest");
      const manifest = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes.subarray(magic.length, nl2)));
      assertNoUnsafeKeys(manifest);
      checkRun(isPlainObj(manifest) && Object.getOwnPropertyNames(manifest).every((k) => PACK_MANIFEST_KEYS.has(k)), "Unexpected .idpack manifest field");
      checkRun(manifest.envelope === RUN_PACK_FORMAT && manifest.format === RUN_FORMAT && Array.isArray(manifest.chunks), "Unsupported .idpack format");
      const payload = bytes.subarray(nl2 + 1);
      checkRun(payload.length === manifest.totalBytes, "Truncated or oversized .idpack payload");
      checkRun(sha256HexSync(payload) === manifest.totalSha256, "Replay pack SHA-256 mismatch");
      let off = 0;
      for (let ci = 0; ci < manifest.chunks.length; ci++) {
        const ch = manifest.chunks[ci];
        checkRun(isPlainObj(ch) && Object.getOwnPropertyNames(ch).every((k) => PACK_CHUNK_KEYS.has(k)), "Invalid .idpack chunk header");
        checkRun(ch.index === ci, `Invalid .idpack chunk index ${ch.index}`);
        checkRun(Number.isSafeInteger(ch.byteLength) && ch.byteLength >= 0 && off + ch.byteLength <= payload.length, `Corrupt .idpack chunk ${ch.index}`);
        checkRun(typeof ch.sha256 === "string" && hashPattern.test(ch.sha256), `Corrupt .idpack chunk ${ch.index}`);
        const slice = payload.subarray(off, off + ch.byteLength);
        checkRun(slice.length === ch.byteLength && sha256HexSync(slice) === ch.sha256, `Corrupt .idpack chunk ${ch.index}`);
        off += ch.byteLength;
      }
      checkRun(off === payload.length, "Chunk coverage mismatch in .idpack");
      const core = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(payload));
      assertNoUnsafeKeys(core);
      checkRun(isPlainObj(core) && Object.getOwnPropertyNames(core).every((k) => PACK_CORE_KEYS.has(k)), "Unexpected .idpack core field");
      const header = normalizeHeader(core.header, { strict: true });
      checkRun(manifest.runId === header.runId, ".idpack manifest runId mismatch");
      checkRun(manifest.appId === header.appId, ".idpack manifest appId mismatch");
      const frames = canonicalClone(core.frames);
      validateImportedFrames(frames, header);
      const summary = core.summary !== undefined ? canonicalClone(core.summary) : undefined;
      if (summary !== undefined) validateBundleSummary(header, frames, summary, { allowServerClaims: false });
      const bundle = { format: RUN_FORMAT, header, frames, ...(summary !== undefined ? { summary } : {}) };
      const sha256 = sha256HexSync(canonicalRunJson({ header, frames, ...(summary !== undefined ? { summary } : {}) }));
      return { format: RUN_PACK_FORMAT, bundle, sha256 };
    }
    text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  }

  const trimmed = text.trim();
  if (trimmed.startsWith("<")) {
    const match = trimmed.match(/<script\s+type="application\/json"\s+id="id-run-bundle">([\s\S]*?)<\/script>/i);
    checkRun(Boolean(match), "Standalone HTML does not contain id-run-bundle");
    text = match[1];
  }

  let parsed;
  try { parsed = JSON.parse(text); } catch { throw new Error("Invalid JSON in replay bundle"); }
  assertNoUnsafeKeys(parsed);
  if (parsed?.envelope === RUN_EXPORT_FORMAT) {
    checkRun(Object.getOwnPropertyNames(parsed).every((k) => EXPORT_ROOT_KEYS.has(k)), "Unexpected .idrun.json root field");
    checkRun(parsed.format === RUN_FORMAT && typeof parsed.sha256 === "string" && hashPattern.test(parsed.sha256), "Malformed .idrun.json envelope");
    const header = normalizeHeader(parsed.header, { strict: true });
    const frames = canonicalClone(parsed.frames);
    validateImportedFrames(frames, header);
    const summary = parsed.summary !== undefined ? canonicalClone(parsed.summary) : undefined;
    if (summary !== undefined) validateBundleSummary(header, frames, summary, { allowServerClaims: false });
    const core = {
      header,
      frames,
      ...(summary !== undefined ? { summary } : {}),
    };
    const actualSha = sha256HexSync(canonicalRunJson(core));
    checkRun(actualSha === parsed.sha256, "Replay SHA-256 integrity check failed");
    return {
      format: RUN_EXPORT_FORMAT,
      bundle: {
        format: RUN_FORMAT,
        header: core.header,
        frames: core.frames,
        ...(summary !== undefined ? { summary } : {}),
      },
      sha256: actualSha,
    };
  }
  if (parsed?.format === RUN_FORMAT || parsed?.header?.format === RUN_FORMAT) {
    const header = normalizeHeader(parsed.header, { strict: true });
    const isPool = header.appId === "pool" || header.appId === "super-backroom-pool";
    for (const k of Object.getOwnPropertyNames(parsed)) {
      if (k === "leaderboard" && isPool && isExactPoolGuard(parsed.leaderboard)) continue;
      checkRun(RAW_ROOT_KEYS.has(k), "Unexpected id.run/v1 root field");
    }
    const frames = canonicalClone(parsed.frames);
    validateImportedFrames(frames, header);
    const summary = parsed.summary !== undefined ? canonicalClone(parsed.summary) : undefined;
    if (summary !== undefined) validateBundleSummary(header, frames, summary, { allowServerClaims: false });
    const sha256 = sha256HexSync(canonicalRunJson({ header, frames, ...(summary !== undefined ? { summary } : {}) }));
    return { format: RUN_FORMAT, bundle: { format: RUN_FORMAT, header, frames, ...(summary !== undefined ? { summary } : {}) }, sha256 };
  }
  if (parsed?.run?.format === "id.live.v1") {
    const expectedRootKeys = new Set(["sha256", "run"]);
    checkRun(
      isPlainObj(parsed) && Object.getOwnPropertyNames(parsed).every((k) => expectedRootKeys.has(k)),
      "Unexpected id.live.v1 root field",
    );
    checkRun(typeof parsed.sha256 === "string" && hashPattern.test(parsed.sha256), "Invalid id.live.v1 sha256");
    const r = parsed.run;
    const expectedKeys = new Set(["format", "build", "hz", "actions", "checks", "end"]);
    checkRun(isPlainObj(r) && Object.getOwnPropertyNames(r).every((k) => expectedKeys.has(k)), "Unexpected id.live.v1 run field");
    const data = { format: r.format, build: r.build, hz: r.hz, actions: r.actions, checks: r.checks, end: r.end };
    checkRun(sha256HexSync(JSON.stringify(data)) === parsed.sha256, "id.live.v1 SHA-256 mismatch");
    const bundle = fromLiveV1(parsed);
    validateImportedFrames(bundle.frames, bundle.header);
    const sha256 = sha256HexSync(canonicalRunJson({ header: bundle.header, frames: bundle.frames }));
    return { format: "id.live.v1", bundle, sha256 };
  }
  if (parsed?.head?.protocol === 1 && Array.isArray(parsed.frames)) {
    const bundle = fromSuperSdkV1(parsed);
    validateImportedFrames(bundle.frames, bundle.header);
    const sha256 = sha256HexSync(canonicalRunJson({ header: bundle.header, frames: bundle.frames }));
    return { format: "super.sdk.v1", bundle, sha256 };
  }
  throw new Error("Unrecognized replay bundle format");
}
export { GAME_RUN_SCHEMA, GameRunRecorder, verifyGameRunReplay } from "./run-replay.mjs";
