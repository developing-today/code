// Private host policy for verified objects. The transfer engine keeps its
// independent id.transfer-policy/v1 pin. Neither version confers authority.
import { blake3Hex } from "./blake3.mjs";

const schema = "id.cache-policy/v1";
const defaults = Object.freeze({
  startupPrefetch: false, latePrefetch: false, pin: false, allowStale: false,
  retainMs: 0, revalidateMs: 0, appBytes: null, userBytes: null,
});
const keys = Object.keys(defaults);
const levels = ["app", "host", "user"];
const label = value => typeof value === "string" && /^[A-Za-z0-9._-]{1,128}$/.test(value);
function check(ok, code = "cache-policy") {
  if (!ok) throw Object.assign(Error("Cache policy refused"), { code });
}

function data(input, allowed) {
  check(input && typeof input === "object" && [Object.prototype, null].includes(Object.getPrototypeOf(input)));
  const result = {};
  for (const key of Reflect.ownKeys(input)) {
    check(allowed.includes(key));
    const field = Object.getOwnPropertyDescriptor(input, key);
    check(field?.enumerable && Object.hasOwn(field,"value") && field.value !== undefined);
    result[key] = field.value;
  }
  return result;
}

function checked(key, value) {
  if (typeof defaults[key] === "boolean") check(typeof value === "boolean");
  else check(Number.isSafeInteger(value) && value >= 0 && !Object.is(value, -0));
  return value;
}

function freeze(value) {
  for (const row of Object.values(value)) if (row && typeof row === "object") freeze(row);
  return Object.freeze(value);
}

function exact(value, expected) {
  if (!expected || typeof expected !== "object") return check(Object.is(value,expected), "version");
  const names = Object.keys(expected), fields = data(value,names);
  check(Object.keys(fields).length === names.length, "version");
  for (const key of names) exact(fields[key],expected[key]);
}

export function resolveCachePolicy(input = {}, authority) {
  const supplied = data(input, [...levels,"ceilings"]);
  const preferences = {}, ceilings = {}, settings = { ...defaults }, provenance = {};
  for (const key of keys) provenance[key] = { level:"default", label:"local-v1", reason:"default" };
  for (const level of levels) {
    if (!Object.hasOwn(supplied,level)) continue;
    const layer = data(supplied[level],["label","settings"]);
    const fields = data(layer.settings,keys);
    check(label(layer.label) && Object.keys(fields).length > 0);
    const values = {};
    for (const key of keys) {
      if (!Object.hasOwn(fields,key)) continue;
      values[key] = settings[key] = checked(key,fields[key]);
      provenance[key] = { level, label:layer.label, reason:"preference" };
    }
    preferences[level] = { label:layer.label, settings:values };
  }
  const limits = data(Object.hasOwn(supplied,"ceilings") ? supplied.ceilings : {},keys);
  for (const key of keys) {
    if (!Object.hasOwn(limits,key)) continue;
    const limit = data(limits[key],["label","value","reason"]);
    const { reason, value } = limit;
    check(label(limit.label) && ["safety","classification"].includes(reason), "ceiling");
    checked(key,value);
    const decision = Object.freeze({ knob:key, level:"host", label:limit.label, value, reason });
    let approved = false;
    try { approved = authority?.allowCeiling?.(decision) === true; } catch {}
    check(approved, "ceiling");
    ceilings[key] = { label:limit.label, value, reason };
    // Boolean limits may disable behavior. A numeric limit can only
    // shorten freshness or retention, or reduce the allowed byte budget.
    if (settings[key] === null || value < settings[key]) {
      settings[key] = value;
      provenance[key] = { level:"host", label:limit.label, reason };
    }
  }
  const body = { schema, preferences, ceilings, settings, provenance };
  const version = blake3Hex(new TextEncoder().encode(JSON.stringify(body)));
  return freeze({ ...body, version });
}

export function verifyCachePolicy(record, expectedVersion, authority) {
  const fields = data(record,["schema","preferences","ceilings","settings","provenance","version"]);
  check(fields.schema === schema && fields.version === expectedVersion, "version");
  const policy = resolveCachePolicy({ ...data(fields.preferences,levels), ceilings:fields.ceilings },authority);
  check(policy.version === expectedVersion, "version");
  exact(record,policy);
  return policy;
}
