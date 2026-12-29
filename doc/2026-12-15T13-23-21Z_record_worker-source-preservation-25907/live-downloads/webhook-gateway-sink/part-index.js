// src/index.js
var index_default = {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (request.method === "POST" && url.pathname === "/reset") {
      const list = await env.SINK_LOG.list();
      for (const key of list.keys) await env.SINK_LOG.delete(key.name);
      return new Response("reset\n", { status: 200 });
    }
    if (request.method === "POST") {
      const body = await request.text();
      const seq = String(Date.now()).padStart(15, "0");
      const rand = Math.random().toString(36).slice(2, 8);
      const record = {
        arrived_at: (/* @__PURE__ */ new Date()).toISOString(),
        gateway_id: request.headers.get("x-webhook-gateway-id"),
        delivery_id: request.headers.get("x-github-delivery"),
        event: request.headers.get("x-github-event"),
        gateway_received_at: request.headers.get("x-webhook-gateway-received-at"),
        body_chars: body.length
      };
      await env.SINK_LOG.put(`arrivals/${seq}-${rand}`, JSON.stringify(record));
      return new Response(JSON.stringify({ ok: true }), {
        status: 200,
        headers: { "content-type": "application/json" }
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
        headers: { "content-type": "text/plain" }
      });
    }
    return new Response("not found\n", { status: 404 });
  }
};
export {
  index_default as default
};
//# sourceMappingURL=index.js.map
