// developing-today-backup — GitHub App webhook receiver + laptop queue.
//
// POST /github        GitHub webhook. Verifies X-Hub-Signature-256 (HMAC
//                     SHA-256 with GITHUB_WEBHOOK_SECRET), stores
//                     {id, repo, event, action, ts} in KV (TTL 7 days).
// GET  /queue         Bearer DRAIN_BEARER. Returns a page; ?cursor follows.
// POST /queue/ack     Bearer DRAIN_BEARER. Body {"ids":[...]} deletes them.
// GET  /health        Liveness.
// GET  /version       Unauthenticated; {ok, service, version} naming
//                     the deployed commit from the VERSION var
//                     (#15793 criterion 1; "unknown" unstamped).
//
// Events are a freshness signal only; the weekly reconcile sweep in
// ../bin/reconcile.py is the correctness floor, so a lost event is not
// lost data. Source of truth: developing-today/code infra/github-backup.

const enc = new TextEncoder();

// KV bulk chunk width (#5496): the binding's get(keys[]) accepts at
// most 100 keys per call; the ack path reuses the same width for its
// parallel delete fan-out.
const KV_BULK_CHUNK = 100;

// Bounded webhook body read (#11335): GitHub caps payloads at 25 MB,
// so a declared or streamed body over that is refused before it is
// buffered whole. The HMAC check below stays the authority.
const MAX_WEBHOOK_BODY_BYTES = 25 * 1024 * 1024;

async function readBodyUpTo(req, limit) {
  const declared = req.headers.get("Content-Length");
  if (declared !== null && Number(declared) > limit) return null;
  if (!req.body) return "";
  const reader = req.body.getReader();
  const chunks = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > limit) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const bytes = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return new TextDecoder().decode(bytes);
}

