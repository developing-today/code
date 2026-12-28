// Private test driver. Only the fixture accepts control commands. The
// roster protocol itself goes through a different URL on each binding.
import { build } from "esbuild";
import { createRequire } from "node:module";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { tag } from "./fixture.mjs";
import { version, worldPolicy } from "./world-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

async function actor(name, code) {
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../../", import.meta.url)), contents: `
      const scope = "${tag(60)}", ids = ["${tag(61)}", "${tag(62)}"], deployment = "${tag(63)}";
      const policy = ${JSON.stringify(worldPolicy())}, tags = policy.slots[0].tags;
      ${code}
      export default { fetch(request, env) {
        return env.DB.get(env.DB.idFromName("${name}")).fetch(request);
      } };
    ` }, bundle: true, write: false, format: "esm",
  });
  return { name, modules: [{ type: "ESModule", path: name + ".mjs", contents: outputFiles[0].text }],
    compatibilityDate: "2026-10-01", durableObjects: { DB: { className: "Actor", useSQLite: true } } };
}

function backend(index) {
  return actor("backend-" + index, `
    import { backendCapacity } from "./src/backend/capacity.mjs";
    import { hostedWorld } from "./src/backend/world.mjs";
    import { counterService } from "./src/backend/counter.mjs";
    import { serveWorldRoster } from "./src/backend/roster.mjs";
    const manifest = ${JSON.stringify(version(1, { idle: "freeze", stepMs: 86400000 }))};
    const id = ids[${index}], instance = policy.slots[${index}].instance;
    export class Actor {
      constructor(ctx) { this.ctx = ctx; }
      async fetch(request) {
        const storage = this.ctx.storage;
        const pool = backendCapacity({ storage, policy, allowed: () => true });
        let delivered;
        const world = hostedWorld({ storage, instance, pool, executor: counterService(),
          authority: { admitted: () => manifest, allowed: () => true,
            caller: () => ({ id: "${tag(180)}", artifact: manifest.clients[0], kind: "app" }) },
          metering: { scope, tags, slot: instance, version: manifest.version, artifact: manifest.artifact,
            deployment, instance: "${tag(71 + index)}", send(site, span) { delivered = { site, span }; } } });
        const url = new URL(request.url);
        if (url.hostname !== "fixture.invalid") {
          const serve = serveWorldRoster({ scope, tags, id, worlds: [world],
            authenticate: () => true, allowed: (key, principal) => key === id && principal === scope });
          return serve(request);
        }
        // Only this test path drives private state transitions.
        if (url.pathname === "/install") {
          world.install(manifest.version, null);
          await world.turn("join");
        } else if (url.pathname === "/pause") world.control("pause", 1);
        else if (url.pathname === "/resume") {
          world.control("resume", 2);
          await world.turn("join");
        } else if (url.pathname === "/turn") {
          const sequence = world.inspect().turns + 1;
          const result = await world.turn("call", { sequence, payload: "12345" });
          if (result.status !== "call" || !delivered) throw Error("Missing committed turn");
          return Response.json(delivered);
        } else throw Error("Invalid fixture action");
        return Response.json(true);
      }
    }
  `);
}

export async function rosterWorkers(t) {
  const collector = await actor("collector", `
    import { durableRunMeter, runMeterAlarm } from "./src/durable-run-meter.mjs";
    import { privateWorldRoster } from "./src/backend/roster.mjs";
    export class Actor {
      constructor(ctx, env) { this.ctx = ctx; this.env = env; }
      alarm() { return runMeterAlarm(this.ctx); }
      async fetch(request) {
        const { action, index, fault } = await request.json();
        const hosts = [this.env.FIRST, this.env.SECOND];
        let checked = 0;
        const read = privateWorldRoster({ scope, tags,
          sources: hosts.map((binding, i) => ({
            id: i && fault === "changed" ? "${tag(88)}" : ids[i], deployments: [deployment],
            binding: i && fault === "missing" ? { fetch: () => new Response(null, { status: 503 }) } : binding,
          })), allowed: () => ++checked <= 2 || fault !== "withdrawn" });
        const meter = durableRunMeter(this.ctx, { scope, tags,
          activeSites: (principal, release, through) =>
            read(principal, release, fault === "stale" ? through - 3600000 : through),
          allowed: (role, principal, release, site) => principal === scope && release.variantHash === tags.variantHash &&
            (role !== "aggregate" || fault !== "aggregate" || !checked) &&
            (role !== "span" || site.component === "server" && site.deployment === deployment) });
        if (action === "views") {
          try { return Response.json(await meter.views()); }
          catch { return Response.json("refused"); }
        }
        const response = await hosts[index].fetch("https://fixture.invalid/" + action);
        if (action !== "turn") return response;
        const { site, span } = await response.json();
        return Response.json(await meter.writer(site)(span));
      }
    }
  `);
  collector.serviceBindings = { FIRST: "backend-0", SECOND: "backend-1" };
  const path = await mkdtemp(join(tmpdir(), "id-roster-"));
  const options = { cf: {}, resourcePersistencePath: path, isolatedResourcePersistencePath: path,
    durableObjectsPersist: path, workers: [collector, await backend(0), await backend(1)] };
  let runtime;
  t.after(async () => {
    try { await runtime?.dispose(); } finally { await rm(path, { recursive: true, force: true }); }
  });
  async function restart() {
    await runtime?.dispose();
    runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
    await runtime.ready;
  }
  await restart();
  return { restart, call: async (action, index = 0, fault) => {
    const response = await runtime.dispatchFetch("https://fixture.test/", {
      method: "POST", body: JSON.stringify({ action, index, fault }) });
    if (response.status !== 200) throw Error("Fixture failed");
    return response.json();
  } };
}
