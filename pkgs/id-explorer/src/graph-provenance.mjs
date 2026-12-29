// Private host boundary. No request fields supply an actor, trust policy,
// signing key, scope or storage binding. A receipt attests one observation.
// It is neither a namespace grant nor a promise of present availability.
import { descriptor, digest } from "../graph/pack.mjs";
import { graphId, natural } from "../graph/read-pull.mjs";
import { verifiedTree, verifyTree } from "./closure-tree.mjs";
import { TakedownPolicy } from "./takedown-policy.mjs";

const utf8 = new TextEncoder();
const decode = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const encode = value => utf8.encode(JSON.stringify(value));
const schema = "id.graph.observed/v1";
const maxReceipt = 4096;
const maxHistory = 64;
const withheld = () => ({ status: "withheld" });

function check(value) {
  if (!value) throw Error("invalid-graph-evidence");
}

function canonical({ operation, actor, grant, scope, object, hash, at, previous }) {
  check(["upload", "pull", "hold", "serve"].includes(operation) &&
    typeof actor === "string" && /^[a-zA-Z0-9._:-]{1,160}$/.test(actor) &&
    [grant, scope, object, hash].every(graphId) && natural(at) && at > 0 &&
    Array.isArray(previous) && previous.length <= 8 &&
    previous.every((id, i) => graphId(id) && (!i || previous[i - 1] < id)));
  return { schema, operation, actor, grant, scope, object, hash, at, previous: [...previous] };
}

export function checkedGraphFile(id, item, limit) {
  const file = structuredClone(item?.file);
  check(graphId(id) && natural(limit) && file?.kind === "file" && descriptor(file) === id &&
    item.bytes instanceof Uint8Array && item.bytes.length === file.size && file.size <= limit);
  const bytes = new Uint8Array(item.bytes);
  check(digest(bytes) === file.hash);
  return { id, file, bytes };
}

function packet(bytes, id) {
  check(bytes instanceof Uint8Array && bytes.length <= maxReceipt && digest(bytes) === id);
  const value = JSON.parse(decode.decode(bytes));
  const record = canonical(value.record);
  const { signature } = value;
  check(typeof signature === "string" && /^[0-9a-f]{128}$/.test(signature) &&
    digest(encode({ record, signature })) === id);
  Object.freeze(record.previous);
  return { record: Object.freeze(record), signature: Uint8Array.from(signature.match(/../g), n => parseInt(n, 16)) };
}

async function verified(bytes, id, subject, policy) {
  const { record, signature } = packet(bytes, id);
  check(record.object === subject.object && record.hash === subject.hash && record.scope === subject.scope &&
    record.at <= Date.now());
  // The trusted projection selects a stable key for this actor, operation,
  // delegation, object, scope and observation time, including revocations.
  const key = policy.trust(record);
  check(key && await crypto.subtle.verify("Ed25519", key, signature, encode(record)));
  const current = () => policy.trust(record) === key;
  check(current());
  return { record, current };
}

// Call only on a completed host action. Do not expose to the guest. An
// uploader signs its own upload. A server can only sign its own operation.
export async function observeGraphFile(item, operation, previous, signer, policy) {
  const object = item.id;
  let exact;
  if (item.chunks) {
    const checkAccess = () => check(policy.observe?.(object, operation) === true);
    exact = await verifyTree(object, item, policy.maxBytes, checkAccess);
    checkAccess();
  } else if (verifiedTree(item.streamed, object)) {
    check(descriptor(item.file) === object && item.file.size <= policy.maxBytes);
    exact = item;
  } else exact = checkedGraphFile(object, item, policy.maxBytes);
  const { hash } = exact.file;
  const { actor, grant, scope, key } = signer;
  check(Array.isArray(previous) && previous.length <= 8);
  const record = canonical({ operation, actor, grant, scope, object, hash, at: Date.now(),
    previous: [...previous].sort() });
  Object.freeze(record.previous);
  Object.freeze(record);
  check(policy.trust(record));
  const signed = new Uint8Array(await crypto.subtle.sign("Ed25519", key, encode(record)));
  const signature = Array.from(signed, n => n.toString(16).padStart(2, "0")).join("");
  const bytes = encode({ record, signature });
  const id = digest(bytes);
  await verified(bytes, id, record, policy);
  return { id, bytes };
}

