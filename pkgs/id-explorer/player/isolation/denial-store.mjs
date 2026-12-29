// Private wallet adapter (#32571, #32793). An authenticated decision can
// suppress a future prompt. Nothing loaded here can authorize an effect.
import { descriptor, digest } from "../../graph/pack.mjs";
import { paymentOp, paymentScope } from "./currency-scope.mjs";
import { keyOf } from "./scopes.mjs";
import { verifyPermission } from "./escalation-capability.mjs";
import { escalationState } from "./escalation.mjs";
import { verifyDecision } from "./launch.mjs";

const schema = "id.privilege.escalation/v1";
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const token = value => typeof value === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(value);
const hex = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const ref = value => typeof value === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value);
const positive = value => Number.isSafeInteger(value) && value > 0;
const exact = (obj, keys) => obj && Object.getPrototypeOf(obj) === Object.prototype &&
  Object.keys(obj).length === keys.length && keys.every(key => Object.hasOwn(obj, key));
function check(value) {
  if (!value) throw Error("denial-unavailable");
}

function scopeKey(scope) {
  if (paymentOp(scope?.op)) return keyOf(paymentScope(scope));
  if (exact(scope, ["op"]) && scope.op === "time.tick") return scope.op;
  check(exact(scope, ["op", "ref"]) && scope.op === "graph.get" && ref(scope.ref));
  return scope.ref;
}

// Rebuild the exact descriptor and verify a private copy of the signed
// bytes. Reject additional fields, including app-supplied free text.
export async function readEscalation(item, publicKey) {
  check(item?.bytes instanceof Uint8Array && item.bytes.length > 0 && item.bytes.length <= 4096);
  const bytes = new Uint8Array(item.bytes);
  const file = { kind: "file", format: "record", label: schema, hash: digest(bytes), size: bytes.length, sources: [] };
  const id = descriptor(file);
  check(item.id === id && descriptor(item.file) === id);
  const raw = utf8.decode(bytes);
  const { record, signature } = JSON.parse(raw);
  check(typeof record === "string" && typeof signature === "string" && /^[0-9a-f]{128}$/.test(signature) &&
    JSON.stringify({ record, signature }) === raw);
  const proof = { record, signature: Uint8Array.from(signature.match(/../g), pair => parseInt(pair, 16)) };
  check(await verifyDecision(publicKey, proof));
  const event = JSON.parse(record);
  const delegated = Object.hasOwn(event, "delegation");
  check(exact(event, [...(delegated ? ["delegation"] : []), "schema", "actor", "appKey", "app", "publisher", "buildSha256", "admission",
    "session", "at", "nonce", "scope", "requested", "outOfCeiling", "decision", "grant"]) &&
    record === JSON.stringify(event) && event.schema === schema && hex(event.appKey) && hex(event.buildSha256) &&
    ref(event.admission) && token(event.session) && positive(event.at) && typeof event.nonce === "string" &&
    /^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(event.nonce) &&
    typeof event.outOfCeiling === "boolean" && exact(event.requested, ["expires", "maxUses"]) &&
    positive(event.requested.expires) && positive(event.requested.maxUses) &&
    (event.decision === "grant" ? !!event.grant :
      (event.decision === "never" || event.decision === "deny") && event.grant === null));
  if (delegated) await verifyPermission(event, publicKey);
  return { item: { id, file, bytes }, event, key: scopeKey(event.scope) };
}

// createEscalation records a cooldown after a suppressed prompt. Never let
// that temporary state replace an authenticated permanent refusal.
class Denials extends Map {
  set(key, value) {
    return this.get(key) === "never" ? this : super.set(key, value);
  }
}

