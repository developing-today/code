// Launchpad universal id.run/v1 Replay Viewer, Bounded Local Cache (id-runs-v1),
// Consent-Gated Sync Client, and Readback-Verified Clear Cache UI.
// Zero inline styles/scripts; works embedded in player.mjs, in /try/runs/:id?format=html,
// inside ID-Midway.html (offline), and in pure Node test harnesses with injected deps.

import { mountReplayOverlay } from "./replay-overlay.mjs";

const RUN_CACHE_DB = "id-runs-v1";
const RUN_CACHE_STORE = "runs";
const ACTIVITY_DB = "id-activity-v1";
const ACTIVITY_STORE = "bodies";
const PROGRESS_DB = "id-player-progress";
const PROGRESS_STORE = "working";
const ACTIVITY_LS_PREFIX = "id-activity/v1/";
const CONSENT_KEY = "id.runs.consent.v1";

export const RUN_CACHE_MAX_BYTES = 16 * 1024 * 1024;
export const RUN_CACHE_MAX_RUNS = 100;

const utf8 = new TextEncoder();

export function formatBytes(bytes) {
  const n = Number(bytes) || 0;
  if (n === 0) return "0 B";
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(2)} MB`;
}

function byteLengthOf(value) {
  if (value == null) return 0;
  if (typeof value === "string") return utf8.encode(value).length;
  if (ArrayBuffer.isView(value) || value instanceof ArrayBuffer) return value.byteLength;
  return utf8.encode(JSON.stringify(value)).length;
}

function stampByteLength(copy) {
  copy.byteLength = 0;
  let len = byteLengthOf(copy);
  copy.byteLength = len;
  let exact = byteLengthOf(copy);
  if (exact !== len) {
    copy.byteLength = exact;
    exact = byteLengthOf(copy);
    copy.byteLength = exact;
  }
  return exact;
}

function safeStorage(getStorage) {
  try {
    return typeof getStorage === "function" ? getStorage() : globalThis.localStorage ?? null;
  } catch {
    return null;
  }
}

async function openIdb(idb, name, onUpgrade) {
  if (!idb || typeof idb.open !== "function") return null;
  return await new Promise((resolve, reject) => {
    const req = idb.open(name, 1);
    req.onupgradeneeded = () => onUpgrade?.(req.result);
    req.onsuccess = () => resolve(req.result);
    req.onerror = req.onblocked = () => reject(req.error || new Error("IndexedDB unavailable"));
  });
}

async function withExistingStore(idb, dbName, storeName, mode, fn) {
  if (!idb || typeof idb.open !== "function") return null;
  const db = await new Promise((resolve, reject) => {
    const req = idb.open(dbName, 1);
    let createdOnOpen = false;
    req.onupgradeneeded = () => {
      createdOnOpen = true;
      if (!req.result.objectStoreNames.contains(storeName)) {
        req.result.createObjectStore(storeName);
      }
    };
    req.onsuccess = () => {
      const conn = req.result;
      if (createdOnOpen && !conn.objectStoreNames.contains(storeName)) {
        conn.close();
        resolve(null);
        return;
      }
      resolve(conn);
    };
    req.onerror = req.onblocked = () => reject(req.error || new Error("IndexedDB unavailable"));
  });
  if (!db) return null;
  try {
    if (!db.objectStoreNames.contains(storeName)) return null;
    return await new Promise((resolve, reject) => {
      const tx = db.transaction(storeName, mode);
      const store = tx.objectStore(storeName);
      const out = fn(store, tx);
      tx.oncomplete = () => resolve(typeof out === "function" ? out() : out?.result);
      tx.onabort = () => reject(tx.error || new Error("IndexedDB transaction aborted"));
    });
  } finally {
    db.close();
  }
}

// A saved archive and an acknowledged score are separate receipts.
function settledRun(row) {
  return row.synced && (row.verified || !row.verifyAfter &&
    !["verification_pending", "rank_pending", "issuer_unavailable", "board_unavailable", "rate_limited", "error"].includes(row.verificationStatus) &&
    !(row.verifyAttempts >= 3 && !row.verificationStatus));
}

function runLabel(row) {
  if (row.verified) return "verified";
  if (!row.synced) return "local";
  if (!settledRun(row)) return row.verificationStatus === "rank_pending" ? "rank pending" : "score check pending";
  if (["diverged", "divergent"].includes(row.verificationStatus)) return "score rejected · replay differs";
  if (row.verificationStatus === "offline_replayed") return "offline replay checked · unranked";
  return row.verifyDone ? "unranked" : "synced";
}

// A binding belongs to the run that actually delivered the answer. Keep
// it outside id.run/v1, whose events may be exported, ranked or uploaded.
const graphJournals = new WeakMap();

function graphBindingChecksum(api, runId, request, frame, binding) {
  return api.sha256HexSync(api.canonicalRunJson([runId, request, frame, binding]));
}

export function resolveGraphRead(session, call, value, binding, api) {
  const frame = call.resolve(value);
  if (!frame || !binding || session.truncated) return;
  if (!graphJournals.has(session)) graphJournals.set(session, []);
  graphJournals.get(session).push({ completion: frame.seq, binding,
    sha256: graphBindingChecksum(api, session.runId, call.request, frame, binding) });
}

// Snapshot with exportBundle(), before the local write joins its queue.
// Truncated transcripts may have already dropped the issuing checkpoint.
export function localGraphFields(session) {
  const entries = graphJournals.get(session);
  return entries && !session.truncated ? { graphBindings: entries.slice() } : {};
}

// Check accidental corruption and mismatched runs without consulting a
// resolver. This checksum cannot confer authority or ranking eligibility.
function verifyLocalGraph(record, api) {
  const entries = record.graphBindings;
  if (entries === undefined) return; // Older runs contain just the guest answer.
  const invalid = () => { throw Error("The saved graph binding does not match this replay."); };
  if (record.runId !== record.header.runId || !Array.isArray(entries) || !entries.length) invalid();
  const pending = new Map();
  let index = 0;
  for (const frame of record.frames) {
    const { effect, event } = frame.payload ?? {};
    if (effect?.stream !== "graph.get") continue;
    if (effect.op === "issue") {
      pending.set(effect.id, effect.request);
      continue;
    }
    const request = pending.get(effect.id);
    pending.delete(effect.id);
    if (effect.op !== "resolve" || !request?.args?.name) continue;
    const row = entries[index++];
    if (row?.completion !== frame.seq || !row.binding ||
        row.sha256 !== graphBindingChecksum(api, record.runId, request, frame, row.binding) ||
        event?.value?.name !== request.args.name || event.value.version !== row.binding.version ||
        event.value.via !== row.binding.via) invalid();
  }
  if (index !== entries.length) invalid();
}

// All local entry points pass through the same check and projection.
// Only this public transcript can reach a viewer, upload or download.
export function localReplayBundle(record, api) {
  verifyLocalGraph(record, api);
  const { format = "id.run/v1", header, frames, summary } = record;
  return { format, header, frames, summary };
}

function createMemoryRunStore({ maxBytes, maxRuns, belongs }) {
  const rows = new Map();
  function totalBytes() {
    let sum = 0;
    for (const r of rows.values()) sum += r.byteLength || 0;
    return sum;
  }
  return {
    volatile: true,
    async putRun(record) {
      if (!belongs(record)) return { stored: false, reason: "unavailable" };
      const copy = structuredClone(record);
      copy.updatedAt = copy.updatedAt ?? Date.now();
      const bytes = stampByteLength(copy);
      if (bytes > maxBytes) {
        return { stored: false, reason: "exceeds_max_bytes", byteLength: bytes, maxBytes, evictedRunIds: [], evictedUnsyncedCount: 0 };
      }
      rows.delete(copy.runId);
      const evictedRunIds = [];
      let evictedUnsyncedCount = 0;
      const ordered = [...rows.values()].sort(
        (a, b) => Boolean(settledRun(b)) === Boolean(settledRun(a))
          ? (a.updatedAt - b.updatedAt) || a.runId.localeCompare(b.runId)
          : (settledRun(a) ? -1 : 1),
      );
      let curBytes = totalBytes();
      while ((rows.size + 1 > maxRuns || curBytes + bytes > maxBytes) && ordered.length) {
        const victim = ordered.shift();
        rows.delete(victim.runId);
        curBytes -= victim.byteLength || 0;
        evictedRunIds.push(victim.runId);
        if (!settledRun(victim)) evictedUnsyncedCount++;
      }
      rows.set(copy.runId, copy);
      return { stored: true, byteLength: bytes, evictedRunIds, evictedUnsyncedCount };
    },
    async getRun(runId) {
      const r = rows.get(runId);
      return belongs(r) ? structuredClone(r) : null;
    },
    async listRuns({ appId, limit = 50 } = {}) {
      return [...rows.values()]
        .filter((r) => belongs(r) && (!appId || r.appId === appId))
        .sort((a, b) => (b.updatedAt - a.updatedAt) || (b.startedAt - a.startedAt))
        .slice(0, limit)
        .map((r) => structuredClone(r));
    },
    async deleteRun(runId) {
      return belongs(rows.get(runId)) && rows.delete(runId);
    },
    async clearRuns() {
      for (const [id, row] of rows) if (belongs(row)) rows.delete(id);
    },
    async stats() {
      let bytes = 0, syncedCount = 0, syncedBytes = 0, unsyncedCount = 0, unsyncedBytes = 0;
      let count = 0;
      for (const r of rows.values()) {
        if (!belongs(r)) continue;
        count++;
        const b = r.byteLength || byteLengthOf(r);
        bytes += b;
        if (settledRun(r)) { syncedCount++; syncedBytes += b; }
        else { unsyncedCount++; unsyncedBytes += b; }
      }
      return { count, bytes, syncedCount, syncedBytes, unsyncedCount, unsyncedBytes };
    },
  };
}

/**
 * Bounded IndexedDB run store (`id-runs-v1`) with FIFO eviction (synced first, then oldest unsynced).
 */
export function createLocalRunStore({
  idb = safeStorage(() => globalThis.indexedDB),
  maxBytes = RUN_CACHE_MAX_BYTES,
  maxRuns = RUN_CACHE_MAX_RUNS,
  ownerId = () => "local",
  activityScope,
  guestProgress = false,
} = {}) {
  // Bind a store to the profile that opened it. Losing that profile locks
  // the handle, including reads already waiting for IndexedDB to complete.
  // Standalone viewers cannot enumerate a signed-in player's local runs.
  const owner = ownerId();
  const scope = activityScope ?? owner;
  const scoped = scope === "local" || scope === owner && accountScope.test(owner);
  const cacheProfile = Object.freeze({
    current: () => Boolean(owner && ownerId() === owner),
    activity: scoped ? scope : null,
    progress: !scoped ? null : owner !== "local" ? owner : guestProgress ? "guest" : "device",
  });
  const belongs = row => Boolean(row && cacheProfile.current() &&
    (row.header ? row.header.participants?.[0]?.playerId : "local") === owner);
  if (!idb || typeof idb.open !== "function") {
    return { ...createMemoryRunStore({ maxBytes, maxRuns, belongs }), cacheProfile };
  }
  const open = () =>
    openIdb(idb, RUN_CACHE_DB, (db) => {
      if (!db.objectStoreNames.contains(RUN_CACHE_STORE)) {
        const store = db.createObjectStore(RUN_CACHE_STORE, { keyPath: "runId" });
        store.createIndex("byUpdated", "updatedAt");
      }
    });

  return {
    volatile: false,
    cacheProfile,
    async putRun(record) {
      const db = await open();
      try {
        return await new Promise((resolve, reject) => {
          const tx = db.transaction(RUN_CACHE_STORE, "readwrite");
          const store = tx.objectStore(RUN_CACHE_STORE);
          const copy = structuredClone(record);
          copy.updatedAt = copy.updatedAt ?? Date.now();
          const bytes = stampByteLength(copy);
          let result = { stored: true, byteLength: bytes, evictedRunIds: [], evictedUnsyncedCount: 0 };
          if (bytes > maxBytes) {
            result = { stored: false, reason: "exceeds_max_bytes", byteLength: bytes, maxBytes, evictedRunIds: [], evictedUnsyncedCount: 0 };
            resolve(result);
            return;
          }
          const allReq = store.getAll();
          allReq.onsuccess = () => {
            const all = allReq.result || [];
            if (!belongs(copy) || all.some(r => r.runId === copy.runId && !belongs(r))) {
              result = { stored: false, reason: "unavailable" };
              return;
            }
            const existing = all.filter(r => r.runId !== copy.runId);
            let curBytes = existing.reduce((acc, r) => acc + (r.byteLength ?? byteLengthOf(r)), 0);
            let curCount = existing.length;
            const candidates = existing.filter(belongs).sort((a, b) => {
              if (Boolean(settledRun(a)) !== Boolean(settledRun(b))) return settledRun(a) ? -1 : 1;
              return ((a.updatedAt || 0) - (b.updatedAt || 0)) || String(a.runId).localeCompare(String(b.runId));
            });
            while ((curCount + 1 > maxRuns || curBytes + bytes > maxBytes) && candidates.length) {
              const victim = candidates.shift();
              curCount--;
              curBytes -= victim.byteLength ?? byteLengthOf(victim);
              result.evictedRunIds.push(victim.runId);
              if (!settledRun(victim)) result.evictedUnsyncedCount++;
            }
            // Keep the global byte/count cap without evicting another
            // account's pending work or disclosing its run IDs.
            if (curCount + 1 > maxRuns || curBytes + bytes > maxBytes) {
              result = { stored: false, reason: "cache_full" };
              return;
            }
            for (const id of result.evictedRunIds) store.delete(id);
            store.put(copy);
          };
          tx.oncomplete = () => resolve(result);
          tx.onabort = () => reject(tx.error || new Error("Failed storing local run"));
        });
      } finally {
        db.close();
      }
    },
    async getRun(runId) {
      const db = await open();
      try {
        return await new Promise((resolve, reject) => {
          const tx = db.transaction(RUN_CACHE_STORE, "readonly");
          const req = tx.objectStore(RUN_CACHE_STORE).get(runId);
          tx.oncomplete = () => resolve(belongs(req.result) ? req.result : null);
          tx.onabort = () => reject(tx.error);
        });
      } finally {
        db.close();
      }
    },
    async listRuns({ appId, limit = 50 } = {}) {
      const db = await open();
      try {
        return await new Promise((resolve, reject) => {
          const tx = db.transaction(RUN_CACHE_STORE, "readonly");
          const req = tx.objectStore(RUN_CACHE_STORE).getAll();
          tx.oncomplete = () => {
            const list = (req.result || [])
              .filter((r) => belongs(r) && (!appId || r.appId === appId))
              .sort((a, b) => ((b.updatedAt || 0) - (a.updatedAt || 0)) || ((b.startedAt || 0) - (a.startedAt || 0)))
              .slice(0, limit);
            resolve(list);
          };
          tx.onabort = () => reject(tx.error);
        });
      } finally {
        db.close();
      }
    },
    async deleteRun(runId) {
      const db = await open();
      try {
        return await new Promise((resolve, reject) => {
          const tx = db.transaction(RUN_CACHE_STORE, "readwrite");
          const store = tx.objectStore(RUN_CACHE_STORE);
          const req = store.get(runId);
          req.onsuccess = () => { if (belongs(req.result)) store.delete(runId); };
          tx.oncomplete = () => resolve(belongs(req.result));
          tx.onabort = () => reject(tx.error);
        });
      } finally {
        db.close();
      }
    },
    async clearRuns() {
      const db = await open();
      try {
        await new Promise((resolve, reject) => {
          const tx = db.transaction(RUN_CACHE_STORE, "readwrite");
          const store = tx.objectStore(RUN_CACHE_STORE);
          const req = store.getAll();
          req.onsuccess = () => {
            for (const row of req.result || []) if (belongs(row)) store.delete(row.runId);
          };
          tx.oncomplete = () => resolve();
          tx.onabort = () => reject(tx.error);
        });
      } finally {
        db.close();
      }
    },
    async stats() {
      const db = await open();
      try {
        return await new Promise((resolve, reject) => {
          const tx = db.transaction(RUN_CACHE_STORE, "readonly");
          const req = tx.objectStore(RUN_CACHE_STORE).getAll();
          tx.oncomplete = () => {
            let bytes = 0, syncedCount = 0, syncedBytes = 0, unsyncedCount = 0, unsyncedBytes = 0;
            const list = (req.result || []).filter(belongs);
            for (const r of list) {
              const b = r.byteLength ?? byteLengthOf(r);
              bytes += b;
              if (settledRun(r)) { syncedCount++; syncedBytes += b; }
              else { unsyncedCount++; unsyncedBytes += b; }
            }
            resolve({ count: list.length, bytes, syncedCount, syncedBytes, unsyncedCount, unsyncedBytes });
          };
          tx.onabort = () => reject(tx.error);
        });
      } finally {
        db.close();
      }
    },
  };
}

const localProfile = Object.freeze({ current: () => true, activity: "local", progress: "device" });
const accountScope = /^u-[a-f0-9]{64}$/;

function checkProfile(profile) {
  if (!profile.current()) throw Error("Profile changed. Reopen to manage this cache.");
}

// Match the exact slot written by enableRecovery, including fixed deals.
// Unverified, directed and unrecognizable legacy slots have no provable owner.
function activityHeads(storage, profile) {
  const heads = [];
  if (!storage || !(profile.activity === "local" || accountScope.test(profile.activity))) return heads;
  for (let i = 0; i < storage.length; i++) {
    const key = storage.key(i);
    if (!key?.startsWith(ACTIVITY_LS_PREFIX)) continue;
    const slot = key.slice(ACTIVITY_LS_PREFIX.length);
    const match = /^[a-z0-9][a-z0-9-]{0,79}(?:\/(local|u-[a-f0-9]{64})(\.deal-\d{1,16})?)?$/.exec(slot);
    if (!match || (match[1] ?? "local") !== profile.activity || (match[1] === "local" && !match[2])) continue;
    const value = storage.getItem(key);
    if (value === null) continue;
    // Follow only this slot's immutable body. A bare key, an orphan, or
    // another slot's pointer cannot establish ownership of a stored body.
    const prefix = "@body/" + slot + "/";
    const body = value.startsWith(prefix) &&
      /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/.test(value.slice(prefix.length));
    heads.push({ key, value, body });
  }
  return heads;
}

async function pendingProgress(idb, profile) {
  const rows = [];
  if (!["guest", "device"].includes(profile.progress) && !accountScope.test(profile.progress)) return rows;
  await withExistingStore(idb, PROGRESS_DB, PROGRESS_STORE, "readonly", store => {
    const keys = store.getAllKeys();
    keys.onsuccess = () => {
      if (!profile.current()) return;
      for (const key of keys.result) {
        if (!Array.isArray(key) || key.length !== 3 || key[0] !== profile.progress) continue;
        const get = store.get(key);
        get.onsuccess = () => {
          if (profile.current() && get.result?.unsent && !get.result.claimed) rows.push(get.result);
        };
      }
    };
  });
  return rows;
}

/**
 * Exact byte usage meter across id-runs-v1, id-activity-v1/id-activity/v1/*,
 * and unsent id-player-progress rows. Never touches id-launchpad-device or manual saves.
 */
export async function measureLocalCache({
  idb = safeStorage(() => globalThis.indexedDB),
  storage = safeStorage(),
  runStore = null,
} = {}) {
  const profile = runStore?.cacheProfile ?? localProfile;
  checkProfile(profile);
  let runsCount = 0, runsBytes = 0;
  let syncedCount = 0, syncedBytes = 0;
  let unsyncedCount = 0, unsyncedBytes = 0;

  if (runStore && typeof runStore.stats === "function") {
    try {
      const s = await runStore.stats();
      runsCount = s.count;
      runsBytes = s.bytes;
      syncedCount = s.syncedCount;
      syncedBytes = s.syncedBytes;
      unsyncedCount = s.unsyncedCount;
      unsyncedBytes = s.unsyncedBytes;
    } catch { /* storage-blocked IndexedDB falls back to zero */ }
  } else {
    const runRows = await withExistingStore(idb, RUN_CACHE_DB, RUN_CACHE_STORE, "readonly", (s) => s.getAll()).catch(() => null);
    if (Array.isArray(runRows)) {
      for (const r of runRows) {
        if (r.header && r.header.participants?.[0]?.playerId !== "local") continue;
        runsCount++;
        const b = r.byteLength ?? byteLengthOf(r);
        runsBytes += b;
        if (settledRun(r)) { syncedCount++; syncedBytes += b; }
        else { unsyncedCount++; unsyncedBytes += b; }
      }
    }
  }

  checkProfile(profile);
  const heads = activityHeads(storage, profile);
  let activityCount = heads.length;
  let activityBytes = heads.reduce((n, head) => n + byteLengthOf(head.key) + byteLengthOf(head.value), 0);
  if (heads.some(head => head.body)) {
    await withExistingStore(idb, ACTIVITY_DB, ACTIVITY_STORE, "readonly", store => {
      if (!profile.current()) return;
      for (const { value, body } of heads) if (body) {
        const get = store.get(value);
        get.onsuccess = () => {
          if (profile.current() && get.result !== undefined) {
            activityCount++;
            activityBytes += byteLengthOf(get.result);
          }
        };
      }
    });
  }
  checkProfile(profile);
  const progress = await pendingProgress(idb, profile);
  checkProfile(profile);
  const unsentProgressCount = progress.length;
  const unsentProgressBytes = progress.reduce((n, row) => n + byteLengthOf(row), 0);

  return {
    runsCount,
    runsBytes,
    syncedCount,
    syncedBytes,
    unsyncedCount,
    unsyncedBytes,
    activityCount,
    activityBytes,
    unsentProgressCount,
    unsentProgressBytes,
    totalCacheBytes: runsBytes + activityBytes,
    totalUnsyncedWarningCount: unsyncedCount + unsentProgressCount,
    totalUnsyncedWarningBytes: unsyncedBytes + unsentProgressBytes,
  };
}

/**
 * Safely clear local run & activity caches after explicit unsynced check,
 * then perform fresh storage readback verification before reporting 0 B.
 * NEVER touches id-launchpad-device, notebooks, manual saves, or id-player-progress.
 */
export async function clearLocalCache({
  idb = safeStorage(() => globalThis.indexedDB),
  storage = safeStorage(),
  runStore = null,
  includeActivity = true,
  confirmFn = null,
  onBeforeClearCache = null,
  onAfterClearCache = null,
} = {}) {
  const profile = runStore?.cacheProfile ?? localProfile;
  includeActivity &&= profile.activity === "local" || accountScope.test(profile.activity);
  const before = await measureLocalCache({ idb, storage, runStore });
  checkProfile(profile);
  if (typeof confirmFn === "function") {
    const parts = [];
    if (before.unsyncedCount > 0) {
      parts.push(`${before.unsyncedCount} unsynced run(s) (${formatBytes(before.unsyncedBytes)})`);
    }
    if (before.unsentProgressCount > 0) {
      parts.push(`${before.unsentProgressCount} unsent checkpoint backup(s) (${formatBytes(before.unsentProgressBytes)})`);
    }
    const warning = parts.length
      ? `Warning: ${parts.join(" and ")} have not uploaded yet. Clear cached local run logs${includeActivity ? " and temporary activity state" : ""}? Your Launchpad ID (id-launchpad-device), manual saves, and notebooks stay untouched.`
      : `Clear ${formatBytes(before.runsBytes + (includeActivity ? before.activityBytes : 0))} of cached local run logs${includeActivity ? " and activity bodies" : ""}? Your Launchpad ID, manual saves, and notebooks stay untouched.`;
    const ok = await confirmFn(warning + " Only this profile’s cache is affected.", before);
    checkProfile(profile);
    if (!ok) return { cleared: false, cancelled: true, before, after: before };
  }

  let activityCleared = false;
  let verified = false;
  let after = before;
  if (includeActivity && typeof onBeforeClearCache === "function") {
    await onBeforeClearCache();
  }
  try {
    checkProfile(profile);
    if (runStore && typeof runStore.clearRuns === "function") {
      await runStore.clearRuns().catch(() => null);
    } else {
      await createLocalRunStore({ idb }).clearRuns().catch(() => null);
    }

    checkProfile(profile);
    if (includeActivity) {
      const heads = activityHeads(storage, profile);
      const remove = store => {
        checkProfile(profile);
        for (const { key, value, body } of heads) {
          if (storage.getItem(key) !== value) continue;
          storage.removeItem(key);
          if (body) store.delete(value);
        }
      };
      if (heads.some(head => head.body)) {
        await withExistingStore(idb, ACTIVITY_DB, ACTIVITY_STORE, "readwrite", remove);
      } else remove();
    }

    after = await measureLocalCache({ idb, storage, runStore });
    checkProfile(profile);
    const runsClean = after.runsCount === 0 && after.runsBytes === 0;
    const activityClean = !includeActivity || (after.activityCount === 0 && after.activityBytes === 0);
    activityCleared = includeActivity && activityClean;
    verified = runsClean && activityClean;
  } finally {
    if (includeActivity && typeof onAfterClearCache === "function") {
      await onAfterClearCache({ activityCleared, verified, after });
    }
  }
  return {
    cleared: verified,
    cancelled: false,
    verified,
    activityCleared,
    before,
    after,
    formattedAfter: verified ? "0 B verified" : `${formatBytes(after.runsBytes + (includeActivity ? after.activityBytes : 0))} remaining`,
  };
}

// Canonical backroom Pool exclusion mirrored from src/pool-id.mjs.
const POOL_EXCLUDED_IDS = Object.freeze([
  "pool",
  "super-backroom-pool",
  "backroom-pool",
  "super-pool",
  "pool-table",
  "backroom-pool-table",
  "super-pool-table",
  "super-backroom-pool-table",
]);
const POOL_IDS = new Set(POOL_EXCLUDED_IDS);
const POOL_IDS_FLAT = new Set(POOL_EXCLUDED_IDS.map((id) => id.replace(/-/g, "")));
const POOL_FAST_STRIP_RE = /[\u0000-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u200b-\u200f\u202a-\u202e\u2060-\u2069\u2800\u3164\ufeff\uffa0]+/g;
const POOL_STRIP_RE = /[\p{M}\p{Cc}\p{Cf}\u00ad\u061c\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0]+/gu;
const POOL_SEP_RE = /[\s_./\\:\-+\p{Pd}\u2043\u2212\u3002\uff61]+/gu;
const MAX_PERCENT_DECODE_ROUNDS = 16;

function stripPoolInvisible(text) {
  return text.replace(POOL_FAST_STRIP_RE, "").replace(POOL_STRIP_RE, "");
}

function normalizePoolTokenText(text) {
  return stripPoolInvisible(stripPoolInvisible(text.normalize("NFD")).normalize("NFKC"))
    .trim()
    .toLowerCase()
    .replace(POOL_SEP_RE, "-")
    .replace(/^-+|-+$/g, "");
}

function matchesPoolToken(norm) {
  return POOL_IDS.has(norm) || POOL_IDS_FLAT.has(norm.replace(/-/g, ""));
}

export function isPoolExcludedId(value, opts = { failClosedPercent: true }) {
  if (typeof value !== "string") return false;
  const failClosedPercent = opts?.failClosedPercent !== false;
  if (typeof value.isWellFormed === "function" && !value.isWellFormed()) return true;
  let text = stripPoolInvisible(value);
  for (let i = 0; i < MAX_PERCENT_DECODE_ROUNDS && text.includes("%"); i++) {
    try {
      const decoded = decodeURIComponent(text);
      if (decoded === text) break;
      text = stripPoolInvisible(decoded);
    } catch {
      break;
    }
  }
  if (failClosedPercent && text.includes("%")) return true;
  const fullNorm = normalizePoolTokenText(text.replace(POOL_SEP_RE, "-").replace(/^-+|-+$/g, ""));
  if (matchesPoolToken(fullNorm)) return true;
  const canonical = stripPoolInvisible(stripPoolInvisible(text.normalize("NFD")).normalize("NFKC"));
  if (/[/:\\]/.test(canonical)) {
    const parts = canonical.split(/[/:\\]+/).filter(Boolean);
    for (const seg of parts) {
      if (matchesPoolToken(normalizePoolTokenText(seg))) return true;
    }
    if (parts.length >= 2 && matchesPoolToken(normalizePoolTokenText(parts.slice(1).join("-")))) {
      return true;
    }
  }
  return false;
}

// Score-eligible hosted runs sync automatically to Cloudflare (private archive +
// public leaderboard projection unless explicitly opted out or excluded like Pool).
export function normalizeRunConsent(value, { publicEligible = true } = {}) {
  const privateArchive = value?.privateArchive === true;
  const publicGraph = publicEligible && privateArchive && value?.publicGraph !== false;
  return { privateArchive, publicGraph };
}

function privateConsent(value, opts) {
  return normalizeRunConsent(value, opts);
}

export function readRunConsent({
  storage = safeStorage(),
  prefix = "",
  defaultPrivate = false,
  publicEligible = true,
  defaultPublic = publicEligible,
} = {}) {
  const eligible = publicEligible !== false;
  try {
    const value = storage?.getItem(prefix + CONSENT_KEY);
    if (value == null) {
      if (defaultPrivate === true) {
        return normalizeRunConsent(
          { privateArchive: true, publicGraph: defaultPublic !== false },
          { publicEligible: eligible },
        );
      }
      return normalizeRunConsent(null, { publicEligible: eligible });
    }
    return normalizeRunConsent(JSON.parse(value), { publicEligible: eligible });
  } catch {
    return normalizeRunConsent(null, { publicEligible: eligible });
  }
}

export function writeRunConsent(next, { storage = safeStorage(), prefix = "", publicEligible = true, keepPrivate = false } = {}) {
  const clean = normalizeRunConsent(next, { publicEligible });
  try {
    storage?.setItem(prefix + CONSENT_KEY, JSON.stringify(keepPrivate ? { ...clean, keepPrivate: true } : clean));
  } catch { /* ignore quota */ }
  return clean;
}

export function createRunSyncClient({
  fetchFn = globalThis.fetch?.bind(globalThis),
  origin = globalThis.location?.origin ?? "https://id.test",
  enabled = () => true,
  ownerId = () => null,
  requireOwner = false,
  scoreGame = () => false,
  // Read at each POST, including automatic retries and explicit verification.
  // Turning sync off must not prevent reading or deleting an existing archive.
  canUpload = () => true,
} = {}) {
  async function postJson(path, bodyObj, { keepalive = false, expectedOwner = ownerId() } = {}) {
    if (!enabled() || !fetchFn || !canUpload()) return { skipped: true };
    const body = JSON.stringify(bodyObj);
    const headers = { "content-type": "application/json" };
    const viewer = ownerId();
    if ((requireOwner && !viewer) || viewer !== expectedOwner) return { skipped: true };
    if (viewer) headers["x-id-viewer"] = viewer;
    const res = await fetchFn(origin + path, {
      method: "POST",
      mode: "same-origin",
      redirect: "error",
      referrerPolicy: "origin",
      cache: "no-store",
      headers,
      body,
      keepalive: Boolean(keepalive && utf8.encode(body).length < 60000),
    });
    const data = await res.json().catch(() => ({}));
    // A final frame or verification can complete after an account switch.
    if (ownerId() !== expectedOwner || !canUpload()) return { skipped: true };
    if (!res.ok) return { ok: false, status: res.status, data };
    return { ok: true, status: res.status, data };
  }

  // Live saves use variable-sized batches. Only advance over frames whose
  // contents match an authenticated readback, never on a sequence hint alone.
  function sameJson(a, b) {
    if (a === b) return true;
    if (!a || !b || typeof a !== "object" || typeof b !== "object" ||
        Array.isArray(a) !== Array.isArray(b)) return false;
    const keys = Object.keys(a);
    return keys.length === Object.keys(b).length &&
      keys.every(key => Object.hasOwn(b, key) && sameJson(a[key], b[key]));
  }
  async function committedPrefix(client, runId, frames, owner, minCount) {
    if (!owner || ownerId() !== owner || !enabled()) return -1;
    const remote = await client.fetchRun(runId).catch(() => null);
    if (ownerId() !== owner || !enabled() || remote?.owner !== owner ||
        remote.header?.runId !== runId || !Array.isArray(remote.frames) ||
        remote.frames.length < minCount) return -1;
    const offset = frames[0]?.seq - 1;
    const n = remote.frames.length - offset;
    if (!Number.isSafeInteger(offset) || offset < 0 || n <= 0 || n > frames.length) return -1;
    for (let i = 0; i < n; ++i) {
      if (frames[i]?.seq !== offset + i + 1 || !sameJson(frames[i], remote.frames[offset + i])) return -1;
    }
    return n;
  }

  // Score replays use the same disclosure subset as publicLiveFrame.
  // Keep the owner and game-supplied result in the local record only.
  // The server independently checks the entire grammar and recomputes
  // the result. Never infer consent or change run IDs during projection.
  const projected = new Set();
  function wireFrames(runId, frames) {
    const end = frames.at(-1);
    if (!projected.has(runId) || end?.kind !== "end" || !Object.hasOwn(end.payload ?? {}, "app_result")) return frames;
    const { app_result, ...payload } = end.payload;
    return [...frames.slice(0, -1), { ...end, payload }];
  }

  async function startRun(header, opts = {}) {
    // Old exports can carry stale permissions. The server also accepts a
    // nested header, so reject envelopes here before normalizing consent.
    if (header.header !== undefined) throw new Error("Expected a single run header.");
    const publicEligible = !isPoolExcludedId(header.appId);
    const expectedOwner = opts.expectedOwner ?? ownerId();
    const body = { ...header, consent: privateConsent(header.consent, { publicEligible }) };
    const participant = body.participants?.[0];
    if (!requireOwner || !expectedOwner || !body.consent.privateArchive || !publicEligible ||
        !scoreGame(header.appId) || body.participants?.length !== 1 || participant?.seat !== 1 ||
        participant.playerId !== expectedOwner || Object.keys(participant).some(k => !["seat", "playerId"].includes(k)))
      return postJson("/try/runs/start", body, opts);
    const options = { ...opts, expectedOwner };
    const start = await postJson("/try/runs/start", {
      ...body, participants: [{ seat: 1, playerId: "local" }],
    }, options);
    if (start.ok) projected.add(header.runId);
    if (start.status !== 409) return start;
    // Previous clients started archives with the owner in the header.
    // The server must match the original header in full before resuming.
    const legacy = await postJson("/try/runs/start", body, options);
    if (legacy.ok) projected.delete(header.runId);
    return legacy;
  }

  return {
    startRun,
    async flushFrames(runId, frames, opts = {}) {
      if (!frames.length) return { ok: true, nextSeq: null };
      frames = wireFrames(runId, frames);
      let lastRes = { ok: true };
      const expectedOwner = Object.hasOwn(opts, "expectedOwner") ? opts.expectedOwner : ownerId();
      let limit = 64;
      for (let i = 0; i < frames.length;) {
        const chunk = frames.slice(i, i + limit);
        lastRes = await postJson(`/try/runs/${encodeURIComponent(runId)}/frames`, { frames: chunk }, { ...opts, expectedOwner });
        if (lastRes.status === 413 && chunk.length > 1) {
          // A single valid frame can be much larger than 1/64 of a batch.
          limit = Math.floor(chunk.length / 2);
          continue;
        }
        const expected = lastRes.data?.expectedSeq;
        if (lastRes.status === 409 && Number.isSafeInteger(expected) && expected > chunk[0].seq) {
          // A lost response can leave a live flush behind the stored head.
          const matched = await committedPrefix(this, runId, frames.slice(i), expectedOwner, expected - 1);
          if (matched < 1) return lastRes;
          i += matched;
          lastRes = { ok: true, data: { duplicate: true, nextSeq: chunk[0].seq + matched } };
          continue;
        }
        if (!lastRes.ok) return lastRes;
        i += chunk.length;
      }
      if (frames.at(-1)?.kind === "end") projected.delete(runId);
      return lastRes;
    },
    verifyRun(runId) {
      return postJson(`/try/runs/${encodeURIComponent(runId)}/verify`, {});
    },
    async listRuns({ appId, mine = false, limit = 20, before } = {}) {
      if (!enabled() || !fetchFn) return { items: [], nextCursor: null };
      const qs = new URLSearchParams();
      if (appId) qs.set("appId", appId);
      if (mine) qs.set("mine", "1");
      if (limit) qs.set("limit", String(limit));
      if (before) qs.set("before", before);
      const res = await fetchFn(`${origin}/try/runs?${qs.toString()}`, { cache: "no-store", mode: "same-origin" });
      if (!res.ok) throw new Error(`Failed loading runs (${res.status})`);
      return res.json();
    },
    async fetchRun(runId) {
      if (!enabled() || !fetchFn) throw new Error("Run network fetch unavailable");
      const res = await fetchFn(`${origin}/try/runs/${encodeURIComponent(runId)}?format=json`, {
        cache: "no-store",
        mode: "same-origin",
      });
      if (!res.ok) throw new Error(`Run ${runId} not found (${res.status})`);
      return res.json();
    },
    async deleteRun(runId) {
      if (!enabled() || !fetchFn) return { ok: false };
      const headers = {};
      const viewer = ownerId();
      if (requireOwner && !viewer) return { skipped: true };
      if (viewer) headers["x-id-viewer"] = viewer;
      const res = await fetchFn(`${origin}/try/runs/${encodeURIComponent(runId)}`, {
        method: "DELETE",
        mode: "same-origin",
        referrerPolicy: "origin",
        cache: "no-store",
        headers,
      });
      return { ok: res.ok, status: res.status };
    },
    async uploadBundle(bundle, opts = {}) {
      const expectedOwner = ownerId();
      const { header, frames } = bundle;
      // The verifier can display a local-only export or another player's
      // replay. Re-enabling sync later must not upload either as this owner.
      if (requireOwner && (!expectedOwner || header.participants?.[0]?.playerId !== expectedOwner ||
          header.consent?.privateArchive !== true)) return { skipped: true };
      // RunSession exports cumulative offline state. The original /start
      // may have been online before a later frame was recorded offline.
      const resumeOffline = expectedOwner && header.offline === true && frames.some(f => f.offline === true);
      // A saved replay can predate the public sharing preference. Never
      // infer permission to publish from permission to keep an archive.
      const startRes = await startRun({
        ...header,
        consent: { ...header.consent, publicGraph: header.consent?.publicGraph === true },
        ...(resumeOffline ? { resumeOffline: true } : {}),
      }, { ...opts, expectedOwner });
      if (!startRes.ok) return startRes;
      const count = startRes.data?.run?.frameCount;
      let offset = 0;
      if (expectedOwner && startRes.data?.duplicate && count > 0) {
        if (frames[0]?.seq !== 1) return { ok: false, status: 409 };
        offset = await committedPrefix(this, header.runId, wireFrames(header.runId, frames), expectedOwner, count);
        if (offset < 1) return { ok: false, status: 409, data: { error: "Stored replay prefix does not match this run." } };
        if (offset === frames.length) {
          if (frames.at(-1)?.kind === "end") projected.delete(header.runId);
          return startRes;
        }
      }
      return this.flushFrames(header.runId, frames.slice(offset), { ...opts, expectedOwner });
    },
  };
}

// Host-side resolution only. The replay worker never sees a URL, file handle,
// cookies, or a callback into the live player. By-ID sources always fail closed.
const wasmDigest = /^[0-9a-f]{64}$/;
const maxValidatorSize = 16 << 20;

async function archiveBytes(response) {
  if (!response.ok || !response.body) throw Error("Missing validator version (HTTP " + response.status + ").");
  const reader = response.body.getReader();
  const chunks = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > maxValidatorSize) {
      await reader.cancel();
      throw Error("Validator exceeds 16 MiB.");
    }
    chunks.push(value);
  }
  return new Uint8Array(await new Blob(chunks).arrayBuffer());
}

async function readGraphPack(root, signal) {
  // Bundled from graph/remote.mjs by the hosted player build. Never load
  // code from the pack. loadPack checks its root and all BLAKE3 blob IDs.
  const modulePath = "/try/player/replay-graph.mjs";
  const { loadPack } = await import(modulePath);
  return loadPack(root, true, (url, init) => fetch(url, { ...init, signal }));
}

const proofModulePath =
  typeof import.meta?.url === "string" && import.meta.url.startsWith("file:")
    ? new URL("./club/score-proof.mjs", import.meta.url).href
    : "/try/player/club/score-proof.mjs";
async function replayKeys(signal) {
  const { matchesRunIssuer, readRunKeys } = await import(proofModulePath);
  const keys = await readRunKeys(async path => {
    const res = await fetch(path, {
      mode: "same-origin", credentials: "omit", redirect: "error", referrerPolicy: "no-referrer", cache: "no-store", signal,
    });
    if (!res.ok) throw Error("Receipt key unavailable.");
    return res.json();
  });
  if (!matchesRunIssuer(keys?.issuer, globalThis.location?.origin)) throw Error("Unsupported issuer.");
  return keys;
}

async function readSignedArtifact(id, signal, hash) {
  if (!wasmDigest.test(id)) throw Error("Enter a replay object SHA-256 ID.");
  const response = await fetch("/try/replay-objects/v1/" + id, {
    mode: "same-origin", credentials: "omit", redirect: "error", referrerPolicy: "no-referrer", signal,
  });
  const bytes = await archiveBytes(response);
  if (await hash(bytes) !== id) throw Error("Replay object digest mismatch.");
  const object = JSON.parse(new TextDecoder().decode(bytes));
  if (object.kind !== "artifact") throw Error("This object is not a validator.");
  const modulePath = "/try/player/replay-inspect.mjs";
  const { inspect } = await import(modulePath);
  const { keys } = await replayKeys(signal);
  const key = keys.find(k => k.algorithm === "Ed25519" && k.publicKey === object.issuer);
  if (!key || await inspect(bytes, key) !== "official") throw Error("Untrusted artifact signature.");
  return Uint8Array.from(atob(object.payload), ch => ch.charCodeAt(0));
}

export async function resolveReplayValidator({
  header, source = "original", id = "", currentBytes, file, packId, signal,
  computeWasmSha256, fetchFn = globalThis.fetch, graph = readGraphPack,
}) {
  const build = header.buildSha256;
  const expected = source === "original" ? build : id || build;
  if (source !== "file" && (typeof expected !== "string" || !wasmDigest.test(expected))) {
    throw Error("Missing version. Choose a local Wasm file or enter a complete SHA-256 ID.");
  }
  let bytes;
  if (source === "file") {
    if (!file) throw Error("Choose a local Wasm file.");
    if (file.size > maxValidatorSize) throw Error("Validator exceeds 16 MiB.");
    bytes = new Uint8Array(await file.arrayBuffer());
  } else if (source === "artifact") {
    bytes = await readSignedArtifact(packId, signal, computeWasmSha256);
  } else if (source === "graph") {
    const pack = await graph(packId, signal);
    for (const candidate of pack.blobs.values()) {
      if (await computeWasmSha256(candidate) === expected) {
        bytes = candidate;
        break;
      }
    }
    if (!bytes) throw Error("Missing version. This graph pack has no matching validator.");
  } else if (source === "original" || source === "archive") {
    if (source === "original" && currentBytes && await computeWasmSha256(currentBytes) === expected) {
      bytes = new Uint8Array(currentBytes);
    } else {
      const response = await fetchFn("/try/validators/v1/sha256/" + expected + ".wasm", {
        cache: "force-cache", mode: "same-origin", credentials: "omit",
        redirect: "error", referrerPolicy: "no-referrer", signal,
      });
      bytes = await archiveBytes(response);
    }
  } else {
    throw Error("Unsupported validator source.");
  }
  if (!bytes.byteLength || bytes.byteLength > maxValidatorSize) throw Error("Unsupported validator size.");
  const digest = await computeWasmSha256(bytes);
  if (!digest) throw Error("SHA-256 unavailable. A secure context is required.");
  if (source !== "file" && digest !== expected) throw Error("Validator digest mismatch. Refusing to execute.");
  return { bytes, digest };
}

export function runReplayWorker(payload, signal, WorkerClass = globalThis.Worker, revision = null) {
  return new Promise((resolve, reject) => {
    if (!WorkerClass) throw Error("Isolated replay is unavailable on this browser.");
    signal.throwIfAborted();
    if (revision !== null && (typeof revision !== "string" || !/^[a-f0-9]{40}$/.test(revision))) {
      throw Error("Unsupported validator revision.");
    }
    const path = revision ? "/try/validators/v1/release/" + revision : "/try";
    const worker = new WorkerClass(path + "/player/replay-worker.mjs", { type: "module" });
    const fail = () => finish(null, "Isolated replay stopped or timed out.");
    function finish(output, error) {
      clearTimeout(timer);
      signal.removeEventListener("abort", fail);
      worker.terminate();
      if (error) reject(Error(error));
      else resolve(output);
    }
    const timer = setTimeout(fail, 15000);
    signal.addEventListener("abort", fail, { once: true });
    worker.onerror = worker.onmessageerror = () => finish(null, revision ? "Missing archived runtime for " + revision : "Replay worker unavailable.");
    worker.onmessage = ({ data }) => finish(data, data.error);
    try {
      worker.postMessage(payload);
    } catch (err) {
      finish(null, err.message);
    }
  });
}

const VM_RECEIPT_ABIS = new Set(["id.vm-replay/v1", "id.vm-watch/v1", "id.vm-telemetry/v1"]);
const VERIFIED_TIER_LABELS = Object.freeze(
  Object.assign(Object.create(null), {
    verified_roc: "Verified · Roc",
    verified_replay: "Verified · Replay",
    verified_ram_watch: "Verified · RAM Watch",
    verified_host_abi: "Verified · Host ABI",
  }),
);
const VALID_RECEIPT_METRICS = new Set([
  "points", "score", "timeMs", "ms", "frames", "level", "pct",
  "elo", "kda", "wins", "moves", "count", "speed", "ratio",
  "presses", "pings", "loops", "gems", "writes", "tests",
  "laps", "coins", "deaths", "kills", "assists", "health",
  "bestLapMs", "completionPct", "levelReached", "levelsCompleted",
]);
const RECEIPT_BOARD_SLUG_RE = /^[a-z0-9][a-z0-9_-]{0,31}(?::[a-z0-9][a-z0-9_.-]{0,31}){0,3}$/;
const RECEIPT_DANGEROUS_KEYS = new Set([
  "__proto__", "prototype", "constructor", "tostring", "valueof",
  "hasownproperty", "isprototypeof", "propertyisenumerable", "tolocalestring",
]);
const HEX64_RE = /^[a-f0-9]{64}$/;

function isValidReceiptBoardSlug(value) {
  if (typeof value !== "string" || !value || value.length > 64 || value.includes("..")) return false;
  if (!RECEIPT_BOARD_SLUG_RE.test(value)) return false;
  for (const seg of value.split(":")) {
    if (RECEIPT_DANGEROUS_KEYS.has(seg.toLowerCase())) return false;
  }
  return true;
}

export async function replayReceiptStatus(bundle, deps, signal, peerPin = null) {
  const { header, frames, summary } = bundle;
  const receipt = summary?.receipt;
  if (!receipt) return { receiptChecked: false, message: "No signed receipt. Using the current ABI v1 replay host." };
  const { canonicalRunJson, sha256HexSync } = deps;
  const isVmAbi = VM_RECEIPT_ABIS.has(receipt.abi);
  if (
    receipt.appId !== header.appId ||
    receipt.runId !== header.runId ||
    receipt.evidenceSha256 !== sha256HexSync(canonicalRunJson({ header, frames }))
  ) {
    throw Error("Receipt does not match this replay.");
  }
  const scoreAllowedNull = isVmAbi
    ? receipt.score === null
    : (receipt.score === undefined || receipt.score === null);
  if (
    !scoreAllowedNull &&
    (typeof receipt.score !== "number" ||
      !Number.isFinite(receipt.score) ||
      receipt.score < 0 ||
      receipt.score > 1e9)
  ) {
    throw Error("Receipt contains an invalid score.");
  }
  if (receipt.boardId !== undefined && !isValidReceiptBoardSlug(receipt.boardId)) {
    throw Error("Receipt contains an invalid boardId.");
  }
  if (receipt.metric !== undefined && (typeof receipt.metric !== "string" || !VALID_RECEIPT_METRICS.has(receipt.metric))) {
    throw Error("Receipt contains an invalid metric.");
  }
  if (
    receipt.verificationTier !== undefined &&
    (typeof receipt.verificationTier !== "string" || !Object.hasOwn(VERIFIED_TIER_LABELS, receipt.verificationTier))
  ) {
    throw Error("Receipt verificationTier is not a verified tier.");
  }
  if (isVmAbi) {
    const expectedSystemId = header.settings?.systemId ?? header.vm?.systemId ?? null;
    const expectedCartSha = header.settings?.cartridgeSha256 ?? header.vm?.cartridgeSha256 ?? null;
    const expectedBuildSha =
      typeof header.buildSha256 === "string" && HEX64_RE.test(header.buildSha256)
        ? header.buildSha256
        : null;
    if (
      typeof receipt.buildSha256 !== "string" ||
      !HEX64_RE.test(receipt.buildSha256) ||
      (expectedBuildSha && receipt.buildSha256 !== expectedBuildSha) ||
      typeof receipt.cartridgeSha256 !== "string" ||
      !HEX64_RE.test(receipt.cartridgeSha256) ||
      (expectedCartSha && receipt.cartridgeSha256 !== expectedCartSha) ||
      (header.vm?.cartridgeSha256 && receipt.cartridgeSha256 !== header.vm.cartridgeSha256) ||
      (receipt.validatorSha256 !== undefined &&
        (typeof receipt.validatorSha256 !== "string" || !HEX64_RE.test(receipt.validatorSha256))) ||
      (receipt.coreWasmSha256 !== undefined &&
        (typeof receipt.coreWasmSha256 !== "string" || !HEX64_RE.test(receipt.coreWasmSha256))) ||
      (receipt.systemId !== undefined &&
        (typeof receipt.systemId !== "string" || (expectedSystemId && receipt.systemId !== expectedSystemId)))
    ) {
      throw Error("Receipt does not match this VM replay.");
    }
  } else if (
    receipt.buildSha256 !== header.buildSha256 ||
    receipt.validatorSha256 !== header.buildSha256
  ) {
    throw Error("Receipt does not match this replay.");
  }
  const { verifyScoreReceipt, verifyPeerReceipt } = await import(proofModulePath);
  const valid = peerPin
    ? await verifyPeerReceipt(receipt, peerPin, canonicalRunJson)
    : await verifyScoreReceipt(receipt, await replayKeys(signal), canonicalRunJson);
  if (!valid) {
    throw Error("Invalid receipt signature or unknown key.");
  }
  if (isVmAbi) {
    if (receipt.revision !== undefined && !/^[a-f0-9]{40}$/.test(receipt.revision)) {
      throw Error("Unsupported or malformed runtime revision.");
    }
    const tier = receipt.verificationTier ?? "verified_replay";
    return {
      revision: receipt.revision ?? null,
      validatorId: receipt.validatorId ?? receipt.validatorSha256 ?? receipt.coreWasmSha256 ?? receipt.buildSha256,
      mode: receipt.mode,
      verificationTier: tier,
      receiptChecked: true,
      message: (peerPin ? "Peer signature checked · claimed host " : "Signature checked against this host’s key · ") +
        receipt.issuer + " · " + tier +
        " · received " + new Date(receipt.receivedAt).toLocaleString() +
        (receipt.score !== null ? " · score " + receipt.score : " · replay verified"),
    };
  }
  if (receipt.abi !== "id.roc-web-wasm/v1" || !/^[a-f0-9]{40}$/.test(receipt.revision)) {
    throw Error("Unsupported or missing runtime revision.");
  }
  return {
    revision: receipt.revision,
    validatorId: receipt.validatorId ?? receipt.validatorSha256,
    mode: receipt.mode,
    verificationTier: "verified_roc",
    receiptChecked: true,
    message: (peerPin ? "Peer signature checked · claimed host " : "Signature checked against this host’s key · ") + receipt.issuer + " · " + receipt.mode +
      " · received " + new Date(receipt.receivedAt).toLocaleString() + " · score " + receipt.score +
      " · runtime " + receipt.revision,
  };
}

// Guest bytes can be identical across releases with different host logic.
export function replayVerificationPlan(proof, digest, recordedDigest, selected, peer, compareRuntime) {
  const original = digest === recordedDigest;
  const alternate = selected && !selected.isDefault && selected.validatorId === digest;
  const recorded = proof.revision ?? null;
  const revision = peer && compareRuntime ? null
    : (alternate && selected.revision) || (original ? recorded : null);
  const comparison = !original || revision !== recorded;
  const authoritative = proof.receiptChecked && !peer && !comparison;
  return { revision, comparison, receiptTrust: !authoritative ? null
    : proof.mode === "live" ? "audited" : proof.mode === "replay" ? "verified" : null };
}

export function classifyRunTrust(bundle, verification = null) {
  const header = bundle?.header;
  const frames = Array.isArray(bundle?.frames) ? bundle.frames : [];
  const offline = Boolean(header?.offline || verification?.offline || frames.some((f) => f.offline));
  // Imported summary metadata is never evidence of this host's decision.
  const receiptTrust = verification?.verified === true && verification.receiptChecked && !verification.peerSigned &&
    verification.status !== "comparison" && verification.status !== "diverged"
    ? verification.receiptTrust : null;
  const verifiedTier =
    receiptTrust &&
    typeof verification?.verificationTier === "string" &&
    Object.hasOwn(VERIFIED_TIER_LABELS, verification.verificationTier)
      ? verification.verificationTier
      : null;
  if (receiptTrust === "audited") {
    return {
      key: "audited",
      tier: verifiedTier ?? "verified_roc",
      label: "Live server-verified (audited)",
      tone: "ok",
    };
  }
  if (receiptTrust === "verified") {
    return {
      key: "verified",
      tier: verifiedTier ?? "verified_roc",
      label: verifiedTier ? VERIFIED_TIER_LABELS[verifiedTier] : "Server-replayed (verified)",
      tone: "ok",
    };
  }
  if (verification?.verified || verification?.status === "comparison") {
    return { key: "client_simulated", label: "Client-simulated", tone: "ok" };
  }
  if (offline) {
    return { key: "offline", label: "Offline / self-reported", tone: "warn" };
  }
  return { key: "self_reported", tier: "self_reported", label: "Unverified score", tone: "neutral" };
}

export function buildValidatorVersionOptions(bundle, extraVersions = []) {
  const header = bundle?.header;
  const receipt = bundle?.summary?.receipt;
  const recordedId = receipt?.validatorId ?? receipt?.validatorSha256 ?? header?.buildSha256 ?? "";
  const recordedRevision = typeof receipt?.revision === "string" && /^[0-9a-f]{40}$/.test(receipt.revision)
    ? receipt.revision
    : null;
  const options = [];
  const seen = new Set();
  const push = (entry) => {
    if (!entry || typeof entry.validatorId !== "string" || !entry.validatorId) return;
    const rev = typeof entry.revision === "string" && /^[0-9a-f]{40}$/.test(entry.revision) ? entry.revision : null;
    const source = entry.source || "archive";
    const key = `${source}:${entry.validatorId}:${rev ?? ""}:${entry.packId ?? ""}`;
    if (seen.has(key)) return;
    seen.add(key);
    options.push({
      key,
      source,
      validatorId: entry.validatorId,
      revision: rev,
      packId: entry.packId ?? "",
      label: entry.label || `${source} · ${entry.validatorId.slice(0, 8)}${rev ? " · rev " + rev.slice(0, 8) : ""}`,
      isDefault: Boolean(entry.isDefault),
    });
  };
  if (wasmDigest.test(recordedId)) {
    push({
      source: "original",
      validatorId: recordedId,
      revision: recordedRevision,
      label: `Recorded original · ${recordedId.slice(0, 8)}${recordedRevision ? " · rev " + recordedRevision.slice(0, 8) : ""}`,
      isDefault: true,
    });
  }
  if (Array.isArray(extraVersions)) {
    for (const v of extraVersions) {
      if (v && typeof v === "object") {
        push({
          source: v.source === "graph" ? "graph" : (v.source === "artifact" ? "artifact" : "archive"),
          validatorId: v.validatorId ?? v.validatorSha256 ?? v.digest ?? "",
          revision: v.revision ?? null,
          packId: v.packId ?? "",
          label: v.label,
        });
      }
    }
  }
  return options;
}

function replayDetails(bundle) {
  const { header, frames, summary } = bundle;
  const elapsed = frames.reduce((total, frame) => total + (frame.dtMs || 0), 0);
  const receipt = summary?.receipt;
  const lines = [
    header.appId + " · " + header.runId,
    "Recorded on device " + new Date(header.startedAt).toLocaleString(),
    "Build " + header.buildSha256,
    "Original validator " + (receipt?.validatorId ?? receipt?.validatorSha256 ?? header.buildSha256),
    "Recorded validator revision " + (receipt?.revision ?? "unpinned"),
    "Recorded score " + (receipt?.score ?? summary?.score ?? "unavailable"),
    "Mode " + (receipt?.gameMode ?? header.modeRoot ?? "unspecified"),
    "Elapsed " + (receipt?.elapsedMs ?? elapsed) + " ms",
    "Settings " + JSON.stringify(header.settings),
  ];
  if (receipt?.mockedEffects) {
    lines.push("Mocked effects " + (receipt.mockedEffectCount ?? "yes") +
      (Array.isArray(receipt.mockedEffectStreams) && receipt.mockedEffectStreams.length
        ? " (" + receipt.mockedEffectStreams.join(", ") + ")"
        : ""));
  }
  return lines.join("\n");
}

let cachedDepsPromise;
// First-party JS reducers have no Wasm to fetch, so a standalone page could
// only check their structure. Replay them in the page instead, but only for
// the exact build the server re-simulates (#27951 C3C).
// Resolve the module at run time: the offline player bundle has no Super files,
// and there the import fails and the page keeps its structural check.
const superModule = path => import(new URL(path, import.meta.url).href);
const JS_REDUCERS = { rally: () => superModule("../super/rally.mjs").then(m => m.rallyGame) };
export async function jsReducerFor(header) {
  const load = typeof header?.appId === "string" && Object.hasOwn(JS_REDUCERS, header.appId) ? JS_REDUCERS[header.appId] : null;
  if (!load) return null;
  const reducer = await load();
  return reducer?.build !== undefined && header.buildSha256 === `${header.appId}-${reducer.build}` ? reducer : null;
}

async function resolveDeps(explicit) {
  if (explicit) return explicit;
  if (!cachedDepsPromise) {
    cachedDepsPromise = Promise.all([
      import("./runtime.mjs"),
      import("./renderer.mjs"),
      import("./live-session.mjs"),
    ]).then(([rt, rn, ls]) => ({ ...rt, ...rn, ...ls }));
  }
  return cachedDepsPromise;
}

function el(doc, tag, className = "", text = "") {
  const node = doc.createElement(tag);
  if (className) node.className = className;
  if (text !== "") node.textContent = text;
  return node;
}

// This function is embedded verbatim in the download. Keep it self-contained.
// Only the archived first-party worker is executable. All replay data is inert.
async function offlineReplay(pins) {
  const byId = id => document.getElementById(id);
  const status = byId("result");
  let worker, timer;
  try {
    const read = async id => {
      const encoded = byId(id).textContent;
      const data = Uint8Array.from(atob(encoded), c => c.charCodeAt(0));
      const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", data));
      const hex = Array.from(digest, n => n.toString(16).padStart(2, "0")).join("");
      if (hex !== pins[id]) throw Error("Changed or missing " + id);
      return id === "worker" ? encoded : data;
    };
    const [source, bytes, evidence] = await Promise.all(["worker", "guest", "evidence"].map(read));
    const {bundle, peerPin} = JSON.parse(new TextDecoder().decode(evidence));
    const receipt = bundle.summary.receipt;
    byId("identity").textContent = [receipt.appId, "Claimed host " + receipt.issuer,
      peerPin ? "Pinned peer key " + peerPin : "Host key checked at export", "Revision " + receipt.revision,
      "Guest " + pins.guest, "Worker " + pins.worker, "Evidence " + receipt.evidenceSha256].join("\n");
    // Chromium cannot load blob module workers from opaque file origins.
    worker = new Worker("data:text/javascript;base64," + source, {type:"module"});
    const result = await new Promise((resolve, reject) => {
      timer = setTimeout(() => reject(Error("Simulation timed out")), 15000);
      worker.onerror = worker.onmessageerror = event => reject(Error("Archived worker unavailable. " + (event.message || event.type)));
      worker.onmessage = ({data}) => resolve(data);
      worker.postMessage({bundle, bytes, digest:pins.guest, validatorRevision:receipt.revision,
        validatorObjectId:pins.guest}, [bytes.buffer]);
    });
    if (result.error) throw Error(result.error);
    const v = result.verification;
    if (v?.verified !== true || v.original !== true || v.digest !== pins.guest ||
        v.validatorRevision !== receipt.revision || v.score !== receipt.score ||
        !Array.isArray(result.views) || !result.views.length) throw Error("Simulation did not match. " + (v?.error || v?.status || ""));
    const slider = byId("frame");
    slider.max = result.views.length - 1;
    slider.oninput = () => {
      byId("position").textContent = "Frame " + (+slider.value + 1) + " of " + result.views.length;
      byId("view").textContent = result.views[+slider.value];
    };
    slider.value = 0;
    slider.oninput();
    slider.hidden = false;
    status.textContent = "Locally reproduced score " + v.score;
  } catch (error) {
    status.textContent = "Unverified. " + error.message;
  } finally {
    clearTimeout(timer);
    worker?.terminate();
  }
}

function encodeReplayBytes(bytes) {
  const chunks = [];
  for (let i = 0; i < bytes.length; i += 24576) {
    chunks.push(btoa(String.fromCharCode(...bytes.subarray(i, i + 24576))));
  }
  return chunks.join("");
}

export async function offlineReplayHtml(input, deps, peerPin = null) {
  const signal = AbortSignal.timeout(30000);
  const bundle = structuredClone({header:input.header, frames:input.frames,
    summary:{receipt:input.summary?.receipt}});
  const proof = await replayReceiptStatus(bundle, deps, signal, peerPin);
  if (!proof.receiptChecked) throw Error("Select a run with a signed receipt.");
  const receipt = bundle.summary.receipt;
  const root = "/try/validators/v1/release/" + proof.revision;
  const read = async path => archiveBytes(await fetch(path, {mode:"same-origin",
    credentials:"omit", redirect:"error", signal}));
  const [manifestBytes, worker, guest] = await Promise.all([
    read(root + ".json"), read(root + "/player/replay-worker.mjs"),
    resolveReplayValidator({header:bundle.header, source:"archive",
      computeWasmSha256:deps.computeWasmSha256, signal}),
  ]);
  const manifest = JSON.parse(new TextDecoder().decode(manifestBytes));
  const workerHash = await deps.computeWasmSha256(worker);
  if (manifest.schema !== "id.validator.release/v1" || manifest.revision !== proof.revision ||
      manifest.abi !== receipt.abi || !workerHash || manifest.workerSha256 !== workerHash ||
      !manifest.apps?.some(a => a.appId === receipt.appId && a.buildSha256 === guest.digest &&
        a.validatorSha256 === guest.digest)) throw Error("Archived release does not match this receipt.");
  const encode = value => new TextEncoder().encode(value);
  const evidence = encode(JSON.stringify({bundle, peerPin}));
  const pins = {worker:workerHash, guest:guest.digest, evidence:await deps.computeWasmSha256(evidence)};
  const script = "(" + offlineReplay.toString() + ")(" + JSON.stringify(pins) + ");";
  const hash = encodeReplayBytes(new Uint8Array(await crypto.subtle.digest("SHA-256", encode(script))));
  return `<!doctype html><html lang="en"><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'sha256-${hash}' 'wasm-unsafe-eval'; worker-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>Offline replay</title>