async function hmacHex(secret, body) {
  const key = await crypto.subtle.importKey(
    "raw", enc.encode(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  const sig = await crypto.subtle.sign("HMAC", key, enc.encode(body));
  return [...new Uint8Array(sig)].map(b => b.toString(16).padStart(2, "0")).join("");
}

// The /version answer (#15793 criterion 1): the deployed commit from
// the VERSION var deploy.mjs stamps per deploy, or "unknown" when a
// deploy carried no stamp (the wrangler.toml [vars] default) — the
// edge probe records the commit only when one is named.
export function versionAnswer(env) {
  const version = typeof env?.VERSION === "string" && env.VERSION.trim() ? env.VERSION.trim() : "unknown";
  return { ok: true, service: "developing-today-backup", version };
}

function authed(req, env) {
  const h = req.headers.get("Authorization") || "";
  return env.DRAIN_BEARER && h === `Bearer ${env.DRAIN_BEARER}`;
}

export default {
  async fetch(req, env) {
    const url = new URL(req.url);
    if (url.pathname === "/version") {
      // Unauthenticated and ahead of every gated route: it reads no
      // KV and no secret, so no gate rationale is touched (#15793).
      if (req.method !== "GET") return new Response("method not allowed", { status: 405 });
      return Response.json(versionAnswer(env));
    }
    if (url.pathname === "/health") return new Response("ok");
    if (url.pathname === "/github" && req.method === "POST") {
      // Fail closed on a misconfigured deployment (#6951): without a
      // secret the HMAC key is zero-length and importKey throws for
      // every delivery, leaving an opaque 500 that names nothing.
      if (!env.GITHUB_WEBHOOK_SECRET) {
        return new Response("webhook secret not configured", { status: 500 });
      }
      const body = await readBodyUpTo(req, MAX_WEBHOOK_BODY_BYTES);
      if (body === null) return new Response("payload too large", { status: 413 });
      const given = (req.headers.get("X-Hub-Signature-256") || "").replace("sha256=", "");
      const expect = await hmacHex(env.GITHUB_WEBHOOK_SECRET, body);
      let diff = given.length ^ expect.length;
      for (let i = 0; i < expect.length; i++)
        diff |= (given.charCodeAt(i) || 0) ^ expect.charCodeAt(i);
      if (diff !== 0) return new Response("bad signature", { status: 401 });
      let payload = {};
      try { payload = JSON.parse(body); } catch { /* ping has form encoding sometimes */ }
      const event = req.headers.get("X-GitHub-Event") || "unknown";
      if (event === "ping") return new Response("pong");
      // A JSON null body parses to null (#6951): every other
      // non-object shape already lands on the 202 below.
      const repo = payload?.repository && payload.repository.full_name;
      if (!repo) return new Response("no repository in payload", { status: 202 });
      const id = `${Date.now()}-${crypto.randomUUID()}`;
      const record = {
        id, repo, event, action: payload.action || null,
        ts: new Date().toISOString(),
      };
      // The event rides in KV metadata too (#37270): list() returns
      // metadata with the key, so /queue needs no per-key read —
      // KV bulk reads are billed per key, and GHB_EVENTS reads were
      // ~103k/7d. Metadata is capped at 1024 bytes; an oversized
      // record (a very long repo name) simply omits it and /queue
      // falls back to reading that key's value.
      const encoded = JSON.stringify(record);
      const options = { expirationTtl: 7 * 24 * 3600 };
      if (enc.encode(encoded).byteLength <= 1024) options.metadata = record;
      await env.GHB_EVENTS.put("ev:" + id, encoded, options);
      return new Response("queued", { status: 202 });
    }
    if (url.pathname === "/queue" && req.method === "GET") {
      if (!authed(req, env)) return new Response("unauthorized", { status: 401 });
      const cursor = url.searchParams.get("cursor");
      const options = { prefix: "ev:", limit: 500 };
      if (cursor) options.cursor = cursor;
      const list = await env.GHB_EVENTS.list(options);
      // Events written with metadata (#37270) come back with the
      // list itself — zero KV reads. Keys without metadata (written
      // before that change, or oversized) fall back to bulk reads
      // (#5496): get() with an array of keys returns as a unit; the
      // per-key loop it replaced made a 500-event page take ~50s —
      // at the drainer's 60s per-request timeout. Bulk reads are
      // still billed per key, which is why metadata is the default.
      const events = new Array(list.keys.length).fill(null);
      const missing = [];
      list.keys.forEach((k, i) => {
        if (k.metadata && typeof k.metadata === "object") events[i] = k.metadata;
        else missing.push([i, k.name]);
      });
      for (let i = 0; i < missing.length; i += KV_BULK_CHUNK) {
        const chunk = missing.slice(i, i + KV_BULK_CHUNK);
        const values = await env.GHB_EVENTS.get(chunk.map(([, name]) => name));
        for (const [index, name] of chunk) {
          const v = values.get(name);
          if (v !== null && v !== undefined) {
            try {
              events[index] = JSON.parse(v);
            } catch {
              return new Response(`invalid JSON stored for queue key ${name}`, { status: 500 });
            }
          }
        }
      }
      return Response.json({
        events: events.filter((e) => e !== null),
        cursor: list.cursor || null,
        list_complete: list.list_complete,
      });
    }
    if (url.pathname === "/queue/ack" && req.method === "POST") {
      if (!authed(req, env)) return new Response("unauthorized", { status: 401 });
      let body;
      try {
        body = await req.json();
      } catch {
        return Response.json({ error: "request body must be valid JSON" }, { status: 400 });
      }
      if (!body || typeof body !== "object" || Array.isArray(body)) {
        return Response.json({ error: "request body must be an object with an ids array" }, { status: 400 });
      }
      const { ids } = body;
      if (!Array.isArray(ids) || ids.some((id) => typeof id !== "string" || id.trim().length === 0)) {
        return Response.json({ error: "ids must be an array of non-empty strings" }, { status: 400 });
      }
      const keys = ids.map((id) => "ev:" + id);
      // The binding has no bulk delete, so fan the per-key deletes
      // out in parallel chunks (#5496): sequential awaits needed
      // ~50s for the drainer's 500-id ack batches and timed it out
      // mid-ack. Deletes are idempotent, so a chunk that fails
      // partway is safe — the drainer retries what remains.
      for (let i = 0; i < keys.length; i += KV_BULK_CHUNK) {
        const chunk = keys.slice(i, i + KV_BULK_CHUNK);
        await Promise.all(chunk.map((k) => env.GHB_EVENTS.delete(k)));
      }
      return Response.json({ acked: keys.length });
    }
    return new Response("not found", { status: 404 });
  },
};
