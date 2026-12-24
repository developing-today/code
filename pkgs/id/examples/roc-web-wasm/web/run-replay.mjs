// Pure ESM additive `id.run/v1` web replay recorder, M2 persistence projector,
// and independent replay verifier over deterministic `web_*` ABI v1 guests
// (`../ABI.md`: `web_init`, `web_update`, `web_snapshot`, `web_records`). Zero
// DOM-only or Node-only imports; relies only on standard Web Crypto
// (`globalThis.crypto.subtle`) and `TextEncoder`.

export const GAME_RUN_SCHEMA = "id.run/v1";

export const VALID_PERSISTENCE_HINTS = new Set([
  "ephemeral",
  "auto_saved",
  "pinned_permanent",
]);

export const DEFAULT_MAX_BYTES = 1024 * 1024;
export const DEFAULT_MAX_ACTIONS = 4096;
export const DEFAULT_KEYFRAME_INTERVAL = 32;

const MAX_U64 = (1n << 64n) - 1n;
const MAX_SAFE_BIGINT = BigInt(Number.MAX_SAFE_INTEGER);
const HEX64_RE = /^[0-9a-f]{64}$/;
const DECIMAL_U64_RE = /^(?:0|[1-9][0-9]*)$/;
const M2_ID_RE = /^[A-Za-z0-9._:-]+$/;
const PLAYER_SLOT_RE = /^p([1-9][0-9]*)$/;
const MAX_M2_ID_BYTES = 128;
const MAX_M2_PLAYERS = 64;
const UTF8_ENCODER = new TextEncoder();

function utf8ByteLength(str) {
  return UTF8_ENCODER.encode(str).byteLength;
}

function isPlainObject(value) {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    return false;
  }
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null;
}

