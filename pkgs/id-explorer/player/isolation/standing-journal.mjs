// Private host only. The authenticated account service owns the SQLite
// handle and controls the current head. Local copies are never authority.
import { readEscalation } from "./denial-store.mjs";
import { currentPermission } from "./escalation-capability.mjs";
import { launchLedger, walletLifetimeEligible, withCapability } from "./launch-ledger.mjs";
import { narrower } from "./currency-scope.mjs";
import { signDecision, verifyDecision } from "./launch.mjs";

const listeners = new WeakMap();
const journals = new WeakMap();
export function checkJournal(journal, user, keys) {
  if (journal === undefined) return;
  const entry = journals.get(journal);
  requireValid(entry && entry.user === user && entry.key === keys.publicKey);
}
const schema = "id.host.standing-grant/v1";
const token = value => typeof value === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(value);
const hash = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const positive = value => Number.isSafeInteger(value) && value > 0;
const hex = bytes => Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("");
const encode = text => new TextEncoder().encode(text);
const digest = async text => hex(new Uint8Array(await crypto.subtle.digest("SHA-256", encode(text))));
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
function requireValid(value) {
  if (!value) throw Error("standing-unavailable");
}

function envelope({ record, signature }) {
  return { record, signature: hex(signature) };
}

async function unpack(publicKey, proof) {
  requireValid(typeof proof?.record === "string" && typeof proof.signature === "string" &&
    /^[0-9a-f]{128}$/.test(proof.signature));
  const signature = Uint8Array.from(proof.signature.match(/../g), byte => parseInt(byte, 16));
  requireValid(await verifyDecision(publicKey, { record: proof.record, signature }));
  const event = JSON.parse(proof.record);
  requireValid(JSON.stringify(event) === proof.record);
  return event;
}

// A signed usage snapshot commits to the original signed launch selection.
// Neither a host-provided lastUsed nor a caller's proposed allow list counts.
async function grantFrom(head, publicKey, ledger, delegate) {
  const { user, publisher, app, id, proof, lastUsed, uses } = head;
  const event = await unpack(publicKey, proof);
  const { buildSha256, admission, declared, selected, once, expires, decision, at, previous } = event;
  const { limited, walletLifetime } = event;
  if (walletLifetime !== undefined)
    requireValid(walletLifetime === true && expires === null && walletLifetimeEligible(declared));
  const narrowed = limited !== undefined;
  if (narrowed) requireValid(limited && Object.getPrototypeOf(limited) === Object.prototype &&
    Object.keys(limited).length > 0 && Object.entries(limited).every(([key, value]) =>
      Array.isArray(selected) && selected.includes(key) && (narrower(declared?.bounds?.[key], value) ||
        (positive(value) && positive(declared?.bounds?.[key]?.maxUses) && value < declared.bounds[key].maxUses))));
  const expected = await withCapability({ schema: "id.roc.launch-decision/v1", user, publisher, app, buildSha256,
    admission, declared, selected, once, expires, ...(narrowed && { limited }),
    ...(walletLifetime && { walletLifetime }), decision, at, previous }, publicKey);
  requireValid(same(event, expected) &&
    hash(buildSha256) && hash(admission) && (previous === null || hash(previous)) &&
    once === false && positive(at) && (walletLifetime || positive(expires)) && positive(lastUsed) && positive(uses) &&
    at <= lastUsed && (walletLifetime || lastUsed < expires) && Array.isArray(declared?.eligible) &&
    Array.isArray(declared.asked) && Array.isArray(selected) && selected.length > 0 &&
    selected.every((key, index) => typeof key === "string" && declared.eligible.includes(key) &&
      declared.asked.includes(key) && (index === 0 || selected[index - 1] < key)) &&
    decision === (!narrowed && selected.length === declared.asked.length ? "grant" : "narrow") &&
    await digest(proof.record) === id);
  const grant = { publisher, app, buildSha256, admission, declared, selected, once, expires, limited,
    lastUsed, uses, id, proof, ...(walletLifetime && { walletLifetime }) };
  if (ledger && expected.capability) {
    grant.capability = expected.capability;
    grant.usage = await ledger.restore(grant, head.usage, delegate);
  }
  return grant;
}

