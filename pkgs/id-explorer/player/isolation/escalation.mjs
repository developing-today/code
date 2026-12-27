// Private #32571 host boundary. The only guest input is a structured effect.
// The admission verifier, user policy, signer, UI and journal belong to the
// host. Do not expose these functions or the decision store to a guest.
import { descriptor, digest } from "../../graph/pack.mjs";

const text = new TextEncoder();
const token = x => typeof x === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(x);
const positive = n => Number.isSafeInteger(n) && n > 0;
const exact = (o, fields) => o && Object.getPrototypeOf(o) === Object.prototype &&
  Object.keys(o).every(key => fields.includes(key));
const label = value => typeof value === "string" && value.length <= 512 &&
  !/[\p{Cc}\p{Cs}\p{Bidi_Control}\u2028\u2029]/u.test(value);
const denied = Object.freeze({ status: "deny" });
const pending = Object.freeze({ status: "pending" });
const warning = "This request exceeds the permissions the app declared at admission.";
const hex = bytes => Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("");

function scopeKey(scope) {
  if (exact(scope, ["op"]) && scope.op === "time.tick") return "time.tick";
  if (exact(scope, ["op", "ref"]) && scope.op === "graph.get" && typeof scope.ref === "string" &&
      /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(scope.ref)) return scope.ref;
  throw Error("unsupported capability");
}

// Reuse this private state across runs for a user. Supply persisted denials
// on startup. Both suppression and limits span build changes.
export function escalationState(denials = new Map()) {
  return { denials, rates: new Map(), waiting: new Set() };
}

function parse(effect, now) {
  if (!exact(effect, ["id", "cap", "args"]) || !token(effect.id) || effect.cap !== "permission.request" ||
      !exact(effect.args, ["scope", "expires", "maxUses", "reason", "context"])) return null;
  const { scope, expires, maxUses, reason = "", context = "" } = effect.args;
  if (!positive(expires) || expires <= now || expires > 8_640_000_000_000_000 ||
      !positive(maxUses) || !label(reason) || !label(context)) return null;
  const key = scopeKey(scope);
  return Object.freeze({ key, scope: Object.freeze({ ...scope }), expires, maxUses, reason, context });
}

function narrow(ask, choice, now, session) {
  if (!exact(choice, ["action", "maxUses", "expires"]) ||
      !["once", "session", "standing"].includes(choice.action)) return null;
  const { action, maxUses = ask.maxUses, expires = ask.expires } = choice;
  if (!positive(maxUses) || maxUses > ask.maxUses || !positive(expires) ||
      expires > ask.expires || expires <= now) return null;
  return Object.freeze({ scope: ask.scope, expires, maxUses: action === "once" ? 1 : maxUses,
    lifetime: action, session: action === "standing" ? null : session });
}

async function journal(host, event, signal) {
  signal.throwIfAborted();
  const expected = JSON.stringify(event);
  const proof = await host.signDecision(host.keys, event);
  if (proof.record !== expected || !(proof.signature instanceof Uint8Array) ||
      proof.signature.length !== 64 || !await host.verifyDecision(host.keys.publicKey, proof))
    throw Error("invalid decision");
  const bytes = text.encode(JSON.stringify({ record: proof.record, signature: hex(proof.signature) }));
  const file = { kind: "file", format: "record", label: event.schema, hash: digest(bytes), size: bytes.length, sources: [] };
  const id = descriptor(file);
  signal.throwIfAborted();
  if (await host.retain({ id, file, bytes }, signal) !== id) throw Error("decision not retained");
  return id;
}