function isSafeNonNegInt(value) {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function isSafePosInt(value) {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 1;
}

function isValidM2Identifier(value) {
  return (
    typeof value === "string" &&
    value.length >= 1 &&
    value.length <= MAX_M2_ID_BYTES &&
    value !== "." &&
    !value.includes("..") &&
    M2_ID_RE.test(value)
  );
}

function parseU64Seed(seed) {
  if (typeof seed === "bigint") {
    if (seed < 0n || seed > MAX_U64) {
      throw new RangeError("seed must be an unsigned 64-bit integer");
    }
    return seed;
  }
  if (typeof seed === "number") {
    if (!Number.isSafeInteger(seed) || seed < 0) {
      throw new RangeError("numeric seed must be a non-negative safe integer");
    }
    return BigInt(seed);
  }
  if (typeof seed === "string" && DECIMAL_U64_RE.test(seed)) {
    const parsed = BigInt(seed);
    if (parsed >= 0n && parsed <= MAX_U64) {
      return parsed;
    }
  }
  throw new RangeError("seed must be a valid unsigned 64-bit integer");
}

function cloneJsonValue(value) {
  if (value === undefined || value === null) return null;
  return JSON.parse(canonicalJson(value));
}

function readGuestRecords(guest) {
  if (!guest || typeof guest.records !== "function") return null;
  const raw = guest.records();
  if (raw === null || raw === undefined) return null;
  if (typeof raw === "string") {
    try {
      const parsed = JSON.parse(raw);
      return isPlainObject(parsed) ? parsed : null;
    } catch {
      return null;
    }
  }
  return isPlainObject(raw) ? raw : null;
}

function resolvePlayerId(actorId, kind, explicitPlayerId) {
  if (explicitPlayerId !== undefined) {
    if (!isSafeNonNegInt(explicitPlayerId)) {
      throw new RangeError("playerId must be a non-negative safe integer");
    }
    return explicitPlayerId;
  }
  if (kind === "host_event" || kind === "host") {
    return 0;
  }
  const slotMatch = PLAYER_SLOT_RE.exec(actorId);
  if (slotMatch) {
    const slot = Number.parseInt(slotMatch[1], 10);
    if (Number.isSafeInteger(slot) && slot >= 1) {
      return slot;
    }
  }
  return 1;
}

/**
 * Deterministic sorted-key JSON serialization.
 * Rejects circular references, BigInt, Symbol, Function, and top-level undefined.
 * @param {unknown} value
 * @returns {string}
 */
export function canonicalJson(value) {
  const seen = new WeakSet();
  function serialize(node) {
    if (node === null) return "null";
    const t = typeof node;
    if (t === "boolean" || t === "string") {
      return JSON.stringify(node);
    }
    if (t === "number") {
      if (!Number.isFinite(node)) return "null";
      return Object.is(node, -0) ? "0" : JSON.stringify(node);
    }
    if (t === "undefined" || t === "bigint" || t === "symbol" || t === "function") {
      throw new TypeError(`Unsupported canonicalJson value type: ${t}`);
    }
    if (typeof node.toJSON === "function") {
      return serialize(node.toJSON());
    }
    if (seen.has(node)) {
      throw new TypeError("Circular reference in canonicalJson");
    }
    seen.add(node);
    try {
      if (Array.isArray(node)) {
        const items = [];
        for (let i = 0; i < node.length; i++) {
          const elem = node[i];
          items.push(elem === undefined ? "null" : serialize(elem));
        }
        return `[${items.join(",")}]`;
      }
      const keys = Object.keys(node).sort();
      const parts = [];
      for (const key of keys) {
        if (!Object.hasOwn(node, key)) continue;
        const prop = node[key];
        if (prop === undefined) continue;
        parts.push(`${JSON.stringify(key)}:${serialize(prop)}`);
      }
      return `{${parts.join(",")}}`;
    } finally {
      seen.delete(node);
    }
  }
  return serialize(value);
}

/**
 * Compute lowercase 64-hex SHA-256 digest of a UTF-8 string or Uint8Array
 * using Web Crypto (`globalThis.crypto.subtle.digest`).
 * @param {string | Uint8Array | ArrayBufferView | ArrayBuffer} input
 * @returns {Promise<string>}
 */
export async function sha256Hex(input) {
  let bytes;
  if (typeof input === "string") {
    bytes = UTF8_ENCODER.encode(input);
  } else if (input instanceof Uint8Array) {
    bytes = input;
  } else if (ArrayBuffer.isView(input)) {
    bytes = new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  } else if (input instanceof ArrayBuffer) {
    bytes = new Uint8Array(input);
  } else {
    throw new TypeError("sha256Hex expects a UTF-8 string or Uint8Array");
  }
  const digest = await globalThis.crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

/**
 * Additive `id.run/v1` recorder for any `WebWasmApp`-compatible deterministic guest.
 *
 * `recordAction(guest, command, opts)` executes `guest.update(playerId, command)`
 * (defaulting `playerId` to the numeric slot of `actorId` such as `"p1"` -> `1`,
 * `0` for `kind: "host_event"`, or `1` otherwise) and records the resulting state hash
 * and keyframes. If the caller already invoked `guest.update(...)`, call
 * `observeStep(guest, command, opts)` instead to record the post-step state without
 * re-executing `guest.update(...)`.
 */
export class GameRunRecorder {
  constructor({
    appId,
    buildSha256,
    seed = 0n,
    keyframeInterval = DEFAULT_KEYFRAME_INTERVAL,
    maxActions = DEFAULT_MAX_ACTIONS,
    maxBytes = DEFAULT_MAX_BYTES,
    defaultActorId = "p1",
  } = {}) {
    if (typeof appId !== "string" || appId.trim().length === 0) {
      throw new TypeError("appId must be a non-empty string");
    }
    if (typeof buildSha256 !== "string" || buildSha256.trim().length === 0) {
      throw new TypeError("buildSha256 must be a non-empty string");
    }
    if (!isSafePosInt(keyframeInterval)) {
      throw new RangeError("keyframeInterval must be an integer >= 1");
    }
    if (!isSafePosInt(maxActions)) {
      throw new RangeError("maxActions must be an integer >= 1");
    }
    if (!isSafePosInt(maxBytes)) {
      throw new RangeError("maxBytes must be an integer >= 1");
    }
    if (typeof defaultActorId !== "string" || defaultActorId.trim().length === 0) {
      throw new TypeError("defaultActorId must be a non-empty string");
    }

    this.appId = appId;
    this.buildSha256 = buildSha256;
    this.seed = parseU64Seed(seed);
    this.keyframeInterval = keyframeInterval;
    this.maxActions = maxActions;
    this.maxBytes = maxBytes;
    this.defaultActorId = defaultActorId;

    this._started = false;
    this._initialSnapshot = null;
    this._initialStateSha256 = null;
    this._finalSnapshot = null;
    this._finalStateSha256 = null;
    this._persistenceHint = "auto_saved";
    this._appResult = null;
    this._graphProposal = null;
    this._lastTick = 0;
    this._elapsedMonoMs = 0;
    this._actions = [];
    this._keyframes = [];
    this._players = new Set();
  }

  get started() {
    return this._started;
  }

  get actionCount() {
    return this._actions.length;
  }

  get keyframeCount() {
    return this._keyframes.length;
  }

  _requireStarted() {
    if (!this._started) {
      throw new Error("GameRunRecorder.start(guest) must be called first");
    }
  }

  _ingestRecords(records) {
    if (!records) return;
    if (Object.hasOwn(records, "persistence_hint") && records.persistence_hint != null) {
      const hint = records.persistence_hint;
      if (typeof hint !== "string" || !VALID_PERSISTENCE_HINTS.has(hint)) {
        throw new Error(`Invalid persistence_hint: ${String(hint)}`);
      }
      this._persistenceHint = hint;
    }
    if (Object.hasOwn(records, "app_result")) {
      this._appResult = cloneJsonValue(records.app_result);
      if (Array.isArray(records.app_result?.players)) {
        for (const p of records.app_result.players) {
          if (typeof p === "string" && p.length > 0) {
            this._players.add(p);
          }
        }
      }
    }
    if (Object.hasOwn(records, "graph_proposal") && records.graph_proposal !== undefined) {
      this._graphProposal = cloneJsonValue(records.graph_proposal);
    }
  }

  async start(guest) {
    if (this._started) {
      throw new Error("GameRunRecorder has already been started");
    }
    if (!guest || typeof guest.snapshot !== "function" || typeof guest.update !== "function") {
      throw new TypeError("guest must implement snapshot() and update(playerId, command)");
    }
    const initialSnapshot = guest.snapshot();
    if (typeof initialSnapshot !== "string" || initialSnapshot.length === 0) {
      throw new Error("Guest returned an empty initial snapshot");
    }
    const initialStateSha256 = await sha256Hex(initialSnapshot);
    const records = readGuestRecords(guest);
    this._ingestRecords(records);

    if (isSafeNonNegInt(records?.tick)) {
      this._lastTick = records.tick;
    } else {
      this._lastTick = 0;
    }

    this._initialSnapshot = initialSnapshot;
    this._initialStateSha256 = initialStateSha256;
    this._finalSnapshot = initialSnapshot;
    this._finalStateSha256 = initialStateSha256;
    this._started = true;

    return {
      initialSnapshot,
      initialStateSha256,
      persistenceHint: this._persistenceHint,
      appResult: cloneJsonValue(this._appResult),
      graphProposal: cloneJsonValue(this._graphProposal),
    };
  }

  /**
   * Apply `guest.update(playerId, command)` and record the resulting frame.
   */
  async recordAction(
    guest,
    command,
    { actorId, playerId, kind = "input", dtMs = 0, tick, forceKeyframe = false } = {},
  ) {
    this._requireStarted();
    if (typeof command !== "string") {
      throw new TypeError("command must be a string");
    }
    const effectiveActorId = actorId ?? this.defaultActorId;
    if (typeof effectiveActorId !== "string" || effectiveActorId.trim().length === 0) {
      throw new TypeError("actorId must be a non-empty string");
    }
    if (typeof kind !== "string" || kind.trim().length === 0) {
      throw new TypeError("kind must be a non-empty string");
    }
    if (!isSafeNonNegInt(dtMs)) {
      throw new RangeError("dtMs must be a non-negative safe integer");
    }
    if (tick !== undefined) {
      if (!isSafeNonNegInt(tick)) {
        throw new RangeError("tick must be a non-negative safe integer");
      }
      if (tick < this._lastTick) {
        throw new RangeError(`Monotonic tick regression: ${tick} < ${this._lastTick}`);
      }
    }
    if (this._actions.length >= this.maxActions) {
      throw new RangeError(`Action limit exceeded (${this.maxActions})`);
    }
    const effectivePlayerId = resolvePlayerId(effectiveActorId, kind, playerId);
    guest.update(effectivePlayerId, command);
    return this._recordPostStep(guest, {
      command,
      actorId: effectiveActorId,
      playerId: effectivePlayerId,
      kind,
      dtMs,
      tick,
      forceKeyframe: Boolean(forceKeyframe),
    });
  }

  /**
   * Record a step that the caller already applied to `guest`.
   */
  async observeStep(
    guest,
    command,
    { actorId, playerId, kind = "input", dtMs = 0, tick, forceKeyframe = false } = {},
  ) {
    this._requireStarted();
    if (typeof command !== "string") {
      throw new TypeError("command must be a string");
    }
    const effectiveActorId = actorId ?? this.defaultActorId;
    if (typeof effectiveActorId !== "string" || effectiveActorId.trim().length === 0) {
      throw new TypeError("actorId must be a non-empty string");
    }
    if (typeof kind !== "string" || kind.trim().length === 0) {
      throw new TypeError("kind must be a non-empty string");
    }
    if (!isSafeNonNegInt(dtMs)) {
      throw new RangeError("dtMs must be a non-negative safe integer");
    }
    if (this._actions.length >= this.maxActions) {
      throw new RangeError(`Action limit exceeded (${this.maxActions})`);
    }
    const effectivePlayerId = resolvePlayerId(effectiveActorId, kind, playerId);
    return this._recordPostStep(guest, {
      command,
      actorId: effectiveActorId,
      playerId: effectivePlayerId,
      kind,
      dtMs,
      tick,
      forceKeyframe: Boolean(forceKeyframe),
    });
  }

  async _recordPostStep(guest, { command, actorId, playerId, kind, dtMs, tick, forceKeyframe }) {
    const snapshot = guest.snapshot();
    if (typeof snapshot !== "string" || snapshot.length === 0) {
      throw new Error("Guest returned an empty snapshot after action");
    }
    const postStateSha256 = await sha256Hex(snapshot);
    const records = readGuestRecords(guest);
    this._ingestRecords(records);

    let nextTick;
    if (tick !== undefined) {
      if (!isSafeNonNegInt(tick)) {
        throw new RangeError("tick must be a non-negative safe integer");
      }
      nextTick = tick;
    } else if (isSafeNonNegInt(records?.tick)) {
      nextTick = records.tick;
    } else {
      nextTick = this._lastTick;
    }
    if (nextTick < this._lastTick) {
      throw new RangeError(`Monotonic tick regression: ${nextTick} < ${this._lastTick}`);
    }
    this._lastTick = nextTick;
    this._elapsedMonoMs += dtMs;

    const seq = this._actions.length;
    const isMilestone = records?.autosave_milestone === true;
    const emitKeyframe =
      isMilestone || forceKeyframe || seq % this.keyframeInterval === 0;

    if (playerId > 0) {
      this._players.add(actorId);
    }

    this._actions.push({
      seq,
      tick: nextTick,
      actor_id: actorId,
      player_id: playerId,
      kind,
      dt_ms: dtMs,
      recorded_at_mono_ms: this._elapsedMonoMs,
      command,
      post_state_sha256: postStateSha256,
    });

    if (emitKeyframe) {
      this._keyframes.push({
        seq,
        tick: nextTick,
        milestone: isMilestone,
        state_sha256: postStateSha256,
        snapshot,
      });
    }

    this._finalSnapshot = snapshot;
    this._finalStateSha256 = postStateSha256;

    return {
      seq,
      tick: nextTick,
      postStateSha256,
      keyframeEmitted: emitKeyframe,
      milestone: isMilestone,
    };
  }

  async exportRunBundle() {
    this._requireStarted();
    const run = {
      schema: GAME_RUN_SCHEMA,
      app_id: this.appId,
      build_sha256: this.buildSha256,
      seed: this.seed.toString(),
      persistence_hint: this._persistenceHint,
      keyframe_interval: this.keyframeInterval,
      initial_snapshot: this._initialSnapshot,
      initial_state_sha256: this._initialStateSha256,
      actions: this._actions.map((a) => ({ ...a })),
      keyframes: this._keyframes.map((k) => ({ ...k })),
      final_snapshot: this._finalSnapshot,
      final_state_sha256: this._finalStateSha256,
      app_result: cloneJsonValue(this._appResult),
      graph_proposal: cloneJsonValue(this._graphProposal),
    };
    const runCanonical = canonicalJson(run);
    const sha256 = await sha256Hex(runCanonical);
    const bundleText = canonicalJson({ sha256, run });
    if (utf8ByteLength(bundleText) > this.maxBytes) {
      throw new RangeError(`Run bundle exceeds maxBytes (${this.maxBytes})`);
    }
    return bundleText;
  }

  /**
   * Project this recorded run into M2's `ReplayHeader` + `ReplayFrame[]` JSON
   * payload (`pkgs/id/crates/id-core/src/game_persistence.rs`).
   */
  toM2ReplayPayload({
    instanceId,
    worldId,
    appVersion = "0.1.0",
    startedAtMonoMs = 0,
  } = {}) {
    this._requireStarted();
    if (!isValidM2Identifier(instanceId)) {
      throw new TypeError("instanceId must be a valid M2 identifier");
    }
    if (!isValidM2Identifier(this.appId)) {
      throw new TypeError("appId must be a valid M2 identifier");
    }
    if (!isValidM2Identifier(appVersion)) {
      throw new TypeError("appVersion must be a valid M2 identifier");
    }
    if (!isValidM2Identifier(worldId)) {
      throw new TypeError("worldId must be a valid M2 identifier");
    }
    if (!isSafeNonNegInt(startedAtMonoMs)) {
      throw new RangeError("startedAtMonoMs must be a non-negative safe integer");
    }

    const players = [...this._players];
    if (players.length === 0) {
      players.push(this.defaultActorId);
    }
    if (players.length > MAX_M2_PLAYERS) {
      throw new RangeError(`players count exceeds M2 limit (${MAX_M2_PLAYERS})`);
    }
    for (const p of players) {
      if (!isValidM2Identifier(p)) {
        throw new TypeError(`Invalid M2 player identifier: ${p}`);
      }
    }

    const keyframeBySeq = new Map();
    for (const kf of this._keyframes) {
      keyframeBySeq.set(kf.seq, kf.snapshot);
    }

    const frames = this._actions.map((a) => {
      if (!isValidM2Identifier(a.actor_id)) {
        throw new TypeError(`Invalid M2 actor_id: ${a.actor_id}`);
      }
      return {
        seq: a.seq,
        tick: a.tick,
        recorded_at_mono_ms: startedAtMonoMs + a.recorded_at_mono_ms,
        actor_id: a.actor_id,
        action_json: canonicalJson({
          command: a.command,
          dt_ms: a.dt_ms,
          kind: a.kind,
          player_id: a.player_id,
        }),
        post_state_sha256: a.post_state_sha256,
        keyframe_snapshot: keyframeBySeq.has(a.seq) ? keyframeBySeq.get(a.seq) : null,
      };
    });

    return {
      instance_id: instanceId,
      app_id: this.appId,
      app_version: appVersion,
      world_id: worldId,
      initial_seed:
        this.seed <= MAX_SAFE_BIGINT ? Number(this.seed) : this.seed.toString(),
      initial_state_sha256: this._initialStateSha256,
      players,
      started_at_mono_ms: startedAtMonoMs,
      keyframe_interval: this.keyframeInterval,
      persistence_hint: this._persistenceHint,
      frames,
    };
  }
}

/**
 * Independently verify an `id.run/v1` bundle by validating its integrity envelope,
 * spawning a fresh guest at `BigInt(run.seed)`, replaying every action from scratch,
 * and asserting initial state, every action hash, every keyframe snapshot, final
 * snapshot/hash, persistence hint, app_result, and graph_proposal against the fresh
 * simulation (never trusting stored snapshots).
 *
 * @param {string} bundleText
 * @param {string} expectedBuildSha256
 * @param {(seed: bigint) => unknown | Promise<unknown>} createGuest
 * @param {{ maxBytes?: number, maxActions?: number }} [options]
 */
export async function verifyGameRunReplay(
  bundleText,
  expectedBuildSha256,
  createGuest,
  { maxBytes = DEFAULT_MAX_BYTES, maxActions = DEFAULT_MAX_ACTIONS } = {},
) {
  if (typeof bundleText !== "string" || bundleText.length === 0) {
    return { ok: false, error: "bundle must be a non-empty string" };
  }
  if (!isSafePosInt(maxBytes) || !isSafePosInt(maxActions)) {
    return { ok: false, error: "invalid verifier bounds" };
  }
  if (utf8ByteLength(bundleText) > maxBytes) {
    return { ok: false, error: `bundle exceeds maxBytes (${maxBytes})` };
  }
  if (typeof expectedBuildSha256 !== "string" || expectedBuildSha256.trim().length === 0) {
    return { ok: false, error: "expectedBuildSha256 must be a non-empty string" };
  }
  if (typeof createGuest !== "function") {
    return { ok: false, error: "createGuest must be a function" };
  }

  let parsed;
  try {
    parsed = JSON.parse(bundleText);
  } catch {
    return { ok: false, error: "bundle is not valid JSON" };
  }
  if (!isPlainObject(parsed)) {
    return { ok: false, error: "bundle root must be a JSON object" };
  }
  const topKeys = Object.keys(parsed).sort();
  if (topKeys.length !== 2 || topKeys[0] !== "run" || topKeys[1] !== "sha256") {
    return { ok: false, error: "bundle root must contain only sha256 and run" };
  }
  const { sha256, run } = parsed;
  if (typeof sha256 !== "string" || !HEX64_RE.test(sha256)) {
    return { ok: false, error: "bundle sha256 must be a 64-character lowercase hex digest" };
  }
  if (!isPlainObject(run)) {
    return { ok: false, error: "bundle run must be a JSON object" };
  }

  let expectedDigest;
  try {
    expectedDigest = await sha256Hex(canonicalJson(run));
  } catch {
    return { ok: false, error: "failed to canonicalize run payload" };
  }
  if (expectedDigest !== sha256) {
    return { ok: false, error: "bundle sha256 digest mismatch" };
  }

  if (run.schema !== GAME_RUN_SCHEMA) {
    return { ok: false, error: `unsupported run schema: ${String(run.schema)}` };
  }
  if (typeof run.app_id !== "string" || run.app_id.trim().length === 0) {
    return { ok: false, error: "run.app_id must be a non-empty string" };
  }
  if (typeof run.build_sha256 !== "string" || run.build_sha256 !== expectedBuildSha256) {
    return { ok: false, error: "run.build_sha256 does not match expectedBuildSha256" };
  }

  let seedBigInt;
  try {
    seedBigInt = parseU64Seed(run.seed);
  } catch {
    return { ok: false, error: "run.seed is not a valid unsigned 64-bit integer" };
  }

  if (
    typeof run.persistence_hint !== "string" ||
    !VALID_PERSISTENCE_HINTS.has(run.persistence_hint)
  ) {
    return {
      ok: false,
      error: `invalid persistence_hint: ${String(run.persistence_hint)}`,
    };
  }
  if (!isSafePosInt(run.keyframe_interval)) {
    return { ok: false, error: "run.keyframe_interval must be an integer >= 1" };
  }
  if (typeof run.initial_snapshot !== "string" || run.initial_snapshot.length === 0) {
    return { ok: false, error: "run.initial_snapshot must be a non-empty string" };
  }
  if (
    typeof run.initial_state_sha256 !== "string" ||
    !HEX64_RE.test(run.initial_state_sha256) ||
    (await sha256Hex(run.initial_snapshot)) !== run.initial_state_sha256
  ) {
    return { ok: false, error: "run.initial_state_sha256 mismatch" };
  }
  if (typeof run.final_snapshot !== "string" || run.final_snapshot.length === 0) {
    return { ok: false, error: "run.final_snapshot must be a non-empty string" };
  }
  if (
    typeof run.final_state_sha256 !== "string" ||
    !HEX64_RE.test(run.final_state_sha256) ||
    (await sha256Hex(run.final_snapshot)) !== run.final_state_sha256
  ) {
    return { ok: false, error: "run.final_state_sha256 mismatch" };
  }

  if (!Array.isArray(run.actions) || run.actions.length > maxActions) {
    return { ok: false, error: "run.actions must be a bounded array" };
  }
  if (!Array.isArray(run.keyframes)) {
    return { ok: false, error: "run.keyframes must be an array" };
  }

  let prevTick = 0;
  for (let i = 0; i < run.actions.length; i++) {
    const a = run.actions[i];
    if (!isPlainObject(a)) {
      return { ok: false, error: "action entry must be an object", seq: i };
    }
    if (a.seq !== i) {
      return {
        ok: false,
        error: `non-contiguous action seq: expected ${i}, got ${String(a.seq)}`,
        seq: i,
      };
    }
    if (!isSafeNonNegInt(a.tick)) {
      return { ok: false, error: "action tick must be a non-negative integer", seq: i };
    }
    if (i > 0 && a.tick < prevTick) {
      return {
        ok: false,
        error: `regressive action tick: ${a.tick} < ${prevTick}`,
        seq: i,
      };
    }
    prevTick = a.tick;
    if (typeof a.actor_id !== "string" || a.actor_id.trim().length === 0) {
      return { ok: false, error: "action actor_id must be a non-empty string", seq: i };
    }
    if (!isSafeNonNegInt(a.player_id)) {
      return { ok: false, error: "action player_id must be a non-negative integer", seq: i };
    }
    if (typeof a.kind !== "string" || a.kind.trim().length === 0) {
      return { ok: false, error: "action kind must be a non-empty string", seq: i };
    }
    if (!isSafeNonNegInt(a.dt_ms)) {
      return { ok: false, error: "action dt_ms must be a non-negative integer", seq: i };
    }
    if (typeof a.command !== "string") {
      return { ok: false, error: "action command must be a string", seq: i };
    }
    if (typeof a.post_state_sha256 !== "string" || !HEX64_RE.test(a.post_state_sha256)) {
      return { ok: false, error: "action post_state_sha256 must be 64-hex", seq: i };
    }
  }

  if (run.actions.length === 0) {
    if (run.final_state_sha256 !== run.initial_state_sha256) {
      return { ok: false, error: "empty run final_state_sha256 must match initial_state_sha256" };
    }
  } else if (
    run.final_state_sha256 !== run.actions[run.actions.length - 1].post_state_sha256
  ) {
    return {
      ok: false,
      error: "final_state_sha256 must match final action post_state_sha256",
      seq: run.actions.length - 1,
    };
  }

  const keyframeBySeq = new Map();
  let lastKfSeq = -1;
  for (const kf of run.keyframes) {
    if (!isPlainObject(kf)) {
      return { ok: false, error: "keyframe entry must be an object" };
    }
    if (!isSafeNonNegInt(kf.seq) || kf.seq >= run.actions.length) {
      return { ok: false, error: `keyframe seq out of range: ${String(kf.seq)}` };
    }
    if (kf.seq <= lastKfSeq) {
      return { ok: false, error: "keyframes must have strictly increasing seq", seq: kf.seq };
    }
    lastKfSeq = kf.seq;
    if (typeof kf.snapshot !== "string" || kf.snapshot.length === 0) {
      return { ok: false, error: "keyframe snapshot must be non-empty", seq: kf.seq };
    }
    if (
      typeof kf.state_sha256 !== "string" ||
      !HEX64_RE.test(kf.state_sha256) ||
      (await sha256Hex(kf.snapshot)) !== kf.state_sha256
    ) {
      return { ok: false, error: "keyframe state_sha256 mismatch", seq: kf.seq };
    }
    const action = run.actions[kf.seq];
    if (kf.state_sha256 !== action.post_state_sha256) {
      return { ok: false, error: "keyframe hash disagrees with action hash", seq: kf.seq };
    }
    if (kf.tick !== action.tick) {
      return { ok: false, error: "keyframe tick disagrees with action tick", seq: kf.seq };
    }
    keyframeBySeq.set(kf.seq, kf);
  }

  // Fresh deterministic replay — never trust stored snapshots.
  let guest;
  try {
    guest = await createGuest(seedBigInt);
  } catch (err) {
    return {
      ok: false,
      error: `createGuest failed: ${err instanceof Error ? err.message : String(err)}`,
    };
  }
  if (!guest || typeof guest.snapshot !== "function" || typeof guest.update !== "function") {
    return { ok: false, error: "guest from createGuest must implement snapshot() and update()" };
  }

  let simPersistenceHint = "auto_saved";
  let simAppResult = null;
  let simGraphProposal = null;

  const absorbSimRecords = (recs) => {
    if (!recs) return null;
    if (Object.hasOwn(recs, "persistence_hint") && recs.persistence_hint != null) {
      if (
        typeof recs.persistence_hint !== "string" ||
        !VALID_PERSISTENCE_HINTS.has(recs.persistence_hint)
      ) {
        return `guest emitted invalid persistence_hint: ${String(recs.persistence_hint)}`;
      }
      simPersistenceHint = recs.persistence_hint;
    }
    if (Object.hasOwn(recs, "app_result")) {
      simAppResult = recs.app_result ?? null;
    }
    if (Object.hasOwn(recs, "graph_proposal") && recs.graph_proposal !== undefined) {
      simGraphProposal = recs.graph_proposal ?? null;
    }
    return null;
  };

  let simInitSnapshot;
  try {
    simInitSnapshot = guest.snapshot();
  } catch (err) {
    return {
      ok: false,
      error: `initial guest.snapshot() failed: ${err instanceof Error ? err.message : String(err)}`,
    };
  }
  if (simInitSnapshot !== run.initial_snapshot) {
    return { ok: false, error: "initial snapshot mismatch against fresh guest" };
  }
  if ((await sha256Hex(simInitSnapshot)) !== run.initial_state_sha256) {
    return { ok: false, error: "initial state sha256 mismatch against fresh guest" };
  }
  const initRecErr = absorbSimRecords(readGuestRecords(guest));
  if (initRecErr) {
    return { ok: false, error: initRecErr };
  }

  let keyframesVerified = 0;
  for (const a of run.actions) {
    try {
      guest.update(a.player_id, a.command);
    } catch (err) {
      return {
        ok: false,
        error: `guest.update failed: ${err instanceof Error ? err.message : String(err)}`,
        seq: a.seq,
      };
    }

    let simSnap;
    try {
      simSnap = guest.snapshot();
    } catch (err) {
      return {
        ok: false,
        error: `guest.snapshot failed: ${err instanceof Error ? err.message : String(err)}`,
        seq: a.seq,
      };
    }
    const simHash = await sha256Hex(simSnap);
    if (simHash !== a.post_state_sha256) {
      return {
        ok: false,
        error: `state hash diverged at seq ${a.seq}`,
        seq: a.seq,
      };
    }

    const recErr = absorbSimRecords(readGuestRecords(guest));
    if (recErr) {
      return { ok: false, error: recErr, seq: a.seq };
    }

    if (keyframeBySeq.has(a.seq)) {
      const kf = keyframeBySeq.get(a.seq);
      if (simSnap !== kf.snapshot) {
        return {
          ok: false,
          error: `keyframe snapshot diverged at seq ${a.seq}`,
          seq: a.seq,
        };
      }
      keyframesVerified += 1;
    }
  }

  const simFinalSnapshot = guest.snapshot();
  if (simFinalSnapshot !== run.final_snapshot) {
    return { ok: false, error: "final snapshot mismatch against fresh guest" };
  }
  if ((await sha256Hex(simFinalSnapshot)) !== run.final_state_sha256) {
    return { ok: false, error: "final state sha256 mismatch against fresh guest" };
  }
  if (simPersistenceHint !== run.persistence_hint) {
    return {
      ok: false,
      error: `persistence_hint mismatch: recorded ${run.persistence_hint}, simulated ${simPersistenceHint}`,
    };
  }
  if (canonicalJson(simAppResult ?? null) !== canonicalJson(run.app_result ?? null)) {
    return { ok: false, error: "app_result mismatch against fresh guest" };
  }
  if (canonicalJson(simGraphProposal ?? null) !== canonicalJson(run.graph_proposal ?? null)) {
    return { ok: false, error: "graph_proposal mismatch against fresh guest" };
  }

  return {
    ok: true,
    actionsVerified: run.actions.length,
    keyframesVerified,
    persistenceHint: run.persistence_hint,
    appResult: cloneJsonValue(run.app_result ?? null),
    graphProposal: cloneJsonValue(run.graph_proposal ?? null),
  };
}
