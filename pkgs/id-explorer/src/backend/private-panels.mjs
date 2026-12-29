// #32516. A private account host may mount this service on its own origin.
// Each panel retains one backend, one session and either a publisher build
// or an independently assigned review. No execution or deployment methods.
import { readBoundedJson } from "../bounded-body.mjs";
import { validPersonID } from "../linked-ids.mjs";
import { activeAccount, initializeControl } from "../namespace-state.mjs";
import { backendAdmissions } from "./admission.mjs";

const check = ok => { if (!ok) throw Error("backend-panel-unavailable"); };
const key = id => typeof id === "string" && /^[a-f0-9]{64}$/.test(id);
const headers = {
  "cache-control": "private, no-store", "referrer-policy": "no-referrer",
  "x-content-type-options": "nosniff", "cross-origin-resource-policy": "same-origin",
};

export function privateBackendPanels({ storage, accounts, origin, host, reviewerFor }) {
  check(new URL(origin).origin === origin && origin.startsWith("https://") &&
    typeof host?.allowed === "function" && typeof reviewerFor === "function");
  // A fresh catalog may have no other namespace consumer yet. The live
  // ownership check reads the current era and freeze projection.
  initializeControl(accounts.namespaces.sql);
  const views = new Map();

  async function dispatch(request) {
    check(request.method === "POST" && request.url === origin + "/private/backend-admission" &&
      request.headers.get("origin") === origin &&
      request.headers.get("content-type")?.split(";")[0] === "application/json");
    const session = await accounts.sessionInfo(request);
    check(validPersonID(session?.id) && session.id === session.root);
    const actor = session.id.slice(2);
    const input = await readBoundedJson(request, 704 * 1024);
    check(Array.isArray(input) && input.length === 3 && Array.isArray(input[2]));
    const [token, action, args] = input;
    const open = action === "open";
    if (open) check(token === null && args.length === 3);
    const view = open ? { backend: args[0], artifact: args[1], version: args[2],
      actor, hash: session.sessionHash, expires: Math.min(Date.now() + 600000, session.expires) } : views.get(token);
    check(view && view.actor === actor && view.hash === session.sessionHash);
    const { backend, artifact, version } = view;
    const reviewing = version !== null;
    check(typeof backend === "string" && /^[a-z][a-z0-9_-]{0,47}$/.test(backend) &&
      (reviewing ? artifact === null && key(version) : key(artifact)));

    function current() {
      const live = accounts.links.identity(session.sessionHash);
      check(!request.signal.aborted && view.expires > Date.now() && (open || views.get(token) === view) &&
        live?.id === session.id && live.root === session.id && activeAccount(accounts.namespaces.sql, session.id));
      check(host.allowed(actor, reviewing ? "review" : "publish", backend) === true);
      if (reviewing) check(reviewerFor(backend, version) === session.id);
    }
    current();
    // Bind the account inside the existing admission transaction, including
    // its recheck after fetching the signed artifact. No mutable global actor.
    const server = backendAdmissions({ storage, host: {
      principal() { current(); return actor; },
      allowed(who, op, target) {
        if (who !== actor) return false;
        if (op === "upload") return !reviewing && target === null && host.allowed(actor, op, backend) === true;
        return target === backend && op === (reviewing ? "review" : "publish");
      },
      artifact: (...args) => host.artifact(...args), sandbox: id => host.sandbox(id),
      owns: (...args) => host.owns(...args), source: (...args) => host.source(...args),
      commands: scope => host.commands?.(scope), budget: id => host.budget(id),
      license: name => host.license(name),
    } });
    let row;
    if (reviewing) {
      row = server.review(version);
      check(!accounts.links.list(session.id).includes("u-" + row.manifest.publisher));
    }
    if (open) {
      const pin = crypto.randomUUID();
      if (views.size >= 256) views.delete(views.keys().next().value);
      views.set(pin, view);
      return { token: pin, account: session.id };
    }
    if (reviewing) {
      check(args[0] === version);
      if (action === "inspect" && args.length === 2) return server.evidence(version, args[1]);
      check(action === "review" && (args.length === 1 || args.length === 3));
      return args.length === 1 ? row : server.review(...args);
    }

    check(args.length === 1);
    const [form] = args;
    if (action === "upload") {
      check(typeof form === "string" && form.length <= 699052);
      const raw = atob(form);
      check(btoa(raw) === form);
      return server.upload(Uint8Array.from(raw, c => c.charCodeAt(0)));
    }
    check((action === "describe" || action === "submit") &&
      form?.backend === backend && form.artifact === artifact);
    const result = await server[action](form);
    current();
    return result;
  }

  async function fetch(request) {
    try {
      const result = await dispatch(request);
      if (result instanceof Uint8Array) return new Response(result, { headers: {
        ...headers, "content-type": "application/octet-stream", "content-disposition": "attachment",
      } });
      return Response.json(result, { headers });
    } catch {
      return Response.json({ error: "backend-panel-unavailable" }, { status: 403, headers });
    }
  }
  return Object.freeze({ fetch });
}
