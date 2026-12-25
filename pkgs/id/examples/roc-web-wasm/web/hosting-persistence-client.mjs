// Pure-ESM browser & Node client for `id-web` LAN hosting, online pool scaling,
// custody sync, instance lifecycle/pinning, epoch-fenced auto-saves,
// deterministic replays, and `IDBUNDLE/2` online backups. Persisted snapshots
// and replay frames remain opaque guest payloads per `../ABI.md` and
// `../../roc-world/ABI.md`.
//
// Zero DOM imports and zero Node-only imports: relies solely on standard
// Web/ES2020 APIs (`fetch`, `TextEncoder`, `Uint8Array`, `Uint32Array`,
// `DataView`, `URLSearchParams`).

const B3_IV = new Uint32Array([
  0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
  0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
]);
const B3_MSG_PERM = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];
const B3_CHUNK_START = 1;
const B3_CHUNK_END = 2;
const B3_PARENT = 4;
const B3_ROOT = 8;

const textEncoder = new TextEncoder();

function rotr32(x, n) {
  return ((x >>> n) | (x << (32 - n))) >>> 0;
}

function b3G(state, a, b, c, d, mx, my) {
  state[a] = (state[a] + state[b] + mx) >>> 0;
  state[d] = rotr32(state[d] ^ state[a], 16);
  state[c] = (state[c] + state[d]) >>> 0;
  state[b] = rotr32(state[b] ^ state[c], 12);
  state[a] = (state[a] + state[b] + my) >>> 0;
  state[d] = rotr32(state[d] ^ state[a], 8);
  state[c] = (state[c] + state[d]) >>> 0;
  state[b] = rotr32(state[b] ^ state[c], 7);
}

function b3Compress(cv, blockWords, counter, blockLen, flags) {
  const s = new Uint32Array([
    cv[0], cv[1], cv[2], cv[3], cv[4], cv[5], cv[6], cv[7],
    B3_IV[0], B3_IV[1], B3_IV[2], B3_IV[3],
    counter >>> 0, Math.floor(counter / 0x100000000) >>> 0,
    blockLen >>> 0, flags >>> 0,
  ]);
  const m = new Uint32Array(blockWords);
  for (let r = 0; r < 7; r += 1) {
    b3G(s, 0, 4, 8, 12, m[0], m[1]);
    b3G(s, 1, 5, 9, 13, m[2], m[3]);
    b3G(s, 2, 6, 10, 14, m[4], m[5]);
    b3G(s, 3, 7, 11, 15, m[6], m[7]);
    b3G(s, 0, 5, 10, 15, m[8], m[9]);
    b3G(s, 1, 6, 11, 12, m[10], m[11]);
    b3G(s, 2, 7, 8, 13, m[12], m[13]);
    b3G(s, 3, 4, 9, 14, m[14], m[15]);
    if (r < 6) {
      const next = new Uint32Array(16);
      for (let i = 0; i < 16; i += 1) next[i] = m[B3_MSG_PERM[i]];
      m.set(next);
    }
  }
  for (let i = 0; i < 8; i += 1) {
    s[i] = (s[i] ^ s[i + 8]) >>> 0;
    s[i + 8] = (s[i + 8] ^ cv[i]) >>> 0;
  }
  return s;
}

function bytesToWords16(buf, offset, len) {
  const block = new Uint8Array(64);
  block.set(buf.subarray(offset, offset + len), 0);
  const words = new Uint32Array(16);
  const dv = new DataView(block.buffer);
  for (let i = 0; i < 16; i += 1) words[i] = dv.getUint32(i * 4, true);
  return words;
}

function wordsToBytes32(words) {
  const out = new Uint8Array(32);
  const dv = new DataView(out.buffer);
  for (let i = 0; i < 8; i += 1) dv.setUint32(i * 4, words[i], true);
  return out;
}

function toBytes(input) {
  if (typeof input === "string") return textEncoder.encode(input);
  if (input instanceof Uint8Array) return input;
  if (ArrayBuffer.isView(input)) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  throw new TypeError("expected string, Uint8Array, TypedArray, or ArrayBuffer");
}

