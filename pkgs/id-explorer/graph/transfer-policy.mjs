// #32476 owns threshold selection, not delivery or authorization. The host
// supplies each level separately from its authenticated source. Nothing in
// this record grants access to a byte, cache entry, capability or budget.
import { blake3Hex } from "./blake3.mjs";

const schema = "id.transfer-policy/v1";
const defaults = Object.freeze({
  cover: 0.80, waste: 0.35, diff: 0.7, smallBatch: 8,
  flatBytes: null, assemblyFloorBytes: null, loadVeto: null,
});
const knobs = Object.keys(defaults);
const levels = ["app", "host", "user"];
const minimums = new Set(["cover", "assemblyFloorBytes"]);
const fractions = new Set(["cover", "waste", "diff", "loadVeto"]);
const hash = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const label = value => typeof value === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(value);
const encoder = new TextEncoder();

function check(ok, code = "policy") {
  if (!ok) throw Object.assign(Error("Transfer policy refused"), { code });
}

// Accept plain data only. Do not call an input's getters or JSON hooks,
// or silently omit unknown, symbolic, undefined or hidden fields.
function fields(input, keys) {
  check(input !== null && typeof input === "object" &&
    [null, Object.prototype].includes(Object.getPrototypeOf(input)));
  const result = {};
  for (const key of Reflect.ownKeys(input)) {
    check(keys.includes(key));
    const desc = Object.getOwnPropertyDescriptor(input, key);
    check(desc?.enumerable && Object.hasOwn(desc, "value") && desc.value !== undefined);
    result[key] = desc.value;
  }
  return result;
}

function setting(knob, value) {
  check(!Object.is(value, -0) && Number.isFinite(value) && value >= 0);
  check(fractions.has(knob) ? value <= 1 : Number.isSafeInteger(value));
  return value;
}

function provenance(level, row, reason, knob) {
  check(label(row.label));
  const result = { level, label: row.label, reason };
  if (row.evidence !== undefined || defaults[knob] === null) {
    check(hash(row.evidence), "evidence");
    result.evidence = row.evidence;
  }
  return result;
}

function freeze(record) {
  for (const value of Object.values(record)) if (value && typeof value === "object") freeze(value);
  return Object.freeze(record);
}

// Build every map in schema order. Even a shadowed level is relevant when
// reconstructing why two decisions received different policy versions.
function compile(input, ceilings) {
  const preferences = fields(input, levels);
  const bounds = fields(ceilings, knobs);
  const values = { ...defaults }, sources = {}, normalized = {}, limits = {}, checks = [];
  for (const knob of knobs) {
    sources[knob] = defaults[knob] === null
      ? { level: "unset", label: null, reason: "metering-required" }
      : { level: "default", label: "32489-2026-12-26", reason: "accepted" };
  }
  // Apply lower priorities first, one knob at a time.
  for (const level of levels) {
    if (!Object.hasOwn(preferences, level)) continue;
    const row = fields(preferences[level], ["label", "settings", "evidence"]);
    const requested = fields(row.settings, knobs), settings = {};
    check(Object.keys(requested).length > 0);
    for (const knob of knobs) {
      if (!Object.hasOwn(requested, knob)) continue;
      const value = setting(knob, requested[knob]);
      const source = provenance(level, row, "preference", knob);
      settings[knob] = values[knob] = value;
      sources[knob] = source;
      if (source.evidence) checks.push({ ...source, knob, value });
    }
    normalized[level] = { label: row.label, settings };
    if (row.evidence) normalized[level].evidence = row.evidence;
  }
  for (const knob of knobs) {
    if (!Object.hasOwn(bounds, knob)) continue;
    const row = fields(bounds[knob], ["label", "reason", "value", "evidence"]);
    check(row.reason === "safety" || row.reason === "classification", "ceiling");
    const value = setting(knob, row.value);
    const source = provenance("host", row, row.reason, knob);
    checks.push({ ...source, knob, value });
    limits[knob] = { label: row.label, reason: row.reason, value };
    if (row.evidence) limits[knob].evidence = row.evidence;
    const prior = values[knob];
    if (prior === null || (minimums.has(knob) ? value > prior : value < prior)) {
      values[knob] = value;
      sources[knob] = source;
    }
  }
  const body = { schema, levels: normalized, ceilings: limits, settings: values, provenance: sources };
  const version = blake3Hex(encoder.encode(JSON.stringify(body)));
  return { policy: freeze({ ...body, version }), checks };
}

function approved({ policy, checks }, authority) {
  function requireApproval(method, entry, code) {
    let allowed;
    try { allowed = authority?.[method]?.(entry); }
    catch { allowed = false; }
    check(allowed === true, code);
  }
  for (const checkData of checks) {
    const entry = Object.freeze(checkData);
    if (entry.evidence) requireApproval("acceptEvidence", entry, "evidence");
    if (entry.reason !== "preference") requireApproval("allowCeiling", entry, "ceiling");
  }
  return policy;
}

export function resolveTransferPolicy(input = {}, authority) {
  const { ceilings = {}, ...preferences } = fields(input, [...levels, "ceilings"]);
  return approved(compile(preferences, ceilings), authority);
}

// Walk the bounded, reconstructed shape rather than serializing untrusted
// data. This also rejects a forged derived field with an unchanged digest.
function exact(actual, expected) {
  if (expected === null || typeof expected !== "object") {
    check(Object.is(actual, expected), "version");
    return;
  }
  const keys = Object.keys(expected), row = fields(actual, keys);
  check(Object.keys(row).length === keys.length, "version");
  for (const key of keys) exact(row[key], expected[key]);
}

/** The expected version comes from an independent host pin. Re-evaluate
 * evidence and ceiling authority before use, even for a frozen record. */
export function verifyTransferPolicy(input, expectedVersion, authority) {
  const record = fields(input, ["schema", "levels", "ceilings", "settings", "provenance", "version"]);
  check(hash(expectedVersion) && record.version === expectedVersion && record.schema === schema, "version");
  const compiled = compile(record.levels, record.ceilings);
  check(compiled.policy.version === expectedVersion, "version");
  exact(record, compiled.policy);
  return approved(compiled, authority);
}
