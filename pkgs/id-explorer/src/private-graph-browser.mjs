// #32434 / #32464. Explicitly mounted, read-only catalog for a private
// same-origin host. No signing, key selection or registry enrollment RPC.
import { readBoundedJson } from "./bounded-body.mjs";
import { GraphForks } from "./graph-forks.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { MirrorSignals } from "./namespace-mirror-signals.mjs";
import { stableId } from "./namespace-registry.mjs";
import { NamespaceSearch } from "./namespace-search.mjs";
import { NamespaceWeights } from "./namespace-weights.mjs";
import { NamespaceSignals } from "./namespace-signals.mjs";
import { dispatchForkAction } from "./private-fork-actions.mjs";
import { activeAccount, catalogRoot } from "./namespace-state.mjs";

const check = ok => { if (!ok) throw Error("revision-unavailable"); };
const graph = id => typeof id === "string" && stableId.test(id);
const exact = (input, ...keys) => check(input && Object.getPrototypeOf(input) === Object.prototype &&
  Object.keys(input).length === keys.length && keys.every(key => Object.hasOwn(input, key)));
const limits = Object.freeze({ edges: 32, bytes: 8 << 20 });
const headers = {
  "content-type": "application/json", "cache-control": "private, no-store", "referrer-policy": "no-referrer",
  "x-content-type-options": "nosniff", "cross-origin-resource-policy": "same-origin",
};

function wire(view) {
  const { bytes, ...object } = view.object;
  check(bytes.byteLength <= 1 << 20 && view.bindings.length <= 256);
  let text = "";
  for (let i = 0; i < bytes.length; i += 16384)
    text += String.fromCharCode(...bytes.subarray(i, i + 16384));
  const result = JSON.stringify({ ...view, object: { ...object, bytes: btoa(text) } });
  check(new TextEncoder().encode(result).length <= 3 << 20);
  return new Response(result, { headers });
}

function visible(view) {
  const ids = [view.object.id, ...view.parents];
  for (const row of view.children) ids.push(row.signed.event.data.target);
  for (const row of view.related) {
    const { source, target } = row.signed.event.data;
    ids.push(source, target);
  }
  return ids;
}

function selection(result) {
  const { winner, trace } = result ?? {};
  check(winner && trace?.via === "explicit" && graph(winner.target) && trace.target === winner.target &&
    graph(winner.binding) && trace.winner === winner.binding && trace.scope?.namespace === winner.namespace &&
    trace.scope.home === winner.home && graph(trace.scope.proof) && graph(trace.policy));
  return JSON.stringify([winner.namespace, winner.home, winner.era, winner.bindingEra, winner.binding,
    winner.target, trace.policy, trace.scope.proof, trace.scope.registration]);
}

