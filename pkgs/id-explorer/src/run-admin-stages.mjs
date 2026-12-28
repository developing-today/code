// Private service only. Bind a fixed policy and authorized source handles
// to one reader. No principal index, stored rollup, endpoint or default role.
import { distribution, runScope } from "../player/run-metering.mjs";
import { stageReport } from "../player/run-trace.mjs";

const counters = ["requests", "transferredBytes", "cacheHits", "cacheBytes"];
const natural = n => Number.isSafeInteger(n) && n >= 0;
const digest = text => typeof text === "string" && /^[0-9a-f]{64}$/.test(text);
function check(ok) {
  if (!ok) throw Error("Stage aggregate unavailable");
}

function policy({ tags, scopes, windowMs, filter = {} }) {
  check(Array.isArray(scopes) && scopes.length >= 2 && scopes.length <= 8 &&
    [...scopes].every(digest) && new Set(scopes).size === scopes.length);
  check(natural(windowMs) && windowMs > 0 && windowMs <= 86400000);
  check(filter !== null && typeof filter === "object" && !Array.isArray(filter));
  const keys = Object.keys(filter).sort();
  const selection = Object.freeze(Object.fromEntries(keys.map(key => [key, filter[key]])));
  // Use the same validated filters as the single-partition report.
  stageReport([], selection);
  check(selection.instance === undefined || selection.deployment !== undefined);
  return Object.freeze({ tags: runScope(tags), scopes: Object.freeze([...scopes]), windowMs, filter: selection });
}

function samePolicy(a, b) {
  return JSON.stringify(a) === JSON.stringify(b);
}

// Keep individual spans, timestamps and trace IDs inside their
// actor. Sorted marginal values preserve exact ranks without transmitting
// which values, failures and times belonged to the same call.
function vectors(rows) {
  const groups = new Map();
  for (const row of rows) {
    const { component, stage } = row;
    const key = component + "/" + stage;
    if (!groups.has(key)) groups.set(key, { component, stage, failed: 0, elapsedMs: [],
      requests: [], transferredBytes: [], cacheHits: [], cacheBytes: [] });
    const group = groups.get(key);
    group.failed += Number(row.outcome === "failed");
    group.elapsedMs.push(row.elapsedMs);
    for (const field of counters) if (row[field] !== undefined) group[field].push(row[field]);
  }
  for (const group of groups.values())
    for (const field of ["elapsedMs", ...counters]) group[field].sort((a, b) => a - b);
  return [...groups.keys()].sort().map(key => groups.get(key));
}

// For a private, authenticated coordinator call only. A normal aggregate
// reader cannot collect these vectors. The host supplies a separate grant.
export function stageContributor({ scope, tags, allowed, snapshot }) {
  const pinned = runScope(tags);
  return (input, through) => {
    const plan = policy(input);
    check(natural(through) && plan.scopes.includes(scope) && samePolicy(plan.tags, pinned));
    check(allowed(scope, plan, through) === true);
    const window = snapshot(), since = through - plan.windowMs;
    // The coordinator pins one cutoff for every actor. Refuse an old or
    // future cutoff to keep all sources on identical window bounds.
    check(window.since <= since && through <= window.through);
    const filters = Object.entries(plan.filter);
    const data = vectors(window.spans.filter(row => row.at > since && row.at <= through &&
      filters.every(([key, value]) => row[key] === value)));
    check(allowed(scope, plan, through) === true);
    return { scope, plan, through, data, validThrough: since + (window.through - window.since),
      incomplete: window.truncated || window.lifetimeLoss.droppedSpans > 0 };
  };
}

function collect(reply, plan, scope, through) {
  check(reply.scope === scope && reply.through === through && samePolicy(policy(reply.plan), plan));
  check(natural(reply.validThrough) && reply.validThrough >= through);
  check(typeof reply.incomplete === "boolean" && Array.isArray(reply.data) && reply.data.length <= 4096);
  const groups = new Map();
  let samples = 0;
  for (const group of reply.data) {
    const { component, stage, elapsedMs, failed } = group;
    stageReport([], { component, stage });
    for (const key of ["component", "stage"])
      check(plan.filter[key] === undefined || group[key] === plan.filter[key]);
    const key = component + "/" + stage;
    check(!groups.has(key) && Array.isArray(elapsedMs) && elapsedMs.length > 0);
    samples += elapsedMs.length;
    check(samples <= 4096 && natural(failed) && failed <= elapsedMs.length);
    check([...elapsedMs].every(n => Number.isFinite(n) && n >= 0 && n <= Number.MAX_SAFE_INTEGER));
    for (const field of counters) {
      const values = group[field];
      check(Array.isArray(values) && values.length <= elapsedMs.length && [...values].every(natural));
    }
    groups.set(key, group);
  }
  return groups;
}

// A component/stage or counter needs contributions from every approved
// partition. Never substitute a smaller group on failure or empty data.
function combine(groups) {
  const series = [];
  for (const key of [...groups[0].keys()].sort()) {
    const rows = groups.map(group => group.get(key));
    if (rows.some(row => !row)) continue;
    const { component, stage } = rows[0];
    const failed = rows.reduce((sum, row) => sum + row.failed, 0);
    const metrics = { elapsedMs: distribution(rows.flatMap(row => row.elapsedMs)) }, totals = {};
    for (const field of counters) {
      const values = rows.every(row => row[field].length) ? rows.flatMap(row => row[field]) : [];
      metrics[field] = distribution(values);
      const sum = values.reduce((a, b) => a + b, 0);
      totals[field] = values.length && natural(sum) ? sum : null;
    }
    series.push({ component, stage, metrics, totals, failed });
  }
  return series;
}

export function adminStages({ tags, sources, filter, windowMs, allowed, signal, now = Date.now }) {
  check(Array.isArray(sources) && sources.length >= 2 && sources.length <= 8);
  const plan = policy({ tags, windowMs, filter, scopes: sources.map(item => item.scope) });
  const read = sources.map(item => item.contribute);
  check(read.every(fn => typeof fn === "function") && typeof allowed === "function");
  function authorize(through) {
    check(signal?.aborted === false && allowed("administrator", plan, through) === true);
    for (const scope of plan.scopes) check(allowed("contribute", plan, through, scope) === true);
    check(!signal.aborted);
  }
  async function request(through) {
    let withdraw;
    const cancelled = new Promise((_, reject) => {
      withdraw = () => reject(Error("withdrawn"));
      signal.addEventListener("abort", withdraw, { once: true });
    });
    try {
      const pending = read.map(fetch => Promise.resolve().then(() => {
        check(!signal.aborted);
        return fetch(plan, through);
      }));
      return await Promise.race([cancelled, Promise.all(pending)]);
    } finally {
      signal.removeEventListener("abort", withdraw);
    }
  }
  return async () => {
    try {
      const through = now();
      check(natural(through));
      authorize(through);
      const replies = await request(through);
      const groups = replies.map((reply, i) => collect(reply, plan, plan.scopes[i], through));
      const series = combine(groups);
      const at = now();
      check(natural(at) && at >= through && replies.every(reply => reply.validThrough >= at));
      authorize(through);
      return { tags: plan.tags, since: through - windowMs, through, series,
        n: series.reduce((n, row) => n + row.metrics.elapsedMs.n, 0),
        incomplete: replies.some(reply => reply.incomplete) };
    } catch {
      throw Error("Stage aggregate unavailable");
    }
  };
}
