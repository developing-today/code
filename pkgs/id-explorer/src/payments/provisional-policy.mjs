// #32556. Two ordinary registry units, one standing policy signed by the
// true currency owner. The authority pins this graph ID on each issuance.
// Restored graph bytes must pass verification again before any policy use.
import { descriptor, digest } from "../../graph/pack.mjs";
import { verifies } from "./signing.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

const verified = new WeakSet();
const schema = "id.provisional-policy/v1";
const encoder = new TextEncoder();
const allowed = ["gear", "platform-goods", "compute", "privileges"];
const graph = value => typeof value === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value);
const time = value => Number.isSafeInteger(value) && value >= 0 && !Object.is(value, -0);
const name = value => identifier(value) && ![".", "..", "__proto__", "constructor", "prototype"].includes(value);
const display = value => typeof value === "string" && value.length > 0 && value.length <= 128 &&
  value.trim() === value && !/[\p{Cc}\p{Cs}\p{Zl}\p{Zp}]/u.test(value) && encoder.encode(value).length <= 128;
const check = condition => requireLedger(condition, "bad-provisional-policy");

function field(input, key) {
  const d = Object.getOwnPropertyDescriptor(input, key);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function object(input) {
  check(input && typeof input === "object" && Object.getPrototypeOf(input) === Object.prototype);
  return Reflect.ownKeys(input);
}

function exact(input, names) {
  check(object(input).length === names.length);
  return Object.fromEntries(names.map(key => [key, field(input, key)]));
}

function list(input, max, copy) {
  check(Array.isArray(input) && Object.getPrototypeOf(input) === Array.prototype &&
    input.length <= max && Reflect.ownKeys(input).length === input.length + 1);
  return Object.freeze(Array.from({ length: input.length }, (_, i) => copy(field(input, i))));
}

function capture(record, pin) {
  const row = exact(record, ["namespace", "owner", "provisional", "currency", "label", "currencyLabel",
    "windows", "trusted", "transferable"]);
  check(graph(row.namespace) && publicKey(row.owner) && name(row.provisional) && name(row.currency) &&
    row.currency !== row.provisional && display(row.label) && display(row.currencyLabel) &&
    row.transferable === false);
  object(pin);
  for (const key of ["namespace", "owner", "provisional", "currency"]) check(row[key] === field(pin, key));

  const methods = object(row.windows);
  check(methods.length > 0 && methods.length <= 128 && methods.every(name));
  row.windows = Object.freeze(Object.fromEntries(methods.sort().map(method => {
    const ms = field(row.windows, method);
    check(time(ms));
    return [method, ms];
  })));
  const seen = new Set();
  row.trusted = list(row.trusted, 1024, entry => {
    const type = object(entry).includes("app") ? "app" : "recipient";
    const rule = exact(entry, [type, "purposes"]);
    const id = rule[type];
    check((type === "app" ? graph(id) : publicKey(id)) && !seen.has(id));
    seen.add(id);
    rule.purposes = list(rule.purposes, allowed.length, purpose => {
      check(allowed.includes(purpose));
      return purpose;
    });
    check(rule.purposes.length && new Set(rule.purposes).size === rule.purposes.length);
    return Object.freeze(rule);
  });
  return Object.freeze(row);
}

function pack(record, signature) {
  const bytes = encoder.encode(JSON.stringify({ schema, record, signature }));
  const file = { kind: "file", format: "record", label: schema, hash: digest(bytes), size: bytes.length, sources: [] };
  return { id: descriptor(file), file, bytes };
}

export async function verifyProvisionalPolicy(signed, pin) {
  // pin is supplied by the trusted registry, never by the submitter.
  const keys = ["record", "signature"];
  if (object(signed).includes("schema")) {
    check(field(signed, "schema") === schema);
    keys.push("schema");
  }
  const { record, signature } = exact(signed, keys);
  const row = capture(record, pin);
  check(await verifies(row.owner, signature, "provisional-policy", row));
  const { id } = pack(row, signature);
  const policy = Object.freeze({ id, ...row, signature });
  verified.add(policy);
  return policy;
}

export function isProvisionalPolicy(policy) {
  return verified.has(policy);
}

export function provisionalGraph(policy) {
  check(isProvisionalPolicy(policy));
  const { id, signature, ...record } = policy;
  const graph = pack(record, signature);
  check(graph.id === id);
  return graph;
}

// issuedAt and method come from the authenticated issuance recording.
// A single half-open boundary excludes reversal once exchange is allowed.
export function provisionalWindow(policy, method, issuedAt, now) {
  check(isProvisionalPolicy(policy) && name(method) && Object.hasOwn(policy.windows, method) &&
    time(issuedAt) && time(now) && now >= issuedAt);
  const until = issuedAt + policy.windows[method];
  check(time(until));
  return Object.freeze({ until, exchangeable: now >= until, reversible: now < until });
}

// The authority supplies the approved listing/service purpose and resolves
// the live recipient key to its app. The proposer is not the recipient.
export function acceptProvisional(policy, commerce) {
  check(isProvisionalPolicy(policy));
  const names = ["kind", "to", "purpose"];
  if (object(commerce).includes("app")) names.push("app");
  const { kind, to, purpose, app } = exact(commerce, names);
  requireLedger(["charge", "purchase"].includes(kind) && publicKey(to) && allowed.includes(purpose) &&
    (app == null || graph(app)) && (to === policy.owner || policy.trusted.some(rule =>
      (rule.recipient === to || (app && rule.app === app)) && rule.purposes.includes(purpose))),
  "provisional-not-accepted");
  return Object.freeze({ usable: true, transferable: false });
}