/**
 * Computes a 32-byte BLAKE3-256 digest using pure standard JavaScript.
 * @param {string | Uint8Array | ArrayBufferView | ArrayBuffer} input
 * @returns {Uint8Array}
 */
export function blake3Bytes(input) {
  const data = toBytes(input);

  const compressChunk = (chunk, counter, isOnly) => {
    let cv = new Uint32Array(B3_IV);
    const numBlocks = Math.max(1, Math.ceil(chunk.length / 64));
    for (let i = 0; i < numBlocks; i += 1) {
      const start = i * 64;
      const len = Math.min(64, chunk.length - start);
      let flags = 0;
      if (i === 0) flags |= B3_CHUNK_START;
      if (i === numBlocks - 1) flags |= B3_CHUNK_END;
      if (isOnly && i === numBlocks - 1) flags |= B3_ROOT;
      cv = b3Compress(cv, bytesToWords16(chunk, start, len), counter, len, flags).subarray(0, 8);
    }
    return cv;
  };

  const parentCv = (left, right, isRoot) => {
    const words = new Uint32Array(16);
    words.set(left, 0);
    words.set(right, 8);
    const flags = isRoot ? B3_PARENT | B3_ROOT : B3_PARENT;
    return b3Compress(B3_IV, words, 0, 64, flags).subarray(0, 8);
  };

  if (data.length <= 1024) {
    return wordsToBytes32(compressChunk(data, 0, true));
  }

  const stack = [];
  let chunkCounter = 0;
  let offset = 0;
  while (offset < data.length) {
    const end = Math.min(offset + 1024, data.length);
    const chunk = data.subarray(offset, end);
    const isLast = end === data.length;
    if (isLast) {
      let cv = compressChunk(chunk, chunkCounter, false);
      while (stack.length > 1) cv = parentCv(stack.pop(), cv, false);
      return wordsToBytes32(parentCv(stack.pop(), cv, true));
    }
    let cv = compressChunk(chunk, chunkCounter, false);
    chunkCounter += 1;
    let total = chunkCounter;
    while ((total & 1) === 0) {
      cv = parentCv(stack.pop(), cv, false);
      total >>>= 1;
    }
    stack.push(cv);
    offset = end;
  }
  return new Uint8Array(32);
}

/**
 * Computes lowercase 64-character hex BLAKE3-256 digest.
 * @param {string | Uint8Array | ArrayBufferView | ArrayBuffer} input
 * @returns {string}
 */
export function blake3Hex(input) {
  const bytes = blake3Bytes(input);
  let hex = "";
  for (let i = 0; i < bytes.length; i += 1) {
    hex += bytes[i].toString(16).padStart(2, "0");
  }
  return hex;
}

/**
 * Structured error matching the `id-web` `{ ok: false, error, message }` contract.
 */
export class HostingPersistenceError extends Error {
  /**
   * @param {{ status: number, code: string, message: string, body?: unknown }} opts
   */
  constructor({ status, code, message, body = null }) {
    super(message || code || `HTTP ${status}`);
    this.name = "HostingPersistenceError";
    this.status = status;
    this.code = code || `http_${status}`;
    this.body = body;
  }
}

function normalizeBaseUrl(baseUrl) {
  if (!baseUrl) return "";
  return String(baseUrl).replace(/\/+$/, "");
}

function encodeSeg(value, fieldName) {
  const trimmed = String(value ?? "").trim();
  if (!trimmed || trimmed === "." || trimmed === "..") {
    throw new HostingPersistenceError({
      status: 400,
      code: "invalid_identifier",
      message: !trimmed
        ? `${fieldName} must not be empty`
        : `${fieldName} must not be "." or ".."`,
    });
  }
  return encodeURIComponent(trimmed);
}

function normalizePolicyAlias(raw) {
  const normalized = String(raw ?? "").trim().toLowerCase();
  if (
    normalized === "pinned" ||
    normalized === "pinned_permanent" ||
    normalized === "pinned-permanent" ||
    normalized === "permanent"
  ) {
    return "pinned_permanent";
  }
  if (
    normalized === "autosaved" ||
    normalized === "auto_saved" ||
    normalized === "auto-saved"
  ) {
    return "auto_saved";
  }
  return normalized;
}

