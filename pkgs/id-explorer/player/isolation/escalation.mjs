// Private #32571 host boundary. The only guest input is a structured effect.
// The admission verifier, user policy, signer, UI and journal belong to the
// host. Do not expose these functions or the decision store to a guest.
import { issuePermission } from "./escalation-capability.mjs";
import { paymentKey, paymentOp, narrower } from "./currency-scope.mjs";
import { activeScope, keyOf, scopeText } from "./scopes.mjs";
import { checkRideAlong } from "./conditions.mjs";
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

export const TERMINAL_SCOPE_LABELS = Object.freeze({
  "terminal.sandboxed": "Sandboxed terminal (local app commands and view only)",
  "terminal.direct": "Direct Terminal access (chat, forums, notifications, settings, graph)",
});

function scopeKey(scope) {
  if (exact(scope, ["op", "currency"]) && paymentOp(scope.op) &&
      typeof scope.currency === "string" && /^[a-zA-Z0-9_.:-]{1,128}$/.test(scope.currency))
    return paymentKey(scope);
  if (exact(scope, ["op"]) && scope.op === "time.tick") return "time.tick";
  if (exact(scope, ["op"]) && scope.op === "terminal.sandboxed") return "terminal.sandboxed";
  if (exact(scope, ["op"]) && scope.op === "terminal.direct") return "terminal.direct";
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
  if (!exact(choice, ["action", "maxUses", "expires", "caps"]) ||
      !["once", "session", "standing"].includes(choice.action)) return null;
  const { action, maxUses = ask.maxUses, expires = ask.expires, caps } = choice;
  if (caps !== undefined && !narrower(ask.scope, caps)) return null;
  if (!positive(maxUses) || maxUses > ask.maxUses || !positive(expires) ||
      expires > ask.expires || expires <= now) return null;
  return Object.freeze({ scope: ask.scope, ...(caps && { caps: Object.freeze({ ...caps }) }),
    expires, maxUses: action === "once" ? 1 : maxUses,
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
  if (host.kept && event.grant?.lifetime === "standing") {
    signal.throwIfAborted();
    await host.kept.keep({ id, file, bytes }, event);
  }
  return id;
}

// Pass #32570 verifiedLaunch, signDecision and verifyDecision as trusted
// dependencies. The terminal callback returns only a grant, deny or pending.
export async function createEscalation(input, host) {
  const { actor, appKey, session, state, rideAlong, now = Date.now, maxRequests = 4,
    windowMs = 60_000, cooldownMs = 300_000, timeoutMs = 60_000 } = host;
  checkRideAlong(rideAlong, actor);
  if (!token(actor) || !token(session) || typeof appKey !== "string" || !/^[0-9a-f]{64}$/.test(appKey) ||
      ![maxRequests, windowMs, cooldownMs, timeoutMs].every(positive) || maxRequests > 256 || timeoutMs > 600_000)
    throw Error("escalation policy");
  const snapshot = { record: input.record, signature: new Uint8Array(input.signature) };
  const admission = await host.verifiedLaunch(snapshot, host);
  const recordId = digest(text.encode(snapshot.record));
  const expected = JSON.stringify(admission);
  const { app, publisher, buildSha256, priv } = admission;
  const initial = new Set(priv.askedFor.map(keyOf));
  const declared = new Map([...priv.askedFor, ...priv.canAskFor].map(scope => [keyOf(scope), scope]));
  const limits = Object.freeze(Object.fromEntries([...declared].map(([key, scope]) => [key, scopeText(scope, "request")])));
  function permitted(ask) {
    const scope = declared.get(ask.key);
    return host.grants?.has(ask.key) === true && (!scope || activeScope(scope, admission, host, now()));
  }
  const appId = JSON.stringify([actor, publisher, app]);
  const queue = host.requestLimits?.(publisher, app, maxRequests, windowMs);
  const entries = [], lifetime = new AbortController();
  const signal = AbortSignal.any([lifetime.signal, host.signal, host.releaseSignal].filter(Boolean));
  let running = false;

  async function current(ask) {
    signal.throwIfAborted();
    const fresh = await host.verifiedLaunch(snapshot, host);
    signal.throwIfAborted();
    if (JSON.stringify(fresh) !== expected || fresh.expires <= now() ||
        (ask && !permitted(ask))) throw Error("withdrawn");
  }

  function stillPermitted({ ask, share }) {
    if (!rideAlong) return true;
    const result = rideAlong.classify(ask, admission);
    return result === "share" || (!share && result === "separate");
  }

  async function decide(item, choice) {
    await current(item.ask);
    if (!stillPermitted(item)) return denied;
    const { ask, pair } = item, at = now();
    const grant = choice?.action === "standing" && host.allowStanding === false
      ? null : narrow(ask, choice, at, session);
    const permanent = choice?.action === "never";
    if (!grant) {
      item.cooldown = at + cooldownMs;
      state.denials.set(pair, permanent ? "never" : item.cooldown);
    }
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
    try {
      const decision = await issuePermission(event, host, declared.get(ask.key));
      id = await Promise.race([journal(host, decision, signal), aborted]);
    }
    finally { signal.removeEventListener("abort", cancel); }
    await current(ask);
    return grant && grant.expires > now() && stillPermitted(item) ? { status: "grant", capability: { id, ...grant } } : denied;
  }

  async function present(batch) {
    await current();
    if (batch.some(item => !stillPermitted(item) || !permitted(item.ask) ||
        item.ask.expires <= now())) return;
    // The declaration, user rules, rate and cooldown have already passed.
    // A remembered decision can only narrow this exact live ask.
    if (host.kept) {
      const visible = [];
      for (const item of batch) {
        try {
          const saved = await host.kept.recall(item.ask, recordId);
          if (!saved) visible.push(item);
          else item.result = saved;
        } catch { item.result = denied; }
      }
      if (!visible.length) return;
      batch = visible;
      await current();
      if (batch.some(item => !stillPermitted(item) || !permitted(item.ask) || item.ask.expires <= now())) return;
    }
    const model = Object.freeze({
      app, publisher, buildSha256, priv, limits, allowStanding: host.allowStanding !== false,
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
      // The fixed sheet expires as a unit, including when a later row expires first.
      const started = now();
      const deadline = Math.min(admission.expires, started + timeoutMs, ...model.requests.map(ask => ask.expires));
      if (deadline <= started) return;
      const decision = AbortSignal.any([signal, AbortSignal.timeout(deadline - started)]);
      const cancelled = new Promise(resolve => decision.addEventListener("abort", () => resolve(null), { once: true }));
      let choices;
      try { choices = await Promise.race([host.prompt(model, decision), cancelled]); }
      catch { choices = null; }
      // A suspended host may deliver the response before the timeout callback.
      const valid = !decision.aborted && now() < deadline &&
        Array.isArray(choices) && choices.length === batch.length;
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
          try {
            if (item.finish && !item.finish(now(), item.cooldown ?? 0)) item.result = denied;
          } catch { item.result = denied; }
          const expired = item.result?.capability && item.result.capability.expires <= now();
          item.resolve(signal.aborted || expired || admission.expires <= now() ||
            !permitted(item.ask) || !stillPermitted(item) ? denied : item.result ?? denied);
        }
      }
    }
    running = false;
  }

  function prepare(effect, at, charge) {
    let ask = parse(effect, at);
    if (!ask || signal.aborted || at >= admission.expires) return denied;
    const scopeLimit = declared.get(ask.key);
    const beyond = !scopeLimit ||
      (scopeLimit.maxUses !== undefined && ask.maxUses > scopeLimit.maxUses) ||
      (scopeLimit.expires !== undefined && ask.expires > scopeLimit.expires);
    // A larger request also exceeds the starting set. No-additional wins
    // before metadata lookup. Otherwise S6 requires an explicit warning.
    // A missing or invalid host binding remains a hard refusal.
    if (priv.noAdditional && (beyond || !initial.has(ask.key))) return denied;
    if (paymentOp(ask.scope.op)) {
      // Currency amounts and recipient identity always come from the
      // trusted host. An unbound unit has no library ceiling to delegate.
      if (!scopeLimit || typeof host.currency !== "function") return denied;
      ask = Object.freeze({ ...ask, scope: scopeLimit, expires: Math.min(ask.expires, scopeLimit.expires) });
    }
    if (!permitted(ask)) return denied;
    const pair = JSON.stringify([appId, ask.key]), blocked = state.denials.get(pair);
    if (blocked === "never" || at < blocked) return denied;
    if (state.waiting.has(pair)) return pending;
    const status = queue?.inspect([ask.key], at);
    if (status) return status === "pending" ? pending : denied;
    if (charge) {
      const history = recent(at);
      if (history.length >= maxRequests || entries.length >= maxRequests) return denied;
      state.rates.set(appId, [...history, at]);
    }
    const { scope, maxUses, expires } = ask;
    const query = Object.freeze({ scope, maxUses, expires });
    const user = rideAlong?.classify(query, admission);
    if (user === "block") return denied;
    const policy = host.classify ? host.classify(query, admission) : user ?? "separate";
    if (policy !== "share" && policy !== "separate") return denied;
    return { pair, share: policy === "share" && user !== "separate",
      ask: Object.freeze({ ...ask, warning: beyond ? warning : null }) };
  }

  function recent(at) {
    return (state.rates.get(appId) ?? []).filter(t => at - t < windowMs);
  }

  function enqueue(item) {
    if (item.status) return Promise.resolve(item);
    state.waiting.add(item.pair);
    return new Promise(resolve => {
      entries.push({ ...item, resolve });
      if (!running) {
        running = true;
        queueMicrotask(drain);
      }
    });
  }

  function reserve(items, at) {
    if (!queue) return;
    const { tickets, status } = queue.reserve(items.map(item => item.ask.key), at);
    if (status) return status === "pending" ? pending : denied;
    items.forEach((item, index) => { item.finish = tickets[index]; });
  }
  function request(effect) {
    try {
      const at = now(), item = prepare(effect, at, true);
      const refusal = !item.status && reserve([item], at);
      return refusal ? Promise.resolve(refusal) : enqueue(item);
    } catch { return Promise.resolve(denied); }
  }

  // Only a contiguous, jointly eligible prefix can be preflighted. A plan
  // has no side effects. Recheck it after the worker pays for every effect.
  function prefix(effects, at) {
    const group = [], seen = new Set();
    const room = maxRequests - Math.max(recent(at).length, entries.length);
    if (!rideAlong || room < 2) return group;
    for (const effect of effects) {
      if (group.length >= room) break;
      let item;
      try { item = prepare(effect, at, false); } catch { break; }
      if (!item.share || seen.has(item.pair)) break;
      try {
        if (queue?.inspect([...group.map(row => row.ask.key), item.ask.key], at)) break;
      } catch { break; }
      seen.add(item.pair);
      group.push(item);
    }
    return group;
  }
  function shareCount(effects) {
    return prefix(effects, now()).length;
  }
  function requestShared(effects) {
    const at = now(), group = prefix(effects, at);
    if (group.length < 2 || group.length !== effects.length) return Promise.resolve(effects.map(() => denied));
    try {
      const refusal = reserve(group, at);
      if (refusal) return Promise.resolve(effects.map(() => refusal));
    } catch { return Promise.resolve(effects.map(() => denied)); }
    state.rates.set(appId, [...recent(at), ...group.map(() => at)]);
    return Promise.all(group.map(enqueue));
  }
  return { request, shareCount, requestShared, close: () => lifetime.abort() };
}
