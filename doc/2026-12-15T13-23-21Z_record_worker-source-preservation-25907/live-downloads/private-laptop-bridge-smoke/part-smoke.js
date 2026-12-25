var __defProp = Object.defineProperty;
var __name = (target, value) => __defProp(target, "name", { value, configurable: true });

// smoke.mjs
import { WorkerEntrypoint } from "cloudflare:workers";
var reply = /* @__PURE__ */ __name((status) => new Response(status === 200 ? "private-bridge-smoke-v1\n" : "denied\n", {
  status,
  headers: { "cache-control": "no-store", "content-type": "text/plain", "x-content-type-options": "nosniff" }
}), "reply");
var GatewayMiddleware = class extends WorkerEntrypoint {
  static {
    __name(this, "GatewayMiddleware");
  }
  async handle(request, context, _next) {
    const { ENABLED, GATEWAY_HOST: host, GATEWAY_ACCOUNT_ID: account, GATEWAY_POLICY_ID: policy, START_MS: start, END_MS: end } = this.env;
    const now = Date.now(), begins = Number(start), ends = Number(end);
    if (ENABLED !== "true" || !/^\d{13}$/.test(start || "") || !/^\d{13}$/.test(end || "") || ends <= begins || ends - begins > 6e5 || now < begins || now >= ends) return reply(503);
    if (typeof host !== "string" || host.length > 253 || host.split(".").some((x) => x.length > 63) || !/^(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+[a-z]{2,63}$/.test(host) || !/^[0-9a-f]{32}$/.test(account || "") || !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(policy || "")) return reply(503);
    const expected = `https://${host}/smoke/v1`;
    if (request.method !== "GET" || request.url !== expected || request.body !== null || [...request.headers.keys()].some((h) => ["authorization", "proxy-authorization", "cookie", "upgrade"].includes(h) || h.startsWith("x-bridge-"))) return reply(403);
    if (!context || context.accountId !== account || context.policyId !== policy || context.host !== host || context.uri !== expected || context.sni !== void 0 && context.sni !== host) return reply(403);
    return reply(200);
  }
};
var smoke_default = { fetch() {
  return reply(403);
} };
export {
  GatewayMiddleware,
  smoke_default as default
};
//# sourceMappingURL=smoke.js.map
