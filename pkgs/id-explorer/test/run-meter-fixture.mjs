import assert from "node:assert/strict";
import { createHash } from "node:crypto";
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
// The permissions and clock are test inputs only. Recreate the host meter
// for each request to ensure no in-memory history can satisfy this oracle.
export async function sqliteMeter(t, tags) {
  const { build } = await import("esbuild");
  const { createRequire } = await import("node:module");
  const { fileURLToPath } = await import("node:url");
  const require = createRequire(import.meta.url);
  const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import { runMeterStore } from "./src/run-meter-store.mjs";
      import { durableRunMeter, runMeterAlarm } from "./src/durable-run-meter.mjs";
      import { collectListingRun } from "./src/listing-collector.mjs";
      export class Collector {
        constructor(ctx) { this.ctx = ctx; this.storage = ctx.storage; }
        async alarm() { await runMeterAlarm(this.ctx); }
        async fetch(req) {
          const { action, scope, tags, at, roles, args, options, durable, failSchedule } = await req.json();
          try {
            const readings = [];
            const now = () => {
              const value = at === null ? Date.now() : at;
              readings.push(value);
              return value;
            };
            if (action === "inspect") {
              const stats = this.storage.sql.exec("SELECT count(*) AS rows,min(at) AS oldest FROM run_sample").one();
              return Response.json({ ...stats, deadline: await this.storage.getAlarm() });
            }
            if (action === "wake") {
              await runMeterAlarm(this.ctx, now);
              return Response.json(true);
            }
            const config = { storage: this.storage, scope, tags, now,
              allowed: role => roles.includes(role), ...options };
            if (roles.includes("roster")) {
              config.activeSites = (principal, release, through) => {
                if (principal !== scope || release.variantHash !== tags.variantHash || through !== at)
                  throw Error("roster scope");
                if (roles.includes("withdraw")) roles.splice(0);
                return options.sites;
              };
            }
            if (roles.includes("private-service"))
              config.allowContribution = member => member === scope && roles.includes("contribute");
            const ctx = !failSchedule ? this.ctx : {
              blockConcurrencyWhile: f => this.ctx.blockConcurrencyWhile(f),
              storage: { sql: this.storage.sql, transactionSync: f => this.storage.transactionSync(f),
                getAlarm: () => this.storage.getAlarm(), setAlarm: () => Promise.reject(Error("outage")) },
            };
            if (action === "listing") return Response.json(await collectListingRun(ctx, config, ...args));
            const meter = durable ? durableRunMeter(ctx, config) : runMeterStore(config);
            if (action === "timed") {
              const accepted = await meter.observe(...args);
              return Response.json({ accepted, readings });
            }
            if (action === "span") return Response.json(await meter.writer(args[0])(args[1]));
            return Response.json(await meter[action](...args));
          } catch { return new Response(null, { status: 403 }); }
        }
      }
      export default { fetch(req, env) {
        return env.LOG.get(env.LOG.idFromName("principal-and-variant")).fetch(req);
      } };
    ` }, bundle: true, write: false, format: "esm",
  });
  const options = { cf: {}, workers: [{
    name: "run-test", modules: [{ type: "ESModule", path: "internal.mjs", contents: outputFiles[0].text }],
    compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
    durableObjects: { LOG: { className: "Collector", useSQLite: true } },
  }] };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  return async (action, args, overrides = {}) => {
    const body = { action, scope: sha("principal"), tags, at: 4000, args,
      roles: ["aggregate", "receipts", "prune", "write"],
      options: { retentionMs: 2000, capacity: 3, frameCapacity: 4 }, ...overrides };
    const response = await mf.dispatchFetch("https://run.test/", { method: "POST", body: JSON.stringify(body) });
    if (response.status === 403) return "refused";
    assert.equal(response.status, 200);
    return response.json();
  };
}
