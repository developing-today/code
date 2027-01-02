// Deterministic offline-first graph sync, conflict reconciliation, and live
// cross-tab subscription mirror for the flagship ID productivity apps:
// checklist, obsidian, notebook, and bookmarks (#27712).

export const APP_GRAPH_PREFIXES = Object.freeze({
  // Tier 1: Core knowledge, tasks, pages & communication
  checklist: "id.checklist/v1:",
  vault: "id.vault/v1:",
  notebook: "id.notebook/v1:",
  bookmarks: "id.bookmarks/v1:",
  "issue-board": "id.issue-board/v1:",
  "workspace-pages": "id.workspace-pages/v1:",
  todo: "id.todo/v1:",
  sheets: "id.sheets/v1:",
  contacts: "id.contacts/v1:",
  "cal-personal": "id.cal-personal/v1:",
  timers: "id.timers/v1:",
  "sticky-didit": "id.sticky-didit/v1:",
  "paste-vault": "id.paste-vault/v1:",
  // Tier 2: Social, community & study
  qotd: "id.qotd/v1:",
  forums: "id.forums/v1:",
  microblog: "id.microblog/v1:",
  irc: "id.irc/v1:",
  "photo-feed": "id.photo-feed/v1:",
  decks: "id.decks/v1:",
  study: "id.study/v1:",
  "default-view": "id.default-view/v1:",
  "core-graph": "id.core-graph/v1:",
  // Tier 3: Extended tools, rooms & bridges
  lounge: "id.lounge/v1:",
  "guildhall-frontier": "id.guildhall-frontier/v1:",
  "atlas-notes": "id.atlas-notes/v1:",
  "meeting-planner": "id.meeting-planner/v1:",
  // Read-only compatibility aliases
  obsidian: "id.obsidian/v1:",
  jira: "id.jira/v1:",
  notion: "id.notion/v1:",
  phpbb: "id.phpbb/v1:",
  twitter: "id.twitter/v1:",
  instagram: "id.instagram/v1:",
  pastebin: "id.pastebin/v1:",
  "pastebin-snippet": "id.pastebin-snippet/v1:",
});

export const MULTI_VALUE_PREDICATES = Object.freeze(
  new Set(["links_to", "depends_on", "tagged"]),
);

export const CONFLICT_PREDICATE = "id.sync/v1:conflict";
export const MAX_RECORDS_PER_SNAPSHOT = 10_000;
export const MAX_LINE_BYTES = 16_384;
export const STORAGE_PREFIX = "id.app-graph-sync/v1:";

const encoder = new TextEncoder();
const FORBIDDEN_CTRL = /[\u0000-\u0008\u000b-\u001f\u007f]/;
const listeners = new Map();
const channels = new Map();

export function isFlagshipGraphApp(appId) {
  return typeof appId === "string" && Object.prototype.hasOwnProperty.call(APP_GRAPH_PREFIXES, appId);
}

function compareStr(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

function tripleKey(t) {
  return `${t.subject}\t${t.predicate}\t${t.objectJson}`;
}

function dedupeAndSort(triples) {
  const seen = new Set();
  const out = [];
  for (const t of triples) {
    const k = tripleKey(t);
    if (!seen.has(k)) {
      seen.add(k);
      out.push(t);
    }
  }
  out.sort((a, b) =>
    compareStr(a.subject, b.subject) ||
    compareStr(a.predicate, b.predicate) ||
    compareStr(a.objectJson, b.objectJson),
  );
  return out;
}

export function parseAppGraphRecords(appId, raw) {
  if (!isFlagshipGraphApp(appId)) {
    throw new RangeError(`Unsupported graph app: ${String(appId)}`);
  }
  if (typeof raw !== "string") {
    throw new TypeError("graph records must be a string");
  }
  const prefix = APP_GRAPH_PREFIXES[appId];
  const trimmed = raw.trim();
  if (!trimmed || trimmed === "GRAPH_EXPORT empty") return [];

  const lines = trimmed.split(/\r?\n/);
  if (lines.length > MAX_RECORDS_PER_SNAPSHOT) {
    throw new RangeError(`Snapshot exceeds ${MAX_RECORDS_PER_SNAPSHOT} triples`);
  }

  const parsed = [];
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (!line) continue;
    if (encoder.encode(line).length > MAX_LINE_BYTES) {
      throw new RangeError(`Triple line ${i + 1} exceeds ${MAX_LINE_BYTES} bytes`);
    }
    const parts = line.split("\t");
    if (parts.length !== 3) {
      throw new SyntaxError(`Triple line ${i + 1} must have exactly 3 tab-separated fields`);
    }
    const [subject, predicate, objectRaw] = parts;
    if (!subject || !predicate || !objectRaw) {
      throw new SyntaxError(`Triple line ${i + 1} has empty field`);
    }
    if (FORBIDDEN_CTRL.test(subject) || FORBIDDEN_CTRL.test(predicate) || FORBIDDEN_CTRL.test(objectRaw)) {
      throw new SyntaxError(`Triple line ${i + 1} contains control characters`);
    }
    if (!subject.startsWith(prefix)) {
      throw new RangeError(`Subject "${subject}" does not match required prefix "${prefix}"`);
    }
    let decoded;
    try {
      decoded = JSON.parse(objectRaw);
    } catch {
      throw new SyntaxError(`Triple line ${i + 1} object is not valid JSON`);
    }
    const canonicalJson = JSON.stringify(decoded);
    parsed.push({ subject, predicate, objectJson: canonicalJson });
  }
  return dedupeAndSort(parsed);
}

