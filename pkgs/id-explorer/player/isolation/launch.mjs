// Internal launch boundary (#32438, #32570). One instance per authenticated
// wallet and trusted origin. A decision narrows the existing host ceiling.
// These signed receipts are evidence, never bearer credentials.
import { check } from "./instrument.mjs";
import { checkRideAlong } from "./conditions.mjs";
import { admit, defaultBudget, runIsolated } from "./sandbox.mjs";
import { permissionChannel } from "./permission-channel.mjs";

const policies = new WeakSet();
export const isLaunchPolicy = value => policies.has(value);

const utf8 = new TextEncoder();
const DAY = 86_400_000;
export const DEFAULT_WINDOW_MS = 30 * DAY;
const keyOf = scope => scope.op === "graph.get" ? scope.ref : scope.op;
const signed = record => utf8.encode("id.host.privilege/v1\n" + record);
const hex = bytes => Array.from(new Uint8Array(bytes), b => b.toString(16).padStart(2, "0")).join("");
const sha = async bytes => hex(await crypto.subtle.digest("SHA-256", bytes));
const identity = (publisher, app) => JSON.stringify([publisher, app]);
const validTime = value => Number.isSafeInteger(value) && value > 0;

export async function signDecision(keys, event) {
  const record = JSON.stringify(event);
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey, signed(record)));
  const receipt = { record, signature };
  check(await verifyDecision(keys.publicKey, receipt), "signer");
  return receipt;
}

export async function verifyDecision(publicKey, receipt) {
  try {
    return typeof receipt.record === "string" && receipt.signature instanceof Uint8Array &&
      receipt.signature.length === 64 &&
      await crypto.subtle.verify("Ed25519", publicKey, receipt.signature, signed(receipt.record));
  } catch { return false; }
}

function proof(input) {
  const { record, signature } = input;
  check(signature instanceof Uint8Array && signature.length === 64, "admission");
  return { record, signature: new Uint8Array(signature) };
}

function combined(host, extra) {
  return AbortSignal.any([host.signal, host.releaseSignal, extra].filter(Boolean));
}

async function guarded(signal, call) {
  check(!signal.aborted, "revoked");
  let stop;
  const withdrawal = new Promise((_, reject) => {
    stop = () => reject(Error("revoked"));
    signal.addEventListener("abort", stop, { once: true });
  });
  try {
    const result = await Promise.race([call(), withdrawal]);
    check(!signal.aborted, "revoked");
    return result;
  } finally { signal.removeEventListener("abort", stop); }
}

// Verify the signed record before using its identity or scopes. Callers
// bind this identity to the actual bytes (open) or an admitted running guest.
export async function verifiedLaunch(input, host) {
  const snapshot = proof(input);
  const timeout = new AbortController();
  const timer = setTimeout(() => timeout.abort(), defaultBudget.timeMs);
  try {
    const signal = combined(host, timeout.signal);
    await guarded(signal, () => admit(snapshot, host, signal));
    const { app, publisher, buildSha256, expires, priv, libraries } = JSON.parse(snapshot.record);
    const scopes = new Set();
    for (const zone of [priv.askedFor, priv.canAskFor]) {
      for (const scope of zone) {
        const key = keyOf(scope);
        check(!scopes.has(key), "duplicate-scope");
        scopes.add(key);
        Object.freeze(scope);
      }
      Object.freeze(zone);
    }
    const pinned = libraries.map(({ id, sha256 }) => Object.freeze({ id, sha256 }));
    return Object.freeze({ app, publisher, buildSha256, expires,
      priv: Object.freeze(priv), libraries: Object.freeze(pinned) });
  } finally { clearTimeout(timer); }
}

function declaration(claim, host, blocked) {
  const { askedFor, canAskFor, noAdditional } = claim.priv;
  const asked = askedFor.map(keyOf).sort();
  return {
    asked, eligible: asked.filter(key => !blocked.has(key) && host.grants?.has(key) === true),
    later: canAskFor.map(keyOf).sort(), noAdditional,
    libraries: claim.libraries.map(item => item.id + "@" + item.sha256).sort(),
  };
}

function model(claim, declared, prior, reason, windowMs, explanation) {
  const previous = prior?.selected ?? [];
  const { eligible, libraries } = declared;
  return Object.freeze({
    app: claim.app, publisher: claim.publisher, buildSha256: claim.buildSha256, reason, windowMs,
    added: Object.freeze(eligible.filter(key => !previous.includes(key))),
    removed: Object.freeze(previous.filter(key => !eligible.includes(key))),
    retained: Object.freeze(previous.filter(key => eligible.includes(key))),
    libraries: Object.freeze([...libraries]), noAdditional: declared.noAdditional,
    laterCount: declared.noAdditional ? 0 : declared.later.length,
    explanation: typeof explanation === "string" ? explanation.slice(0, 512) : "",
  });
}

