var __defProp = Object.defineProperty;
var __name = (target, value) => __defProp(target, "name", { value, configurable: true });

// src/index.js
var RELEVANT_HEADERS = [
  "content-type",
  "user-agent",
  "x-github-event",
  "x-github-delivery",
  "x-github-hook-id",
  "x-github-hook-installation-target-type",
  "x-github-hook-installation-target-id"
];
function timingSafeEqual(a, b) {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}
__name(timingSafeEqual, "timingSafeEqual");
async function hmacHex(secret, bodyText) {
  const key = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"]
  );
  const sig = await crypto.subtle.sign(
    "HMAC",
    key,
    new TextEncoder().encode(bodyText)
  );
  return [...new Uint8Array(sig)].map((b) => b.toString(16).padStart(2, "0")).join("");
}
__name(hmacHex, "hmacHex");
function json(data, status = 200) {
  return new Response(JSON.stringify(data), {
    status,
    headers: { "content-type": "application/json" }
  });
}
__name(json, "json");
function adminAuthorized(request, env) {
  const auth = request.headers.get("authorization") || "";
  const expected = `Bearer ${env.ADMIN_TOKEN}`;
  return auth.length === expected.length && timingSafeEqual(auth, expected);
}
__name(adminAuthorized, "adminAuthorized");
async function enqueuePending(env, limit = 100) {
  const { results } = await env.DB.prepare(
    `SELECT id FROM deliveries
     WHERE status = 'pending'
     ORDER BY received_at ASC, id ASC
     LIMIT ?`
  ).bind(limit).all();
  for (const row of results) {
    await env.DELIVERY_QUEUE.send({ ledgerId: row.id });
  }
  return results.length;
}
__name(enqueuePending, "enqueuePending");
async function handleGitHub(request, env) {
  const rawBody = await request.text();
  const signature = request.headers.get("x-hub-signature-256") || "";
  const expected = "sha256=" + await hmacHex(env.GITHUB_SECRET, rawBody);
  if (!timingSafeEqual(signature, expected)) {
    return json({ error: "invalid signature" }, 401);
  }
  const eventType = request.headers.get("x-github-event") || "unknown";
  const deliveryId = request.headers.get("x-github-delivery") || `no-delivery-id-${crypto.randomUUID()}`;
  const receivedAt = (/* @__PURE__ */ new Date()).toISOString();
  let repo = null;
  try {
    const parsed = JSON.parse(rawBody);
    repo = parsed?.repository?.full_name ?? null;
  } catch {
  }
  const headers = {};
  for (const name of RELEVANT_HEADERS) {
    const v = request.headers.get(name);
    if (v !== null) headers[name] = v;
  }
  const payloadKey = `github/${deliveryId}.json`;
  await env.PAYLOADS.put(payloadKey, rawBody, {
    httpMetadata: { contentType: "application/json" },
    customMetadata: { event: eventType, repo: repo ?? "", receivedAt }
  });
  const insert = await env.LEDGER.appendDelivery({
    sender: "github",
    repo,
    eventType,
    deliveryId,
    receivedAt,
    payloadKey,
    headers: JSON.stringify(headers)
  });
  if (insert && insert.id) {
    await env.DELIVERY_QUEUE.send({ ledgerId: insert.id });
    return json({ accepted: true, id: insert.id, delivery_id: deliveryId }, 202);
  }
  return json({ accepted: true, duplicate: true, delivery_id: deliveryId }, 202);
}
__name(handleGitHub, "handleGitHub");
async function attemptDelivery(env, ledgerId) {
  const row = await env.DB.prepare(
    `SELECT * FROM deliveries WHERE id = ?`
  ).bind(ledgerId).first();
  if (!row || row.status === "delivered") return { skipped: true };
  const obj = await env.PAYLOADS.get(row.payload_key);
  if (!obj) {
    await env.DB.prepare(
      `UPDATE deliveries SET attempts = attempts + 1, last_attempt_at = ?,
       last_error = 'payload missing in R2' WHERE id = ?`
    ).bind((/* @__PURE__ */ new Date()).toISOString(), ledgerId).run();
    return { failed: true, error: "payload missing in R2" };
  }
  const body = await obj.text();
  const storedHeaders = row.headers ? JSON.parse(row.headers) : {};
  const outboundHeaders = {
    "content-type": storedHeaders["content-type"] || "application/json",
    "x-github-event": row.event_type,
    "x-github-delivery": row.delivery_id,
    "x-webhook-gateway-id": String(row.id),
    "x-webhook-gateway-received-at": row.received_at
  };
  if (storedHeaders["user-agent"]) {
    outboundHeaders["user-agent"] = storedHeaders["user-agent"];
  }
  const now = (/* @__PURE__ */ new Date()).toISOString();
  try {
    const init = { method: "POST", headers: outboundHeaders, body };
    let resp;
    if (env.TARGET_URL.startsWith("service://")) {
      const binding = env[env.TARGET_URL.slice("service://".length)];
      if (!binding) throw new Error(`unknown service binding in TARGET_URL`);
      resp = await binding.fetch("https://inward.invalid/", init);
    } else {
      resp = await fetch(env.TARGET_URL, init);
    }
    await resp.text().catch(() => {
    });
    if (resp.status >= 200 && resp.status < 300) {
      await env.DB.prepare(
        `UPDATE deliveries SET status = 'delivered', attempts = attempts + 1,
         last_attempt_at = ?, delivered_at = ?, last_error = NULL
         WHERE id = ?`
      ).bind(now, now, ledgerId).run();
      return { delivered: true, status: resp.status };
    }
    await env.DB.prepare(
      `UPDATE deliveries SET attempts = attempts + 1, last_attempt_at = ?,
       last_error = ? WHERE id = ?`
    ).bind(now, `HTTP ${resp.status}`, ledgerId).run();
    return { failed: true, error: `HTTP ${resp.status}` };
  } catch (err) {
    await env.DB.prepare(
      `UPDATE deliveries SET attempts = attempts + 1, last_attempt_at = ?,
       last_error = ? WHERE id = ?`
    ).bind(now, String(err && err.message ? err.message : err), ledgerId).run();
    return { failed: true, error: String(err) };
  }
}
__name(attemptDelivery, "attemptDelivery");
var index_default = {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (request.method === "GET" && url.pathname === "/health") {
      return json({ ok: true, service: "webhook-gateway" });
    }
    if (request.method === "POST" && url.pathname === "/webhooks/github") {
      return handleGitHub(request, env);
    }
    if (request.method === "POST" && url.pathname === "/admin/replay") {
      if (!adminAuthorized(request, env)) {
        return json({ error: "unauthorized" }, 401);
      }
      const count = await enqueuePending(env, 500);
      return json({ replayed: count });
    }
    if (request.method === "GET" && url.pathname === "/admin/status") {
      if (!adminAuthorized(request, env)) {
        return json({ error: "unauthorized" }, 401);
      }
      const counts = await env.DB.prepare(
        `SELECT status, COUNT(*) AS n FROM deliveries GROUP BY status`
      ).all();
      const recent = await env.DB.prepare(
        `SELECT id, sender, repo, event_type, delivery_id, received_at,
                status, attempts, last_error, delivered_at
         FROM deliveries ORDER BY received_at DESC, id DESC LIMIT 20`
      ).all();
      return json({
        target_url: env.TARGET_URL,
        counts: counts.results,
        recent: recent.results
      });
    }
    return json({ error: "not found" }, 404);
  },
  async queue(batch, env) {
    for (const message of batch.messages) {
      const ledgerId = message.body && message.body.ledgerId;
      if (typeof ledgerId !== "number") {
        message.ack();
        continue;
      }
      const result = await attemptDelivery(env, ledgerId);
      if (result.failed) {
        const row = await env.DB.prepare(
          `SELECT attempts FROM deliveries WHERE id = ?`
        ).bind(ledgerId).first();
        const attempts = row ? row.attempts : 1;
        const delaySeconds = Math.min(60 * 2 ** Math.min(attempts, 5), 1800);
        message.retry({ delaySeconds });
      } else {
        message.ack();
      }
    }
  },
  async scheduled(event, env, ctx) {
    const staleBefore = new Date(Date.now() - 10 * 60 * 1e3).toISOString();
    const { results } = await env.DB.prepare(
      `SELECT id FROM deliveries
       WHERE status = 'pending'
         AND (last_attempt_at IS NULL OR last_attempt_at < ?)
       ORDER BY received_at ASC, id ASC
       LIMIT 100`
    ).bind(staleBefore).all();
    for (const row of results) {
      await env.DELIVERY_QUEUE.send({ ledgerId: row.id });
    }
    if (results.length > 0) {
      console.log(`sweeper re-enqueued ${results.length} pending deliveries`);
    }
    const deliveredBefore = new Date(
      Date.now() - 30 * 24 * 60 * 60 * 1e3
    ).toISOString();
    const expired = await env.DB.prepare(
      `SELECT id, payload_key FROM deliveries
       WHERE status = 'delivered'
         AND delivered_at IS NOT NULL
         AND delivered_at < ?
         AND payload_deleted_at IS NULL
       ORDER BY delivered_at ASC, id ASC
       LIMIT 1000`
    ).bind(deliveredBefore).all();
    if (expired.results.length > 0) {
      await env.PAYLOADS.delete(expired.results.map((row) => row.payload_key));
      const placeholders = expired.results.map(() => "?").join(", ");
      await env.DB.prepare(
        `UPDATE deliveries SET payload_deleted_at = ?
         WHERE id IN (${placeholders}) AND payload_deleted_at IS NULL`
      ).bind((/* @__PURE__ */ new Date()).toISOString(), ...expired.results.map((row) => row.id)).run();
    }
    if (expired.results.length > 0) {
      console.log(`sweeper deleted ${expired.results.length} expired delivered payloads`);
    }
  }
};
export {
  index_default as default
};
//# sourceMappingURL=index.js.map