export function standingJournal({ storage, provider, active, user, keys, signal }) {
  requireValid(token(provider) && token(user) && typeof active === "function" &&
    signal instanceof AbortSignal && !signal.aborted && typeof storage.transactionSync === "function");
  const { sql } = storage, rows = (stmt, ...args) => sql.exec(stmt, ...args).toArray();
  const binding = [user, provider];
  const valid = id => {
    try { return !signal.aborted && active(...binding, id) === true; }
    catch { return false; }
  };
  requireValid(valid(null));
  const ledger = launchLedger(rows, user, provider);
  rows(`CREATE TABLE IF NOT EXISTS wallet_launch_heads(
    user TEXT NOT NULL, publisher TEXT NOT NULL, app TEXT NOT NULL, revision INTEGER NOT NULL,
    proof TEXT NOT NULL, PRIMARY KEY(user,publisher,app))`);
  rows(`CREATE TRIGGER IF NOT EXISTS wallet_launch_next BEFORE UPDATE ON wallet_launch_heads
    WHEN NEW.revision != OLD.revision + 1 OR NEW.user != OLD.user OR
      NEW.publisher != OLD.publisher OR NEW.app != OLD.app
    BEGIN SELECT RAISE(ABORT,'stale wallet head'); END`);
  rows(`CREATE TRIGGER IF NOT EXISTS wallet_launch_keep BEFORE DELETE ON wallet_launch_heads
    BEGIN SELECT RAISE(ABORT,'protected wallet head'); END`);
  let peers = listeners.get(sql);
  if (!peers) listeners.set(sql, peers = new Set());
  let invalidate;
  function watch(callback) {
    requireValid(!invalidate && valid(null));
    invalidate = (...args) => callback(...args);
    peers.add(invalidate);
    signal.addEventListener("abort", () => peers.delete(invalidate), { once: true });
  }

  async function open({ publisher, app }, host, run, recipient) {
    requireValid(token(publisher) && token(app) && !run.aborted && valid(null));
    const scope = [user, publisher, app];
    const key = host.authority;
    const issuer = hex(new Uint8Array(await crypto.subtle.exportKey("raw", key)));
    requireValid(hash(issuer) && key.algorithm.name === "Ed25519");
    // A broker-backed grant names the app genesis in the signed declaration.
    // A rotation invalidates the connection but leaves that identity intact.
    const keyPin = () => recipient ? host.launchDelegate?.binding.app : host.escalation?.appKey ?? null;
    const graph = host.publicGraph?.policy ?? null, appKey = keyPin();
    requireValid((graph === null || token(graph)) && (recipient ? appKey === recipient.app : appKey === null || hash(appKey)));
    const row = rows("SELECT revision,proof FROM wallet_launch_heads WHERE user=? AND publisher=? AND app=?", ...scope)[0];
    let revision = row?.revision ?? 0;
    let decision = null, grant, reason, sameProvider = false, approved = false;
    const current = () => valid(null) && key === host.authority && (host.publicGraph?.policy ?? null) === graph &&
      keyPin() === appKey &&
      (rows("SELECT revision FROM wallet_launch_heads WHERE user=? AND publisher=? AND app=?", ...scope)[0]?.revision ?? 0) === revision;
    if (row?.proof === "") reason = "withdrawn";
    else if (row) {
      requireValid(positive(revision) && typeof row.proof === "string" && row.proof.length <= 524288);
      const head = await unpack(keys.publicKey, JSON.parse(row.proof));
      requireValid(head.schema === schema && head.user === user && head.publisher === publisher && head.app === app &&
        head.revision === revision && hash(head.id));
      decision = head.id;
      sameProvider = same(head.provider, [provider, issuer, graph, appKey]);
      if (head.status === "withdrawn") reason = "withdrawn";
      else if (head.status === "changed") reason = "changed";
      else {
        requireValid(head.status === "approved");
        approved = true;
        if (!sameProvider) reason = "changed";
        else if (!valid(decision)) reason = "withdrawn";
        else grant = await grantFrom(head, keys.publicKey, ledger, host.launchDelegate);
      }
    }
    requireValid(!run.aborted && current());
    const authorized = id => current() && valid(id);
    function update(next, id, proof, use, evidence) {
      // Namespace resolution needs its own read transaction. Check it
      // synchronously here, then the live binding again inside the write.
      evidence?.authorize();
      storage.transactionSync(() => {
        requireValid(revision + 1 === next && current() && (!use || (!run.aborted && valid(id))));
        evidence?.write();
        rows(`INSERT INTO wallet_launch_heads(user,publisher,app,revision,proof) VALUES(?,?,?,?,?)
          ON CONFLICT(user,publisher,app) DO UPDATE SET revision=excluded.revision,proof=excluded.proof`,
        ...scope, next, proof);
      });
      revision = next;
      decision = id;
      for (const notify of peers) if (notify !== invalidate) notify(...scope);
      return true;
    }
    async function prepare(id, status, use, evidence) {
      requireValid(hash(id) && current());
      const next = revision + 1;
      requireValid(positive(next));
      const head = { schema, user, publisher, app, provider: [provider, issuer, graph, appKey],
        revision: next, id, status };
      if (use) {
        requireValid(!run.aborted && valid(id));
        Object.assign(head, { proof: use.proof, lastUsed: use.lastUsed, uses: use.uses });
        if (evidence) head.usage = evidence.usage.id;
        await grantFrom(head, keys.publicKey);
      }
      const proof = JSON.stringify(envelope(await signDecision(keys, head)));
      requireValid(proof.length <= 524288);
      // Keep the signed candidate private. Commit synchronously at delivery,
      // after a successful worker reply and the host's final checks.
      return () => update(next, id, proof, use, evidence);
    }
    return {
      grant, reason, current, authorized, sameProvider, approved, get id() { return decision; },
      prepareUse: (grant, evidence) => prepare(grant.id, "approved", grant, evidence),
      async effects(grant, release, attempts, count, durable) {
        const evidence = await ledger.prepare(grant, host.launchDelegate, release, attempts, count);
        const commit = durable ? await prepare(grant.id, "approved", grant, evidence) :
          () => {
            evidence.authorize();
            return storage.transactionSync(() => {
              requireValid(!run.aborted && authorized(grant.id));
              evidence.write();
              return true;
            });
          };
        return { commit, usage: evidence.usage };
      },
      async stop(id, reason = "withdrawn") {
        // Retire the old positive proof before awaiting a signature. A crash
        // or key failure here leaves no approval that could be restored.
        if (decision) update(revision + 1, null, "", null);
        (await prepare(id, reason))();
      },
    };
  }
  // Inventory never repopulates the launch cache or updates last-used.
  const select = "SELECT publisher,app,revision,proof FROM wallet_launch_heads WHERE user=?";
  async function review(row, now) {
    if (!row?.proof) return null;
    const { publisher, app, revision, proof } = row;
    requireValid(valid(null) && token(publisher) && token(app) && positive(revision) &&
      typeof proof === "string" && proof.length <= 524288);
    const head = await unpack(keys.publicKey, JSON.parse(proof));
    requireValid(head.schema === schema && head.user === user && head.publisher === publisher &&
      head.app === app && head.revision === revision && hash(head.id) &&
      Array.isArray(head.provider) && head.provider.length === 4);
    if (head.status !== "approved" || head.provider[0] !== provider) return null;
    const grant = await grantFrom(head, keys.publicKey, ledger);
    if ((!grant.walletLifetime && grant.expires <= now()) || !valid(head.id)) return null;
    return { grant, revision, provider: head.provider };
  }

  function unchanged(row) {
    return valid(null) && rows("SELECT revision FROM wallet_launch_heads WHERE user=? AND publisher=? AND app=?",
      user, row.publisher, row.app)[0]?.revision === row.revision;
  }

  const cursors = new WeakMap();
  async function saved(cursor, now) {
    const after = cursors.get(cursor);
    requireValid(valid(null) && (!cursor || after));
    // Bound scanned rows including tombstones, foreign providers and expired
    // grants. Keep the continuation inside this authenticated wallet.
    const batch = rows(select + " AND (publisher,app) > (?,?) ORDER BY publisher,app LIMIT 9",
      user, after?.publisher ?? "", after?.app ?? "");
    const more = batch.length > 8;
    if (more) batch.pop();
    const grants = [];
    for (const row of batch) {
      const view = await review(row, now);
      if (view) grants.push(view.grant);
    }
    requireValid(valid(null) && batch.every(unchanged));
    const last = batch.at(-1);
    const next = more ? Object.freeze({}) : null;
    if (more) cursors.set(next, { publisher: last.publisher, app: last.app });
    return { grants: grants.filter(grant => valid(grant.id) && (grant.walletLifetime || grant.expires > now())), next };
  }

  async function withdrawSaved(publisher, app, id, now) {
    requireValid(valid(null) && token(publisher) && token(app) && hash(id));
    const row = rows(select + " AND publisher=? AND app=?", user, publisher, app)[0];
    const view = await review(row, now);
    if (!view || view.grant.id !== id || !unchanged(row)) return null;
    // Withdraw first. If signing fails, the empty tombstone still supersedes
    // the old approval. Never overwrite a fresh decision during signing.
    const scope = [user, publisher, app], revision = row.revision + 2;
    requireValid(positive(revision));
    const replace = (previous, value) => storage.transactionSync(() => {
      requireValid(unchanged({ publisher, app, revision: previous }));
      rows("UPDATE wallet_launch_heads SET revision=?,proof=? WHERE user=? AND publisher=? AND app=?",
        previous + 1, value, ...scope);
    });
    replace(row.revision, "");
    for (const notify of peers) notify(...scope);
    const receipt = await signDecision(keys, { schema, user, publisher, app, provider: view.provider,
      revision, id, status: "withdrawn" });
    if (unchanged({ publisher, app, revision: revision - 1 }))
      replace(revision - 1, JSON.stringify(envelope(receipt)));
    return view.grant;
  }

  async function retain(proof) {
    const copy = { ...proof };
    const event = await unpack(keys.publicKey, copy);
    requireValid(valid(null) && event.schema === "id.roc.launch-decision/v1" &&
      event.user === user && event.declared?.recipient);
    ledger.retain(copy);
  }
  async function recordPermission(item, delegate, use, live) {
    requireValid(valid(null) && live());
    const { event, key, item: verified } = await readEscalation(item, keys.publicKey);
    const { grant, admission, session, at, ordinal } = use;
    const current = () => valid(null) && live() && currentPermission(event, delegate, delegate.binding.key);
    requireValid(event.actor === user && verified.id === grant.id && key === use.key &&
      event.admission === admission && event.delegation && same(event.delegation.ceiling, use.ceiling) &&
      same(event.scope, grant.scope) && grant.lifetime === event.grant.lifetime &&
      (event.grant.session === null || event.grant.session === session) &&
      grant.maxUses <= event.grant.maxUses && positive(ordinal) && ordinal <= grant.maxUses &&
      positive(at) && event.at <= at && at < grant.expires && grant.expires <= event.grant.expires && current());
    await ledger.permission(verified, delegate, { session, at, ordinal, admission, key }, current);
  }
  const journal = Object.freeze({ watch, open, saved, withdrawSaved, retain, recordPermission });
  journals.set(journal, { user, key: keys.publicKey });
  return journal;
}
