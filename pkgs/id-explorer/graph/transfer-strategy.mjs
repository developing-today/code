// #32489. Numeric planning only. Eligibility, transport and observations
// stay with the authorized host. Replay cannot issue a graph request.
import { verifyTransferPolicy } from "./transfer-policy.mjs";

const base = ["sizes", "ratios", "total", "parallel", "overheadMs", "load", "assemblyMs",
  "bandwidth", "latencyMs", "bundleRatio", "diffBytes", "objectBytes"];
const reusable = ["bundleBytes", "wasteBytes", "coverage", "covered", "edgeHot", "edgeBandwidth"];
const finite = n => Number.isFinite(n) && !Object.is(n, -0) && n >= 0 && n <= Number.MAX_SAFE_INTEGER;
const natural = n => finite(n) && Number.isSafeInteger(n);
const positive = n => finite(n) && n > 0;

function check(ok, code = "inputs") {
  if (!ok) throw Object.assign(new Error("Transfer decision refused: " + code), { code });
}

// Accept only data properties. Neither a guest-defined getter nor an
// unknown telemetry field can change the calculation or enter its record.
function fields(input, allowed) {
  check(input !== null && typeof input === "object" &&
    [null, Object.prototype].includes(Object.getPrototypeOf(input)));
  const result = {};
  for (const key of Reflect.ownKeys(input)) {
    const field = Object.getOwnPropertyDescriptor(input, key);
    check(allowed.includes(key) && field.enumerable && Object.hasOwn(field, "value"));
    if (field.value !== undefined) result[key] = field.value;
  }
  return result;
}

function vector(values, valid) {
  check(Array.isArray(values) && values.length <= 1000 && Reflect.ownKeys(values).length === values.length + 1);
  const result = [];
  for (let i = 0; i < values.length; i++) {
    const field = Object.getOwnPropertyDescriptor(values, i);
    check(field?.enumerable && Object.hasOwn(field, "value") && valid(field.value));
    result.push(field.value);
  }
  return Object.freeze(result);
}

function checked(n) {
  check(finite(n), "overflow");
  return n;
}

function metrics(raw) {
  const row = fields(raw, [...base, "candidate", ...reusable]);
  const sizes = vector(row.sizes, natural), ratios = vector(row.ratios, finite);
  const { parallel, overheadMs, load, assemblyMs, bandwidth, latencyMs, bundleRatio, diffBytes, objectBytes } = row;
  check(sizes.length === ratios.length && natural(parallel) && parallel > 0 &&
    finite(overheadMs) && finite(load) && load <= 1 && finite(assemblyMs) &&
    positive(bandwidth) && finite(latencyMs) && finite(bundleRatio));
  const total = sizes.reduce((sum, size) => checked(sum + size), 0);
  check(row.total === undefined || row.total === total);
  const inputs = { sizes, ratios, total, parallel, overheadMs, load, assemblyMs, bandwidth, latencyMs, bundleRatio };
  if (diffBytes !== undefined || objectBytes !== undefined) {
    check(sizes.length === 1 && objectBytes === sizes[0] && natural(diffBytes) && diffBytes <= objectBytes);
    Object.assign(inputs, { diffBytes, objectBytes });
  }

  // The live host supplies the candidate separately. The meter stores a
  // flat numeric row, with indices into this same post-negotiation vector.
  const flat = reusable.some(key => Object.hasOwn(row, key));
  if (flat || row.candidate !== undefined) {
    check(sizes.length > 0 && !(flat && row.candidate !== undefined));
    const candidate = flat ? row : fields(row.candidate, reusable);
    const { bundleBytes, wasteBytes, edgeHot, edgeBandwidth } = candidate;
    check(natural(bundleBytes) && bundleBytes > 0 && natural(wasteBytes) && wasteBytes <= bundleBytes &&
      typeof edgeHot === "boolean" && (!edgeHot || positive(edgeBandwidth)) &&
      (edgeBandwidth === undefined || positive(edgeBandwidth)));
    const indices = vector(candidate.covered, i => natural(i) && i < sizes.length);
    const covered = Object.freeze([...indices].sort((a, b) => a - b));
    check(new Set(covered).size === covered.length);
    const bytes = covered.reduce((sum, index) => sum + sizes[index], 0);
    const coverage = total ? bytes / total : 0;
    check(candidate.coverage === undefined || candidate.coverage === coverage);
    Object.assign(inputs, { bundleBytes, wasteBytes, coverage, covered, edgeHot });
    if (edgeBandwidth !== undefined) inputs.edgeBandwidth = edgeBandwidth;
  }
  return Object.freeze(inputs);
}