function selection(answer, declared, at, windowMs) {
  const { selected = [], duration = "default" } = answer ?? {};
  check(Array.isArray(selected) && selected.length <= declared.eligible.length &&
    new Set(selected).size === selected.length && selected.every(key => declared.eligible.includes(key)),
  "outside-request");
  const period = duration === "default" || duration === "once" ? windowMs : duration;
  const expires = period === "until-revoked" ? null : at + period;
  check(period === "until-revoked" || (validTime(period) && validTime(expires)), "grant-expiry");
  return { selected: [...selected].sort(), expires, once: duration === "once" };
}

/**
 * append must durably accept the signed decision before a guest starts.
 * Discarding this wallet session discards standing authority (fail closed).
 * The host supplies grants as a ceiling, never an app-supplied permission.
 */
export function createLaunchPolicy({ user, keys, prompt, append, rideAlong, launchBlocks,
  now = Date.now, windowMs = DEFAULT_WINDOW_MS }) {
  checkRideAlong(rideAlong, user);
  check(launchBlocks === undefined || typeof launchBlocks === "function", "launch-policy");
  check(typeof user === "string" && user.length > 0 && user.length <= 128 && validTime(windowMs) &&
    typeof prompt === "function" && typeof append === "function", "launch-policy");
  const standing = new Map(), active = new Map();
  const listeners = new Set();
  function subscribe(listener) {
    check(typeof listener === "function", "launch-listener");
    listeners.add(listener);
    return () => listeners.delete(listener);
  }
  function notifyGrants() {
    // An observer receives an invalidation only. A broken or detached
    // display cannot participate in signing or enforcement.
    for (const listener of listeners) queueMicrotask(() => {
      if (!listeners.has(listener)) return;
      try { Promise.resolve(listener()).catch(() => {}); } catch {}
    });
  }
  const live = (grant, at) => grant.expires === null || at < grant.expires;
  const recent = (grant, at) => !grant.once && live(grant, at) && grant.lastUsed !== null &&
    at >= grant.lastUsed && at - grant.lastUsed < windowMs;

  async function record(grant, decision, at) {
    const { app, publisher, buildSha256, admission, declared, selected, once, expires } = grant;
    const receipt = await signDecision(keys, {
      schema: "id.roc.launch-decision/v1", user, publisher, app, buildSha256, admission,
      declared, selected, once, expires, decision, at, previous: grant.id ?? null,
    });
    const id = await sha(utf8.encode(receipt.record));
    check(await append(receipt) === true, "decision-storage");
    return id;
  }

  async function open(input, host) {
    const snapshot = proof(input);
    const claim = await verifiedLaunch(snapshot, host);
    const { app, publisher, buildSha256 } = claim;
    const id = identity(publisher, app);
    check(!active.has(id), "launch-pending");
    const lease = new AbortController();
    const signal = combined(host, lease.signal);
    active.set(id, lease);
    let timer;
    try {
      const raw = input.bytes;
      check(raw instanceof Uint8Array && raw.length > 0 &&
        raw.length <= Math.min(host.budget?.moduleBytes ?? defaultBudget.moduleBytes, 24 << 20), "size");
      const bytes = new Uint8Array(raw);
      check(await sha(bytes) === buildSha256, "artifact");
      // Permanent refusals belong to the wallet, independent of which
      // admission zone a later build chooses. Never restore positive grants.
      async function refusals() {
        if (!launchBlocks || !claim.priv.askedFor.length) return new Set();
        const live = AbortSignal.any([signal, AbortSignal.timeout(defaultBudget.timeMs)]);
        try {
          const result = await guarded(live, () => launchBlocks(claim, live));
          check(result instanceof Set, "capability");
          return result;
        } catch { check(false, signal.aborted ? "revoked" : "capability"); }
      }
      const blocked = await refusals();
      const declared = declaration(claim, host, blocked);
      const unchanged = denied => JSON.stringify(declaration(claim, host, denied)) === JSON.stringify(declared);
      const prior = standing.get(id);
      let grant = prior, previous = prior?.id;
      if (grant?.selected.some(key => blocked.has(key))) {
        standing.delete(id);
        notifyGrants();
        previous = await record(grant, "revoke", now());
        check(!signal.aborted, "revoked");
        grant = undefined;
      }
      const changed = !grant || JSON.stringify(grant.declared) !== JSON.stringify(declared);
      const silent = !changed && recent(grant, now());
      if (!silent && (grant || declared.eligible.length || declared.libraries.length)) {
        const reason = !prior ? "first" : changed ? "changed" : "stale";
        const display = model(claim, declared, prior, reason, windowMs, JSON.parse(snapshot.record).explanation);
        const remaining = claim.expires - Date.now();
        check(remaining > 0, "revoked");
        timer = setTimeout(() => lease.abort(), Math.min(remaining, 2_147_483_647));
        const answer = await guarded(signal, () => prompt(display, signal));
        clearTimeout(timer);
        // Pins, publication, authorization and the policy ceiling can all
        // change while the human is deciding. Never sign stale consent.
        await verifiedLaunch(snapshot, { ...host, signal });
        check(unchanged(await refusals()), "policy-changed");
        const at = now();
        const choice = selection(answer, declared, at, windowMs);
        grant = { app, publisher, buildSha256, declared, ...choice, lastUsed: null, uses: 0,
          admission: await sha(utf8.encode(snapshot.record)), id: previous };
        const decision = !grant.selected.length ? "deny" :
          grant.selected.length < declared.asked.length ? "narrow" : "grant";
        grant.id = await record(grant, decision, at);
        check(unchanged(await refusals()), "capability");
        check(!signal.aborted && live(grant, now()), "revoked");
        standing.set(id, grant);
        notifyGrants();
      }
      if (grant?.expires != null) {
        const remaining = grant.expires - now();
        check(remaining > 0, "grant-expiry");
        if (remaining <= 60_000) timer = setTimeout(() => lease.abort(), remaining);
      }
      const grants = { has: key => !signal.aborted && grant?.selected.includes(key) === true &&
        live(grant, now()) && host.grants?.has(key) === true };
      const authorized = () => !signal.aborted && (!grant || live(grant, now())) &&
        unchanged(blocked) &&
        claim.libraries.every(({ id, sha256 }) => host.pins?.get(id) === sha256);
      const run = {
        ...host, grants, releaseSignal: signal,
        async status(...args) {
          const status = await host.status(...args);
          return authorized() ? status : "revoked";
        },
        acceptRelease(verified) {
          return authorized() && (!host.acceptRelease || host.acceptRelease(verified) === true);
        },
      };
      // Privileged opt-in belongs to the authenticated launch host. Keep
      // the full host ceiling separate from the initial user selection.
      const extra = host.escalation;
      run.openPermissions = extra ? (starting, abort) => permissionChannel(snapshot, {
        actor: user, keys, now, rideAlong, appKey: extra.appKey, state: extra.state,
        retain: extra.retain, pause: extra.pause, prompt: extra.prompt, classify: extra.classify,
        timeoutMs: extra.timeoutMs, cooldownMs: extra.cooldownMs, maxRequests: extra.maxRequests,
        windowMs: extra.windowMs, authority: run.authority, pins: run.pins, status: run.status,
        grants: host.grants, verifiedLaunch, signDecision, verifyDecision,
      }, starting, abort) : undefined;
      const result = await runIsolated({ ...input, ...snapshot, bytes }, run);
      if (result.ok && grant && !signal.aborted && live(grant, now())) {
        grant.lastUsed = now();
        grant.uses++;
        if (!grant.once && grant.selected.length) notifyGrants();
      }
      return { ...result, grant: !grant?.selected.length ? "no-grant" : grant.once ? "once" : "standing" };
    } finally {
      clearTimeout(timer);
      active.delete(id);
    }
  }

  async function revoke(publisher, app, expectedId) {
    const id = identity(publisher, app), grant = standing.get(id);
    // A stale control may only withdraw the exact standing decision it
    // displayed. The host can still cancel an arbitrary run without a grant.
    if (expectedId !== undefined && (expectedId !== grant?.id || grant.once ||
        !grant.selected.length || !live(grant, now()))) return false;
    active.get(id)?.abort();
    standing.delete(id);
    if (!grant) return false;
    notifyGrants();
    await record(grant, "revoke", now());
    return true;
  }

  function list() {
    const at = now();
    return [...standing.values()].filter(grant => !grant.once && grant.selected.length && live(grant, at))
      .map(({ publisher, app, declared, selected, expires, uses, lastUsed, id }) =>
        ({ publisher, app, selected: [...selected], expires, uses, lastUsed, id,
          noAdditional: declared.noAdditional, expiresInMs: expires === null ? null : expires - at }));
  }
  const policy = Object.freeze({ open, list, revoke, subscribe, owns: owner => owner === user });
  policies.add(policy);
  return policy;
}