// The storage key includes the policy partition. Conditional writes are
// always followed by a verified read, including races and retries.
export function observationStore(bucket, scope) {
  check(graphId(scope));
  const prefix = "id-private/observations/v1/" + scope.slice(-64) + "/";
  async function load(id) {
    check(graphId(id));
    const row = await bucket.get(prefix + id.slice(-64));
    if (row === null) return null;
    check(natural(row.size) && row.size <= maxReceipt);
    const bytes = new Uint8Array(await row.arrayBuffer());
    check(bytes.length === row.size);
    return bytes;
  }
  return Object.freeze({ scope, load, async retain({ id, bytes }, subject, policy) {
    check(graphId(id) && subject.scope === scope && bytes instanceof Uint8Array && bytes.length <= maxReceipt);
    const copy = new Uint8Array(bytes);
    const { record, current } = await verified(copy, id, subject, policy);
    check(policy.retain(record) === true && current());
    await bucket.put(prefix + id.slice(-64), copy, { onlyIf: { etagDoesNotMatch: "*" } });
    const saved = await load(id);
    check(saved && digest(saved) === id && current() && policy.retain(record) === true);
    return id;
  } });
}

// Private authorized audit. Missing links, invalid packets and unavailable
// stores are distinct. Never export a raw graph edge to a denied reader.
// Return the immutable commitment instead of copying signatures or keys.
export async function reviewObservations({ object, hash, scope }, roots, store, policy) {
  const subject = Object.freeze({ object, hash, scope });
  check([object, hash, scope].every(graphId) && scope === store.scope &&
    Array.isArray(roots) && roots.length <= maxHistory && roots.every(graphId));
  const visible = id => policy.visible(subject, id) === true;
  if (!visible(null)) return withheld();
  if (!roots.length) return { status: "unsigned" };
  const pending = new Set(roots);
  const rows = new Map();
  for (const id of pending) {
    if (!visible(id)) return withheld();
    let bytes;
    try { bytes = await store.load(id); }
    catch { rows.set(id, { status: "unavailable" }); continue; }
    if (bytes === null) { rows.set(id, { status: "missing" }); continue; }
    try {
      const note = await verified(bytes, id, subject, policy);
      rows.set(id, { status: "verified", ...note });
      for (const parent of note.record.previous) pending.add(parent);
    } catch { rows.set(id, { status: "broken" }); }
    if (pending.size > maxHistory) return { status: "budget" };
  }
  if (!visible(null)) return withheld();
  const observations = [];
  for (const [id, row] of rows) {
    if (!visible(id)) return withheld();
    let { status, record } = row;
    if (record && (!row.current() || record.previous.some(parent => rows.get(parent).record?.at > record.at)))
      status = "broken";
    observations.push(status === "verified" ? { id, status, ...record } : { id, status });
  }
  const status = ["broken", "unavailable", "missing"].find(s => observations.some(o => o.status === s));
  // Overlay current local decisions only after authentication of every
  // edge. Neither a missing link nor a caller's claimed hash is authority.
  if (!visible(null) || ![...rows.keys()].every(visible)) return withheld();
  if (status || policy.takedowns === undefined)
    return { ...subject, status: status ?? "verified", observations };
  check(policy.takedowns instanceof TakedownPolicy);
  const takedowns = policy.takedowns.provenance({ target: object, hash });
  return { ...subject, status: "verified", observations, ...(takedowns.length ? { takedowns } : {}) };
}