function compactObject(obj) {
  const out = {};
  for (const [k, v] of Object.entries(obj)) {
    if (v !== undefined) out[k] = v;
  }
  return out;
}

/**
 * Creates a client bound to `baseUrl` and `fetchImpl` (defaults to `globalThis.fetch`).
 * @param {{ baseUrl?: string, fetchImpl?: typeof fetch }} [options]
 */
export function createHostingPersistenceClient(options = {}) {
  const baseUrl = normalizeBaseUrl(options.baseUrl ?? "");
  const getFetch = () => {
    const fn = options.fetchImpl ?? globalThis.fetch;
    if (typeof fn !== "function") {
      throw new HostingPersistenceError({
        status: 0,
        code: "fetch_unavailable",
        message: "fetch implementation is not available",
      });
    }
    return fn;
  };

  async function parseJsonResponse(resp, fallbackMessage) {
    const contentType = String(resp.headers?.get?.("content-type") ?? "").toLowerCase();
    if (resp.status === 204 && resp.ok) {
      return { ok: true };
    }
    const rawText = typeof resp.text === "function" ? await resp.text() : "";
    const isHtml =
      contentType.includes("text/html") || /^\s*(?:<!doctype\b|<html\b)/i.test(rawText);
    if (resp.ok && rawText === "" && !isHtml) {
      return { ok: true };
    }
    let parsed = null;
    if (rawText !== "" && !isHtml) {
      try {
        parsed = JSON.parse(rawText);
      } catch {
        parsed = null;
      }
    }
    if (!resp.ok) {
      const errorText = rawText.trim();
      throw new HostingPersistenceError({
        status: resp.status,
        code: parsed?.error ?? `http_${resp.status}`,
        message: parsed?.message ?? (errorText || fallbackMessage),
        body: parsed ?? (errorText ? { ok: false, message: errorText } : null),
      });
    }
    if (isHtml || parsed === null) {
      throw new HostingPersistenceError({
        status: resp.status,
        code: "invalid_json",
        message: isHtml ? "expected JSON response, received HTML" : "failed to parse JSON response",
        body: rawText,
      });
    }
    if (parsed && parsed.ok === false) {
      throw new HostingPersistenceError({
        status: resp.status,
        code: parsed.error ?? `http_${resp.status}`,
        message: parsed.message ?? fallbackMessage,
        body: parsed,
      });
    }
    return parsed;
  }

  async function requestJson(method, path, body) {
    const url = `${baseUrl}${path}`;
    const init = {
      method,
      credentials: "same-origin",
      headers: { Accept: "application/json" },
    };
    if (body !== undefined) {
      init.headers["Content-Type"] = "application/json";
      init.body = JSON.stringify(body);
    }
    const resp = await getFetch()(url, init);
    return parseJsonResponse(resp, `Request failed (${resp.status})`);
  }

  async function requestBinaryJson(method, path, rawBytes) {
    const url = `${baseUrl}${path}`;
    const payload = toBytes(rawBytes);
    const resp = await getFetch()(url, {
      method,
      credentials: "same-origin",
      headers: {
        Accept: "application/json",
        "Content-Type": "application/octet-stream",
      },
      body: payload,
    });
    return parseJsonResponse(resp, `Binary upload failed (${resp.status})`);
  }

  return {
    // --- 1. LAN host / directory / telemetry ---
    listLanGames() {
      return requestJson("GET", "/api/hosting/lan/games");
    },

    hostLanGame(opts) {
      return requestJson(
        "POST",
        "/api/hosting/lan/host",
        compactObject({
          app_id: opts.appId ?? opts.app_id,
          world_id: opts.worldId ?? opts.world_id,
          title: opts.title,
          max_players: opts.maxPlayers ?? opts.max_players,
          relay_urls: opts.relayUrls ?? opts.relay_urls,
          lan_addrs: opts.lanAddrs ?? opts.lan_addrs,
          shape: opts.shape,
          persistence: opts.persistence,
          ttl_secs: opts.ttlSecs ?? opts.ttl_secs,
          auto_create_persistence: Boolean(
            opts.autoCreatePersistence ?? opts.auto_create_persistence ?? false,
          ),
        }),
      );
    },

    updateLanTelemetry(opts) {
      return requestJson(
        "POST",
        "/api/hosting/lan/telemetry",
        compactObject({
          instance_id: opts.instanceId ?? opts.instance_id,
          target_shape: opts.targetShape ?? opts.target_shape,
          relay_urls: opts.relayUrls ?? opts.relay_urls,
          ttl_secs: opts.ttlSecs ?? opts.ttl_secs,
          path: opts.path,
          rtt_ms: opts.rttMs ?? opts.rtt_ms,
          remote_addr: opts.remoteAddr ?? opts.remote_addr,
        }),
      );
    },

    // --- 2. Online pool scaling / load / custody sync / multi-node ---
    listPoolInstances() {
      return requestJson("GET", "/api/hosting/pool/instances");
    },

    routeParticipant(opts) {
      return requestJson(
        "POST",
        "/api/hosting/pool/route",
        compactObject({
          app_id: opts.appId ?? opts.app_id,
          role: opts.role,
          journal_tip: opts.journalTip ?? opts.journal_tip,
        }),
      );
    },

    scalePool(opts) {
      return requestJson(
        "POST",
        "/api/hosting/pool/scale",
        compactObject({
          app_id: opts.appId ?? opts.app_id,
          overload: opts.overload,
          journal_tip: opts.journalTip ?? opts.journal_tip,
          drain_idle: Boolean(opts.drainIdle ?? opts.drain_idle ?? false),
          idle_advance_ms: opts.idleAdvanceMs ?? opts.idle_advance_ms,
        }),
      );
    },

    updatePoolLoad(opts) {
      return requestJson(
        "POST",
        "/api/hosting/pool/load",
        compactObject({
          instance_id: opts.instanceId ?? opts.instance_id,
          active_players: opts.activePlayers ?? opts.active_players,
          active_spectators: opts.activeSpectators ?? opts.active_spectators,
          last_sequence: opts.lastSequence ?? opts.last_sequence,
          graph_head_hex: opts.graphHeadHex ?? opts.graph_head_hex,
          drain: opts.drain !== undefined ? Boolean(opts.drain) : undefined,
        }),
      );
    },

    getSyncCustody() {
      return requestJson("GET", "/api/hosting/sync/custody");
    },

    triggerCustodySync(opts) {
      return requestJson(
        "POST",
        "/api/hosting/sync/trigger",
        compactObject({
          item_id: opts.itemId ?? opts.item_id,
          payload: opts.payload,
          backup_manifest_hex: opts.backupManifestHex ?? opts.backup_manifest_hex,
          ack_peer: opts.ackPeer ?? opts.ack_peer,
          retain_until_ms: opts.retainUntilMs ?? opts.retain_until_ms,
        }),
      );
    },

    attestHost(opts) {
      return requestJson(
        "POST",
        "/api/hosting/multi-node/attest",
        compactObject({
          attestation: opts.attestation,
          pin_host_label: opts.pinHostLabel ?? opts.pin_host_label,
        }),
      );
    },

    listMultiNodeSessions() {
      return requestJson("GET", "/api/hosting/multi-node/sessions");
    },

    // --- 3. Instances & pinning ---
    createInstance(opts) {
      return requestJson(
        "POST",
        "/api/instances",
        compactObject({
          instance_id: opts.instanceId ?? opts.instance_id,
          app_id: opts.appId ?? opts.app_id,
          world_id: opts.worldId ?? opts.world_id,
          policy: opts.policy,
          pin_reason: opts.pinReason ?? opts.pin_reason,
          keep_latest_checkpoints:
            opts.keepLatestCheckpoints ?? opts.keep_latest_checkpoints,
          write_lease_epoch: opts.writeLeaseEpoch ?? opts.write_lease_epoch,
        }),
      );
    },

    listInstances({ summary = false } = {}) {
      return requestJson("GET", summary ? "/api/instances?summary=1" : "/api/instances");
    },

    getInstance(id) {
      return requestJson("GET", `/api/instances/${encodeSeg(id, "instance_id")}`);
    },

    setInstancePolicy(id, opts) {
      const targetPolicy = String(opts.policy ?? "").trim();
      const reason = String(opts.reason ?? "").trim();
      const hasCamel =
        Object.prototype.hasOwnProperty.call(opts, "allowDemotion") &&
        opts.allowDemotion !== undefined;
      const hasSnake =
        Object.prototype.hasOwnProperty.call(opts, "allow_demotion") &&
        opts.allow_demotion !== undefined;
      const allowDemotion =
        (hasCamel || hasSnake) &&
        (!hasCamel || opts.allowDemotion === true) &&
        (!hasSnake || opts.allow_demotion === true);
      const currentPolicy = opts.currentPolicy ?? opts.current_policy;
      const isDemotion =
        normalizePolicyAlias(currentPolicy) === "pinned_permanent" &&
        normalizePolicyAlias(targetPolicy) !== "pinned_permanent";
      if (!reason) {
        throw new HostingPersistenceError({
          status: 400,
          code: "missing_reason",
          message: "reason is required to update instance policy",
        });
      }
      if (isDemotion && !allowDemotion) {
        throw new HostingPersistenceError({
          status: 409,
          code: "demotion_not_authorized",
          message:
            "demoting a pinned_permanent instance requires explicit allowDemotion: true",
        });
      }
      return requestJson(
        "POST",
        `/api/instances/${encodeSeg(id, "instance_id")}/policy`,
        compactObject({
          policy: targetPolicy,
          reason,
          allow_demotion: allowDemotion,
          keep_latest_checkpoints:
            opts.keepLatestCheckpoints ?? opts.keep_latest_checkpoints,
        }),
      );
    },

    // --- 4. Auto-save to graph ---
    putAutoSave(id, opts) {
      return requestJson(
        "POST",
        `/api/instances/${encodeSeg(id, "instance_id")}/autosave`,
        compactObject({
          seq: opts.seq,
          tick: opts.tick,
          schema_version: opts.schemaVersion ?? opts.schema_version,
          write_lease_epoch: opts.writeLeaseEpoch ?? opts.write_lease_epoch,
          state: opts.state,
          milestone: Boolean(opts.milestone ?? false),
        }),
      );
    },

    getLatestAutoSave(id) {
      return requestJson(
        "GET",
        `/api/instances/${encodeSeg(id, "instance_id")}/autosave/latest`,
      );
    },

    listAutoSaves(id) {
      return requestJson("GET", `/api/instances/${encodeSeg(id, "instance_id")}/autosaves`);
    },

    // --- 5. Replay & seek ---
    appendReplayFrame(id, opts) {
      const keyframeState = opts.keyframeState ?? opts.keyframe_state;
      const initialState = opts.initialState ?? opts.initial_state;
      const postStateBlake3 =
        opts.postStateBlake3 ??
        opts.post_state_blake3 ??
        (typeof keyframeState === "string" ? blake3Hex(keyframeState) : undefined);
      const initialStateBlake3 =
        opts.initialStateBlake3 ??
        opts.initial_state_blake3 ??
        (typeof initialState === "string" ? blake3Hex(initialState) : undefined);
      return requestJson(
        "POST",
        `/api/instances/${encodeSeg(id, "instance_id")}/replay/frame`,
        compactObject({
          seq: opts.seq,
          tick: opts.tick,
          actor: opts.actor,
          action: opts.action,
          post_state_blake3: postStateBlake3,
          keyframe_state: keyframeState,
          initial_state: initialState,
          initial_state_blake3: initialStateBlake3,
          seal_segment: Boolean(opts.sealSegment ?? opts.seal_segment ?? false),
          initial_seed: opts.initialSeed ?? opts.initial_seed,
          keyframe_interval: opts.keyframeInterval ?? opts.keyframe_interval,
        }),
      );
    },

    getReplay(id) {
      return requestJson("GET", `/api/instances/${encodeSeg(id, "instance_id")}/replay`);
    },

    verifyReplay(id) {
      return requestJson(
        "GET",
        `/api/instances/${encodeSeg(id, "instance_id")}/replay/verify`,
      );
    },

    seekReplay(id, opts = {}) {
      const params = new URLSearchParams();
      if (opts.seq !== undefined && opts.seq !== null) {
        params.set("seq", String(opts.seq));
      } else if (opts.tick !== undefined && opts.tick !== null) {
        params.set("tick", String(opts.tick));
      } else {
        throw new HostingPersistenceError({
          status: 400,
          code: "missing_seek_target",
          message: "specify seq or tick when seeking replay",
        });
      }
      return requestJson(
        "GET",
        `/api/instances/${encodeSeg(id, "instance_id")}/replay/seek?${params.toString()}`,
      );
    },

    // --- 6. IDBUNDLE/2 online backups ---
    createBackup(backupId) {
      const trimmed = backupId == null ? "" : String(backupId).trim();
      const body = trimmed ? { backup_id: trimmed } : {};
      return requestJson("POST", "/api/backup/create", body);
    },

    listBackups() {
      return requestJson("GET", "/api/backup/list");
    },

    async downloadBackup(backupId) {
      const url = `${baseUrl}/api/backup/${encodeSeg(backupId, "backup_id")}/download`;
      const resp = await getFetch()(url, {
        method: "GET",
        credentials: "same-origin",
      });
      if (!resp.ok) {
        await parseJsonResponse(resp, `Backup download failed (${resp.status})`);
      }
      const buf = await resp.arrayBuffer();
      return {
        bytes: new Uint8Array(buf),
        archiveBlake3: resp.headers?.get?.("x-id-archive-blake3") ?? null,
        contentType: resp.headers?.get?.("content-type") ?? null,
      };
    },

    verifyBackup(bytes, { store = false } = {}) {
      const qs = store ? "?store=1" : "";
      return requestBinaryJson("POST", `/api/backup/verify${qs}`, bytes);
    },

    restoreBackup(bytes, { noAutoPin = false } = {}) {
      const qs = noAutoPin ? "?no_auto_pin=1" : "";
      return requestBinaryJson("POST", `/api/backup/restore${qs}`, bytes);
    },

    deleteBackup(backupId) {
      return requestJson(
        "DELETE",
        `/api/backup/${encodeSeg(backupId, "backup_id")}`,
      );
    },
  };
}

