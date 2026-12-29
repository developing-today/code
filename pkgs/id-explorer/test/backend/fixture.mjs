// Test-only actor. Only this fixture accepts a simulated clock, policy,
// opaque principals and fault injection over a .test request.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { mkdtemp, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = require("miniflare");
export const tag = n => n.toString(16).padStart(64, "0");
export const cost = (fuel, memoryBytes = 1, bandwidthBytes = 1, timeMs = 1) =>
  ({ fuel, timeMs, memoryBytes, bandwidthBytes });
export const all = n => cost(n, n, n, n);
export function policy() {
  const slots = [
    ["a1", "garden", "east", "edge"], ["a2", "garden", "west", "operator"],
    ["b1", "grove", "east", "edge"], ["c1", "trail", "east", "operator"],
  ].map(([instance, backend, shard, host]) => ({ instance, backend, shard, host, ceiling: all(80),
    tags: { appId: backend, buildSha256: tag(11), variantHash: tag(12), cache: "warm", source: "backend" } }));
  return { windowMs: 1000, recentMs: 5000, pulseMs: 1000, maxPlayers: 16, capacity: all(100),
    budgets: ["garden", "grove", "trail"].map(backend => ({
      backend, base: all(30), increment: all(5), hard: all(85),
    })), slots };
}
export const receipt = ({ fuel, timeMs, memoryBytes, bandwidthBytes }) =>
  ({ source: "backend", elapsedMs: timeMs, outcome: "complete", partial: false, fuel, memoryBytes, bandwidthBytes });

export async function fixture(t, config = policy(), extra = "", dispatch = "", methods = "", serviceBindings = {}) {
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../../", import.meta.url)), contents: `
      import { backendCapacity } from "./src/backend/capacity.mjs";
      ${extra}
      export class Operator {
        constructor(ctx, env) { this.ctx = ctx; this.env = env; }
        ${methods}
        async fetch(request) {
          if (this.player && new URL(request.url).origin === "https://player.test") return this.player(request);
          const { action, args, at, policy, deny, interrupt, fault } = await request.json();
          try {
            const storage = this.ctx.storage;
            let reads = 0;
            const pool = backendCapacity({ storage, policy, now: () => at,
              allowed: role => role !== deny && (role !== interrupt || ++reads < 2) });
            ${dispatch}
            return Response.json(pool[action](...args));
          } catch (error) {
            if (error.message.endsWith("-refused") || error instanceof TypeError) return Response.json("refused");
            throw error;
          }
        }
      }
      export default { fetch(req, env) {
        return env.POOL.get(env.POOL.idFromName("operator-pool")).fetch(req);
      } };
    ` }, bundle: true, write: false, format: "esm", external: ["cloudflare:*", "node:*"],
  });
  const path = await mkdtemp(join(tmpdir(), "id-backend-"));
  let runtime;
  t.after(async () => {
    try { await runtime?.dispose(); } finally { await rm(path, { recursive: true, force: true }); }
  });
  async function restart() {
    await runtime?.dispose();
    const options = { cf: {}, resourcePersistencePath: path, isolatedResourcePersistencePath: path,
      durableObjectsPersist: path, workers: [{
        name: "backend-fixture", serviceBindings, compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
        modules: [{ type: "ESModule", path: "backend.mjs", contents: outputFiles[0].text }],
        durableObjects: { POOL: { className: "Operator", useSQLite: true } },
      }] };
    runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
    await runtime.ready;
  }
  await restart();
  const send = async (action, args = [], at = 0, overrides = {}) => {
    const response = await runtime.dispatchFetch("https://backend.test/fixture", {
      method: "POST", body: JSON.stringify({ action, args, at, policy: config, ...overrides }),
    });
    assert.equal(response.status, 200);
    return response.json();
  };
  return { send, restart, fetch: (url, init) => runtime.dispatchFetch(url, init) };
}
