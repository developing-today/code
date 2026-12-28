// Authenticated host storage for explicit mid-run standing decisions.
// The guest's result describes a selection. It never carries authority.
import { currentPermission } from "./escalation-capability.mjs";
import { readEscalation } from "./denial-store.mjs";
import { signDecision, verifyDecision } from "./launch.mjs";
import { narrower, paymentOp, paymentTerms } from "./currency-scope.mjs";
import { keyOf } from "./scopes.mjs";

const schema = "id.host.kept-permission/v1";
const observers = new WeakMap();
const hex = bytes => Array.from(bytes, byte => byte.toString(16).padStart(2, "0")).join("");
const equal = (a, b) => JSON.stringify(a) === JSON.stringify(b);
function check(ok) {
  if (!ok) throw Error("kept-grant-unavailable");
}

export function keptGrants({ storage, provider, active, user, keys, now = Date.now, signal, blocked }) {
  const { sql } = storage;
  const rows = (stmt, ...args) => sql.exec(stmt, ...args).toArray();
  const authorized = id => !signal.aborted && active(user, provider, id) === true;
  const account = [user, provider];
  const path = (publisher, app, key) => [...account, publisher, app, key];
  const query = "SELECT publisher,app,scope,revision,proof FROM wallet_kept WHERE user=? AND provider=?";
  const read = address => rows(query + " AND publisher=? AND app=? AND scope=?", ...address)[0];
  const unchanged = (address, revision) => authorized(null) && (read(address)?.revision ?? 0) === revision;
  rows("CREATE TABLE IF NOT EXISTS wallet_kept(user TEXT, provider TEXT, publisher TEXT, app TEXT, " +
    "scope TEXT, revision INTEGER NOT NULL, proof TEXT NOT NULL, PRIMARY KEY(user,provider,publisher,app,scope))");
  rows("CREATE TRIGGER IF NOT EXISTS wallet_kept_next BEFORE UPDATE ON wallet_kept WHEN " +
    "NEW.revision != OLD.revision + 1 OR NEW.user != OLD.user OR NEW.provider != OLD.provider OR " +
    "NEW.publisher != OLD.publisher OR NEW.app != OLD.app OR NEW.scope != OLD.scope " +
    "BEGIN SELECT RAISE(ABORT,'stale standing decision'); END");
  rows("CREATE TRIGGER IF NOT EXISTS wallet_kept_keep BEFORE DELETE ON wallet_kept " +
    "BEGIN SELECT RAISE(ABORT,'protected standing decision'); END");
  let peers = observers.get(sql);
  if (!peers) observers.set(sql, peers = new Set());
  function subscribe(fn) {
    const refresh = (owner, source) => { if (owner === user && provider === source && !signal.aborted) fn(); };
    peers.add(refresh);
    const stop = () => peers.delete(refresh);
    signal.addEventListener("abort", stop, { once: true });
    return () => { stop(); signal.removeEventListener("abort", stop); };
  }

  async function unpack(row) {
    if (!row?.proof) return null;
    const { publisher, app, scope, proof, revision } = row;
    check(Number.isSafeInteger(revision) && revision > 0 && proof.length <= 16384);
    const { record, signature } = JSON.parse(proof);
    check(typeof signature === "string" && /^[a-f0-9]{128}$/.test(signature) &&
      await verifyDecision(keys.publicKey, { record,
        signature: Uint8Array.from(signature.match(/../g), pair => parseInt(pair, 16)) }));
    const head = JSON.parse(record);
    check(head.schema === schema && head.revision === revision && head.user === user && head.provider === provider &&
      head.publisher === publisher && head.app === app && head.scope === scope);
    if (head.action === "revoke") return null;
    const { id, file, raw, uses, lastUsed } = head;
    const { event, key } = await readEscalation({ id, file, bytes: new TextEncoder().encode(raw) }, keys.publicKey);
    const grant = event.grant;
    check(event.actor === user && event.publisher === publisher && event.app === app && key === scope &&
      event.decision === "grant" && grant?.lifetime === "standing" && grant.session === null &&
      equal(grant.scope, event.scope) && (!Object.hasOwn(grant, "caps") || narrower(grant.scope, grant.caps)) &&
      Number.isSafeInteger(grant.maxUses) &&
      grant.maxUses > 0 && grant.maxUses <= event.requested.maxUses &&
      Number.isSafeInteger(grant.expires) && grant.expires > event.at && grant.expires <= event.requested.expires &&
      Number.isSafeInteger(uses) && uses >= 0 && uses <= grant.maxUses &&
      (uses === 0 ? lastUsed === null : Number.isSafeInteger(lastUsed) &&
        lastUsed >= event.at && lastUsed < grant.expires) && head.action === (uses ? "use" : "keep"));
    return { head, event };
  }
  const current = ({ head, event }) => authorized(head.id) && now() >= (head.lastUsed ?? event.at) &&
    now() < event.grant.expires && unchanged(path(head.publisher, head.app, head.scope), head.revision);
  function put(address, revision, proof) {
    storage.transactionSync(() => {
      check(Number.isSafeInteger(revision) && unchanged(address, revision - 1) && proof.length <= 16384);
      rows("INSERT INTO wallet_kept(user,provider,publisher,app,scope,revision,proof) VALUES(?,?,?,?,?,?,?) " +
        "ON CONFLICT(user,provider,publisher,app,scope) DO UPDATE SET revision=excluded.revision,proof=excluded.proof",
      ...address, revision, proof);
    });
    for (const refresh of peers) queueMicrotask(() => { try { refresh(...account); } catch {} });
  }

  async function save(head, run) {
    const { publisher, app, scope, revision, id } = head;
    const address = path(publisher, app, scope);
    const { record, signature } = await signDecision(keys, head);
    const proof = JSON.stringify({ record, signature: hex(signature) });
    const next = await unpack({ publisher, app, scope, revision, proof });
    if (next) {
      check(!await blocked(publisher, app, scope, run) && authorized(id) &&
        now() >= (next.head.lastUsed ?? next.event.at) && now() < next.event.grant.expires);
    }
    run.throwIfAborted();
    put(address, revision, proof);
    return next;
  }

  function bind({ publisher, app, appKey, graph, authority, delegate }) {
    // A new invocation gets a fresh set of leases. Never restore from
    // guest input, a different provider or an in-memory receipt alone.
    return run => {
      const leases = new Map(), versions = new Map();
      const valid = (key, id) => !run.aborted && leases.get(key)?.head.id === id && current(leases.get(key));
      async function recall(ask, admission) {
        const { key } = ask, address = path(publisher, app, key);
        check(!run.aborted && authorized(null) && !await blocked(publisher, app, key, run));
        const row = read(address);
        const value = await unpack(row);
        versions.set(key, row?.revision ?? 0);
        check(!run.aborted && unchanged(address, versions.get(key)));
        if (!value) return null;
        const { head, event } = value;
        if (event.admission !== admission || !currentPermission(event, delegate, appKey) || head.graph !== graph ||
            head.issuer !== await authority() || event.outOfCeiling !== !!ask.warning ||
            !current(value) || head.uses >= event.grant.maxUses) return null;
        check(!await blocked(publisher, app, key, run) && current(value) && !run.aborted);
        leases.set(key, value);
        return { status: "grant", capability: { id: head.id, ...event.grant,
          expires: Math.min(ask.expires, event.grant.expires),
          maxUses: Math.min(ask.maxUses, event.grant.maxUses - head.uses) } };
      }
      async function keep(item, event) {
        const scope = keyOf(event.scope);
        check(event.publisher === publisher && event.app === app && event.appKey === appKey &&
          currentPermission(event, delegate, appKey) && versions.has(scope) && event.grant.lifetime === "standing");
        const { id, file, bytes } = item;
        const next = await save({ schema, user, provider, publisher, app, scope, revision: versions.get(scope) + 1,
          id, file, raw: new TextDecoder().decode(bytes), graph, issuer: await authority(),
          uses: 0, lastUsed: null, action: "keep" }, run);
        check(equal(next.event, event));
        leases.set(scope, next);
      }
      async function use(key, id, begin) {
        check(valid(key, id) && !await blocked(publisher, app, key, run) && valid(key, id));
        if (begin) {
          const { head, event } = leases.get(key);
          check(head.uses < event.grant.maxUses);
          // Commit the attempt before any graph I/O. A competing writer
          // must win the same comparison, even across wallet instances.
          leases.set(key, await save({ ...head, revision: head.revision + 1, action: "use",
            uses: head.uses + 1, lastUsed: now() }, run));
        }
        check(valid(key, id));
      }
      function receipt(key, id) {
        if (!valid(key, id)) return;
        const { head } = leases.get(key);
        return { id, file: structuredClone(head.file), bytes: new TextEncoder().encode(head.raw) };
      }
      return Object.freeze({ recall, keep, valid, use, receipt });
    };
  }

  const cursors = new WeakMap();
  async function saved(cursor) {
    const after = cursors.get(cursor);
    check(authorized(null) && (!cursor || after));
    const batch = rows(query + " AND (publisher,app,scope) > (?,?,?) ORDER BY publisher,app,scope LIMIT 9",
      ...account, ...(after ?? ["", "", ""]));
    const next = batch.length > 8 ? Object.freeze({}) : null;
    if (next) batch.pop();
    const grants = [];
    for (const row of batch) {
      const value = await unpack(row);
      if (!value || !current(value)) continue;
      const { head, event } = value;
      const { publisher, app, scope, id, lastUsed, uses } = head;
      const { maxUses, expires } = event.grant;
      if (uses === maxUses || await blocked(publisher, app, scope, signal)) continue;
      grants.push({ publisher, app, selected: [scope], id, uses, maxUses, lastUsed, expires,
        ...(paymentOp(event.scope.op) && { limits: {
          [scope]: paymentTerms({ ...event.scope, ...event.grant.caps, expires }),
        } }),
        warning: event.outOfCeiling, expiresInMs: expires - now() });
    }
    check(authorized(null) && batch.every(row => unchanged(path(row.publisher, row.app, row.scope), row.revision)));
    const last = batch.at(-1);
    if (next) cursors.set(next, [last.publisher, last.app, last.scope]);
    return { grants: grants.filter(grant => authorized(grant.id) && grant.expires > now()), next };
  }
  async function revoke(publisher, app, id, scope) {
    const address = path(publisher, app, scope);
    const value = await unpack(read(address));
    if (!value || value.head.id !== id || !current(value)) return false;
    const revision = value.head.revision + 1;
    put(address, revision, "");
    await save({ schema, user, provider, publisher, app, scope, revision: revision + 1,
      id, action: "revoke", at: now() }, signal);
    return true;
  }
  return Object.freeze({ bind, saved, revoke, subscribe });
}