const defaultClient = createHostingPersistenceClient();

export const listLanGames = () => defaultClient.listLanGames();
export const hostLanGame = (opts) => defaultClient.hostLanGame(opts);
export const updateLanTelemetry = (opts) => defaultClient.updateLanTelemetry(opts);
export const listPoolInstances = () => defaultClient.listPoolInstances();
export const routeParticipant = (opts) => defaultClient.routeParticipant(opts);
export const scalePool = (opts) => defaultClient.scalePool(opts);
export const updatePoolLoad = (opts) => defaultClient.updatePoolLoad(opts);
export const getSyncCustody = () => defaultClient.getSyncCustody();
export const triggerCustodySync = (opts) => defaultClient.triggerCustodySync(opts);
export const attestHost = (opts) => defaultClient.attestHost(opts);
export const listMultiNodeSessions = () => defaultClient.listMultiNodeSessions();
export const createInstance = (opts) => defaultClient.createInstance(opts);
export const listInstances = (opts) => defaultClient.listInstances(opts);
export const getInstance = (id) => defaultClient.getInstance(id);
export const setInstancePolicy = (id, opts) => defaultClient.setInstancePolicy(id, opts);
export const putAutoSave = (id, opts) => defaultClient.putAutoSave(id, opts);
export const getLatestAutoSave = (id) => defaultClient.getLatestAutoSave(id);
export const listAutoSaves = (id) => defaultClient.listAutoSaves(id);
export const appendReplayFrame = (id, opts) => defaultClient.appendReplayFrame(id, opts);
export const getReplay = (id) => defaultClient.getReplay(id);
export const verifyReplay = (id) => defaultClient.verifyReplay(id);
export const seekReplay = (id, opts) => defaultClient.seekReplay(id, opts);
export const createBackup = (backupId) => defaultClient.createBackup(backupId);
export const listBackups = () => defaultClient.listBackups();
export const downloadBackup = (backupId) => defaultClient.downloadBackup(backupId);
export const verifyBackup = (bytes, opts) => defaultClient.verifyBackup(bytes, opts);
export const restoreBackup = (bytes, opts) => defaultClient.restoreBackup(bytes, opts);
export const deleteBackup = (backupId) => defaultClient.deleteBackup(backupId);
