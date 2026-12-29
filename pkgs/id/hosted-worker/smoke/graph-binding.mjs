// A private workerd front door, the real D1 tenancy schema, and a separate
// service Worker. Fixture identities and grants live only in this process.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { readdir, readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const internal = createRequire(require.resolve("wrangler"));
const { Miniflare, convertV4MiniflareOptions, Log, LogLevel } = internal("miniflare");
const { build } = internal("esbuild");
const random = (bytes = 32) => randomBytes(bytes).toString("hex");

async function bundle(source) {
  const { outputFiles } = await build({
    entryPoints: [fileURLToPath(new URL(source, import.meta.url))],
    format: "esm", bundle: true, write: false, external: ["cloudflare:*", "node:*"],
  });
  return [{ type: "ESModule", path: "worker.mjs", contents: outputFiles[0].text }];
}

async function provision(db, nodes) {
  const folder = new URL("../tenancy/migrations/", import.meta.url);
  const files = (await readdir(folder)).filter(name => name.endsWith(".sql")).sort();
  for (const file of files) {
    const script = await readFile(new URL(file, folder), "utf8");
    const statements = script.replace(/--[^\n]*/g, "").split(";").map(sql => sql.trim()).filter(Boolean);
    await db.batch(statements.map(sql => db.prepare(sql)));
  }
  const schema = await db.prepare("SELECT value FROM meta WHERE name='schema_version'").first("value");
  assert.equal(Number(schema), files.length);
  for (const { bindingId, jurisdiction, irohId } of nodes) {
    const now = new Date().toISOString();
    await db.batch([
      db.prepare("INSERT INTO account(account_id,sub,created_at,state,tier) VALUES(?,?,?,'active','fixture')")
        .bind(bindingId, random(), now),
      db.prepare("INSERT INTO binding(binding_id,account_id,iroh_id,status,bound_at) VALUES(?,?,?,'active',?)")
        .bind(bindingId, bindingId, irohId, now),
      db.prepare(`INSERT INTO tenant_db(tenant_id,participant_kind,jurisdiction,backend,state,schema_version,created_at)
        VALUES(?,'user_hosted',?,'redb','active',1,?)`).bind(bindingId, jurisdiction, now),
    ]);
  }
}

