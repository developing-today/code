// Internal host telemetry. Isolate each release, variant and principal in
// its own SQLite Durable Object, with no cross-partition index.
import { runScope } from "../player/run-metering.mjs";
import { transferOverview } from "./transfer-overview.mjs";

const natural = n => Number.isSafeInteger(n) && n >= 0;
const finite = n => Number.isFinite(n) && n >= 0 && n <= Number.MAX_SAFE_INTEGER;
const fraction = n => finite(n) && n <= 1;
const hash = s => typeof s === "string" && /^[a-f0-9]{64}$/.test(s);
const types = ["text", "json", "wasm", "image", "video", "audio", "other"];
const choices = ["none", "custom", "reusable", "individual", "partial"];
const ratio = (a, b) => b ? a / b : null;

function check(ok) {
  if (!ok) throw Error("Invalid transfer observation");
}

function fields(value, schema) {
  const result = {};
  for (const [name, validate] of Object.entries(schema)) {
    const item = value[name];
    if (item === undefined) continue;
    check(validate(item));
    result[name] = item;
  }
  return result;
}

// Copy numeric inputs and bounded categories only. No request IDs,
// private descriptors, raw receipts, URLs, names or client identifiers.
function decision({ strategy, policy, estimatedBytes, actualBytes, inputs, completed, settings, costsMs, reason }) {
  check(choices.includes(strategy) && hash(policy) && natural(estimatedBytes) && natural(actualBytes));
  const { sizes, ratios } = inputs;
  check(Array.isArray(sizes) && (sizes.length === 0) === (strategy === "none") && sizes.length <= 1000 &&
    Array.isArray(ratios) && sizes.length === ratios.length);
  if (strategy === "none") check(estimatedBytes === 0 && actualBytes === 0);
  check(completed === undefined || typeof completed === "boolean");
  let total = 0;
  const items = [], compression = [];
  for (let i = 0; i < sizes.length; i++) {
    const bytes = sizes[i], factor = ratios[i];
    check(natural(bytes) && finite(factor) && natural(total += bytes));
    items.push(bytes);
    compression.push(factor);
  }
  const clean = fields(inputs, {
    parallel: n => natural(n) && n > 0, overheadMs: finite, load: fraction, assemblyMs: finite,
    bandwidth: n => finite(n) && n > 0, latencyMs: finite, bundleRatio: finite,
    bundleBytes: natural, wasteBytes: natural, coverage: fraction, edgeBandwidth: n => finite(n) && n > 0,
    edgeHot: b => typeof b === "boolean", diffBytes: natural, objectBytes: natural,
  });
  check(clean.parallel && clean.bandwidth && clean.latencyMs !== undefined &&
    clean.overheadMs !== undefined && clean.load !== undefined);
  if (clean.wasteBytes !== undefined) check(clean.wasteBytes <= clean.bundleBytes);
  if (clean.diffBytes !== undefined) check(clean.diffBytes <= clean.objectBytes);
  if (inputs.covered !== undefined) {
    const list = inputs.covered;
    check(Array.isArray(list) && list.length <= sizes.length);
    const seen = new Set();
    for (const index of list) {
      check(natural(index) && index < sizes.length && !seen.has(index));
      seen.add(index);
    }
    clean.covered = [...seen];
  }
  const record = { strategy, policy, estimatedBytes, actualBytes, completed, inputs: {
    sizes: items, ratios: compression, total, ...clean,
  } };
  // Legacy writers only supplied the version. Preserve the planner's
  // effective thresholds and alternatives when present, without retaining
  // preference labels, evidence IDs or caller-supplied explanation text.
  if (settings !== undefined) {
    const optional = valid => n => n === null || valid(n);
    record.settings = fields(settings, {
      cover: fraction, waste: fraction, diff: fraction, smallBatch: natural,
      flatBytes: optional(natural), assemblyFloorBytes: optional(natural), loadVeto: optional(fraction),
    });
    check(Object.keys(record.settings).length === 7);
  }
  if (costsMs !== undefined) {
    record.costsMs = fields(costsMs, { none: finite, individual: finite, reusable: finite,
      custom: finite, partial: finite });
    check(Object.hasOwn(record.costsMs, strategy));
  }
  if (reason !== undefined) {
    const reasons = { none: ["empty"], partial: ["diff"], individual: ["small", "load-veto"],
      reusable: ["coverage", "load-veto"], custom: ["bandwidth", "assembly"] };
    check(reasons[strategy].includes(reason));
    record.reason = reason;
  }
  return record;
}