export function denialJournal({ actor, publicKey, signal, store = browserDenialStore(), report }) {
  check(token(actor) && publicKey?.type === "public" && publicKey.algorithm?.name === "Ed25519" &&
    signal instanceof AbortSignal && !signal.aborted);
  const state = escalationState(new Denials());
  signal.addEventListener("abort", () => {
    state.denials.clear();
    state.waiting.clear();
    state.rates.clear();
  }, { once: true });

  function release(publisher, app) {
    check(!signal.aborted && token(publisher) && token(app));
    const identity = JSON.stringify([actor, publisher, app]);
    const pair = key => JSON.stringify([identity, key]);
    const ours = event => event.actor === actor && event.publisher === publisher && event.app === app;
    function failed(live) {
      if (!live.aborted) {
        try { Promise.resolve(report?.("denial-unavailable")).catch(() => {}); } catch {}
      }
      throw Error("denial-unavailable");
    }

    async function suppressed(key, live) {
      live.throwIfAborted();
      const name = pair(key);
      if (state.denials.get(name) === "never") return true;
      const saved = await store.read(name, live);
      live.throwIfAborted();
      if (saved === null) return state.denials.get(name) === "never";
      const decision = await readEscalation(saved, publicKey);
      // Suppression spans builds, app key rotation and new run sessions.
      check(ours(decision.event) && decision.key === key && decision.event.decision === "never");
      live.throwIfAborted();
      state.denials.set(name, "never");
      return true;
    }
    return { suppressed, failed, ours, pair };
  }

  // Bind trusted publisher and app identities before composing host.escalation.
  // The host's original private writer remains responsible for fresh grants
  // and ordinary denials. It cannot supply decisions for restoration.
  function bind({ publisher, app, appKey, prompt, retain }) {
    check(hex(appKey) && typeof prompt === "function" && typeof retain === "function");
    const { suppressed, failed, ours, pair } = release(publisher, app);

    async function present(model, run) {
      const live = AbortSignal.any([signal, run]);
      const visible = [];
      try {
        check(model.publisher === publisher && model.app === app);
        for (const ask of model.requests) {
          const key = scopeKey(ask.scope);
          check(key === ask.key);
          if (!await suppressed(key, live)) visible.push(ask);
        }
      } catch { return failed(live); }
      if (live.aborted || !visible.length) return null;
      const answers = await prompt(Object.freeze({ ...model, requests: Object.freeze(visible) }), live);
      if (live.aborted || !Array.isArray(answers) || answers.length !== visible.length) return null;
      const selected = new Map(visible.map((ask, index) => [ask, answers[index]]));
      return model.requests.map(ask => selected.get(ask) ?? null);
    }

    async function record(input, run) {
      const live = AbortSignal.any([signal, run]);
      try {
        live.throwIfAborted();
        const { item, event, key } = await readEscalation(input, publicKey);
        check(ours(event) && event.appKey === appKey);
        live.throwIfAborted();
        if (event.decision === "never") {
          const name = pair(key);
          state.denials.set(name, "never");
          check(await store.append(name, item, live) === item.id);
        } else {
          // A different tab can choose never while the prompt is up or
          // while our existing private journal is committing a decision.
          if (event.decision === "grant" && await suppressed(key, live)) return null;
          check(await retain(item, live) === item.id);
          if (event.decision === "grant" && await suppressed(key, live)) return null;
        }
        live.throwIfAborted();
        return item.id;
      } catch { return failed(live); }
    }
    return Object.freeze({ state, appKey, prompt: present, retain: record });
  }

  // A future build can move an exact ask from mid-run into the launch set.
  // A verified admission supplies the identity and scopes, never the guest.
  async function launchBlocks({ publisher, app, priv }, run) {
    const live = AbortSignal.any([signal, run]);
    const { suppressed, failed } = release(publisher, app);
    const blocked = new Set();
    try {
      for (const scope of priv.askedFor) {
        const key = keyOf(scope);
        if (await suppressed(key, live)) blocked.add(key);
      }
      live.throwIfAborted();
      return blocked;
    } catch { return failed(live); }
  }
  const blocked = (publisher, app, key, run) =>
    release(publisher, app).suppressed(key, AbortSignal.any([signal, run]));
  return Object.freeze(Object.assign(bind, { launchBlocks, blocked }));
}

// One append-only key per signed receipt. An indexed lookup takes just one
// verified witness, even when two tabs chose never for the same pair.
function browserDenialStore() {
  function access(pair, signal, item) {
    return new Promise((resolve, reject) => {
      signal.throwIfAborted();
      const request = indexedDB.open("id.host.escalation-denials", 1);
      const fail = () => reject(Error("denial-unavailable"));
      let blocked = false;
      request.onerror = fail;
      request.onblocked = () => { blocked = true; fail(); };
      request.onupgradeneeded = () => request.result.createObjectStore("receipts");
      request.onsuccess = () => {
        const db = request.result;
        try {
          if (blocked || signal.aborted) return fail();
          const tx = db.transaction("receipts", item ? "readwrite" : "readonly", { durability: "strict" });
          const abort = () => { try { tx.abort(); } catch { /* Already committed. */ } };
          const clear = () => signal.removeEventListener("abort", abort);
          signal.addEventListener("abort", abort, { once: true });
          tx.onabort = () => { clear(); fail(); };
          const rows = tx.objectStore("receipts");
          const op = item ? rows.add(item, [pair, item.id]) :
            rows.openCursor(IDBKeyRange.bound([pair], [pair, []]));
          tx.oncomplete = () => {
            clear();
            if (item) return resolve(item.id);
            if (!op.result) return resolve(null);
            const { key, value } = op.result;
            if (!value || value.id !== key[1]) return fail();
            resolve(value);
          };
        } catch { fail(); }
        finally { db.close(); }
      };
    });
  }
  return { read: access, append: (pair, item, signal) => access(pair, signal, item) };
}
