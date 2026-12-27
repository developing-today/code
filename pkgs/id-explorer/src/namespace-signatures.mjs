// Actor signatures for #32492. The catalog independently pins the signer,
// checks ownership or live grant lineage and issues its own server receipt.
import { splitName, versionRank } from "./graph-names.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { namespaceArea } from "./meadowcap.mjs";
import { stableId } from "./namespace-registry.mjs";

const schema = "id.namespace.action/v1";
const utf8 = new TextEncoder();
const base = ["schema", "namespace", "owner", "era", "actor", "grant", "at", "nonce", "operation"];
const fields = new Map([
  ["grant", [...base, "area"]],
  ["revoke", [...base, "target"]],
  ["publish", [...base, "path", "version", "target"]],
]);
const graphId = value => typeof value === "string" && stableId.test(value);
const principal = value => validPersonID(value) ||
  (typeof value === "string" && value.startsWith("group:") && graphId(value.slice(6)));
const uuid = /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/;

function check(ok) {
  if (!ok) throw Object.assign(new Error("Invalid signed namespace action"), { code: "action" });
}

// Only signing can reorder fields and supply scope defaults. Never invoke
// a claimant's accessor or JSON hook while producing the signed bytes.
function snapshot(input, expected, canonical) {
  check(input && typeof input === "object" && [Object.prototype, null].includes(Object.getPrototypeOf(input)));
  const keys = Reflect.ownKeys(input);
  check(keys.length === expected.length);
  const copy = {};
  for (const [i, key] of expected.entries()) {
    const field = Object.getOwnPropertyDescriptor(input, key);
    check((!canonical || keys[i] === key) && field?.enumerable &&
      Object.hasOwn(field, "value") && field.value !== undefined);
    copy[key] = field.value;
  }
  return copy;
}

function action(input, canonical) {
  check(input && typeof input === "object");
  const operation = Object.getOwnPropertyDescriptor(input, "operation")?.value;
  check(fields.has(operation));
  const event = snapshot(input, fields.get(operation), canonical);
  check(event.operation === operation && event.schema === schema && graphId(event.namespace) &&
    principal(event.owner) && graphId(event.era) && validPersonID(event.actor) &&
    (event.grant === null || graphId(event.grant)) && Number.isSafeInteger(event.at) &&
    event.at >= 0 && !Object.is(event.at, -0) && typeof event.nonce === "string" && uuid.test(event.nonce));
  if (operation === "grant") {
    const area = namespaceArea(event.area);
    check(area.namespace === event.namespace);
    if (canonical) {
      const keys = Object.keys(area), stored = snapshot(event.area, keys, true);
      check(keys.every(key => Object.is(stored[key], area[key])));
    }
    event.area = area;
  } else {
    check(graphId(event.target));
    if (operation === "publish") {
      check(typeof event.path === "string" && splitName(event.namespace + "/" + event.path)?.path === event.path &&
        versionRank(event.version) !== null);
    }
  }
  return Object.freeze(event);
}

const message = event => schema + "\n" + JSON.stringify(event);

export async function signNamespaceAction(privateKey, input) {
  const event = action(input, false);
  const data = await crypto.subtle.sign("Ed25519", privateKey, utf8.encode(message(event)));
  const signature = Array.from(new Uint8Array(data), n => n.toString(16).padStart(2, "0")).join("");
  return Object.freeze({ event, signature });
}

// Capture before resolving the trusted actor key. This only checks shape.
// The resulting immutable snapshot still requires signature verification.
export function snapshotNamespaceAction(signed) {
  const { event, signature } = snapshot(signed, ["event", "signature"], true);
  check(typeof signature === "string" && /^[0-9a-f]{128}$/.test(signature));
  return Object.freeze({ event: action(event, true), signature });
}

export async function verifyNamespaceAction(publicKey, signed) {
  try {
    const { event, signature } = snapshotNamespaceAction(signed);
    const text = message(event);
    const bytes = Uint8Array.from(signature.match(/../g), pair => parseInt(pair, 16));
    if (!await crypto.subtle.verify("Ed25519", publicKey, bytes, utf8.encode(text))) return false;
    // A decoded wire envelope can be mutable while WebCrypto is running.
    const current = snapshotNamespaceAction(signed);
    return message(current.event) === text && current.signature === signature;
  } catch { return false; }
}