function sample(raw, publicBundle) {
  const data = fields(raw, {
    load: fraction, assemblyMs: finite, assembledBytes: natural, bandwidth: finite, latencyMs: finite,
    diffBytes: natural, objectBytes: natural, probes: natural, falseHits: natural,
    reusableBytes: natural, wasteBytes: natural,
  });
  if (raw.decision !== undefined) data.decision = decision(raw.decision);
  // A publisher's protected accounting index owns attribution and
  // admission. Only the measured numeric deltas belong in telemetry.
  if (raw.storage !== undefined) {
    const request = value => value === 0 || value === 1;
    data.storage = fields(raw.storage, {
      storedBytes: Number.isSafeInteger, egressBytes: natural, replicaRequests: request, pinRequests: request,
    });
    check(Object.keys(data.storage).length === 4 &&
      (!data.decision || data.storage.egressBytes === data.decision.actualBytes));
  }
  if (data.assemblyMs !== undefined || data.load !== undefined || data.assembledBytes !== undefined)
    check(data.load !== undefined && data.assemblyMs !== undefined && data.assembledBytes !== undefined);
  for (const [n, d] of [["diffBytes", "objectBytes"], ["falseHits", "probes"], ["wasteBytes", "reusableBytes"]]) {
    if (data[n] !== undefined || data[d] !== undefined) check(data[n] <= data[d]);
  }
  if (data.wasteBytes !== undefined) check(data.decision?.strategy === "reusable");
  const { bundle, edgeHit } = raw;
  if (bundle !== undefined || edgeHit !== undefined) {
    check(hash(bundle) && publicBundle(bundle) === true && typeof edgeHit === "boolean");
    data.bundle = bundle;
    data.edgeHit = edgeHit;
  }
  if (raw.compression !== undefined) {
    check(Array.isArray(raw.compression) && raw.compression.length > 0 && raw.compression.length <= 32);
    data.compression = [];
    for (const { type, codec, original, packed } of raw.compression) {
      check(types.includes(type) && ["raw", "zstd", "brotli"].includes(codec) &&
        natural(original) && natural(packed));
      data.compression.push({ type, codec, original, packed });
    }
  }
  check(Object.keys(data).length);
  return data;
}

// Retain measured byte counts. Never substitute estimates for missing
// client observations or infer false positives from evictions.
function tuningSeries(rows, publicBundle) {
  const assembly = [], compression = [], network = [], waste = [], bloom = [], diff = [];
  const bundles = new Map(), storage = [];
  for (const row of rows) {
    if (row.storage) storage.push({ at: row.at, ...row.storage });
    if (row.assemblyMs !== undefined) assembly.push([row.load, row.assembledBytes, row.assemblyMs]);
    if (row.bundle !== undefined && publicBundle(row.bundle) === true) {
      const entry = bundles.get(row.bundle) ?? { bundle: row.bundle, hits: 0, n: 0 };
      entry.n++;
      if (row.edgeHit) entry.hits++;
      bundles.set(row.bundle, entry);
    }
    for (const { type, codec, original, packed } of row.compression ?? [])
      compression.push({ type, codec, original, packed, ratio: ratio(packed, original) });
    if (row.bandwidth !== undefined || row.latencyMs !== undefined)
      network.push([row.bandwidth ?? null, row.latencyMs ?? null]);
    if (row.reusableBytes !== undefined) waste.push([row.wasteBytes, row.reusableBytes, ratio(row.wasteBytes, row.reusableBytes)]);
    if (row.probes !== undefined) bloom.push([row.falseHits, row.probes, ratio(row.falseHits, row.probes)]);
    if (row.diffBytes !== undefined) diff.push([row.diffBytes, row.objectBytes, ratio(row.diffBytes, row.objectBytes)]);
  }
  const edge = [...bundles.values()].map(row => ({ ...row, rate: row.hits / row.n }));
  return { assembly, edge, compression, network, waste, bloom, diff, ...(storage.length && { storage }) };
}

// Resolve only the host assignment. A sample cannot name a release or
// provide an app label. Legacy and deliberately untagged logs stay untagged.
function assignment(scope, tagsFor) {
  return tagsFor === undefined ? null : runScope(tagsFor(scope));
}

function assigned(storage, tags) {
  const [row] = storage.sql.exec("SELECT tags FROM transfer_assignment WHERE id=1").toArray();
  return row ? row.tags === JSON.stringify(tags) : tags === null;
}

// Also guard alarm scheduling and loss accounting in the durable wrapper.
export function transferWritable(storage, { scope, allowed, tagsFor }) {
  return allowed("write", scope) === true && assigned(storage, assignment(scope, tagsFor)) &&
    allowed("write", scope) === true;
}

