import { fetchSessionActivity } from "./src/session-activity.ts";
import { primeActivityCounts, buildQuotaAnalytics } from "./src/analytics-store.ts";
import { writeFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const payload = {
  tools: [{ name: "shell", count: 3 }],
  skills: [{ name: "diagnosing-bugs", count: 2 }],
  fleetShellCommands: ["fleet queue dispatch"],
  sessions: { total: 3, roots: 2, subs: 1 },
  userTurns: 3,
};
const server = Bun.serve({
  port: 0,
  fetch(req) {
    const url = new URL(req.url);
    console.log("SERVER HIT:", url.pathname, "auth:", req.headers.get("authorization"));
    if (url.pathname !== "/api/experimental/session/activity") return new Response("nf", { status: 404 });
    return Response.json({ data: payload });
  },
});
const target = { baseUrl: `http://127.0.0.1:${server.port}`, password: "pw" };
console.log("target:", target.baseUrl);
try {
  const direct = await fetchSessionActivity(target, { since: 1, until: 2 });
  console.log("DIRECT FETCH OK:", JSON.stringify(direct));
} catch (e) {
  console.log("DIRECT FETCH FAILED:", String(e));
}
const dir = mkdtempSync(join(tmpdir(), "probe-"));
const qcp = join(dir, "quota-current.json");
writeFileSync(qcp, JSON.stringify({ providers: [{ providerId: "mistral", credentialId: "cred-1" }] }));
let settle!: () => void;
const settled = new Promise<void>((r) => { settle = r; });
const started = primeActivityCounts(target, join(dir, "ledger"), join(dir, "fleet.jsonl"), settle);
console.log("prime started:", started);
await settled;
console.log("prime settled");
const analytics = buildQuotaAnalytics({
  quota: { pools: [{ id: "mistral", provider: "mistral", plan: "test", state: "ok", windows: [] }], burn: [], choices: { hasHeadroom: [], burnBeforeReset: [], doNotStart: [] } } as never,
  usage: { services: [], uninstrumentedServices: [], payg: [], charges: [], attention: [], domains: null, subscriptions: [], history: {} } as never,
  quotaCurrentPath: qcp,
  routeApi: target,
  mcpxCallLedgerDir: join(dir, "ledger"),
  fleetInvocationLedgerFile: join(dir, "fleet.jsonl"),
});
console.log("dbAvailable:", analytics.dbAvailable);
console.log("activity7d:", JSON.stringify(analytics.activity7d));
server.stop(true);
