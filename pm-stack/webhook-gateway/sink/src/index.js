// webhook-gateway-sink — tiny stand-in receiver used to prove the gateway's
// ordered durable replay. Every POST is recorded in KV with a monotonic
// sequence key, so the arrival order can be read back and compared with
// the gateway ledger's received order. Returns 200 on success.
//
// GET /         -> text list of recorded arrivals (sequence, gateway id,
//                  github delivery id, event, received-at)
// POST /reset   -> clears the log (test hygiene)
//
// KV census C (#37270, 2027-01-02): arrivals had no TTL and the
// namespace had grown to 323,864 keys / 116.8 MB — 97% of the
// account's KV storage — while GET / paid one billed read per
// listed key. New arrivals expire after 7 days (expiry is free;
// deleting the backlog would bill one delete per key) and carry
// the record in list metadata, so GET / needs zero reads for
// them. Legacy keys without metadata fall back to a per-key get.

const ARRIVAL_TTL_S = 7 * 24 * 3600;

export default {
  async fetch(request, env) {
    const url = new URL(request.url);

    if (request.method === "POST" && url.pathname === "/reset") {
      const list = await env.SINK_LOG.list();
      // The KV binding has no array-delete form, so issue the batch's
      // deletes concurrently instead of one awaited delete per key.
      // One list page only, deliberately: reset is test hygiene, and
      // draining a six-figure backlog here would bill a delete per
      // key; TTL expiry retires the rest for free.
      await Promise.all(list.keys.map((key) => env.SINK_LOG.delete(key.name)));
      return new Response("reset\n", { status: 200 });
    }

    if (request.method === "POST") {
      const body = await request.text();
      const seq = String(Date.now()).padStart(15, "0");
      const rand = Math.random().toString(36).slice(2, 8);
      const record = {
        arrived_at: new Date().toISOString(),
        gateway_id: request.headers.get("x-webhook-gateway-id"),
        delivery_id: request.headers.get("x-github-delivery"),
        event: request.headers.get("x-github-event"),
        gateway_received_at: request.headers.get("x-webhook-gateway-received-at"),
        body_chars: body.length,
      };
      await env.SINK_LOG.put(`arrivals/${seq}-${rand}`, JSON.stringify(record), {
        expirationTtl: ARRIVAL_TTL_S,
        metadata: record,
      });
      return new Response(JSON.stringify({ ok: true }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }

    if (request.method === "GET" && url.pathname === "/") {
      const list = await env.SINK_LOG.list({ prefix: "arrivals/" });
      const lines = [];
      for (const key of list.keys) {
        if (key.metadata && typeof key.metadata === "object") {
          lines.push(JSON.stringify(key.metadata));
          continue;
        }
        const v = await env.SINK_LOG.get(key.name);
        if (v) lines.push(v);
      }
      return new Response(lines.join("\n") + "\n", {
        status: 200,
        headers: { "content-type": "text/plain" },
      });
    }

    return new Response("not found\n", { status: 404 });
  },
};
