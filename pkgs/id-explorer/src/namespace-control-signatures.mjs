// Private transfer and dispute commands (#32493, #32494). This binds an
// exact command to a signer. The catalog independently checks the actor's
// pinned key, era, authority and each operation's data schema.
import { validPersonID } from "./linked-ids.mjs";
import { stableId } from "./namespace-registry.mjs";

const schema = "id.namespace.control/v1";
const fields = ["schema", "actor", "namespace", "era", "operation", "at", "nonce", "data"];
const uuid = /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/;
const utf8 = new TextEncoder();
const maxBytes = 64 << 10;

function check(ok) {
  if (!ok) throw Object.assign(Error("Invalid namespace control command"), { code: "control" });
}

function object(value) {
  check(value && typeof value === "object" && !Array.isArray(value) &&
    [Object.prototype, null].includes(Object.getPrototypeOf(value)));
}

// Inspect descriptors before copying. No input getters or serialization
// hooks participate in constructing the bytes passed to WebCrypto.
function own(value, key) {
  const field = Object.getOwnPropertyDescriptor(value, key);
  check(field?.enumerable && Object.hasOwn(field, "value") && field.value !== undefined);
  return field.value;
}

function fixed(value, keys, canonical) {
  object(value);
  const actual = Reflect.ownKeys(value);
  check(actual.length === keys.length && (!canonical || keys.every((key, i) => actual[i] === key)));
  return Object.fromEntries(keys.map(key => [key, own(value, key)]));
}

function payload(data, canonical) {
  object(data);
  // Bound traversal and aggregate string allocation before serializing.
  // The final UTF-8 check also charges punctuation and JSON escapes.
  let remaining = 4096, units = maxBytes;
  function text(value) {
    check(typeof value === "string" && (units -= value.length) >= 0 && !/[\ud800-\udfff]/u.test(value));
    return value;
  }
  function copy(value, depth) {
    check(depth <= 16 && --remaining >= 0);
    if (typeof value === "string") return text(value);
    if (value === null || typeof value === "boolean") return value;
    if (typeof value === "number") {
      check(Number.isFinite(value) && !Object.is(value, -0) && (!Number.isInteger(value) || Number.isSafeInteger(value)));
      return value;
    }
    if (Array.isArray(value)) {
      check(Object.getPrototypeOf(value) === Array.prototype);
      const length = Object.getOwnPropertyDescriptor(value, "length").value;
      check(length <= remaining && Reflect.ownKeys(value).length === length + 1);
      const items = [];
      for (let i = 0; i < length; i++) items.push(copy(own(value, i), depth + 1));
      return Object.freeze(items);
    }
    object(value);
    const keys = Reflect.ownKeys(value);
    check(keys.length <= remaining);
    for (const key of keys) {
      text(key);
      check(!["__proto__", "constructor", "prototype", "toJSON"].includes(key));
    }
    // JSON.stringify follows ECMAScript property order, so integer indices
    // precede the remaining names, which are sorted by UTF-16 code unit.
    const row = Object.fromEntries([...keys].sort().map(key => [key, copy(own(value, key), depth + 1)]));
    check(!canonical || Object.keys(row).every((key, i) => keys[i] === key));
    return Object.freeze(row);
  }
  return copy(data, 1);
}

function command(input, canonical) {
  const event = fixed(input, fields, canonical);
  check(event.schema === schema && validPersonID(event.actor) &&
    typeof event.namespace === "string" && stableId.test(event.namespace) &&
    typeof event.era === "string" && stableId.test(event.era) &&
    typeof event.operation === "string" && event.operation.length <= 64 && /^[a-z]+(?:-[a-z]+)*$/.test(event.operation) &&
    Number.isSafeInteger(event.at) && event.at >= 0 && !Object.is(event.at, -0) &&
    typeof event.nonce === "string" && uuid.test(event.nonce));
  event.data = payload(event.data, canonical);
  check(utf8.encode(JSON.stringify(event)).length <= maxBytes);
  return Object.freeze(event);
}

const message = event => schema + "\n" + JSON.stringify(event);

// An owner bridge can bind its approval to these exact canonical bytes
// before delegating signing to a separate trusted device.
export const prepareControl = input => command(input, false);

export async function signControl(privateKey, input) {
  const event = prepareControl(input);
  const bytes = await crypto.subtle.sign("Ed25519", privateKey, utf8.encode(message(event)));
  const signature = Array.from(new Uint8Array(bytes), n => n.toString(16).padStart(2, "0")).join("");
  return Object.freeze({ event, signature });
}

// Capture synchronously before resolving a trusted key. This checks shape
// and canonical order only. The caller must still verify the signature.
export function snapshotControl(signed) {
  const { event, signature } = fixed(signed, ["event", "signature"], true);
  check(typeof signature === "string" && /^[a-f0-9]{128}$/.test(signature));
  return Object.freeze({ event: command(event, true), signature });
}

export async function verifyControl(publicKey, signed) {
  try {
    const { event, signature } = snapshotControl(signed);
    const text = message(event);
    const bytes = Uint8Array.from(signature.match(/../g), pair => parseInt(pair, 16));
    if (!await crypto.subtle.verify("Ed25519", publicKey, bytes, utf8.encode(text))) return false;
    const current = snapshotControl(signed);
    return current.signature === signature && message(current.event) === text;
  } catch { return false; }
}