export async function graphBinding(origin = "http://127.0.0.1:3000", callers = [random(), random()], memberKeys) {
  const addresses = new URL(origin);
  assert.ok(addresses.protocol === "http:" && addresses.hostname === "127.0.0.1" && addresses.origin === origin);
  const nodes = ["us", "eu"].map((jurisdiction, i) => ({ bindingId: random(16), token: callers[i], jurisdiction }));
  // Only the provisioned registry and the admitted roster know these
  // member keys. The front door attests the binding and jurisdiction.
  if (memberKeys !== undefined) {
    assert.ok(Array.isArray(memberKeys) && memberKeys.length === nodes.length &&
      new Set(memberKeys).size === nodes.length && memberKeys.every(id => /^[a-f0-9]{64}$/.test(id)));
  }
  const members = nodes.map(({ bindingId, jurisdiction }, i) => ({
    bindingId, jurisdiction, irohId: memberKeys ? memberKeys[i] : random(),
  }));
  const key = random(), issuer = "https://id.invalid", audience = "graph-fixture";
  const identity = {
    FRONT_DOOR_CALLERS: JSON.stringify(nodes),
    GRAPH_CALLER_CONTEXT_SECRET: key, GRAPH_CALLER_CONTEXT_ISSUER: issuer, GRAPH_CALLER_CONTEXT_AUDIENCE: audience,
    REGISTRY_CACHE_TTL_MS: "5000",
  };
  const config = await readFile(new URL("../wrangler.deploy.toml", import.meta.url), "utf8");
  assert.match(config, /^main = "src\/worker\.ts"$/m);
  const compatibilityDate = config.match(/^compatibility_date = "([0-9-]+)"$/m)[1];
  const front = {
    name: "front", compatibilityDate, modules: await bundle("../src/worker.ts"), bindings: identity,
    d1Databases: { TENANCY_DB: "private-tenancy" }, serviceBindings: { GRAPH_SESSION_SERVICE: "graph-receiver" },
  };
  const receiver = {
    name: "graph-receiver", compatibilityDate, modules: await bundle("./graph-service-fixture.mjs"),
    bindings: {
      ISSUER: issuer, AUDIENCE: audience, SERVICE_KEY: key, ORIGIN: origin,
      MEMBERS: JSON.stringify(members),
    },
    d1Databases: { TENANCY_DB: "private-tenancy" },
    durableObjects: { AUTHORITY: { className: "PrivateSession", useSQLite: true } },
  };
  const options = {
    cf: {}, host: "127.0.0.1", log: new Log(LogLevel.NONE),
    workers: [
      front, receiver, { name: "unconfigured", compatibilityDate, modules: front.modules },
      { ...front, name: "other-key", bindings: { ...identity, GRAPH_CALLER_CONTEXT_SECRET: random() } },
      { ...front, name: "other-audience", bindings: { ...identity, GRAPH_CALLER_CONTEXT_AUDIENCE: "other" } },
    ],
  };
  const runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  try {
    await runtime.ready;
    const db = await runtime.getD1Database("TENANCY_DB", "front");
    await provision(db, members);
    const namespace = await runtime.getDurableObjectNamespace("AUTHORITY", "graph-receiver");
    const actor = namespace.get(namespace.idFromName("private-session"));
    async function command(action, index, endpoints) {
      const response = await actor.fetch("https://fixture.invalid/grants", {
        method: "POST", body: JSON.stringify({ action, index, endpoints }),
      });
      if (!response.ok) throw Error("Private session operation refused");
      return response.json();
    }
    return {
      async issue(index, pair) {
        const endpoints = pair && { data: pair.data, control: pair.control };
        return (await command("issue", index, endpoints)).pair;
      },
      async upgrade(index, pair, channel, worker = "front") {
        const headers = { upgrade: "websocket", "x-id-graph-pair": pair };
        if (index !== null) headers.authorization = "Bearer " + nodes[index].token;
        const url = issuer + "/ws/graph/" + channel;
        if (worker !== "front") return (await runtime.getWorker(worker)).fetch(url, { headers });
        return runtime.dispatchFetch(url, { headers });
      },
      forward(channel, headers) {
        if (channel !== "data" && channel !== "control") throw Error("Unknown channel");
        return runtime.dispatchFetch(issuer + "/ws/graph/" + channel, { headers: {
          upgrade: "websocket", authorization: headers.authorization, "x-id-graph-pair": headers["x-id-graph-pair"],
        } });
      },
      end: () => command("end"),
      async requestGrantOverService() {
        const service = await runtime.getWorker("graph-receiver");
        return service.fetch("https://fixture.invalid/grants", {
          method: "POST", body: JSON.stringify({ action: "issue", index: 0 }),
        });
      },
      rebind: index => db.prepare("UPDATE binding SET iroh_id=? WHERE binding_id=?")
        .bind(random(), nodes[index].bindingId).run(),
      setBinding: (index, status) => db.prepare("UPDATE binding SET status=? WHERE binding_id=?")
        .bind(status, nodes[index].bindingId).run(),
      setTenant: (index, state) => db.prepare("UPDATE tenant_db SET state=? WHERE tenant_id=?")
        .bind(state, nodes[index].bindingId).run(),
      setAccount: (index, state) => db.prepare("UPDATE account SET state=? WHERE account_id=?")
        .bind(state, nodes[index].bindingId).run(),
      revalidate: index => command("revalidate", index),
      advance: index => command("advance", index),
      withdraw: index => command("withdraw", index),
      counts: () => command("counts"),
      close: () => runtime.dispose(),
    };
  } catch (error) {
    await runtime.dispose();
    throw error;
  }
}