// Pass #32570 verifiedLaunch, signDecision and verifyDecision as trusted
// dependencies. The terminal callback returns only a grant, deny or pending.
export async function createEscalation(input, host) {
  const { actor, appKey, session, state, now = Date.now, maxRequests = 4,
    windowMs = 60_000, cooldownMs = 300_000, timeoutMs = 60_000 } = host;
  if (!token(actor) || !token(session) || typeof appKey !== "string" || !/^[0-9a-f]{64}$/.test(appKey) ||
      ![maxRequests, windowMs, cooldownMs, timeoutMs].every(positive) || maxRequests > 256 || timeoutMs > 600_000)
    throw Error("escalation policy");
  const snapshot = { record: input.record, signature: new Uint8Array(input.signature) };
  const admission = await host.verifiedLaunch(snapshot, host);
  const recordId = digest(text.encode(snapshot.record));
  const expected = JSON.stringify(admission);
  const { app, publisher, buildSha256, priv } = admission;
  const initial = new Set(priv.askedFor.map(scopeKey)), later = new Set(priv.canAskFor.map(scopeKey));
  const appId = JSON.stringify([actor, publisher, app]);
  const entries = [], lifetime = new AbortController();
  const signal = AbortSignal.any([lifetime.signal, host.signal, host.releaseSignal].filter(Boolean));
  let running = false;

  async function current(ask) {
    signal.throwIfAborted();
    const fresh = await host.verifiedLaunch(snapshot, host);
    signal.throwIfAborted();
    if (JSON.stringify(fresh) !== expected || fresh.expires <= now() ||
        (ask && host.grants?.has(ask.key) !== true)) throw Error("withdrawn");
  }

  async function decide(item, choice) {
    await current(item.ask);
    const { ask, pair } = item, at = now();
    const grant = choice?.action === "standing" && host.allowStanding === false
      ? null : narrow(ask, choice, at, session);
    const permanent = choice?.action === "never";
    if (!grant) state.denials.set(pair, permanent ? "never" : at + cooldownMs);
    const event = {
      schema: "id.privilege.escalation/v1", actor, appKey, app, publisher, buildSha256, admission: recordId,
      session, at, nonce: crypto.randomUUID(), scope: ask.scope,
      requested: { expires: ask.expires, maxUses: ask.maxUses },
      outOfCeiling: !!ask.warning, decision: grant ? "grant" : permanent ? "never" : "deny", grant,
    };
    let cancel;
    const aborted = new Promise((_, reject) => {
      cancel = () => reject(Error("withdrawn"));
      signal.addEventListener("abort", cancel, { once: true });
    });
    let id;
    try { id = await Promise.race([journal(host, event, signal), aborted]); }
    finally { signal.removeEventListener("abort", cancel); }
    await current(ask);
    return grant && grant.expires > now() ? { status: "grant", capability: { id, ...grant } } : denied;
  }

  async function present(batch) {
    await current();
    const model = Object.freeze({
      app, publisher, buildSha256, priv, allowStanding: host.allowStanding !== false,
      requests: Object.freeze(batch.map(item => item.ask)),
    });
    const resume = host.pause();
    if (typeof resume !== "function") throw Error("host must pause execution");
    // Release the host even when its storage adapter stalls. The run
    // watchdog can revoke the entire channel at any point during signing.
    let paused = true;
    function release() {
      if (!paused) return;
      paused = false;
      signal.removeEventListener("abort", release);
      resume();
    }
    signal.addEventListener("abort", release, { once: true });
    try {
      signal.throwIfAborted();
      const remaining = admission.expires - now();
      if (remaining <= 0) return;
      const decision = AbortSignal.any([signal, AbortSignal.timeout(Math.min(remaining, timeoutMs))]);
      const cancelled = new Promise(resolve => decision.addEventListener("abort", () => resolve(null), { once: true }));
      let choices;
      try { choices = await Promise.race([host.prompt(model, decision), cancelled]); }
      catch { choices = null; }
      const valid = !decision.aborted && Array.isArray(choices) && choices.length === batch.length;
      for (const [index, item] of batch.entries()) {
        try { item.result = await decide(item, valid ? choices[index] : null); }
        catch { item.result = denied; }
      }
    } finally { release(); }
  }

  async function drain() {
    while (entries.length) {
      const batch = [entries.shift()];
      // Coalesce only adjacent requests the user explicitly allows to share
      // a decision. Never add a row after showing the host's fixed prompt.
      while (batch[0].share && entries[0]?.share) batch.push(entries.shift());
      try { await present(batch); }
      catch { for (const item of batch) item.result = denied; }
      finally {
        for (const item of batch) {
          state.waiting.delete(item.pair);
          const expired = item.result?.capability && item.result.capability.expires <= now();
          item.resolve(signal.aborted || expired || admission.expires <= now() ||
            host.grants?.has(item.ask.key) !== true ? denied : item.result ?? denied);
        }
      }
    }
    running = false;
  }

  function request(effect) {
    try {
      const at = now(), ask = parse(effect, at);
      if (!ask || signal.aborted || at >= admission.expires) return Promise.resolve(denied);
      const starting = initial.has(ask.key);
      // The signed no-additional marker precedes even the user's own policy.
      if (priv.noAdditional && !starting) return Promise.resolve(denied);
      if (host.grants?.has(ask.key) !== true) return Promise.resolve(denied);
      const pair = JSON.stringify([appId, ask.key]), blocked = state.denials.get(pair);
      if (blocked === "never" || at < blocked) return Promise.resolve(denied);
      if (state.waiting.has(pair)) return Promise.resolve(pending);
      const recent = (state.rates.get(appId) ?? []).filter(t => at - t < windowMs);
      if (recent.length >= maxRequests || entries.length >= maxRequests) return Promise.resolve(denied);
      state.rates.set(appId, [...recent, at]);
      const { scope, maxUses, expires } = ask;
      const policy = host.classify ? host.classify({ scope, maxUses, expires }, admission) : "separate";
      if (policy !== "share" && policy !== "separate") return Promise.resolve(denied);
      state.waiting.add(pair);
      return new Promise(resolve => {
        entries.push({ pair, resolve, share: policy === "share",
          ask: Object.freeze({ ...ask, warning: starting || later.has(ask.key) ? null : warning }) });
        if (!running) {
          running = true;
          queueMicrotask(drain);
        }
      });
    } catch { return Promise.resolve(denied); }
  }
  return { request, close: () => lifetime.abort() };
}
