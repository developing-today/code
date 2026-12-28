// #32474. Only trusted hosts create trace context. A trace correlates
// measurements, never authorizes a read or changes a guest's budget.
import { copyTrace, distribution } from "./run-metering.mjs";

const components = ["browser", "host", "server", "graph", "peer"];
const stages = ["startup", "fetch", "demo", "boot-pack", "dependency", "query", "sync", "cache", "turn"];
const queries = ["get", "range", "batch", "list", "search", "pull", "push"];
const counters = ["requests", "transferredBytes", "cacheHits", "cacheBytes"];
const digest = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
function check(ok) {
  if (!ok) throw Error("Invalid run span");
}

function randomId(bytes) {
  const data = crypto.getRandomValues(new Uint8Array(bytes));
  check(data.some(value => value !== 0));
  return Array.from(data, n => n.toString(16).padStart(2, "0")).join("");
}

export function newRunSpan(parent) {
  if (parent !== undefined) copyTrace({}, parent);
  const traceId = parent?.traceId ?? randomId(16);
  const spanId = randomId(8);
  check(spanId !== parent?.spanId);
  return Object.freeze({ traceId, spanId, ...(parent && { parentSpanId: parent.spanId }) });
}

// Use only inside an already authorized call. Match the expected context
// independently before following a trace across a transport boundary.
export function runTraceParent(context) {
  copyTrace({}, context);
  return "00-" + context.traceId + "-" + context.spanId + "-01";
}

export function matchRunParent(header, expected) {
  check(header === runTraceParent(expected));
  return Object.freeze({ traceId: expected.traceId, spanId: expected.spanId });
}

// Use this for an async host operation. Preserve the original result or
// exception, including when the observer fails or cannot obtain a clock.
export async function measureRunStage({ parent, stage, query, observe, counters: read,
  now = () => performance.now() }, perform) {
  let trace, start, outcome = "failed", result;
  try {
    trace = newRunSpan(parent);
    start = now();
  } catch { /* run without telemetry */ }
  try {
    result = await perform(trace);
    outcome = "complete";
    return result;
  } finally {
    try {
      const elapsedMs = now() - start;
      if (trace && Number.isFinite(elapsedMs) && elapsedMs >= 0) {
        const record = { trace, stage, query, elapsedMs, outcome };
        if (outcome === "complete" && read) {
          const measured = read(result);
          for (const key of counters) if (measured[key] !== undefined) record[key] = measured[key];
        }
        Promise.resolve(observe(record)).catch(() => {});
      }
    } catch { /* telemetry is best effort, even for failed operations */ }
  }
}

// The receiver supplies the origin from its admitted scope. Do not take
// deployment names, instance IDs, SQL, URLs or labels from the sender.
export function stageSource({ component, deployment, instance }) {
  check(components.includes(component) && digest(deployment) && digest(instance));
  return Object.freeze({ component, deployment, instance });
}

export function runStage(source, input) {
  const { trace, stage, elapsedMs, outcome, query } = input;
  check(stages.includes(stage) && Number.isFinite(elapsedMs) && elapsedMs >= 0 &&
    elapsedMs <= Number.MAX_SAFE_INTEGER && ["complete", "failed"].includes(outcome));
  const row = { ...stageSource(source), stage, elapsedMs, outcome };
  copyTrace(row, trace);
  if (query !== undefined) {
    check(queries.includes(query));
    row.query = query;
  }
  for (const key of counters) {
    const n = input[key];
    if (n === undefined) continue;
    check(Number.isSafeInteger(n) && n >= 0);
    row[key] = n;
  }
  return row;
}

export function stageReport(rows, filter = {}) {
  const allowed = { deployment: digest, instance: digest, query: v => queries.includes(v),
    stage: v => stages.includes(v), component: v => components.includes(v) };
  const filters = Object.entries(filter);
  for (const [key, value] of filters) check(Object.hasOwn(allowed, key) && allowed[key](value));
  const selected = rows.filter(row => filters.every(([key, value]) => row[key] === value));
  const groups = new Map();
  for (const row of selected) {
    const key = row.component + "/" + row.stage;
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(row);
  }
  const series = [];
  for (const group of groups.values()) {
    const { component, stage } = group[0];
    const metrics = { elapsedMs: distribution(group.map(row => row.elapsedMs)) };
    const totals = {};
    for (const key of counters) {
      const values = group.map(row => row[key]).filter(n => n !== undefined);
      const total = values.reduce((a, b) => a + b, 0);
      totals[key] = values.length && Number.isSafeInteger(total) ? total : null;
      metrics[key] = distribution(values);
    }
    series.push({ component, stage, metrics, totals, failed: group.filter(r => r.outcome === "failed").length });
  }
  return { n: selected.length, series };
}

// A trusted host supplies the active site list in a stable order. Expose
// only ordinals and fixed query classes. App and query views include every
// admitted site in this partition, even sites that have since retired.
export function stageViews(rows, sites = [], through) {
  check(Array.isArray(sites) && sites.length <= 16);
  const deployments = new Map(), seen = new Set(), active = new Map();
  const ordered = [];
  for (const { deployment, instance, admittedAt, expiresAt } of sites) {
    const key = deployment + instance;
    check(digest(deployment) && digest(instance) && !seen.has(key));
    seen.add(key);
    if (admittedAt !== undefined || expiresAt !== undefined) {
      check(Number.isSafeInteger(through) && Number.isSafeInteger(admittedAt) && admittedAt >= 0 &&
        Number.isSafeInteger(expiresAt) && expiresAt > admittedAt);
      if (through < admittedAt || through >= expiresAt) continue;
    }
    active.set(key, admittedAt);
    ordered.push({ deployment, instance });
  }
  // Retiring an instance must also remove its contribution to its
  // deployment. A reused pair begins a new interval on admission.
  const current = rows.filter(row => {
    const key = row.deployment + row.instance;
    const start = active.get(key);
    return active.has(key) && (start === undefined || row.at >= start);
  });
  const views = [{ level: "app", ...stageReport(rows) }];
  for (const [index, { deployment, instance }] of ordered.entries()) {
    if (!deployments.has(deployment)) {
      deployments.set(deployment, deployments.size + 1);
      views.push({ level: "deployment", deploymentNumber: deployments.size, ...stageReport(current, { deployment }) });
    }
    views.push({ level: "instance", deploymentNumber: deployments.get(deployment), instanceNumber: index + 1,
      ...stageReport(current, { deployment, instance }) });
  }
  for (const query of queries) {
    const report = stageReport(rows, { query });
    if (report.n) views.push({ level: "query", query, ...report });
  }
  return views;
}

export function stageLabel({ component, stage }) {
  check(components.includes(component) && stages.includes(stage));
  return component + " · " + stage;
}

export function viewLabel({ level, query, deploymentNumber, instanceNumber }) {
  if (level === "app") return "All sites";
  if (level === "query") {
    check(queries.includes(query));
    return "Query · " + query;
  }
  const ordinal = n => Number.isInteger(n) && n >= 1 && n <= 16;
  check(ordinal(deploymentNumber));
  if (level === "deployment") return "Deployment " + deploymentNumber;
  check(level === "instance" && ordinal(instanceNumber));
  return "Deployment " + deploymentNumber + " · Instance " + instanceNumber;
}