export function formatAppGraphRecords(triples) {
  if (!Array.isArray(triples) || !triples.length) return "";
  return dedupeAndSort(triples).map(tripleKey).join("\n");
}

function validateSnapshot(appId, snap, label) {
  if (!snap || typeof snap !== "object") {
    throw new TypeError(`${label} snapshot must be an object`);
  }
  if (typeof snap.replicaId !== "string" || !snap.replicaId.trim()) {
    throw new RangeError(`${label}.replicaId must be a non-empty string`);
  }
  if (!Number.isSafeInteger(snap.logicalClock) || snap.logicalClock < 0) {
    throw new RangeError(`${label}.logicalClock must be a non-negative safe integer`);
  }
  const prefix = APP_GRAPH_PREFIXES[appId];
  const triples = Array.isArray(snap.triples) ? snap.triples : [];
  for (const t of triples) {
    if (!t || typeof t.subject !== "string" || !t.subject.startsWith(prefix)) {
      throw new RangeError(`${label} contains triple outside namespace ${prefix}`);
    }
  }
  return {
    replicaId: snap.replicaId,
    logicalClock: snap.logicalClock,
    triples: dedupeAndSort(triples),
  };
}

function compareWinner(a, b) {
  return (
    (a.logicalClock - b.logicalClock) ||
    compareStr(a.objectJson, b.objectJson) ||
    compareStr(a.replicaId, b.replicaId)
  );
}

export function reconcileAppSnapshots(appId, local, remote) {
  if (!isFlagshipGraphApp(appId)) {
    throw new RangeError(`Unsupported graph app: ${String(appId)}`);
  }
  const left = validateSnapshot(appId, local, "local");
  const right = validateSnapshot(appId, remote, "remote");

  const multiSet = new Map();
  const scalarCandidates = new Map();

  for (const side of [left, right]) {
    const sideScalars = new Map();
    for (const t of side.triples) {
      if (t.predicate === CONFLICT_PREDICATE) continue;
      if (MULTI_VALUE_PREDICATES.has(t.predicate)) {
        multiSet.set(tripleKey(t), t);
      } else {
        const slot = `${t.subject}\t${t.predicate}`;
        const prev = sideScalars.get(slot);
        if (!prev || compareStr(t.objectJson, prev.objectJson) > 0) {
          sideScalars.set(slot, t);
        }
      }
    }
    for (const [slot, t] of sideScalars.entries()) {
      let list = scalarCandidates.get(slot);
      if (!list) {
        list = [];
        scalarCandidates.set(slot, list);
      }
      list.push({
        subject: t.subject,
        predicate: t.predicate,
        objectJson: t.objectJson,
        logicalClock: side.logicalClock,
        replicaId: side.replicaId,
      });
    }
  }

  const out = [...multiSet.values()];
  const conflicts = [];

  for (const [, list] of scalarCandidates.entries()) {
    list.sort(compareWinner);
    const winner = list[list.length - 1];
    out.push({
      subject: winner.subject,
      predicate: winner.predicate,
      objectJson: winner.objectJson,
    });
    const distinctValues = new Set(list.map((c) => c.objectJson));
    if (distinctValues.size > 1) {
      for (const cand of list) {
        if (cand.objectJson === winner.objectJson) continue;
        const record = {
          subject: winner.subject,
          predicate: winner.predicate,
          winningReplica: winner.replicaId,
          winningValue: winner.objectJson,
          losingReplica: cand.replicaId,
          losingValue: cand.objectJson,
        };
        conflicts.push(record);
        out.push({
          subject: winner.subject,
          predicate: CONFLICT_PREDICATE,
          objectJson: JSON.stringify({
            predicate: record.predicate,
            winning_replica: record.winningReplica,
            winning_value: record.winningValue,
            losing_replica: record.losingReplica,
            losing_value: record.losingValue,
          }),
        });
      }
    }
  }

  conflicts.sort((a, b) =>
    compareStr(a.subject, b.subject) ||
    compareStr(a.predicate, b.predicate) ||
    compareStr(a.winningReplica, b.winningReplica) ||
    compareStr(a.losingReplica, b.losingReplica) ||
    compareStr(a.losingValue, b.losingValue),
  );

  return {
    triples: dedupeAndSort(out),
    conflicts,
  };
}

function getStorage() {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
}