function individuals(inputs, skip) {
  const { sizes, ratios, parallel, latencyMs, bandwidth, overheadMs } = inputs;
  let count = 0, bytes = 0;
  for (let i = 0; i < sizes.length; i++) {
    if (skip?.has(i)) continue;
    count++;
    bytes = checked(bytes + sizes[i] * ratios[i]);
  }
  const ms = checked(Math.ceil(count / parallel) * latencyMs + bytes / bandwidth + count * overheadMs);
  return { bytes, ms };
}

function estimates(inputs) {
  const { sizes, latencyMs, bandwidth, assemblyMs, total, bundleRatio, bundleBytes,
    covered, edgeHot, edgeBandwidth, diffBytes } = inputs;
  if (!sizes.length) return { none: { bytes: 0, ms: 0 } };
  const customBytes = checked(total * bundleRatio);
  const options = {
    individual: individuals(inputs),
    custom: { bytes: customBytes, ms: checked(latencyMs + assemblyMs + customBytes / bandwidth) },
  };
  if (covered) {
    const rest = individuals(inputs, new Set(covered));
    options.reusable = {
      bytes: checked(bundleBytes + rest.bytes),
      ms: checked(latencyMs + bundleBytes / (edgeHot ? edgeBandwidth : bandwidth) + rest.ms),
    };
  }
  if (diffBytes !== undefined)
    options.partial = { bytes: diffBytes, ms: checked(latencyMs + diffBytes / bandwidth) };
  return options;
}

/** Bandwidth is bytes/ms. assemblyMs is the measured projection at the
 * reported load, so no arbitrary load multiplier or cutoff is needed. */
export function decideTransfer({ policy, expectedVersion, authority, inputs: raw }) {
  const { version, settings } = verifyTransferPolicy(policy, expectedVersion, authority);
  const inputs = metrics(raw), options = estimates(inputs);
  const { sizes, total, coverage, wasteBytes, bundleBytes, load, diffBytes, objectBytes } = inputs;
  const costsMs = Object.freeze(Object.fromEntries(Object.entries(options).map(([name, cost]) => [name, cost.ms])));
  function decide(strategy, reason) {
    return Object.freeze({ policy: version, settings, inputs, strategy, reason, costsMs,
      estimatedBytes: Math.ceil(options[strategy].bytes) });
  }
  if (!sizes.length) return decide("none", "empty");
  if (options.partial && objectBytes > 0 && diffBytes / objectBytes < settings.diff)
    return decide("partial", "diff");
  const veto = settings.loadVeto !== null && load >= settings.loadVeto;
  if (options.reusable && inputs.covered.length && coverage >= settings.cover &&
      wasteBytes / bundleBytes <= settings.waste) {
    if (!veto && options.custom.bytes < options.reusable.bytes && costsMs.custom < costsMs.reusable)
      return decide("custom", "bandwidth");
    return decide("reusable", veto ? "load-veto" : "coverage");
  }
  if (sizes.length <= settings.smallBatch &&
      (settings.assemblyFloorBytes === null || total < settings.assemblyFloorBytes))
    return decide("individual", "small");
  return veto ? decide("individual", "load-veto") : decide("custom", "assembly");
}

function sameFields(actual, expected) {
  const keys = Object.keys(expected), copy = fields(actual, keys);
  check(keys.length === Object.keys(copy).length && keys.every(k => copy[k] === expected[k]), "replay");
}

/** Accept either the original decision or a redacted #32474 log row.
 * Actual transfer observations do not feed back into this historical plan. */
export function replayTransfer({ policy, authority, decision }) {
  const row = fields(decision, ["seq", "at", "completed", "policy", "strategy", "estimatedBytes",
    "actualBytes", "inputs", "settings", "costsMs", "reason"]);
  const result = decideTransfer({ policy, authority, expectedVersion: row.policy, inputs: row.inputs });
  check(result.strategy === row.strategy && result.estimatedBytes === row.estimatedBytes &&
    (row.reason === undefined || row.reason === result.reason), "replay");
  if (row.settings !== undefined) sameFields(row.settings, result.settings);
  if (row.costsMs !== undefined) sameFields(row.costsMs, result.costsMs);
  return result;
}
