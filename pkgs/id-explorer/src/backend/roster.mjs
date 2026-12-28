// #32474. Private Fetcher bindings only. The receiver derives its world
// handles and assignment from local policy, never from the request.
import { digest } from "../../graph/pack.mjs";
import { runScope } from "../../player/run-metering.mjs";

const url = "https://roster.invalid/v1/sites";
const headers = { "content-type": "application/json", "cache-control": "no-store" };
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const opaque = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const natural = n => Number.isSafeInteger(n) && n >= 0;
const bounded = n => natural(n) && n >= 1 && n <= 16;
function check(ok) {
  if (!ok) throw Error("Private roster unavailable");
}
function exact(value, fields) {
  check(value && typeof value === "object" && !Array.isArray(value) &&
    Object.keys(value).length === fields.length && fields.every(key => Object.hasOwn(value, key)));
}

// Bind the same immutable assignment at both ends without sending the
// principal, release tags or inventory names. This is not authentication.
function assignment(scope, tags, id, count) {
  check(opaque(scope) && opaque(id) && bounded(count));
  return digest(new TextEncoder().encode(JSON.stringify(["roster/v1", scope, tags, id, count]))).slice(-64);
}

async function read(message, limit) {
  check(message.headers.get("content-type") === headers["content-type"] && message.body);
  const reader = message.body.getReader(), decoder = new TextDecoder("utf-8", { fatal: true });
  let text = "", length = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      length += value.byteLength;
      check(length <= limit);
      text += decoder.decode(value, { stream: true });
    }
    return JSON.parse(text + decoder.decode());
  } finally {
    await reader.cancel().catch(() => {});
  }
}

function pair(site) {
  if (site === null) return null;
  const { deployment, instance } = site;
  check(opaque(deployment) && opaque(instance));
  return { deployment, instance };
}

export function serveWorldRoster({ scope, tags: input, id, worlds, authenticate, allowed }) {
  const tags = runScope(input);
  check(Array.isArray(worlds) && bounded(worlds.length));
  const key = assignment(scope, tags, id, worlds.length);
  const lookups = Array.from(worlds, world => world.activeSite.bind(world));
  return async request => {
    try {
      check(request.method === "POST" && request.url === url && authenticate(request) === true);
      const query = await read(request, 256);
      exact(query, ["key", "nonce", "through"]);
      const { nonce, through } = query;
      check(query.key === key && typeof nonce === "string" && uuid.test(nonce) && natural(through));
      check(allowed(id, scope, tags, through) === true);
      const sites = lookups.map(lookup => {
        const site = lookup(scope, tags, through);
        check(site === null || site.component === "server");
        return pair(site);
      });
      check(allowed(id, scope, tags, through) === true);
      return Response.json({ key, nonce, through, sites }, { headers });
    } catch {
      return new Response(null, { status: 403, headers });
    }
  };
}

async function requestSites({ binding, key, deployments }, through, signal) {
  const nonce = crypto.randomUUID();
  const response = await binding.fetch(new Request(url, {
    method: "POST", headers, redirect: "manual", signal, body: JSON.stringify({ key, nonce, through }),
  }));
  check(response.status === 200 && !response.redirected);
  const reply = await read(response, 4096);
  exact(reply, ["key", "nonce", "through", "sites"]);
  check(reply.key === key && reply.nonce === nonce && reply.through === through &&
    Array.isArray(reply.sites) && reply.sites.length === deployments.length);
  return reply.sites.map((site, i) => {
    if (site !== null) {
      exact(site, ["deployment", "instance"]);
      check(site.deployment === deployments[i]);
    }
    return pair(site);
  });
}

// Supply as activeSites. Read all authorities at one cutoff in configured
// order. A null slot is inactive. An absent slot invalidates the snapshot.
export function privateWorldRoster({ scope, tags: input, sources, allowed, signal, timeoutMs = 1500 }) {
  const tags = runScope(input);
  check(Array.isArray(sources) && bounded(sources.length) &&
    natural(timeoutMs) && timeoutMs > 0 && timeoutMs <= 10000);
  const plan = Array.from(sources, ({ id, deployments, binding }) => {
    check(typeof binding?.fetch === "function" && Array.isArray(deployments) &&
      bounded(deployments.length) && [...deployments].every(opaque));
    return { id, binding, deployments: [...deployments], key: assignment(scope, tags, id, deployments.length) };
  });
  check(new Set(plan.map(item => item.id)).size === plan.length &&
    bounded(plan.reduce((total, item) => total + item.deployments.length, 0)));
  return async (principal, release, through) => {
    const controller = new AbortController();
    let timer, stop;
    function authorize() {
      check(!signal?.aborted && !controller.signal.aborted);
      for (const { id } of plan) check(allowed(id, scope, tags, through) === true);
      check(!signal?.aborted && !controller.signal.aborted);
    }
    try {
      check(principal === scope && JSON.stringify(runScope(release)) === JSON.stringify(tags) && natural(through));
      authorize();
      const cancelled = new Promise((_, reject) => {
        stop = () => { controller.abort(); reject(Error("Private roster unavailable")); };
        signal?.addEventListener("abort", stop, { once: true });
        timer = setTimeout(stop, timeoutMs);
      });
      const replies = await Promise.race([cancelled,
        Promise.all(plan.map(item => requestSites(item, through, controller.signal)))]);
      const sites = replies.flat().filter(Boolean);
      check(new Set(sites.map(site => site.deployment + site.instance)).size === sites.length);
      authorize();
      return sites;
    } catch {
      throw Error("Private roster unavailable");
    } finally {
      clearTimeout(timer);
      if (stop) signal?.removeEventListener("abort", stop);
      controller.abort();
    }
  };
}