export function transferMeter({ storage, scope, allowed, tagsFor, publicBundle = () => false,
  now = Date.now, retentionMs = 86_400_000, capacity = 1024 }) {
  check(hash(scope) && typeof allowed === "function" && natural(capacity) && capacity > 0 &&
    capacity <= 4096 && natural(retentionMs) && retentionMs > 0 && retentionMs <= 86_400_000);
  const query = (sql, ...values) => storage.sql.exec(sql, ...values).toArray();
  query("CREATE TABLE IF NOT EXISTS transfer_log(seq INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, data TEXT NOT NULL)");
  query("CREATE TABLE IF NOT EXISTS transfer_scope(id INTEGER PRIMARY KEY, scope TEXT, dropped INTEGER, overwritten INTEGER)");
  query("CREATE TABLE IF NOT EXISTS transfer_policy(id INTEGER PRIMARY KEY, window_ms INTEGER, capacity INTEGER, last_at INTEGER)");
  query("CREATE TABLE IF NOT EXISTS transfer_assignment(id INTEGER PRIMARY KEY, tags TEXT NOT NULL)");
  const state = () => query("SELECT * FROM transfer_scope WHERE id=1")[0];
  const config = () => query("SELECT * FROM transfer_policy WHERE id=1")[0];
  const writable = () => transferWritable(storage, { scope, allowed, tagsFor });
  const matches = row => row?.window_ms === retentionMs && row.capacity === capacity && state()?.scope === scope;
  storage.transactionSync(() => {
    const partition = state();
    if (partition) check(partition.scope === scope);
    const prior = config();
    if (prior) {
      check(matches(prior));
      return;
    }
    // A reader cannot claim a fresh scope or choose a legacy log's limits.
    if (allowed("write", scope) !== true) return;
    if (!partition) {
      query("INSERT INTO transfer_scope VALUES(1,?,0,0)", scope);
      const tags = assignment(scope, tagsFor);
      if (tags) query("INSERT INTO transfer_assignment VALUES(1,?)", JSON.stringify(tags));
    }
    // Recheck after the host lookup. A withdrawal or reassignment rolls
    // back the entire first claim, including the scope and retention pins.
    check(writable());
    const last = query("SELECT coalesce(max(at),0) AS last FROM transfer_log")[0].last;
    query("INSERT INTO transfer_policy VALUES(1,?,?,?)", retentionMs, capacity, last);
  });
  function expire() {
    const at = now(), policy = config();
    check(matches(policy) && natural(at) && at >= policy.last_at);
    if (at > policy.last_at) query("UPDATE transfer_policy SET last_at=? WHERE id=1", at);
    query("DELETE FROM transfer_log WHERE at<=?", at - retentionMs);
    return at;
  }
  function prune() {
    check(allowed("prune", scope) === true);
    return storage.transactionSync(() => {
      expire();
      const { at } = query("SELECT min(at) AS at FROM transfer_log")[0];
      return at === null ? null : at + retentionMs;
    });
  }
  function observe(raw) {
    try {
      if (!writable()) return false;
      const row = sample(raw, publicBundle);
      const bytes = JSON.stringify(row);
      check(bytes.length <= 65536);
      storage.transactionSync(() => {
        check(writable());
        const at = expire();
        query("INSERT INTO transfer_log(at,data) VALUES(?,?)", at, bytes);
        const [{ n }] = query("SELECT count(*) AS n FROM transfer_log");
        if (n > capacity) {
          query("DELETE FROM transfer_log WHERE seq IN (SELECT seq FROM transfer_log ORDER BY seq LIMIT ?)", n - capacity);
          query("UPDATE transfer_scope SET overwritten=overwritten+? WHERE id=1", n - capacity);
        }
      });
      return true;
    } catch {
      try {
        if (writable() && matches(config())) query("UPDATE transfer_scope SET dropped=dropped+1 WHERE id=1");
      } catch { /* Storage may be unavailable. */ }
      return false;
    }
  }
  function authorizeRead(decisions = false) {
    const permitted = () => allowed("aggregate", scope) === true && (!decisions || allowed("decisions", scope) === true);
    check(permitted());
    const tags = assignment(scope, tagsFor);
    check(assigned(storage, tags) && permitted());
    return tags;
  }
  function report({ after = 0, limit = 32, decisions = false } = {}) {
    check(natural(after) && natural(limit) && limit >= 1 && limit <= 64 && typeof decisions === "boolean");
    authorizeRead(decisions);
    storage.transactionSync(expire);
    const page = query("SELECT * FROM transfer_log WHERE seq>? ORDER BY seq LIMIT ?", after, limit + 1);
    const more = page.length > limit;
    if (more) page.pop();
    const records = page.map(({ seq, at, data }) => ({ seq, at, ...JSON.parse(data) }));
    const { dropped, overwritten } = state();
    const summary = { dropped, overwritten, n: records.length, after: records.at(-1)?.seq ?? after, more,
      series: tuningSeries(records, publicBundle) };
    if (decisions) summary.decisions = records.filter(r => r.decision)
      .map(({ at, seq, decision }) => ({ at, seq, ...decision }));
    authorizeRead(decisions);
    return summary;
  }
  // Resolve tags only through the trusted host's immutable partition map.
  // A caller cannot select an app, build or variant through a report.
  function overview(windowMs) {
    check(natural(windowMs) && windowMs > 0 && windowMs <= retentionMs);
    const tags = authorizeRead();
    check(tags);
    const through = storage.transactionSync(expire);
    const since = through - windowMs;
    const rows = storage.sql.exec("SELECT data FROM transfer_log WHERE at>? AND at<=? ORDER BY seq", since, through);
    const summary = transferOverview(rows, publicBundle);
    const { dropped, overwritten } = state();
    authorizeRead();
    return { tags, since, through, lifetimeLoss: { dropped, overwritten }, ...summary };
  }
  return Object.freeze({ observe, report, prune, ...(typeof tagsFor === "function" && { overview }) });
}
