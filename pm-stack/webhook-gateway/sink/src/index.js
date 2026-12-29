// webhook-gateway-sink — tiny stand-in receiver used to prove the gateway's
// ordered durable replay. Every POST is recorded in KV with a monotonic
// sequence key, so the arrival order can be read back and compared with
// the gateway ledger's received order. Returns 200 on success.
//
// GET /         -> text list of recorded arrivals (sequence, gateway id,
//                  github delivery id, event, received-at)
// POST /reset   -> clears the log (test hygiene)

export default {
  async fetch(request, env) {
    const url = new URL(request.url);

    if (request.method === "POST" && url.pathname === "/reset") {
      const list = await env.SINK_LOG.list();
      // The KV binding has no array-delete form, so issue the batch's
      // deletes concurrently instead of one awaited delete per key.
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
      await env.SINK_LOG.put(`arrivals/${seq}-${rand}`, JSON.stringify(record));
      return new Response(JSON.stringify({ ok: true }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }

    if (request.method === "GET" && url.pathname === "/") {
      const list = await env.SINK_LOG.list({ prefix: "arrivals/" });
      const lines = [];
      for (const key of list.keys) {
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
