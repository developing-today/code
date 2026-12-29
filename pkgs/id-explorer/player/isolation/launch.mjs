// Internal launch boundary (#32438, #32570). One instance per authenticated
// wallet and trusted origin. A decision narrows the existing host ceiling.
// These signed receipts are evidence, never bearer credentials.
import { narrower, paymentOp } from "./currency-scope.mjs";
import { check } from "./instrument.mjs";
import { checkRideAlong } from "./conditions.mjs";
import { admit, defaultBudget, runIsolated } from "./sandbox.mjs";
import { permissionChannel } from "./permission-channel.mjs";
import { activeScope, ceiling, keyOf, privileges, scopeText } from "./scopes.mjs";
import { launchRights, recipient, selection as graphSelection, walletLifetimeEligible, withCapability } from "./launch-ledger.mjs";
import { checkJournal } from "./standing-journal.mjs";

const policies = new WeakSet();
const approvals = new WeakMap();
// Single-effect handles never cross the Worker port. The private library
// still verifies the signed decision against the connected wallet's key.
const payments = new WeakMap();
export function launchPayment(ticket, user, publisher, app, key) {
  return payments.get(ticket)?.(user, publisher, app, key);
}
// Private library query. No caller can promote a cached list entry, one-off
// run, expired receipt or stale displayed decision to an active approval.
export function livePaymentApproval(policy, publisher, app, key) {
  return approvals.get(policy)?.(publisher, app, key);
}
export const isLaunchPolicy = value => policies.has(value);

const utf8 = new TextEncoder();
const DAY = 86_400_000;
export const DEFAULT_WINDOW_MS = 30 * DAY;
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
    const pinned = libraries.map(({ id, sha256 }) => Object.freeze({ id, sha256 }));
    return Object.freeze({ app, publisher, buildSha256, expires,
      priv: privileges(priv), libraries: Object.freeze(pinned) });
  } finally { clearTimeout(timer); }
}

function declaration(claim, host, blocked) {
  const { askedFor, canAskFor, noAdditional } = claim.priv;
  const asked = askedFor.map(keyOf).sort();
  const scopes = [...askedFor, ...canAskFor].filter(ceiling).map(scope => [keyOf(scope), scope]);
  scopes.sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0);
  const bounds = Object.freeze(Object.fromEntries(scopes));
  return {
    ...(host.launchDelegate && askedFor.some(scope => !paymentOp(scope.op)) &&
      { recipient: recipient(host) }),
    ...(scopes.length && { bounds }),
    asked, eligible: asked.filter(key => !blocked.has(key) && host.grants?.has(key) === true &&
      (!bounds[key] || activeScope(bounds[key], claim, host))),
    later: canAskFor.map(keyOf).sort(), noAdditional,
    libraries: claim.libraries.map(item => item.id + "@" + item.sha256).sort(),
  };
}

function labels(declared, limited) {
  return Object.freeze(Object.fromEntries(Object.entries(declared?.bounds ?? {})
    .map(([key, scope]) => [key, scopeText(!limited?.[key] ? scope :
      paymentOp(scope.op) ? { ...scope, ...limited[key] } : { ...scope, maxUses: limited[key] })])));
}

