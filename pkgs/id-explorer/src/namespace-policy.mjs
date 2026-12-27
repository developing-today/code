// #32490. The account authority supplies a fresh, synchronous snapshot.
// Never bind these inputs to a public request or accept a claimant's own
// assertions as identity, owner, classification or verification evidence.
import { validPersonID } from "./linked-ids.mjs";
import { stableId } from "./namespace-registry.mjs";

// Shared with #32496. Entries are in the server's normalized key space.
// Additional per-entity operator holds arrive via the trusted gate below.
export const RESERVED_NAMESPACES = Object.freeze([
  "admin", "administrator", "api", "auth", "cdn", "developing.today", "dns",
  "graph", "id", "id.developing.today", "launchpad", "localhost", "mail",
  "names", "operator", "qotd", "registry", "root", "server", "static", "system", "www",
]);

export function reservedNamespace(normalized) {
  return typeof normalized === "string" && (RESERVED_NAMESPACES.includes(normalized) ||
    /^u-[0-9a-f]{64}$/.test(normalized) || stableId.test(normalized));
}

const tiers = ["public", "internal", "private", "sensitive"];
export function canReadNamespace(classification, ceiling) {
  // #32434 choice (9) caps user namespaces at private independently
  // of the reader's #31062 ceiling.
  const level = tiers.indexOf(classification);
  return level >= 0 && level <= tiers.indexOf("private") && level <= tiers.indexOf(ceiling);
}

const utf8 = new TextEncoder();
const bounded = (s, max) => typeof s === "string" && s.length > 0 && s.length <= max &&
  !/[\ud800-\udfff]/u.test(s) && utf8.encode(s).length <= max;
const natural = n => Number.isSafeInteger(n) && n >= 0;
const current = (stamp, now) => natural(stamp.issued) && natural(stamp.expires) &&
  stamp.issued <= now && now < stamp.expires;

function check(ok, code = "evidence") {
  if (!ok) throw Object.assign(new Error("Namespace claim refused: " + code), { code });
}

function snapshot(input, keys, code) {
  check(input && typeof input === "object" && [Object.prototype, null].includes(Object.getPrototypeOf(input)) &&
    Reflect.ownKeys(input).length === keys.length, code);
  const result = {};
  for (const key of keys) {
    const field = Object.getOwnPropertyDescriptor(input, key);
    check(field?.enumerable && Object.hasOwn(field, "value") && field.value !== undefined, code);
    result[key] = field.value;
  }
  return result;
}

function proof(reference, stamp, now) {
  if (reference === null) return null;
  const record = snapshot(reference, ["actor", "normalized", "skeleton", "kind", "reference", "issued", "expires"],
    "verification");
  check(record.actor === stamp.actor && record.normalized === stamp.normalized &&
    record.skeleton === stamp.skeleton && current(record, now) &&
    ["organization", "project", "public-identity"].includes(record.kind) &&
    typeof record.reference === "string" && stableId.test(record.reference), "verification");
  return record.reference;
}

/**
 * Use the server normalizer's exact result. The registry executes this
 * check, the established-name query and unique insertion in one transaction.
 * The snapshot is scoped to a single owner, normalized name and skeleton.
 */
export function claimDecision(name, actor, evidence, established, now) {
  check(validPersonID(actor), "forbidden");
  const { raw, normalized, skeleton } = snapshot(name, ["raw", "normalized", "skeleton"], "name");
  check(bounded(raw, 256) && bounded(normalized, 256) && bounded(skeleton, 2048), "name");
  check(!reservedNamespace(normalized), "reserved");
  const stamp = snapshot(evidence, ["actor", "owner", "normalized", "skeleton", "standing", "issued",
    "expires", "classification", "ceiling", "minAgeMs", "minActivity", "gate", "verification"]);
  check(natural(now) && current(stamp, now) && stamp.normalized === normalized && stamp.skeleton === skeleton);
  check(stamp.actor === actor && stamp.owner === actor && stamp.standing === "good", "forbidden");
  check(canReadNamespace(stamp.classification, stamp.ceiling), "classification");
  check(stamp.gate !== "blocked", "forbidden");
  check(stamp.gate !== "reserved", "reserved");
  check(stamp.gate !== "auction", "auction");
  check(stamp.gate === "standard" || stamp.gate === "verified");
  check(natural(stamp.minAgeMs) && natural(stamp.minActivity) && stamp.minActivity >= 1 &&
    typeof established === "function");
  const verification = proof(stamp.verification, stamp, now);
  const collision = established(stamp.minAgeMs, stamp.minActivity);
  check(typeof collision === "boolean");
  check(!(collision || stamp.gate === "verified") || verification !== null, "verification");
  return Object.freeze({
    claimClass: verification === null ? "standard" : "verified",
    verification, classification: stamp.classification,
  });
}