<style>body{color:#e8f2ff;background:#101926;font:1rem system-ui;max-width:54rem;margin:auto;padding:1rem}
pre{white-space:pre-wrap;overflow-wrap:anywhere}input{width:100%}h1{color:#7be8cc;font-size:1.45rem}</style>
<h1 id="result">Checking the recorded simulation…</h1>
<p>${peerPin ? "Peer signature checked against the supplied key at export. The claimed host is unconfirmed." : "Launchpad checked the host signature at export."} This file checks the simulation locally. Only open files from sources you trust.</p>
<details><summary>Run details</summary><pre id="identity"></pre></details>
<p id="position"></p><input hidden id="frame" aria-label="Replay frame" type="range" min="0"><pre id="view"></pre>
<script type="application/octet-stream" id="worker">${encodeReplayBytes(worker)}</script>
<script type="application/octet-stream" id="guest">${encodeReplayBytes(guest.bytes)}</script>
<script type="application/octet-stream" id="evidence">${encodeReplayBytes(evidence)}</script>
<script>${script}</script></html>`;
}

function downloadBlob(doc, filename, content, type) {
  const blob = new Blob([content], { type });
  const a = doc.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = filename;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 30000);
}

const VM_ADAPTER_FILES = Object.freeze({
  wasm4: "wasm4.mjs",
  microw8: "microw8.mjs",
  chip8: "chip8.mjs",
  superchip: "chip8.mjs",
  xochip: "chip8.mjs",
  gb: "gb.mjs",
  gbc: "gb.mjs",
  tic80: "tic80.mjs",
  uxn: "uxn.mjs",
  zmachine: "zmachine.mjs",
  glulx: "glulx.mjs",
  pico8: "pico8.mjs",
  pyxel: "pyxel.mjs",
  vircon32: "vircon32.mjs",
  liko12: "liko12.mjs",
  zzt: "zzt.mjs",
  "makecode-arcade": "makecode-arcade.mjs",
  "lowres-nx": "lowres-nx.mjs",
  nes: "nes.mjs",
  gba: "gba.mjs",
  dos: "dos.mjs",
  snes: "snes.mjs",
  genesis: "genesis.mjs",
  psx: "psx.mjs",
  n64: "n64.mjs",
});

const VM_CORE_WASM_REL = Object.freeze({
  chip8: "chip8/core/chip8_core.wasm",
  superchip: "chip8/core/chip8_core.wasm",
  xochip: "chip8/core/chip8_core.wasm",
  gb: "gb/core/gb_core.wasm",
  gbc: "gb/core/gb_core.wasm",
  nes: "nes/core/nes_core.wasm",
  gba: "gba/core/gba_core.wasm",
  dos: "dos/core/dos_core.wasm",
  snes: "snes/core/snes_core.wasm",
  genesis: "genesis/core/genesis_core.wasm",
  psx: "psx/core/psx_core.wasm",
  n64: "n64/core/n64_core.wasm",
  uxn: "uxn/core/uxn_core.wasm",
  vircon32: "vircon32/core/vircon32_core.wasm",
  zmachine: "zmachine/core/zmachine_core.wasm",
  glulx: "glulx/core/glulx_core.wasm",
  zzt: "zzt/core/zzt_core.wasm",
  "makecode-arcade": "makecode-arcade/core/makecode_arcade_core.wasm",
  "lowres-nx": "lowres-nx/core/lowres_nx_core.wasm",
  tic80: "tic80/core/tic80_core.wasm",
  pico8: "pico8/core/pico8_core.wasm",
  liko12: "liko12/core/liko12_core.wasm",
  pyxel: "pyxel/core/pyxel_core.wasm",
});

const vmCoreBytesCache = new Map();

export function isVmReplayBundle(bundle) {
  const h = bundle?.header;
  if (!h || typeof h !== "object") return false;
  return (
    h.modeRoot === "system" ||
    h.settings?.vmReplaySchema === "id.vm-replay/v1" ||
    typeof h.settings?.systemId === "string" ||
    typeof h.vm?.systemId === "string"
  );
}

async function loadVmCoreBytes(coreRel, fetchFn = globalThis.fetch) {
  if (vmCoreBytesCache.has(coreRel)) return vmCoreBytesCache.get(coreRel);
  const url = new URL("../platforms/fixtures/" + coreRel, import.meta.url);
  let bytes;
  if (url.protocol === "file:") {
    const nodeFsSpec = ["node", "fs/promises"].join(":");
    const fsMod = await import(nodeFsSpec);
    const buf = await fsMod.readFile(url);
    bytes = new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
  } else {
    if (typeof fetchFn !== "function") {
      throw Error(`Cannot load VM core ${coreRel}: fetch unavailable.`);
    }
    const res = await fetchFn(url.href, {
      cache: "force-cache",
      mode: "same-origin",
      credentials: "omit",
      redirect: "error",
      referrerPolicy: "no-referrer",
    });
    if (!res.ok) throw Error(`Missing VM core ${coreRel} (HTTP ${res.status}).`);
    bytes = new Uint8Array(await res.arrayBuffer());
  }
  vmCoreBytesCache.set(coreRel, bytes);
  return bytes;
}

async function createVmAdapterForSystem(
  systemId,
  { coreWasmBytes = null, coreWasmModule = null, enableTelemetry = false, fetchFn = globalThis.fetch } = {},
) {
  const regUrl = new URL("../platforms/system-registry.mjs", import.meta.url).href;
  const { defaultRegistry } = await import(regUrl);
  if (typeof systemId !== "string" || !defaultRegistry.get(systemId) || !VM_ADAPTER_FILES[systemId]) {
    throw Object.assign(Error(`Unknown or unsupported VM system '${String(systemId)}'.`), {
      code: "unknown_system",
    });
  }
  const adapterUrl = new URL("../platforms/adapters/" + VM_ADAPTER_FILES[systemId], import.meta.url).href;
  const mod = await import(adapterUrl);
  const coreRel = VM_CORE_WASM_REL[systemId] || null;
  const opts = {};
  if (coreRel) {
    if (coreWasmModule) {
      opts.coreWasmModule = coreWasmModule;
    } else {
      const bytes = coreWasmBytes || (await loadVmCoreBytes(coreRel, fetchFn));
      opts.coreWasmBytes = bytes;
      if (systemId === "nes") opts.wasmBytes = bytes;
      if (systemId === "gb" || systemId === "gbc") {
        opts.coreWasm = bytes;
      }
    }
    if (systemId === "gb" || systemId === "gbc") {
      opts.systemId = systemId;
    }
    if (systemId === "chip8" || systemId === "superchip" || systemId === "xochip") {
      opts.profileId = systemId;
    }
  }
  if (enableTelemetry === true && (systemId === "wasm4" || systemId === "microw8" || systemId === "uxn")) {
    opts.enableTelemetry = true;
  }
  return Object.keys(opts).length ? mod.createAdapter(opts) : mod.createAdapter();
}

function captureVmFrameView(adapter, systemId, vmFrame) {
  const frame = typeof adapter.getFrame === "function" ? adapter.getFrame() : null;
  let rgba = null;
  if (frame?.rgba && ArrayBuffer.isView(frame.rgba)) {
    rgba = new Uint8Array(frame.rgba.buffer, frame.rgba.byteOffset, frame.rgba.byteLength).slice();
  }
  const text =
    typeof adapter.getTextOutput === "function"
      ? adapter.getTextOutput()
      : typeof frame?.text === "string"
        ? frame.text
        : "";
  const watchHud = typeof adapter.getLiveWatchHud === "function" ? adapter.getLiveWatchHud() : null;
  return {
    kind: "vm-frame",
    systemId,
    vmFrame,
    width: Number.isInteger(frame?.width) && frame.width > 0 ? frame.width : 0,
    height: Number.isInteger(frame?.height) && frame.height > 0 ? frame.height : 0,
    rgba,
    text: typeof text === "string" ? text : "",
    watchHud,
  };
}

function applyVmReplayEvent(adapter, ev, inputBox, decodeKey = null) {
  if (!ev || typeof ev !== "object") return;
  const resolveKey = (rawKey) => {
    if (typeof decodeKey === "function") return decodeKey(adapter, rawKey);
    if (typeof rawKey === "string" && rawKey.startsWith("pyxel:")) {
      const numStr = rawKey.slice(6);
      if (/^-?\d+$/.test(numStr)) {
        const n = Number(numStr);
        if (Number.isSafeInteger(n)) {
          const sysId = typeof adapter.describe === "function" ? adapter.describe()?.systemId : null;
          if (sysId === "pyxel") return n;
        }
      }
    }
    return rawKey;
  };
  if (ev.kind === "keyDown" && typeof adapter.keyDown === "function") {
    if (inputBox) inputBox.lastObj = null;
    adapter.keyDown(resolveKey(ev.key));
  } else if (ev.kind === "keyUp" && typeof adapter.keyUp === "function") {
    if (inputBox) inputBox.lastObj = null;
    adapter.keyUp(resolveKey(ev.key));
  } else if (ev.kind === "sendText" && typeof adapter.sendText === "function") {
    if (inputBox) inputBox.lastObj = null;
    adapter.sendText(ev.text);
  } else if (ev.kind === "setInput" && typeof adapter.setInput === "function") {
    inputBox.lastObj = ev.input && typeof ev.input === "object" ? { ...ev.input } : ev.input;
    adapter.setInput(inputBox.lastObj);
  } else if (ev.kind === "inputDelta" && typeof adapter.setInput === "function") {
    const next = { ...(inputBox.lastObj && typeof inputBox.lastObj === "object" ? inputBox.lastObj : {}), ...(ev.delta || {}) };
    inputBox.lastObj = next;
    adapter.setInput(next);
  } else if (ev.kind === "step" && typeof adapter.step === "function") {
    const count = Number.isSafeInteger(ev.count) && ev.count > 0 ? ev.count : 1;
    for (let s = 0; s < count; s++) {
      adapter.step();
    }
  } else if (ev.kind === "pause" && typeof adapter.pause === "function") {
    adapter.pause();
  } else if (ev.kind === "resume" && typeof adapter.resume === "function") {
    adapter.resume();
  } else if (ev.kind === "resetSameRom" && typeof adapter.resetSameRom === "function") {
    adapter.resetSameRom();
  }
}

/**
 * Stateful deterministic playback + verification engine for any `id.run/v1` bundle.
 * Never mutates live app state; creates isolated fresh guest instances via `createGuest`.
 */
export function createReplayController(bundle, {
  deps,
  createGuest = null,
  simulate = null,
  expectedBuildSha256 = null,
  romBytes = null,
  coreWasmBytes = null,
  coreWasmModule = null,
  watchDescriptor = null,
  resolveRomBytes = null,
  fetchFn = globalThis.fetch,
  onState = null,
} = {}) {
  const frames = Array.isArray(bundle?.frames) ? bundle.frames : [];
  let cursor = 0;
  let speed = 1;
  let playing = false;
  let timer = null;
  let verification = null;
  let vmScrubAdapter = null;
  let vmSystemId = null;
  let vmFrameForCursor = null;
  const snapshots = new Map();
  const views = new Map();

  function stopTimer() {
    clearTimeout(timer);
    timer = null;
    playing = false;
  }

  function pause() {
    const wasPlaying = playing || timer !== null;
    stopTimer();
    if (wasPlaying) emit();
  }

  function currentSnapshot() {
    return snapshots.get(cursor) ?? null;
  }

  function currentView() {
    if (views.has(cursor)) return views.get(cursor);
    if (vmScrubAdapter && Array.isArray(vmFrameForCursor) && cursor >= 0 && cursor < vmFrameForCursor.length) {
      const targetVmFrame = vmFrameForCursor[cursor];
      if (typeof vmScrubAdapter.seekToFrame === "function") {
        const seekRes = vmScrubAdapter.seekToFrame(targetVmFrame);
        if (seekRes && seekRes.ok !== false && !(seekRes instanceof Promise)) {
          const v = captureVmFrameView(vmScrubAdapter, vmSystemId, targetVmFrame);
          views.set(cursor, v);
          return v;
        }
      }
    }
    return null;
  }

  function emit() {
    onState?.({
      bundle,
      cursor,
      frame: frames[cursor] ?? null,
      total: frames.length,
      speed,
      playing,
      verification,
      view: currentView(),
      snapshot: currentSnapshot(),
    });
  }

  let pendingCheck = null;
  async function verify() {
    if (!deps && !isVmReplayBundle(bundle)) throw new Error("Missing replay dependencies");
    pendingCheck?.abort();
    const check = pendingCheck = new AbortController();
    snapshots.clear();
    views.clear();
    vmScrubAdapter?.dispose?.();
    vmScrubAdapter = null;
    vmSystemId = null;
    vmFrameForCursor = null;

    if (simulate) {
      verification = { status: "checking" };
      emit();
      try {
        const output = await simulate(check.signal);
        if (check.signal.aborted) return;
        verification = output.verification;
        output.views.forEach((view, index) => views.set(index, view));
      } catch (err) {
        if (check.signal.aborted) return;
        verification = { status: "unavailable", verified: false, error: err.message };
      }
    } else if (isVmReplayBundle(bundle)) {
      verification = { status: "checking" };
      emit();
      try {
        const rawSystemId = bundle?.header?.settings?.systemId ?? bundle?.header?.vm?.systemId;
        const regMod = await import(new URL("../platforms/system-registry.mjs", import.meta.url).href);
        if (typeof rawSystemId !== "string" || !regMod.defaultRegistry.get(rawSystemId)) {
          verification = {
            ok: false,
            verified: false,
            status: "unsupported",
            code: "unknown_system",
            error: `Unknown or unsupported VM system '${String(rawSystemId)}'.`,
          };
          emit();
          return verification;
        }

        const [vmReplayMod, shaMod] = await Promise.all([
          import(new URL("../platforms/vm-replay.mjs", import.meta.url).href),
          import(new URL("../platforms/sha256.mjs", import.meta.url).href),
        ]);
        if (check.signal.aborted) return;

        let rec;
        try {
          rec = vmReplayMod.decodeRunFramesToVmReplay(bundle.header, bundle.frames);
        } catch (err) {
          verification = {
            ok: false,
            verified: false,
            status: "invalid",
            code: err?.code ?? "invalid_vm_replay",
            error: err instanceof Error ? err.message : "Invalid VM replay transcript.",
          };
          emit();
          return verification;
        }

        if (!regMod.defaultRegistry.get(rec.systemId)) {
          verification = {
            ok: false,
            verified: false,
            status: "unsupported",
            code: "unknown_system",
            error: `Unknown or unsupported VM system '${String(rec.systemId)}'.`,
          };
          emit();
          return verification;
        }

        const rawRom =
          romBytes ??
          bundle.romBytes ??
          (typeof resolveRomBytes === "function" ? await resolveRomBytes(rec, check.signal) : null);
        if (check.signal.aborted) return;

        const effectiveRom =
          rawRom instanceof Uint8Array
            ? rawRom
            : rawRom instanceof ArrayBuffer
              ? new Uint8Array(rawRom)
              : ArrayBuffer.isView(rawRom)
                ? new Uint8Array(rawRom.buffer, rawRom.byteOffset, rawRom.byteLength)
                : null;

        if (!effectiveRom || effectiveRom.byteLength === 0) {
          verification = {
            ok: false,
            verified: false,
            status: "unavailable",
            code: "missing_rom",
            error: `Missing ROM cartridge bytes for VM system '${rec.systemId}'.`,
          };
          emit();
          return verification;
        }

        const actualDigest = shaMod.sha256Hex(effectiveRom);
        if (actualDigest !== rec.cartridgeSha256) {
          verification = {
            ok: false,
            verified: false,
            status: "diverged",
            code: "cartridge_digest_mismatch",
            error: `Corrupted ROM cartridge digest mismatch for '${rec.systemId}': expected ${rec.cartridgeSha256.slice(0, 12)}, got ${actualDigest.slice(0, 12)}.`,
          };
          emit();
          return verification;
        }

        let resolvedWatch = watchDescriptor;
        if (!resolvedWatch) {
          try {
            const watchMod = await import(new URL("../platforms/vm-watch.mjs", import.meta.url).href);
            resolvedWatch =
              watchMod.findWatchDescriptor({
                systemId: rec.systemId,
                cartridgeSha256: rec.cartridgeSha256,
                cartridgeId: rec.cartridgeId,
              }) || null;
          } catch {
            resolvedWatch = null;
          }
        }
        if (check.signal.aborted) return;

        const verifyAdapter = await createVmAdapterForSystem(rec.systemId, {
          coreWasmBytes,
          coreWasmModule,
          enableTelemetry: rec.enableTelemetry,
          fetchFn,
        });
        let replayRes;
        try {
          replayRes = await vmReplayMod.replayVmRecording({
            adapter: verifyAdapter,
            romBytes: effectiveRom,
            recording: rec,
            watchDescriptor: resolvedWatch,
            verifyCheckpoints: true,
          });
        } finally {
          verifyAdapter?.dispose?.();
        }
        if (check.signal.aborted) return;

        if (!replayRes?.ok) {
          verification = {
            ok: false,
            verified: false,
            status: "diverged",
            code: replayRes?.code ?? "vm_replay_mismatch",
            error: replayRes?.reason || "VM replay verification mismatch.",
            mismatch: replayRes?.mismatch ?? null,
          };
          emit();
          return verification;
        }

        // Map each id.run/v1 bundle frame index to its corresponding VM frame number.
        const frameToVm = new Array(frames.length);
        let curVm = 0;
        for (let i = 0; i < frames.length; i++) {
          const f = frames[i];
          if (f?.kind === "start") {
            curVm = 0;
          } else if (f?.kind === "tick") {
            const delta = Number(f.payload?.vmFrames ?? 1);
            curVm += Number.isInteger(delta) && delta > 0 ? delta : 1;
          } else if (f?.kind === "checkpoint" && Number.isInteger(f.payload?.vmFrame)) {
            curVm = f.payload.vmFrame;
          } else if (f?.kind === "input" && Number.isInteger(f.payload?.vmFrame)) {
            curVm = f.payload.vmFrame;
          } else if (f?.kind === "end") {
            curVm = rec.totalFrames;
          }
          frameToVm[i] = Math.max(0, Math.min(rec.totalFrames, curVm));
        }

        const uniqueStops = [...new Set(frameToVm)].sort((a, b) => a - b);
        const stopSet = new Set(uniqueStops);
        const eagerCap = 240;
        const eagerAll = uniqueStops.length <= eagerCap;
        const cpByFrame = new Map(rec.checkpoints.map((cp) => [cp.frame, cp]));

        const scrubRaw = await createVmAdapterForSystem(rec.systemId, {
          coreWasmBytes,
          coreWasmModule,
          enableTelemetry: rec.enableTelemetry,
          fetchFn,
        });
        if (check.signal.aborted) {
          scrubRaw.dispose?.();
          return;
        }
        const scrubAdapter = vmReplayMod.createRecordedAdapter(scrubRaw, {
          systemId: rec.systemId,
          profileId: rec.profileId,
          cartridgeId: rec.cartridgeId,
          cartridgeSha256: rec.cartridgeSha256,
          watchDescriptor: resolvedWatch,
          enableTelemetry: rec.enableTelemetry,
        });
        try {
          await scrubAdapter.load(effectiveRom, {
            cartId: rec.cartridgeId,
            profileId: rec.profileId,
            enableTelemetry: rec.enableTelemetry,
          });
          if (check.signal.aborted) {
            scrubAdapter.dispose?.();
            return;
          }
          const loadDiag = typeof scrubAdapter.getDiagnostics === "function" ? scrubAdapter.getDiagnostics() : null;
          if (rec.startPaused === true) {
            if (loadDiag?.paused !== true && typeof scrubAdapter.pause === "function") {
              scrubAdapter.pause();
            }
          } else if (loadDiag?.paused === true && typeof scrubAdapter.resume === "function") {
            scrubAdapter.resume();
          }

          const viewByVmFrame = new Map();
          const inputBox = { lastObj: null };
          let evIdx = 0;
          if (stopSet.has(0)) {
            viewByVmFrame.set(0, captureVmFrameView(scrubAdapter, rec.systemId, 0));
          }
          const decodeKey = typeof vmReplayMod.decodeEventKeyForAdapter === "function"
            ? vmReplayMod.decodeEventKeyForAdapter
            : null;
          for (let f = 0; f < rec.totalFrames; f++) {
            while (evIdx < rec.events.length && rec.events[evIdx].frame === f) {
              applyVmReplayEvent(scrubAdapter, rec.events[evIdx], inputBox, decodeKey);
              evIdx++;
            }
            scrubAdapter.runFrame();
            const nextVm = f + 1;
            if (stopSet.has(nextVm) && (eagerAll || viewByVmFrame.size < eagerCap)) {
              viewByVmFrame.set(nextVm, captureVmFrameView(scrubAdapter, rec.systemId, nextVm));
            }
          }
          let appliedTrailing = false;
          while (evIdx < rec.events.length) {
            applyVmReplayEvent(scrubAdapter, rec.events[evIdx], inputBox, decodeKey);
            evIdx++;
            appliedTrailing = true;
          }
          if (stopSet.has(rec.totalFrames) && (appliedTrailing || !viewByVmFrame.has(rec.totalFrames))) {
            viewByVmFrame.set(rec.totalFrames, captureVmFrameView(scrubAdapter, rec.systemId, rec.totalFrames));
          }

          for (let i = 0; i < frames.length; i++) {
            const vmF = frameToVm[i];
            if (viewByVmFrame.has(vmF)) {
              views.set(i, viewByVmFrame.get(vmF));
            }
            const cp = cpByFrame.get(vmF);
            snapshots.set(i, {
              vmFrame: vmF,
              stateSha256: cp?.stateSha256 ?? (vmF === rec.totalFrames ? replayRes.finalStateSha256 : null),
              fbSha256: cp?.fbSha256 ?? (vmF === rec.totalFrames ? replayRes.finalFbSha256 : null),
            });
          }

          if (check.signal.aborted) {
            scrubAdapter.dispose?.();
            return;
          }
          if (eagerAll) {
            scrubAdapter.dispose?.();
          } else {
            vmScrubAdapter = scrubAdapter;
            vmSystemId = rec.systemId;
            vmFrameForCursor = frameToVm;
          }
        } catch (captureErr) {
          scrubAdapter.dispose?.();
          throw captureErr;
        }

        let receiptProof = null;
        if (bundle.summary?.receipt && deps?.canonicalRunJson && deps?.sha256HexSync) {
          try {
            receiptProof = await replayReceiptStatus(bundle, deps, check.signal);
          } catch {
            receiptProof = null;
          }
        }
        if (check.signal.aborted) {
          vmScrubAdapter?.dispose?.();
          vmScrubAdapter = null;
          return;
        }

        verification = {
          ok: true,
          verified: true,
          status: "verified",
          systemId: rec.systemId,
          profileId: rec.profileId,
          totalFrames: rec.totalFrames,
          updates: rec.totalFrames,
          rounds: 1,
          checkpointsVerified: replayRes.checkpointsVerified,
          finalStateHash: replayRes.finalStateSha256,
          finalFbSha256: replayRes.finalFbSha256,
          watchResult: replayRes.watchResult ?? null,
          telemetryEvents: replayRes.telemetryEvents ?? [],
          ...(receiptProof
            ? {
                receiptChecked: Boolean(receiptProof.receiptChecked),
                receiptTrust: receiptProof.receiptChecked
                  ? receiptProof.mode === "live"
                    ? "audited"
                    : "verified"
                  : null,
                verificationTier: receiptProof.verificationTier ?? null,
              }
            : {}),
        };
      } catch (err) {
        if (check.signal.aborted) return;
        verification = {
          ok: false,
          verified: false,
          status: "invalid",
          code: err?.code ?? "vm_replay_error",
          error: err instanceof Error ? err.message : "VM replay verification failed.",
        };
      }
    } else {
      const result = await deps.verifyRunTranscript(bundle, {
        expectedBuildSha256: expectedBuildSha256 ?? undefined,
        createGuest: typeof createGuest === "function" ? createGuest : undefined,
        requireEffects: true,
        yieldAsync: false,
        onFrameVerified({ frame, guest }) {
          if (check.signal.aborted) return;
          const idx = frame.seq - 1;
          snapshots.set(idx, guest.snapshot());
          if (typeof guest.view === "function") views.set(idx, guest.view());
        },
      });
      if (check.signal.aborted) return;
      verification = result;
    }
    emit();
    return verification;
  }

  function seek(index) {
    stopTimer();
    if (!frames.length) {
      cursor = 0;
      emit();
      return;
    }
    cursor = Math.max(0, Math.min(frames.length - 1, Math.floor(Number(index) || 0)));
    emit();
  }

  function nextTick() {
    stopTimer();
    if (cursor < frames.length - 1) cursor++;
    emit();
  }

  function setSpeed(nextSpeed) {
    if ([0.25, 0.5, 1, 2, 4, 8].includes(Number(nextSpeed))) {
      speed = Number(nextSpeed);
      emit();
      if (playing) {
        clearTimeout(timer);
        timer = null;
        schedule();
      }
    }
  }

  function schedule() {
    if (!playing || cursor >= frames.length - 1) {
      stopTimer();
      emit();
      return;
    }
    const nextFrame = frames[cursor + 1];
    const rawDt = Number(nextFrame?.dtMs) > 0 ? Number(nextFrame.dtMs) : 16;
    const delay = Math.max(16, Math.min(2000, Math.round(rawDt / speed)));
    timer = setTimeout(() => {
      cursor++;
      emit();
      schedule();
    }, delay);
  }

  function play() {
    if (!frames.length || playing) return;
    if (cursor >= frames.length - 1) cursor = 0;
    playing = true;
    emit();
    schedule();
  }

  function close() {
    pendingCheck?.abort();
    stopTimer();
    vmScrubAdapter?.dispose?.();
    vmScrubAdapter = null;
    vmSystemId = null;
    vmFrameForCursor = null;
    snapshots.clear();
    views.clear();
  }

  emit();
  return {
    get cursor() { return cursor; },
    get playing() { return playing; },
    get speed() { return speed; },
    get verification() { return verification; },
    play,
    pause,
    nextTick,
    seek,
    setSpeed,
    verify,
    currentSnapshot,
    currentView,
    close,
  };
}

/**
 * Render the complete Replay Viewer + Local Cache panel UI into either:
 * - Launchpad Player (`#controls` before `Platform & session details`)
 * - Standalone Run Viewer (`/try/runs/:id?format=html`)
 */
export function mountReplayPanel({
  doc = globalThis.document,
  controlsRoot = null,
  surface = null,
  bannerParent = null,
  standaloneRoot = null,
  appId = null,
  title = "",
  deps = null,
  runStore,
  syncClient = null,
  storage = safeStorage(),
  consentPrefix = "",
  defaultPrivate = false,
  hosted = false,
  canSync = () => false,
  historyOwner = () => null,
  getActiveBundle = null,
  getCreateGuest = null,
  getWasmBytes = null,
  getExpectedBuildSha256 = null,
  validatorVersions = [],
  getValidatorVersions = null,
  onReplayModeChange = null,
  onRenderReplayView = null,
  onBeforeClearCache = null,
  onAfterClearCache = null,
  includeActivityInClear = true,
  confirmFn = (msg) => globalThis.confirm?.(msg) ?? true,
} = {}) {
  const details = el(doc, "details");
  details.id = "replay-panel";
  const summary = el(doc, "summary", "", "Replays & Verification");
  const stack = el(doc, "div", "replay-stack");

  // Sync toggle when hosted (enabled automatically for score-eligible apps)
  const consentRow = el(doc, "div", "replay-row");
  const publicEligible = !isPoolExcludedId(appId);
  let consent = readRunConsent({ storage, prefix: consentPrefix, defaultPrivate, publicEligible, defaultPublic: defaultPrivate && publicEligible });
  const privLabel = el(doc, "label");
  const privCheck = el(doc, "input");
  privCheck.type = "checkbox";
  privCheck.id = "replay-consent-private";
  privCheck.checked = consent.privateArchive;
  // A pre-existing private-only preference stays private across off/on.
  let keepPrivate = publicEligible && consent.privateArchive && !consent.publicGraph;
  try {
    if (JSON.parse(storage?.getItem(consentPrefix + CONSENT_KEY) || "null")?.keepPrivate === true)
      keepPrivate = true;
  } catch { /* readRunConsent already disables corrupt preferences */ }
  const allowPublic = publicEligible && !keepPrivate;
  privLabel.append(privCheck, allowPublic
    ? "Sync runs to Cloudflare. Eligible verified scores and replays may be public. Turn off to stop future uploads."
    : "Sync runs privately to Cloudflare. Turn off to stop future uploads.");
  consentRow.hidden = !hosted;
  consentRow.append(privLabel);

  privCheck.onchange = () => {
    consent = writeRunConsent(
      { privateArchive: privCheck.checked, publicGraph: privCheck.checked && allowPublic },
      { storage, prefix: consentPrefix, publicEligible, keepPrivate },
    );
  };

  // Source row
  const sourceRow = el(doc, "div", "replay-row");
  const sourceSelect = el(doc, "select");
  sourceSelect.id = "replay-source";
  sourceSelect.setAttribute("aria-label", "Choose a run to inspect");
  const loadBtn = el(doc, "button", "primary", "Inspect run");
  loadBtn.type = "button";
  loadBtn.id = "replay-load";
  const refreshBtn = el(doc, "button", "", "Refresh runs");
  refreshBtn.type = "button";
  refreshBtn.id = "replay-refresh";
  const importBtn = el(doc, "button", "", "Open file");
  importBtn.type = "button";
  importBtn.id = "replay-import";
  const importFile = el(doc, "input");
  importFile.type = "file";
  importFile.id = "replay-file";
  importFile.accept = ".json,.idrun.json,.idpack,.html";
  importFile.hidden = true;
  sourceRow.append(sourceSelect, loadBtn, refreshBtn, importBtn, importFile);

  const picker = el(doc, "fieldset", "replay-validator");
  picker.append(el(doc, "legend", "", "Check replay locally"));
  let versionOptions = [];
  const versionSelect = el(doc, "select");
  versionSelect.id = "replay-validator-version";
  versionSelect.setAttribute("aria-label", "Validator version");
  const validator = el(doc, "select");
  validator.id = "replay-validator";
  validator.setAttribute("aria-label", "Validator source");
  for (const [value, label] of [
    ["original", "Original build"],
    ["archive", "Archive by SHA-256"],
    ["graph", "Public graph pack"],
    ["artifact", "Signed replay object"],
    ["file", "Local Wasm file"],
  ]) {
    const option = el(doc, "option", "", label);
    option.value = value;
    validator.append(option);
  }
  validator.value = "original";
  const digestInput = el(doc, "input");
  digestInput.id = "replay-validator-id";
  digestInput.placeholder = "Validator SHA-256 (blank uses original)";
  digestInput.setAttribute("aria-label", digestInput.placeholder);
  const packInput = el(doc, "input");
  packInput.id = "replay-validator-pack";
  packInput.placeholder = "Graph pack ID · content/raw-blake3-256.…";
  packInput.setAttribute("aria-label", packInput.placeholder);
  const wasmFile = el(doc, "input");
  wasmFile.type = "file";
  wasmFile.id = "replay-validator-file";
  wasmFile.accept = ".wasm";
  wasmFile.setAttribute("aria-label", "Local validator Wasm file");
  function syncVersionOptions(bundle, extra = null) {
    const dynamic = extra ?? (typeof getValidatorVersions === "function" ? getValidatorVersions(bundle?.header) : validatorVersions);
    versionOptions = buildValidatorVersionOptions(bundle, dynamic);
    versionSelect.replaceChildren(
      ...versionOptions.map((entry) => {
        const opt = el(doc, "option", "", entry.label);
        opt.value = entry.key;
        return opt;
      }),
    );
    const preferred = versionOptions.find((e) => e.isDefault) ?? versionOptions[0];
    if (preferred) versionSelect.value = preferred.key;
    versionSelect.hidden = versionOptions.length === 0;
  }
  versionSelect.onchange = () => {
    const selected = versionOptions.find((e) => e.key === versionSelect.value);
    if (!selected) return;
    if (selected.isDefault || selected.source === "original") {
      validator.value = "original";
      digestInput.value = "";
      packInput.value = "";
    } else {
      validator.value = selected.source;
      digestInput.value = selected.validatorId;
      packInput.value = selected.packId || "";
    }
    validator.onchange();
  };
  validator.onchange = () => {
    digestInput.hidden = !["graph", "archive", "artifact"].includes(validator.value);
    packInput.hidden = !["graph", "artifact"].includes(validator.value);
    packInput.placeholder = validator.value === "artifact" ? "Signed object SHA-256" : "Graph pack ID · content/raw-blake3-256.…";
    packInput.setAttribute("aria-label", packInput.placeholder);
    wasmFile.hidden = validator.value !== "file";
  };
  validator.onchange();
  versionSelect.hidden = true;
  const provenance = el(doc, "details", "replay-provenance");
  const evidence = el(doc, "p");
  const receiptStatus = el(doc, "p");
  provenance.append(el(doc, "summary", "", "Run and validator details"), evidence, receiptStatus);
  const comparison = el(doc, "p", "replay-status");
  comparison.id = "replay-comparison";
  picker.append(versionSelect, validator, digestInput, packInput, wasmFile,
    el(doc, "small", "", "Choose a validator version or source and press Verify. Local checks leave your Cloudflare receipt unchanged."));
  picker.hidden = !hosted;

  // Playback controls row
  const playRow = el(doc, "div", "replay-row");
  const playBtn = el(doc, "button", "primary", "Play");
  playBtn.type = "button";
  playBtn.id = "replay-play";
  const stepBtn = el(doc, "button", "", "Next Tick");
  stepBtn.type = "button";
  stepBtn.id = "replay-step";
  const speedLabel = el(doc, "label", "", "Speed ");
  const speedSelect = el(doc, "select");
  speedSelect.id = "replay-speed";
  for (const s of [0.25, 0.5, 1, 2, 4, 8]) {
    const opt = el(doc, "option", "", `${s}x`);
    opt.value = String(s);
    if (s === 1) opt.selected = true;
    speedSelect.append(opt);
  }
  speedLabel.append(speedSelect);
  const verifyBtn = el(doc, "button", "", "Verify");
  verifyBtn.type = "button";
  verifyBtn.id = "replay-verify";
  const serverVerifyBtn = el(doc, "button", "", "Re-verify on Cloudflare");
  serverVerifyBtn.type = "button";
  serverVerifyBtn.id = "replay-server-verify";
  // A standalone run page that cannot sync has nothing to re-verify.
  serverVerifyBtn.hidden = !hosted || Boolean(standaloneRoot && !canSync());
  const exitBtn = el(doc, "button", "", "Back to live");
  exitBtn.type = "button";
  exitBtn.id = "replay-exit";
  exitBtn.hidden = true;
  playRow.append(playBtn, stepBtn, speedLabel, verifyBtn, serverVerifyBtn, exitBtn);

  const scrubber = el(doc, "input", "replay-scrubber");
  scrubber.type = "range";
  scrubber.id = "replay-scrubber";
  scrubber.min = "0";
  scrubber.max = "0";
  scrubber.value = "0";
  scrubber.setAttribute("aria-label", "Replay checkpoint scrubber");

  const badges = el(doc, "div", "replay-badges");
  badges.id = "replay-badges";
  const statusEl = el(doc, "p", "replay-status", "Select a run, open a replay file, or verify your live run.");
  statusEl.id = "replay-verify-status";
  statusEl.setAttribute("role", "status");

  // Export row
  const exportRow = el(doc, "div", "replay-row");
  const dlJsonBtn = el(doc, "button", "", "Export .idrun.json");
  dlJsonBtn.type = "button";
  dlJsonBtn.id = "replay-export-json";
  const dlPackBtn = el(doc, "button", "", "Export .idpack");
  dlPackBtn.type = "button";
  dlPackBtn.id = "replay-export-pack";
  const offlineBtn = el(doc, "button", "", "Save offline verifier");
  offlineBtn.type = "button";
  offlineBtn.id = "replay-offline-verifier";
  offlineBtn.title = "Download this signed run with its original game and replay worker.";
  const dlHtmlBtn = el(doc, "button", "", "Export transcript HTML");
  dlHtmlBtn.type = "button";
  dlHtmlBtn.id = "replay-export-html";
  const overlayBtn = el(doc, "button", "", "Overlay all runs");
  overlayBtn.type = "button";
  overlayBtn.id = "replay-overlay-toggle";
  overlayBtn.setAttribute("aria-expanded", "false");
  const overlayHost = el(doc, "div", "overlay-host");
  overlayHost.id = "replay-overlay-host";
  overlayHost.hidden = true;
  let mountedOverlay = null;
  overlayBtn.onclick = async () => {
    if (mountedOverlay) {
      mountedOverlay.destroy();
      mountedOverlay = null;
      overlayHost.hidden = true;
      overlayBtn.setAttribute("aria-expanded", "false");
      return;
    }
    const stored = await (runStore?.listRuns?.({ limit: 50 }) ?? Promise.resolve([]));
    const traces = (stored || []).map((r, i) => ({
      attemptId: r.runId ?? `run-${i + 1}`,
      playerId: r.actorId ?? "local",
      label: r.label ?? `#${i + 1}`,
      seed: r.seed ?? 0,
      events: r.frames ?? r.events ?? [],
      outcome: r.cleared ? "cleared" : "failed",
      cause: r.cause ?? "attempt",
    }));
    overlayHost.hidden = false;
    overlayBtn.setAttribute("aria-expanded", "true");
    mountedOverlay = mountReplayOverlay(overlayHost, traces, {
      title: "Simultaneous attempts overlay",
    });
  };
  exportRow.append(dlJsonBtn, dlPackBtn, dlHtmlBtn, offlineBtn, overlayBtn);

  const timelineEl = el(doc, "div", "replay-timeline");
  timelineEl.id = "replay-timeline";

  const frameDetailEl = el(doc, "pre");
  frameDetailEl.id = "replay-frame-detail";

  let stageEl = null;
  if (standaloneRoot) {
    const heading = el(doc, "h1", "", title || "Run Replay Viewer");
    stageEl = el(doc, "section", "replay-stage");
    stageEl.id = "replay-stage";
    stageEl.setAttribute("aria-label", "Replay stage");
    standaloneRoot.append(heading, stageEl);
    details.open = true;
  }

  const historyRoot = el(doc, "div");
  historyRoot.hidden = true;
  stack.append(
    consentRow,
    sourceRow,
    historyRoot,
    picker,
    playRow,
    scrubber,
    badges,
    statusEl,
    comparison,
    provenance,
    exportRow,
    overlayHost,
    timelineEl,
    frameDetailEl,
  );
  details.append(summary, stack);

  // Cache panel
  const cacheDetails = el(doc, "details");
  cacheDetails.id = "cache-panel";
  const cacheSummary = el(doc, "summary", "", "Local Cache & Retention");
  const cacheStack = el(doc, "div", "replay-stack");
  const cacheMeter = el(doc, "div", "cache-meter");
  cacheMeter.id = "cache-meter";
  const cacheStatus = el(doc, "p", "cache-status", "Checking local storage…");
  cacheStatus.id = "cache-status";
  cacheStatus.setAttribute("role", "status");
  const cacheActions = el(doc, "div", "replay-row");
  const cacheRefreshBtn = el(doc, "button", "", "Measure cache");
  cacheRefreshBtn.type = "button";
  cacheRefreshBtn.id = "cache-refresh";
  const clearCacheBtn = el(doc, "button", "", "Clear Cache");
  clearCacheBtn.type = "button";
  clearCacheBtn.id = "cache-clear";
  cacheActions.append(cacheRefreshBtn, clearCacheBtn);
  cacheStack.append(cacheMeter, cacheStatus, cacheActions);
  cacheDetails.append(cacheSummary, cacheStack);

  // Replay banner above #surface when replaying inside player.mjs
  let banner = null;
  let bannerText = null;
  if (bannerParent && surface) {
    banner = el(doc, "div");
    banner.id = "replay-banner";
    banner.hidden = true;
    bannerText = el(doc, "span", "", "Viewing Replay");
    const bannerExit = el(doc, "button", "", "Exit Replay");
    bannerExit.type = "button";
    bannerExit.onclick = () => exitReplay();
    banner.append(bannerText, bannerExit);
    bannerParent.insertBefore(banner, surface);
  }

  if (controlsRoot) {
    const anchor = controlsRoot.querySelector(":scope > details:last-child");
    if (anchor) {
      controlsRoot.insertBefore(details, anchor);
      controlsRoot.insertBefore(cacheDetails, anchor);
    } else {
      controlsRoot.append(details, cacheDetails);
    }
  } else if (standaloneRoot) {
    standaloneRoot.append(details, cacheDetails);
  }

  let controller = null;
  // Each open or exit takes a new generation, so an open still waiting on
  // its dependencies or structural check cannot bring a replay back after
  // the viewer exited or a newer open began.
  let openGeneration = 0;
  let activeViewerBundle = null;
  let activePeerPin = null;
  let availableRuns = [];
  let inReplayMode = false;

  async function refreshCacheMeter() {
    let m;
    try {
      m = await measureLocalCache({ runStore, storage });
      checkProfile(runStore?.cacheProfile ?? localProfile);
    } catch {
      cacheMeter.replaceChildren();
      cacheSummary.textContent = "Local Cache";
      cacheStatus.textContent = "Cache unavailable. Check this profile and reopen.";
      return null;
    }
    cacheMeter.replaceChildren();
    const lines = [
      ["Local run logs (id-runs-v1)", `${m.runsCount} runs · ${formatBytes(m.runsBytes)}`],
      ["Synced vs unsynced", `${m.syncedCount} synced / ${m.unsyncedCount} unsynced (${formatBytes(m.unsyncedBytes)})`],
      ["Activity drafts & recovery", `${m.activityCount} entries · ${formatBytes(m.activityBytes)}`],
      ["Pending backup checkpoints", `${m.unsentProgressCount} unsent (${formatBytes(m.unsentProgressBytes)})`],
    ];
    for (const [k, v] of lines) {
      const row = el(doc, "div", "cache-meter-line");
      row.append(el(doc, "span", "", k), el(doc, "strong", "", v));
      cacheMeter.append(row);
    }
    cacheSummary.textContent = `Local Cache · ${formatBytes(m.totalCacheBytes)}`;
    if (cacheStatus.textContent === "Checking local storage…") {
      cacheStatus.textContent = `Measured ${formatBytes(m.totalCacheBytes)} across local run and activity caches.`;
    }
    return m;
  }

  cacheRefreshBtn.onclick = async () => {
    const m = await refreshCacheMeter();
    if (!m) return;
    cacheStatus.textContent = `Measured ${formatBytes(m.totalCacheBytes)} across local run and activity caches.`;
  };

  clearCacheBtn.onclick = async () => {
    clearCacheBtn.disabled = true;
    try {
      const res = await clearLocalCache({
        runStore,
        storage,
        includeActivity: includeActivityInClear,
        confirmFn,
        onBeforeClearCache,
        onAfterClearCache,
      });
      if (!await refreshCacheMeter()) return;
      if (res.cancelled) {
        cacheStatus.textContent = "Cache clear cancelled. Stored data is unchanged.";
      } else {
        cacheStatus.textContent = res.verified
          ? "Cache cleared · 0 B verified (Launchpad ID and saved files kept)."
          : `Cache clear incomplete: ${res.formattedAfter}`;
        await refreshRunList();
      }
    } catch (err) {
      cacheStatus.textContent = "Could not clear cache: " + (err?.message || "storage error");
    } finally {
      clearCacheBtn.disabled = false;
    }
  };

  let historyVersion = 0, historyKey, closeArchive;
  function clearHistory() {
    if (runStore?.cacheProfile && !runStore.cacheProfile.current()) {
      cacheMeter.replaceChildren();
      cacheSummary.textContent = "Local Cache";
      cacheStatus.textContent = "Reopen to manage this profile’s cache.";
    }
    historyVersion++;
    historyKey = null;
    closeArchive?.();
    closeArchive = null;
    historyRoot.replaceChildren();
    historyRoot.hidden = true;
  }
  async function updateHistory() {
    const item = availableRuns.find(row => row.id === sourceSelect.value)?.archive;
    if (!item || !hosted || item.owner !== historyOwner() || !canSync()) return clearHistory();
    const key = JSON.stringify([item.owner, item.runId, item.historyGeneration]);
    if (historyKey === key) return;
    clearHistory();
    historyKey = key;
    const version = historyVersion;
    try {
      const modulePath = "/try/player/private-history.mjs";
      const { mountOwnerHistory } = await import(modulePath);
      const runtime = await resolveDeps(deps);
      if (version !== historyVersion || item.owner !== historyOwner()) return;
      closeArchive = mountOwnerHistory(historyRoot, {
        item, current: () => item.owner === historyOwner() && canSync(),
        render: runtime.renderSurface,
        download: (name, text) => downloadBlob(doc, name, text, "application/json"),
        active(value) {
          if (value) controller?.pause();
          if (!inReplayMode) onReplayModeChange?.(value);
        },
      });
    } catch {
      if (version === historyVersion) clearHistory();
    }
  }
  sourceSelect.onchange = () => void updateHistory();

  let listRevision = 0;

  async function refreshRunList() {
    const rev = ++listRevision;
    const options = [];
    if (getActiveBundle) {
      const cur = getActiveBundle();
      if (cur?.frames?.length) {
        options.push({ kind: "live", id: cur.header.runId, label: `Current live run (${cur.frames.length} frames)`, bundle: cur });
      }
    }
    const locals = runStore ? await runStore.listRuns({ appId, limit: 30 }).catch(() => []) : [];
    if (rev !== listRevision) return;
    for (const item of locals) {
      const active = options.find(o => o.id === item.runId);
      if (active) {
        if (item.summary?.lifecycle === "ended") active.label += " · " + runLabel(item);
        continue;
      }
      const tag = item.offline ? " · offline" : "";
      const st = runLabel(item);
      options.push({
        kind: "local",
        id: item.runId,
        label: `${item.appId}${tag} · ${new Date(item.startedAt).toLocaleTimeString()} · ${item.frames?.length ?? 0} frames (${st})`,
        record: item,
      });
    }
    if (syncClient && hosted) {
      try {
        const mine = canSync();
        const owner = historyOwner();
        const res = await syncClient.listRuns({ appId, mine, limit: 20 });
        if (rev !== listRevision) return;
        if (owner !== historyOwner()) return clearHistory();
        for (const r of res.items || []) {
          const archive = mine && owner && r.owner === owner && r.appId === appId &&
            /^[a-zA-Z0-9_-]{8,128}$/.test(r.runId) && typeof r.historyGeneration === "string" ? r : null;
          const local = options.find(o => o.id === r.runId);
          if (local) {
            const header = local.record?.header ?? local.bundle?.header;
            if (archive && header?.buildSha256 === r.buildSha256 && header.appVersion === r.appVersion)
              local.archive = archive;
            continue;
          }
          options.push({
            kind: "remote", archive,
            id: r.runId,
            label: `Server · ${r.appId}${r.offline ? " *" : ""} · ${r.frameCount} frames (${r.trust})`,
          });
        }
      } catch { /* offline / unauthenticated fallback */ }
    }
    if (rev !== listRevision) return;
    const previous = sourceSelect.value;
    availableRuns = options;
    sourceSelect.replaceChildren(
      ...options.map((o) => {
        const opt = el(doc, "option", "", o.label);
        opt.value = o.id;
        return opt;
      }),
    );
    if (previous && options.some(row => row.id === previous)) sourceSelect.value = previous;
    await updateHistory();
  }

  function renderBadges(bundle, verification) {
    badges.replaceChildren();
    if (!bundle) return;
    const h = bundle.header;
    const frames = bundle.frames || [];
    const assisted = Boolean(verification?.nextTickAssisted || frames.some((f) => f.kind === "tick" && f.mode === "next_tick"));
    const adjusted = Boolean(verification?.settingsChanged || verification?.restarted || frames.some((f) => f.kind === "setting" || f.kind === "restart"));
    const addBadge = (text, tone = "neutral") => {
      const b = el(doc, "span", "replay-badge", text);
      b.dataset.tone = tone;
      badges.append(b);
    };
    const trust = classifyRunTrust(bundle, verification);
    if (verification?.status === "diverged") {
      addBadge("Diverged", "warn");
    } else if (trust.key === "client_simulated") {
      addBadge("Locally checked · client-simulated", "ok");
    } else {
      addBadge(trust.key === "offline" ? trust.label + " *" : trust.label, trust.tone);
    }
    const mockedCount = verification?.mockedEffects?.paired ?? bundle.summary?.receipt?.mockedEffectCount ?? 0;
    if (mockedCount > 0 || verification?.mockedEffects?.present || bundle.summary?.receipt?.mockedEffects) {
      const sameTick = verification?.mockedEffects?.sameTick ?? bundle.summary?.receipt?.sameTickMockResponses;
      addBadge(`Mocked effects (${mockedCount}${sameTick ? " · same-tick" : ""})`, "neutral");
    }
    if (verification?.peerSigned) addBadge("Peer signature checked", "neutral");
    const rev = verification && "validatorRevision" in verification
      ? verification.validatorRevision : bundle.summary?.receipt?.revision;
    if (typeof rev === "string" && /^[0-9a-f]{40}$/.test(rev)) {
      addBadge("Validator " + rev.slice(0, 8), "neutral");
    }
    addBadge(assisted ? "Next-tick assisted" : "Continuous");
    if (adjusted) addBadge("Settings/restarted", "warn");
    addBadge("Seed " + h.seed);
    addBadge("Build " + String(h.buildSha256).slice(0, 8));
    if (typeof h.settings?.systemId === "string" && h.settings.systemId) {
      addBadge("System " + h.settings.systemId, "neutral");
    }
    if (isPoolExcludedId(h.appId)) {
      addBadge("Pool: no leaderboard", "warn");
    }
  }

  let renderedBundleRef = null;
  let renderedDivergedSeq = null;
  let timelineButtons = [];
  let activeTimelineIdx = -1;

  function renderTimeline(state) {
    const frames = state.bundle?.frames || [];
    const divergedSeq = state.verification?.divergedAtSeq ?? null;
    if (
      state.bundle === renderedBundleRef &&
      divergedSeq === renderedDivergedSeq &&
      frames.length === timelineButtons.length
    ) {
      if (activeTimelineIdx >= 0 && timelineButtons[activeTimelineIdx]) {
        timelineButtons[activeTimelineIdx].removeAttribute?.("aria-current");
      }
      if (timelineButtons[state.cursor]) {
        timelineButtons[state.cursor].setAttribute("aria-current", "step");
      }
      activeTimelineIdx = state.cursor;
      return;
    }
    renderedBundleRef = state.bundle;
    renderedDivergedSeq = divergedSeq;
    timelineButtons = [];
    activeTimelineIdx = -1;
    timelineEl.replaceChildren();
    for (let i = 0; i < frames.length; i++) {
      const f = frames[i];
      const btn = el(doc, "button", "replay-event");
      btn.type = "button";
      const label = `#${f.seq} · ${f.kind}${f.mode ? " (" + f.mode + ")" : ""}${f.offline ? " *" : ""}`;
      const meta = `+${f.dtMs}ms · seat ${f.seat}${f.stateHash ? " · " + f.stateHash.slice(0, 8) : ""}`;
      btn.append(el(doc, "span", "", label), el(doc, "small", "", meta));
      if (i === state.cursor) {
        btn.setAttribute("aria-current", "step");
        activeTimelineIdx = i;
      }
      if (divergedSeq === f.seq) btn.dataset.diverged = "1";
      btn.onclick = () => controller?.seek(i);
      timelineButtons.push(btn);
      timelineEl.append(btn);
    }
  }

  async function renderStageFrame(state, resolvedDeps) {
    const targetSurface = stageEl || surface;
    if (!targetSurface || !state.view) return;
    if (state.view?.kind === "vm-frame") {
      const view = state.view;
      const frag = [];
      if (view.rgba && view.width > 0 && view.height > 0) {
        const canvas = el(doc, "canvas", "replay-vm-canvas");
        canvas.width = view.width;
        canvas.height = view.height;
        const ctx = typeof canvas.getContext === "function" ? canvas.getContext("2d") : null;
        if (ctx && typeof ImageData === "function") {
          const clamped = new Uint8ClampedArray(view.rgba.buffer, view.rgba.byteOffset, view.rgba.byteLength);
          if (clamped.byteLength === view.width * view.height * 4) {
            ctx.putImageData(new ImageData(clamped, view.width, view.height), 0, 0);
          }
        }
        frag.push(canvas);
      }
      if (typeof view.text === "string" && view.text.length > 0) {
        frag.push(el(doc, "pre", "replay-vm-text", view.text));
      }
      if (view.watchHud && typeof view.watchHud === "object") {
        const hudDiv = el(doc, "div", "replay-vm-hud");
        const parts = [`Watch: ${view.watchHud.descriptorId || "active"}`];
        if (view.watchHud.primaryBoard) {
          parts.push(`${view.watchHud.primaryBoard.label || view.watchHud.primaryBoard.boardId}: ${view.watchHud.primaryBoard.value}`);
        }
        if (view.watchHud.currentLevel != null) {
          parts.push(`Level ${view.watchHud.currentLevel}`);
        }
        hudDiv.textContent = parts.join(" · ");
        frag.push(hudDiv);
      }
      targetSurface.replaceChildren(...frag);
      return;
    }
    if (onRenderReplayView && !standaloneRoot) {
      await onRenderReplayView(state);
      return;
    }
    const parsed = resolvedDeps.parseView(state.view);
    resolvedDeps.renderSurface(targetSurface, parsed, { preserveFormState: false });
  }

  async function openBundle(bundle, { enterPlayerReplay = !standaloneRoot, autoVerify = true, peerPin = null, compareRuntime = false, romBytes = null } = {}) {
    const generation = ++openGeneration;
    const superseded = { ok: false, status: "superseded" };
    const resolvedDeps = await resolveDeps(deps);
    if (generation !== openGeneration) return superseded;
    const isVm = isVmReplayBundle(bundle);
    if (!isVm) {
      const structural = await resolvedDeps.verifyRunTranscript(bundle, { yieldAsync: false });
      if (generation !== openGeneration) return superseded;
      if (!structural.ok) {
        if (!controller) statusEl.dataset.verifyState = "error";
        statusEl.textContent = "Could not open replay: " + (structural.error || structural.status);
        return structural;
      }
    }
    const reducer = !isVm && !getCreateGuest && standaloneRoot ? await jsReducerFor(bundle.header).catch(() => null) : null;
    if (generation !== openGeneration) return superseded;
    clearHistory();
    controller?.close();
    activeViewerBundle = bundle;
    activePeerPin = peerPin;
    renderedBundleRef = null;
    renderedDivergedSeq = null;
    timelineButtons = [];
    activeTimelineIdx = -1;
    if (enterPlayerReplay && !standaloneRoot) {
      inReplayMode = true;
      onReplayModeChange?.(true);
      if (banner) banner.hidden = false;
      exitBtn.hidden = false;
    }
    const createGuest = isVm ? null : (getCreateGuest ? getCreateGuest(bundle.header) : reducer ? () => reducer : null);
    const expectedBuild = isVm ? null : (getExpectedBuildSha256 ? getExpectedBuildSha256(bundle.header)
      : reducer ? bundle.header.buildSha256 : null);

    evidence.textContent = replayDetails(bundle);
    receiptStatus.textContent = "";
    // Loading another run never reuses an alternative validator implicitly.
    syncVersionOptions(bundle);
    validator.value = "original";
    wasmFile.value = digestInput.value = packInput.value = "";
    validator.onchange();
    if (isVm && picker) picker.hidden = true;
    const isolated = !isVm && hosted && (getWasmBytes || !getCreateGuest) && !reducer;
    const resolveHostedVmRom = isVm && hosted
      ? async (rec, signal) => {
          if (!rec?.cartridgeSha256 || !/^[a-f0-9]{64}$/.test(rec.cartridgeSha256)) return null;
          const res = await fetch(`/try/cartridges/sha256/${rec.cartridgeSha256}`, {
            mode: "same-origin",
            credentials: "same-origin",
            redirect: "error",
            signal,
          });
          if (!res.ok) return null;
          return new Uint8Array(await res.arrayBuffer());
        }
      : null;
    const simulate = async signal => {
      const source = validator.value;
      const selectedEntry = versionOptions.find((e) => e.key === versionSelect.value) ?? null;
      const timeout = AbortSignal.any([signal, AbortSignal.timeout(15000)]);
      const proof = await replayReceiptStatus(bundle, resolvedDeps, timeout, peerPin);
      signal.throwIfAborted();
      receiptStatus.textContent = proof.message;
      const resolved = await resolveReplayValidator({
        header: bundle.header, source, currentBytes: getWasmBytes?.(bundle.header),
        file: wasmFile.files?.[0], id: digestInput.value.trim(), packId: packInput.value.trim(),
        computeWasmSha256: resolvedDeps.computeWasmSha256,
        signal: timeout,
      });
      const plan = replayVerificationPlan(proof, resolved.digest, bundle.header.buildSha256,
        selectedEntry?.source === source ? selectedEntry : null, Boolean(peerPin), compareRuntime);
      const result = await runReplayWorker({
        bundle, ...resolved, validatorRevision: plan.revision, validatorObjectId: resolved.digest,
      }, signal, globalThis.Worker, plan.revision);
      if (result.verification) {
        const checked = result.verification.verified === true;
        result.verification = {
          ...result.verification,
          validatorRevision: plan.revision,
          receiptChecked: Boolean(proof.receiptChecked),
          peerSigned: Boolean(peerPin && proof.receiptChecked),
          receiptTrust: checked ? plan.receiptTrust : null,
          ...(plan.comparison && checked ? { verified: false, status: "comparison" } : {}),
        };
      }
      if (plan.comparison) receiptStatus.textContent += plan.revision
        ? " · compared with runtime " + plan.revision
        : " · compared with this player’s current runtime";
      return result;
    };

    let session = null;
    session = createReplayController(bundle, {
      simulate: isolated ? simulate : null,
      deps: resolvedDeps,
      createGuest,
      expectedBuildSha256: expectedBuild,
      romBytes: romBytes ?? bundle.romBytes ?? null,
      resolveRomBytes: resolveHostedVmRom,
      onState(state) {
        scrubber.max = String(Math.max(0, state.total - 1));
        scrubber.value = String(state.cursor);
        playBtn.textContent = state.playing ? "Pause" : "Play";
        const f = state.frame;
        frameDetailEl.textContent = f ? JSON.stringify(f, null, 2) : "";
        if (bannerText && f) {
          bannerText.textContent = `Replay · #${f.seq}/${state.total} · ${f.kind}${f.mode ? " (" + f.mode + ")" : ""}`;
        }
        renderBadges(state.bundle, state.verification);
        renderTimeline(state);
        if (state.verification) {
          const v = state.verification;
          comparison.textContent = v.digest ? [
            (v.original ? "Original" : "Alternative") + " validator " + (v.validatorObjectId || v.digest),
            v.validatorRevision ? "Revision " + v.validatorRevision : "",
            v.mockedEffects?.paired ? "Mocked effects " + v.mockedEffects.paired + (v.mockedEffects.sameTick ? " (same-tick)" : "") : "",
            v.score != null ? "Computed score " + v.score : "",
            v.expectedHash ? "Expected " + v.expectedHash + " · computed " + v.actualHash : "",
          ].filter(Boolean).join(" · ") : "";
          if (v.status === "checking") {
            statusEl.dataset.verifyState = "";
            statusEl.textContent = "Checking in isolation…";
            (stageEl || surface)?.replaceChildren();
          } else if (v.status === "comparison") {
            statusEl.dataset.verifyState = "ok";
            statusEl.textContent = "Alternative matched all recorded checkpoints. Comparison only.";
          } else if (v.status === "unavailable") {
            statusEl.dataset.verifyState = "error";
            statusEl.textContent = "Replay unavailable. " + v.error;
          } else if (v.status === "verified") {
            statusEl.dataset.verifyState = "verified";
            statusEl.textContent = `Verified · ${v.updates} updates across ${v.rounds} round(s). Local check only.`;
          } else if (v.status === "diverged") {
            statusEl.dataset.verifyState = "diverged";
            statusEl.textContent = v.error;
          } else if (v.status === "structure_ok") {
            statusEl.dataset.verifyState = "ok";
            statusEl.textContent = "Structure and lifecycle valid (open inside player to re-simulate guest).";
          } else if (v.status === "incomplete") {
            statusEl.dataset.verifyState = "ok";
            statusEl.textContent = `Replayed live transcript (${v.updates} updates) — end run to finalize verification.`;
          } else if (v.status === "restored_snapshot_continuation") {
            statusEl.dataset.verifyState = "ok";
            statusEl.textContent = "Resumed from device snapshot (continuation — unverified from seed).";
          } else {
            statusEl.dataset.verifyState = v.ok ? "ok" : "error";
            statusEl.textContent = v.error || v.status;
          }
        } else if (f) {
          statusEl.dataset.verifyState = "";
          statusEl.textContent = `Frame #${f.seq}/${state.total} · ${f.kind}${f.mode ? " (" + f.mode + ")" : ""}`;
        }
        void renderStageFrame(state, resolvedDeps).catch((err) => {
          // A late failure from a session that was closed or replaced must
          // not overwrite the newer session's status.
          if (session && controller !== session) return;
          if (!controller) statusEl.dataset.verifyState = "error";
          statusEl.textContent = "Could not render replay frame: " + (err?.message || "render error");
        });
      },
    });
    controller = session;
    if (autoVerify) {
      await session.verify();
    }
  }

  function exitReplay() {
    clearHistory();
    openGeneration++;
    controller?.close();
    controller = null;
    activeViewerBundle = null;
    activePeerPin = null;
    evidence.textContent = receiptStatus.textContent = comparison.textContent = "";
    if (inReplayMode) {
      inReplayMode = false;
      if (banner) banner.hidden = true;
      exitBtn.hidden = true;
      onReplayModeChange?.(false);
    }
  }

  exitBtn.onclick = () => { exitReplay(); void updateHistory(); };
  playBtn.onclick = () => {
    if (!controller) return;
    if (controller.playing) controller.pause();
    else controller.play();
  };
  stepBtn.onclick = () => controller?.nextTick();
  speedSelect.onchange = () => controller?.setSpeed(speedSelect.value);
  scrubber.oninput = () => controller?.seek(scrubber.value);
  verifyBtn.onclick = async () => {
    if (!controller) return;
    await controller.verify();
  };

  refreshBtn.onclick = () => refreshRunList();

  loadBtn.onclick = async () => {
    const id = sourceSelect.value;
    if (!id) {
      if (getActiveBundle) {
        const cur = getActiveBundle();
        if (cur) return openBundle(cur);
      }
      return;
    }
    const choice = availableRuns.find((o) => o.id === id);
    if (!choice) return;
    // Keep the archive actions available after inspecting the selected
    // run. File imports and peer bundles never supply this selection.
    const inspectChoice = async bundle => {
      const result = await openBundle(bundle);
      if (choice.archive && bundle === activeViewerBundle && sourceSelect.value === choice.id &&
          bundle.header?.runId === choice.id && bundle.header.buildSha256 === choice.archive.buildSha256)
        await updateHistory();
      return result;
    };
    try {
      if (choice.kind === "live" && getActiveBundle) {
        return await inspectChoice(getActiveBundle());
      }
      if (choice.kind === "local" && choice.record) {
        return await inspectChoice(localReplayBundle(choice.record, deps));
      }
      if (choice.kind === "remote" && syncClient) {
        const bundle = await syncClient.fetchRun(choice.id);
        return await inspectChoice(bundle);
      }
    } catch (err) {
      if (!controller) statusEl.dataset.verifyState = "error";
      statusEl.textContent = err?.message || "Failed loading replay.";
    }
  };

  importBtn.onclick = () => importFile.click();
  importFile.onchange = async () => {
    const file = importFile.files?.[0];
    importFile.value = "";
    if (!file) return;
    try {
      const resolvedDeps = await resolveDeps(deps);
      const buf = new Uint8Array(await file.arrayBuffer());
      const parsed = resolvedDeps.reimportRunBundle(buf);
      await openBundle(parsed.bundle);
    } catch (err) {
      if (!controller) statusEl.dataset.verifyState = "error";
      statusEl.textContent = "Could not open replay file: " + (err?.message || "invalid bundle");
    }
  };

  async function requireExportBundle() {
    if (activeViewerBundle) return activeViewerBundle;
    if (getActiveBundle) {
      const cur = getActiveBundle();
      if (cur?.frames?.length) return cur;
    }
    throw new Error("Load or start a run before exporting.");
  }

  dlJsonBtn.onclick = async () => {
    try {
      const resolvedDeps = await resolveDeps(deps);
      const bundle = await requireExportBundle();
      downloadBlob(doc, `${bundle.header.appId}-${bundle.header.runId}.idrun.json`, resolvedDeps.exportRunJson(bundle), "application/json");
    } catch (err) {
      if (!controller) statusEl.dataset.verifyState = "error";
      statusEl.textContent = err.message;
    }
  };
  dlPackBtn.onclick = async () => {
    try {
      const resolvedDeps = await resolveDeps(deps);
      const bundle = await requireExportBundle();
      downloadBlob(doc, `${bundle.header.appId}-${bundle.header.runId}.idpack`, resolvedDeps.exportRunPack(bundle), "application/octet-stream");
    } catch (err) {
      if (!controller) statusEl.dataset.verifyState = "error";
      statusEl.textContent = err.message;
    }
  };
  offlineBtn.onclick = async () => {
    if (offlineBtn.disabled) return;
    offlineBtn.disabled = true;
    offlineBtn.textContent = "Preparing verifier…";
    try {
      const bundle = await requireExportBundle();
      const pin = bundle === activeViewerBundle ? activePeerPin : null;
      const content = await offlineReplayHtml(bundle, await resolveDeps(deps), pin);
      downloadBlob(doc, "offline-replay.html", content, "text/html");
    } catch (err) {
      statusEl.textContent = "Offline export unavailable. " + err.message;
    } finally {
      offlineBtn.disabled = false;
      offlineBtn.textContent = "Save offline verifier";
    }
  };

  dlHtmlBtn.onclick = async () => {
    try {
      const resolvedDeps = await resolveDeps(deps);
      const bundle = await requireExportBundle();
      downloadBlob(doc, `${bundle.header.appId}-${bundle.header.runId}.bundle.html`, resolvedDeps.exportStandaloneReplayHtml(bundle), "text/html");
    } catch (err) {
      if (!controller) statusEl.dataset.verifyState = "error";
      statusEl.textContent = err.message;
    }
  };

  serverVerifyBtn.onclick = async () => {
    if (!syncClient) return;
    try {
      const bundle = activeViewerBundle ?? getActiveBundle?.();
      if (!bundle) throw new Error("No active run to verify.");
      if (bundle.frames.at(-1)?.kind !== "end") {
        throw new Error("Finish or restart the run before verifying on server.");
      }
      const up = await syncClient.uploadBundle({
        ...bundle,
        header: { ...bundle.header, consent: { ...bundle.header.consent,
          publicGraph: consent.publicGraph === true && bundle.header.consent?.publicGraph === true } },
      });
      if (!up.ok) {
        statusEl.dataset.verifyState = "error";
        statusEl.textContent = up.skipped
          ? "Cloudflare verification unavailable (sign in to sync automatically)."
          : up.data?.error || `Server rejected upload (${up.status})`;
        return;
      }
      const res = await syncClient.verifyRun(bundle.header.runId);
      const isVerified = Boolean(res.ok && res.data?.verified === true);
      const isOkUnverified = Boolean(res.ok && res.data?.ok === true && !isVerified);
      statusEl.dataset.verifyState = isVerified
        ? "verified"
        : isOkUnverified
          ? "ok"
          : res.data?.status === "diverged"
            ? "diverged"
            : "error";
      statusEl.textContent = res.ok
        ? res.data?.status === res.data?.trust
          ? `Server verification: ${res.data?.status}`
          : `Server verification: ${res.data?.status} (${res.data?.trust})`
        : res.data?.error || `Server rejected run (${res.status})`;
    } catch (err) {
      statusEl.dataset.verifyState = "error";
      statusEl.textContent = err?.message || "Server verification failed.";
    }
  };

  void refreshCacheMeter();
  void refreshRunList();

  return {
    details,
    cacheDetails,
    openBundle,
    exitReplay,
    clearHistory,
    refreshRunList,
    refreshCacheMeter,
    setValidatorVersions: (versions) => syncVersionOptions(activeViewerBundle, versions),
    getConsent: () => ({ ...consent }),
    isReplaying: () => inReplayMode,
  };
}

/**
 * Standalone entry point when served via `GET /try/runs/:id?format=html`.
 */
export async function bootStandaloneRunViewer() {
  const root = globalThis.document?.querySelector("main[data-run-viewer]");
  if (!root) return null;
  const runId = root.getAttribute("data-run-id");
  const resolvedDeps = await resolveDeps(null);
  const runStore = createLocalRunStore();
  const syncClient = createRunSyncClient({ enabled: () => true });
  const panel = mountReplayPanel({
    doc: document,
    standaloneRoot: root,
    deps: resolvedDeps,
    runStore,
    syncClient,
    hosted: true,
    canSync: () => false,
    title: `Run Replay · ${runId}`,
  });
  try {
    const bundle = await syncClient.fetchRun(runId);
    await panel.openBundle(bundle, { enterPlayerReplay: false, autoVerify: true });
  } catch (err) {
    const status = document.getElementById("replay-verify-status");
    if (status) {
      status.dataset.verifyState = "error";
      status.textContent = err?.message || "Run unavailable.";
    }
  }
  return panel;
}

if (typeof globalThis.document !== "undefined" && globalThis.document.querySelector?.("main[data-run-viewer]")) {
  void bootStandaloneRunViewer();
}