function model(claim, declared, prior, reason, windowMs, explanation, walletLifetime) {
  const previous = prior?.selected ?? [];
  const { eligible, libraries } = declared;
  const differs = key => JSON.stringify(declared.bounds?.[key]) !== JSON.stringify(prior?.declared.bounds?.[key]);
  return Object.freeze({
    limits: labels(declared), previousLimits: labels(prior?.declared, prior?.limited),
    uses: Object.freeze(Object.fromEntries(eligible.filter(key => declared.bounds?.[key]?.maxUses)
      .map(key => [key, Object.freeze({ max: declared.bounds[key].maxUses,
        value: (!differs(key) && prior?.limited?.[key]) || declared.bounds[key].maxUses })]))),
    charges: Object.freeze(Object.fromEntries(eligible.filter(key => declared.bounds?.[key]?.op === "currency.charge")
      .map(key => [key, Object.freeze({ ...declared.bounds[key],
        ...(!differs(key) && prior?.limited?.[key]) })]))),
    app: claim.app, publisher: claim.publisher, buildSha256: claim.buildSha256, reason, windowMs,
    previousOnce: prior?.once === true,
    added: Object.freeze(eligible.filter(key => !previous.includes(key) || differs(key))),
    removed: Object.freeze(previous.filter(key => !eligible.includes(key) || differs(key))),
    retained: Object.freeze(previous.filter(key => eligible.includes(key) && !differs(key))),
    libraries: Object.freeze([...libraries]), noAdditional: declared.noAdditional,
    recipient: declared.recipient, walletLifetime,
    laterCount: declared.noAdditional ? 0 : declared.later.length,
    // Compare declarations separately from the user's grant. Later scopes
    // explain a re-ask but are never selectable in this decision.
    laterChanges: prior && Object.freeze({
      added: Object.freeze(declared.later.filter(key => !prior.declared.later.includes(key) || differs(key))),
      removed: Object.freeze(prior.declared.later.filter(key => !declared.later.includes(key) || differs(key))),
      restrictionChanged: prior.declared.noAdditional !== declared.noAdditional,
    }),
    explanation: typeof explanation === "string" ? explanation.slice(0, 512) : "",
  });
}

function selection(answer, declared, at, windowMs, walletLifetime) {
  const { selected = [], duration = "default" } = answer ?? {};
  check(Array.isArray(selected) && selected.length <= declared.eligible.length &&
    new Set(selected).size === selected.length && selected.every(key => declared.eligible.includes(key)),
  "outside-request");
  const limited = {};
  const uses = answer?.uses;
  check(uses === undefined || (uses && Object.getPrototypeOf(uses) === Object.prototype), "outside-request");
  for (const [key, value] of Object.entries(uses ?? {})) {
    const scope = declared.bounds?.[key];
    if (scope?.op === "currency.charge") {
      check(selected.includes(key) && narrower(scope, value), "outside-request");
      if (value.per_tx !== scope.per_tx || value.total !== scope.total)
        limited[key] = Object.freeze({ per_tx: value.per_tx, total: value.total });
      continue;
    }
    const maximum = scope?.maxUses;
    check(selected.includes(key) && validTime(value) && validTime(maximum) && value <= maximum, "outside-request");
    if (value < maximum) limited[key] = value;
  }
  const persist = duration === "wallet-until-revoked";
  check(!persist || walletLifetime, "outside-request");
  const period = persist ? "until-revoked" :
    duration === "default" || duration === "once" ? windowMs : duration;
  const expires = period === "until-revoked" ? null : at + period;
  check(period === "until-revoked" || (validTime(period) && validTime(expires)), "grant-expiry");
  return { selected: [...selected].sort(), expires, once: duration === "once",
    ...(persist && selected.length && { walletLifetime: true }),
    ...(Object.keys(limited).length && { limited: Object.freeze(limited) }) };
}

/**
 * append must durably accept the signed decision before a guest starts.
 * Without an authenticated standing journal all authority is session-local.
 * The host supplies grants as a ceiling, never an app-supplied permission.
 */