export class AppGraphMirror {
  constructor(appId, scope = "local", { replicaId = "tab-local", storage = getStorage() } = {}) {
    if (!isFlagshipGraphApp(appId)) {
      throw new RangeError(`Unsupported graph app: ${String(appId)}`);
    }
    this.appId = appId;
    this.scope = String(scope || "local");
    this.replicaId = String(replicaId || "tab-local");
    this.storage = storage;
    this.key = `${STORAGE_PREFIX}${encodeURIComponent(this.scope)}:${this.appId}`;
    this.subscribers = new Set();
    this.snapshot = this.load();
    this.channel = null;
    if (typeof globalThis.BroadcastChannel === "function") {
      try {
        this.channel = new globalThis.BroadcastChannel(this.key);
        this.channel.onmessage = ({ data }) => {
          if (data && data.appId === this.appId && Array.isArray(data.triples)) {
            this.mergeRemote(data);
          }
        };
      } catch {
        this.channel = null;
      }
    }
  }

  load() {
    if (!this.storage) {
      return { replicaId: this.replicaId, logicalClock: 0, triples: [], conflicts: [] };
    }
    try {
      const raw = this.storage.getItem(this.key);
      if (!raw) return { replicaId: this.replicaId, logicalClock: 0, triples: [], conflicts: [] };
      const parsed = JSON.parse(raw);
      if (!parsed || !Array.isArray(parsed.triples) || !Number.isSafeInteger(parsed.logicalClock)) {
        return { replicaId: this.replicaId, logicalClock: 0, triples: [], conflicts: [] };
      }
      return {
        replicaId: typeof parsed.replicaId === "string" ? parsed.replicaId : this.replicaId,
        logicalClock: parsed.logicalClock,
        triples: dedupeAndSort(parsed.triples),
        conflicts: Array.isArray(parsed.conflicts) ? parsed.conflicts : [],
      };
    } catch {
      return { replicaId: this.replicaId, logicalClock: 0, triples: [], conflicts: [] };
    }
  }

  persist(next) {
    this.snapshot = next;
    if (this.storage) {
      try {
        this.storage.setItem(this.key, JSON.stringify(next));
      } catch {
        /* Quota full; retain in-memory snapshot. */
      }
    }
    for (const fn of [...this.subscribers]) {
      try {
        fn(next);
      } catch {
        /* Isolate subscriber errors. */
      }
    }
  }

  record(rawGraphRecords) {
    const triples = parseAppGraphRecords(this.appId, rawGraphRecords);
    const nextClock = this.snapshot.logicalClock + 1;
    const prevRaw = formatAppGraphRecords(this.snapshot.triples.filter((t) => t.predicate !== CONFLICT_PREDICATE));
    const nextRaw = formatAppGraphRecords(triples);
    if (prevRaw === nextRaw) return this.snapshot;
    const next = {
      replicaId: this.replicaId,
      logicalClock: nextClock,
      triples,
      conflicts: [],
    };
    this.persist(next);
    if (this.channel) {
      try {
        this.channel.postMessage({
          appId: this.appId,
          replicaId: next.replicaId,
          logicalClock: next.logicalClock,
          triples: next.triples,
        });
      } catch {
        /* Ignore closed channel. */
      }
    }
    return next;
  }

  mergeRemote(remoteSnapshot) {
    const reconciled = reconcileAppSnapshots(this.appId, this.snapshot, remoteSnapshot);
    const next = {
      replicaId: this.replicaId,
      logicalClock: Math.max(this.snapshot.logicalClock, remoteSnapshot.logicalClock),
      triples: reconciled.triples,
      conflicts: reconciled.conflicts,
    };
    this.persist(next);
    return next;
  }

  subscribe(fn) {
    this.subscribers.add(fn);
    return () => this.subscribers.delete(fn);
  }

  exportText() {
    return formatAppGraphRecords(this.snapshot.triples);
  }

  close() {
    this.subscribers.clear();
    if (this.channel) {
      try { this.channel.close(); } catch { /* already closed */ }
      this.channel = null;
    }
  }
}

export function recordAppGraphSnapshot(appId, scope, rawGraphRecords) {
  if (!isFlagshipGraphApp(appId) || typeof rawGraphRecords !== "string" || !rawGraphRecords.trim()) {
    return null;
  }
  const key = `${String(scope || "local")}:${appId}`;
  let mirror = channels.get(key);
  if (!mirror) {
    mirror = new AppGraphMirror(appId, scope);
    channels.set(key, mirror);
  }
  const snap = mirror.record(rawGraphRecords);
  const subs = listeners.get(key);
  if (subs) {
    for (const fn of [...subs]) {
      try { fn(snap); } catch { /* isolate */ }
    }
  }
  return snap;
}

export function subscribeAppGraph(appId, scope, fn) {
  const key = `${String(scope || "local")}:${appId}`;
  let set = listeners.get(key);
  if (!set) {
    set = new Set();
    listeners.set(key, set);
  }
  set.add(fn);
  return () => set.delete(fn);
}
