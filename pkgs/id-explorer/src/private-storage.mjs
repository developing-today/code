// #32543. Explicitly mounted private host. The catalog supplies the live
// principal, namespace owner, classification, group checks and operator.
// No public route and no request field that grants a role or names a signer.
import { storageClient } from "../player/isolation/storage-view.mjs";
import { readBoundedJson } from "./bounded-body.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { activeAccount, catalogRoot } from "./namespace-state.mjs";
import { publicationTransfer, publishedTransfer } from "./storage-file-transport.mjs";
import { storageHost } from "./storage-host.mjs";

const check = ok => { if (!ok) throw Error("storage-unavailable"); };
const exact = (value, keys) => check(value && Object.getPrototypeOf(value) === Object.prototype &&
  Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key)));
const reply = (value, status = 200) => Response.json(value, { status, headers: {
  "cache-control": "private, no-store", "referrer-policy": "no-referrer",
  "x-content-type-options": "nosniff", "cross-origin-resource-policy": "same-origin",
} });

export function privateStorage(storage, { accounts, origin, operator, approve, adminEmails = "",
  member, authorize, ceiling, classification, transfer, meter, resolveFile, resolvePublished, authorizePublic, maxChunkBytes, retentionMs, now = Date.now }) {
  check(new URL(origin).origin === origin && origin.startsWith("https://") &&
    [operator, approve, authorize, ceiling, classification, transfer, meter].every(fn => typeof fn === "function"));
  const authority = accounts.namespaces;

  function actor(session) {
    const live = accounts.links.identity(session.hash);
    check(!session.signal.aborted && live?.id === session.id && live.root === session.id &&
      activeAccount(authority.sql, session.id) && (!session.live || session.live()));
    return live.id;
  }
  async function authenticate(request) {
    check(request.method === "POST" && new URL(request.url).origin === origin &&
      request.headers.get("origin") === origin && !request.signal.aborted);
    const info = await accounts.sessionInfo(request);
    check(validPersonID(info?.id) && info.id === info.root);
    const session = { id: info.id, hash: info.sessionHash, signal: request.signal };
    actor(session);
    return session;
  }
  const admin = session => accounts.isSuperRootAdmin(actor(session), adminEmails) === true;
  const belongs = (session, account, action) => member?.(actor(session), account, action) === true;
  const host = storageHost(storage, {
    authority, operator, actor, classification, transfer, meter, authorizePublic, maxChunkBytes, retentionMs, now,
    member: belongs, ceiling: session => ceiling(actor(session)),
    authorize: (session, scope) => authorize(actor(session), scope),
    access(session, account, namespace) {
      const id = actor(session);
      if (namespace !== null) {
        const root = catalogRoot(authority.sql, namespace);
        check(root?.owner === account && canReadNamespace(root.classification, ceiling(id)));
      }
      if (admin(session)) return "operator";
      return account === id || (account?.startsWith("group:") && belongs(session, account, "usage"))
        ? "publisher" : null;
    },
  });

  // The trusted file transport supplies the descriptor, payload and
  // operation. Re-check the actual session at each use and during delivery.
  // The reporting endpoint below cannot serve, upload or remove any file.
  async function bind(request) {
    const session = await authenticate(request);
    return Object.freeze({
      store: (namespace, item) => host.store(session, namespace, item),
      storeChunks: (namespace, object, file, parts) =>
        host.storeChunks(session, namespace, object, file, parts, { signal: session.signal }),
      readChunks: (namespace, object, start, end) =>
        host.readChunks(session, namespace, object, { start, end, signal: session.signal }),
      drop: (namespace, object) => host.drop(session, namespace, object),
      request: (namespace, object, kind) => host.request(session, namespace, object, kind),
      serve: (namespace, object) => host.serve(session, namespace, object, { signal: session.signal }),
    });
  }

  // A browser never receives a session hash. Each view is scoped to the
  // original cookie and role. Reload after a restart or a change of account.
  const views = new Map();
  function open(session) {
    const elevated = admin(session);
    const key = elevated ? operator() : null;
    let view = views.get(session.hash);
    if (!view || view.id !== session.id || view.key !== key || view.elevated !== elevated) {
      view = { token: crypto.randomUUID(), id: session.id, key, elevated };
      if (views.size >= 256) views.delete(views.keys().next().value);
      views.set(session.hash, view);
    }
    return { view: view.token, id: session.id, operator: elevated };
  }
  function authorized(session, pin) {
    return views.get(session.hash) === pin && actor(session) === pin.id &&
      admin(session) === pin.elevated && (!pin.elevated || operator() === pin.key);
  }
  async function dispatch(session, { view, method, input }) {
    if (method === "open") {
      check(view === null && input === null);
      return open(session);
    }
    const pin = views.get(session.hash);
    check(pin && pin.token === view);
    const current = () => authorized(session, pin);
    check(current());
    const client = storageClient(host.allowances, { session, current, now, signal: session.signal,
      ...(pin.elevated && { operator: pin.key, approve }) });
    switch (method) {
      case "account": return client.account(input);
      case "namespace": return client.namespace(input);
      case "head": return client.head(input);
      case "configure":
        exact(input, ["account", "namespace", "previous", "limits", "version"]);
        if (input.limits !== null) exact(input.limits, ["storedBytes", "egressBytes", "replicaRequests",
          "pinRequests", "requestsPerMinute", "uploadsPerMinute"]);
        return client.configure(input, session.signal);
      default: check(false);
    }
  }
  async function fetch(request) {
    try {
      if (typeof resolveFile === "function" && request.url.startsWith(origin + "/private/storage/file/")) {
        const session = await authenticate(request);
        return await publicationTransfer(request, { origin, resolveFile, session, host, actor });
      }
      check(request.url === origin + "/private/storage" &&
        request.headers.get("content-type")?.split(";")[0] === "application/json");
      const session = await authenticate(request);
      const body = await readBoundedJson(request, 4096);
      exact(body, ["method", "view", "input"]);
      const value = await dispatch(session, body);
      const pin = views.get(session.hash);
      check(pin && pin.token === (body.method === "open" ? value.view : body.view) && authorized(session, pin));
      return reply(value);
    } catch {
      return reply({ error: "storage-unavailable" }, 403);
    }
  }

  // A separate, unmounted handler. Private endpoints never accept a
  // public operation. Every pre-delivery refusal has the same response.
  async function fetchPublished(request) {
    try {
      check(typeof resolvePublished === "function" && typeof authorizePublic === "function");
      return await publishedTransfer(request, { origin, host, resolvePublished });
    } catch {
      return new Response(null, { status: 404, headers: { "cache-control": "private, no-store" } });
    }
  }

  // Bootstrap only with an independently signed default. No fallback
  // allowance or administrator key is minted by the service.
  function installDefault(signed) {
    check(signed?.record?.account === null);
    return host.allowances.configure(signed);
  }
  return Object.freeze({ bind, fetch, fetchPublished, installDefault, pruneUploads: host.pruneUploads });
}