export function createLaunchPolicy({ user, keys, prompt, append, rideAlong, launchBlocks, journal,
  now = Date.now, windowMs = DEFAULT_WINDOW_MS }) {
  checkRideAlong(rideAlong, user);
  checkJournal(journal, user, keys);
  check(launchBlocks === undefined || typeof launchBlocks === "function", "launch-policy");
  check(typeof user === "string" && user.length > 0 && user.length <= 128 && validTime(windowMs) &&
    typeof prompt === "function" && typeof append === "function", "launch-policy");
  const standing = new Map(), active = new Map();
  const listeners = new Set();
  journal?.watch((owner, publisher, app) => {
    if (owner !== user) return;
    const id = identity(publisher, app);
    active.get(id)?.abort();
    standing.delete(id);
    notifyGrants();
  });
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
    const event = await withCapability({
      schema: "id.roc.launch-decision/v1", user, publisher, app, buildSha256, admission,
      declared, selected, once, expires, ...(grant.limited && { limited: grant.limited }),
      ...(grant.walletLifetime && { walletLifetime: true }),
      decision, at, previous: grant.id ?? null,
      ...(declared.recipient && decision === "revoke" && grant.proof && { revokes: graphSelection(grant.proof).id }),
    }, keys.publicKey);
    const receipt = await signDecision(keys, event);
    if (event.capability) grant.capability = event.capability;
    const id = await sha(utf8.encode(receipt.record));
    if (journal) {
      const proof = { record: receipt.record, signature: hex(receipt.signature) };
      if (declared.recipient) await journal.retain(proof);
      if (decision !== "revoke") grant.proof = proof;
    }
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
      // admission zone a later build chooses.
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
      const source = journal ? await guarded(signal, () => journal.open(claim, host, signal, declared.recipient)) : null;
      const cached = standing.get(id);
      // Legacy open-ended grants remain local to this provider session.
      // Only a signed wallet lifetime can persist without a fixed expiry.
      const prior = !source ? cached : source.grant ??
        (source.sameProvider && cached?.expires === null && !cached.walletLifetime && source.id === cached.id &&
          source.authorized(cached.id) ? cached : undefined);
      if (source && cached && !prior && standing.delete(id)) notifyGrants();
      let grant = prior, previous = source?.id ?? prior?.id;
      if (source?.approved && source.reason) await source.stop(source.id, source.reason);
      if (grant?.selected.some(key => blocked.has(key))) {
        standing.delete(id);
        notifyGrants();
        await source?.stop(grant.id);
        previous = await record(grant, "revoke", now());
        check(!signal.aborted, "revoked");
        grant = undefined;
      }
      const changed = !grant || JSON.stringify(grant.declared) !== JSON.stringify(declared);
      const silent = !changed && recent(grant, now());
      if (source?.grant && grant && !silent) {
        if (standing.delete(id)) notifyGrants();
        await source.stop(grant.id, "changed");
      }
      if (!silent && (grant || declared.eligible.length || declared.libraries.length)) {
        const reason = !prior ? source?.reason ?? "first" : changed ? "changed" :
          source && !live(prior, now()) ? "expired" : "stale";
        const walletLifetime = !!source && walletLifetimeEligible(declared);
        const display = model(claim, declared, prior, reason, windowMs, JSON.parse(snapshot.record).explanation,
          walletLifetime);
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
        const choice = selection(answer, declared, at, windowMs, walletLifetime);
        grant = { app, publisher, buildSha256, declared, ...choice, lastUsed: null, uses: 0,
          admission: await sha(utf8.encode(snapshot.record)), id: previous };
        const decision = !grant.selected.length ? "deny" :
          grant.limited || grant.selected.length < declared.asked.length ? "narrow" : "grant";
        grant.id = await record(grant, decision, at);
        check(unchanged(await refusals()), "capability");
        check(!signal.aborted && live(grant, now()), "revoked");
        if (source && (grant.once || (grant.expires === null && !grant.walletLifetime) || !grant.selected.length))
          await source.stop(grant.id, grant.selected.length ? "changed" : "withdrawn");
      }
      const authority = () => !source || (grant?.selected.length ? source.authorized(grant.id) : source.current());
      check(!signal.aborted && authority(), "revoked");
      const durable = source && grant?.selected.length && !grant.once && (grant.expires !== null || grant.walletLifetime);
      const started = now();
      const rights = grant?.declared.recipient && launchRights(grant, host.launchDelegate);
      const tracked = source && grant?.capability;
      const release = tracked && { build: buildSha256, admission: await sha(utf8.encode(snapshot.record)),
        replay: input.replay !== undefined };
      const used = grant && { ...grant, lastUsed: started, uses: grant.uses + 1 };
      let usage, commitUse = durable && !tracked ? await source.prepareUse(used) : null;
      check(!signal.aborted && authority(), "revoked");
      if (grant && (!silent || source)) {
        if (source) grant.source = source;
        standing.set(id, grant);
        notifyGrants();
      }
      if (grant?.expires != null) {
        const remaining = grant.expires - now();
        check(remaining > 0, "grant-expiry");
        if (remaining <= 60_000) timer = setTimeout(() => lease.abort(), remaining);
      }
      const grants = { has: key => !signal.aborted && authority() && grant?.selected.includes(key) === true &&
        live(grant, now()) && (!rights || rights(key, now())) && host.grants?.has(key) === true,
        maxUses: key => grant?.limited?.[key] };
      const authorized = () => !signal.aborted && authority() && (!grant || live(grant, now())) &&
        unchanged(blocked) &&
        claim.libraries.every(({ id, sha256 }) => host.pins?.get(id) === sha256);
      const run = {
        ...host, grants, releaseSignal: signal,
        async status(...args) {
          const status = await host.status(...args);
          if (source && grant?.selected.length && !unchanged(await refusals())) return "revoked";
          return authorized() ? status : "revoked";
        },
        prepareLaunchUsage: tracked ? async (attempts, effects, live) => {
          check(authorized(), "revoked");
          const evidence = await guarded(live, () => source.effects(used, release, attempts, effects, durable));
          check(authorized(), "revoked");
          commitUse = evidence.commit;
          usage = evidence.usage;
        } : undefined,
        acceptRelease(verified) {
          if (!authorized() || (tracked && !commitUse)) return false;
          let committed = false;
          const commit = () => committed || (committed = !commitUse || commitUse());
          return (!host.acceptRelease || host.acceptRelease(verified, commit) === true) && commit();
        },
      };
      // Privileged opt-in belongs to the authenticated launch host. Keep
      // the full host ceiling separate from the initial user selection.
      const extra = host.escalation;
      async function pay({ key, cap, args, signal: effectSignal, valid }) {
        const scope = declared.bounds?.[key];
        const liveEffect = () => valid() && active.get(id) === lease && authorized() &&
          grant?.selected.includes(key) && source?.authorized(grant.id) && grant.proof &&
          paymentOp(scope?.op) && now() < scope.expires && now() < claim.expires;
        check(liveEffect(), "capability");
        const ticket = Object.freeze({});
        payments.set(ticket, (actor, issuer, name, requested) =>
          actor === user && issuer === publisher && name === app && requested === key && liveEffect() ?
            structuredClone({ decision: grant.id, proof: grant.proof, admission: grant.admission,
              expires: grant.expires, scope: { ...scope, ...grant.limited?.[key] } }) : null);
        try {
          const result = await extra.currency({ cap, args, launch: ticket, signal: effectSignal,
            valid: () => payments.has(ticket) && liveEffect() });
          check(liveEffect(), "capability");
          return result;
        } finally { payments.delete(ticket); }
      }
      run.openPermissions = extra ? (starting, abort) => permissionChannel(snapshot, {
        actor: user, keys, now, rideAlong, appKey: extra.appKey, state: extra.state,
        kept: journal && extra.kept?.(abort),
        launchDelegate: host.launchDelegate, recordPermission: journal?.recordPermission,
        requestLimits: extra.requestLimits,
        permissionScope: key => claim.priv.askedFor.concat(claim.priv.canAskFor).find(s => keyOf(s) === key) ?? null,
        currency: claim.libraries.some(item => item.id === "id.currency") ? extra.currency : undefined,
        launchCurrency: pay,
        retain: extra.retain, pause: extra.pause, prompt: extra.prompt, classify: extra.classify,
        timeoutMs: extra.timeoutMs, cooldownMs: extra.cooldownMs, maxRequests: extra.maxRequests,
        windowMs: extra.windowMs, authority: run.authority, pins: run.pins, status: run.status,
        publicGraph: host.publicGraph, grants: { has(key) {
          const scope = declared.bounds?.[key];
          return host.grants?.has(key) === true && (!scope || activeScope(scope, claim, host));
        } }, verifiedLaunch, signDecision, verifyDecision,
      }, [...starting, ...((grant?.selected ?? []).filter(key =>
        paymentOp(declared.bounds?.[key]?.op)))], abort) : undefined;
      const result = await runIsolated({ ...input, ...snapshot, bytes }, run);
      if (durable && !result.ok && !silent && standing.delete(id)) notifyGrants();
      if (result.ok && grant && !signal.aborted && live(grant, now())) {
        if (usage) grant.usage = usage;
        grant.lastUsed = durable ? started : now();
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
    if (grant.source) await grant.source.stop(grant.id);
    await record(grant, "revoke", now());
    return true;
  }

  function display({ publisher, app, declared, limited, selected, expires, uses, lastUsed, id, usage }, at) {
    // Scope deadlines can precede the signed decision's expiry, including
    // when that decision is open-ended. Project live access without editing
    // the selection used for revocation, audit or the next launch diff.
    const end = key => declared.bounds?.[key]?.expires ?? Infinity;
    const current = selected.filter(key => at < end(key));
    if (!current.length) return null;
    const deadlines = current.map(end);
    const first = Math.min(...deadlines), last = Math.max(...deadlines);
    const visible = values => Object.fromEntries(current.filter(key => Object.hasOwn(values, key))
      .map(key => [key, values[key]]));
    return { publisher, app, selected: current, expires, uses, lastUsed, id,
      ...(first < (expires ?? Infinity) && { refreshInMs: first - at }),
      ...(last < (expires ?? Infinity) && { activeUntil: last }),
      ...(declared.bounds && { limits: visible(labels(declared, limited)) }),
      ...(usage && { capability: usage.capability, lastRecord: usage.id, scopeUses: visible(usage.totals) }),
      noAdditional: declared.noAdditional, expiresInMs: expires === null ? null : expires - at };
  }

  function list() {
    const at = now();
    return [...standing.values()].filter(grant => !grant.once && grant.selected.length && live(grant, at) &&
      (!grant.source || grant.source.authorized(grant.id))).map(grant => display(grant, at)).filter(Boolean);
  }

  async function saved(cursor) {
    const { grants, next } = await journal.saved(cursor, now);
    const at = now(), visible = new Set(list().map(grant => grant.id));
    return { next, grants: grants.filter(grant => !visible.has(grant.id) && live(grant, at))
      .map(grant => display(grant, at)).filter(Boolean) };
  }

  async function revokeSaved(publisher, app, expectedId) {
    const grant = await journal.withdrawSaved(publisher, app, expectedId, now);
    if (!grant) return false;
    await record(grant, "revoke", now());
    return true;
  }

  const policy = Object.freeze({ open, list, revoke, subscribe, owns: owner => owner === user,
    ...(journal && { saved, revokeSaved }) });
  if (journal) approvals.set(policy, (publisher, app, key) => {
    const item = standing.get(identity(publisher, app));
    const scope = item?.declared.bounds?.[key];
    if (!paymentOp(scope?.op) || item.once || !item.expires || !item.uses || !item.selected.includes(key) ||
        !item.source?.authorized(item.id) || !recent(item, now()) || now() >= scope.expires) return null;
    return structuredClone({ decision: item.id, proof: item.proof, admission: item.admission, expires: item.expires,
      scope: { ...scope, ...item.limited?.[key] } });
  });
  policies.add(policy);
  return policy;
}