export function privateGraphBrowser({ accounts, origin, trust, allowOwner, ownerActions, ranking }) {
  const authority = accounts.namespaces, { federation } = trust;
  check(allowOwner === undefined || typeof allowOwner === "function");
  if (ownerActions !== undefined) check(allowOwner && typeof ownerActions?.authorize === "function" &&
    typeof ownerActions.query === "function" && typeof trust.active === "function");
  check(new URL(origin).origin === origin && origin.startsWith("https://") &&
    federation?.authority === authority && typeof federation.prepare === "function");
  for (const field of ["ceiling", "eligible", "normalize", "index", "policy", "exists", "object", "canRead", "bindings"])
    check(typeof trust[field] === "function");
  check(typeof trust.prepareEvidence === "function" || typeof trust.evidence === "function");
  if (ranking !== undefined) check(trust.socialOrigin === origin && typeof trust.personalize === "function" &&
    typeof ranking?.allow === "function");
  const catalog = ranking && new NamespaceWeights(authority, ranking);
  const search = new NamespaceSearch(authority, {
    ...trust, signals: new NamespaceSignals(authority, trust),
    mirrors: new MirrorSignals(federation, federation.registry, trust),
    current: (id, reader) => federation.registry.current(id) === true &&
      (!trust.current || trust.current(id, reader) === true),
  });
  const forks = new GraphForks(authority, trust);
  const views = new Map();

  // A separate authenticated owner host may offer actions for an unpinned
  // local head. The browser token is never a publication authorization.
  function ownerCurrent(actor, scope) {
    const root = catalogRoot(authority.sql, scope.namespace);
    return root?.owner === actor && root.era === scope.era && root.freeze === "none" &&
      trust.policy(actor) === scope.policy && allowOwner(actor, scope) === true;
  }

  function current(request, session, view) {
    const live = accounts.links.identity(session.sessionHash);
    check(!request.signal.aborted && session.expires > Date.now() && live?.id === session.id &&
      live.root === session.id && activeAccount(authority.sql, session.id) && trust.federation === federation);
    if (view) check(views.get(view.token) === view && view.actor === session.id &&
      view.hash === session.sessionHash && view.expires > Date.now());
    if (view?.owner) check(ownerCurrent(session.id, view.owner));
  }

  function anchor(view, record) {
    check(record?.object.id === view.root && record.bindings.some(row =>
      row.namespace === view.namespace && row.binding === view.binding && row.path === view.query.name &&
      (view.pin !== null || row.current) && !row.takedowns?.some(mark => mark.state === "suspended")));
  }

  async function resolve(input, reader) {
    return search.resolveIn(input.reference, input.query, reader, input.pin === null ? {} : { pin: input.pin });
  }

  async function open(request, session, input) {
    exact(input, "method", "reference", "query", "pin");
    const result = await resolve(input, session.id);
    const chosen = selection(result);
    current(request, session);
    const { target, namespace, binding } = result.winner;
    const read = await forks.prepareView(target, session.id, limits);
    const view = { ...input, token: crypto.randomUUID(), hash: session.sessionHash, actor: session.id,
      root: target, namespace, binding, chosen, expires: Math.min(session.expires, Date.now() + 300000), ids: new Set([target]) };
    check(selection(await resolve(input, session.id)) === chosen);
    anchor(view, read());
    current(request, session);
    const { home, era, bindingEra } = result.winner;
    if (allowOwner && input.pin === null && result.trace.scope.registration === null && bindingEra === era) {
      const scope = Object.freeze({ target, binding, namespace, home, era, policy: result.trace.policy,
        query: Object.freeze({ ...input.query }) });
      if (ownerCurrent(session.id, scope)) view.owner = scope;
    }
    if (views.size >= 64) views.delete(views.keys().next().value);
    views.set(view.token, view);
    return Response.json({ view: view.token, target, binding, namespace, home,
      ...(view.owner ? { owner: { era, policy: view.owner.policy } } : {}),
      lifetime: view.expires - Date.now() }, { headers });
  }

  async function read(request, session, input) {
    exact(input, "method", "view", "id");
    const view = views.get(input.view);
    check(view && graph(input.id) && view.ids.has(input.id));
    current(request, session, view);
    const base = await forks.prepareView(view.root, session.id, limits);
    const selected = input.id === view.root ? base : await forks.prepareView(input.id, session.id, limits);
    check(selection(await resolve(view, session.id)) === view.chosen);
    const source = base();
    anchor(view, source);
    const revision = selected === base ? source : selected();
    check(revision?.object.id === input.id);
    const response = wire(revision);
    current(request, session, view);
    const ids = new Set([...view.ids, ...visible(revision)]);
    check(ids.size <= 256);
    view.ids = ids;
    return response;
  }

  // Internal only. The host rechecks the request before each action and
  // must independently authorize its exact inputs and signing operation.
  async function verifiedOwner(request, token) {
    check(request.method === "POST" && new URL(request.url).origin === origin &&
      request.headers.get("origin") === origin && request.headers.get("content-type")?.split(";")[0] === "application/json");
    const session = await accounts.sessionInfo(request), view = views.get(token);
    check(view?.owner && session?.id === view.actor && session.root === session.id);
    current(request, session, view);
    const base = await forks.prepareView(view.root, session.id, limits);
    check(selection(await resolve(view, session.id)) === view.chosen);
    anchor(view, base());
    current(request, session, view);
    return { scope: Object.freeze({ actor: session.id, ...view.owner }), view,
      current: () => current(request, session, view) };
  }

  async function ownerScope(request, token) {
    return (await verifiedOwner(request, token)).scope;
  }

  // The authenticated bridge calls this directly. Never route it through
  // fetch. A decimal byte array needs up to four wire bytes per file byte.
  async function ownerAction(request) {
    try {
      const packet = await readBoundedJson(request, 5 << 20);
      const owner = await verifiedOwner(request, packet.view);
      const result = await dispatchForkAction({ authority, forks, trust, host: ownerActions, ...owner }, packet);
      await verifiedOwner(request, packet.view);
      return result;
    } catch {
      throw Error("revision-unavailable");
    }
  }

  async function fetch(request) {
    try {
      check(request.method === "POST" && request.url === origin + "/private/graph-browser" &&
        request.headers.get("origin") === origin && request.headers.get("content-type")?.split(";")[0] === "application/json");
      const session = await accounts.sessionInfo(request);
      check(validPersonID(session?.id) && session.root === session.id);
      const input = await readBoundedJson(request, 8192);
      current(request, session);
      if (input.method === "search" && catalog) {
        exact(input, "method", "query");
        const allowed = (reader, query) => {
          current(request, session);
          return reader === session.id && ranking.allow(reader, query) === true;
        };
        const result = await search.resolvePublished(accounts, request, input.query, catalog, allowed);
        current(request, session);
        return Response.json({ ...result, lifetime: Math.min(300000, session.expires - Date.now()) }, { headers });
      }
      if (input.method === "open") return await open(request, session, input);
      if (input.method === "read") return await read(request, session, input);
    } catch { /* Do not disclose which name, session or permission was absent. */ }
    return Response.json({ error: "revision-unavailable" }, { status: 403, headers });
  }
  return Object.freeze({ fetch, ...(allowOwner ? { ownerScope } : {}), ...(ownerActions ? { ownerAction } : {}) });
}
