import { createHash } from "node:crypto";
import { Worker } from "node:worker_threads";
import { descriptor, digest } from "../../graph/pack.mjs";
import { admitRocBuild, buildStatement, prepareRocBuild } from "../../src/roc-build.mjs";
import { backendAdmissions } from "../../src/backend/admission.mjs";
import { backendCapacity } from "../../src/backend/capacity.mjs";
import { hostedWorld } from "../../src/backend/world.mjs";
import { makeSuperWorldCtx } from "../e2e-teamwork/helpers/doubles.mjs";
import { buildSyntheticRocWasmBytes } from "../roc-wasm-fixture.mjs";
import { all, cost, policy, tag } from "./fixture.mjs";
import { player } from "./world-fixture.mjs";

const encode = value => new TextEncoder().encode(value);
const sha = input => createHash("sha256").update(input).digest("hex");
const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const hex = input => Buffer.from(input).toString("hex");

// The test builder attests a fixed Wasm ABI fixture, not a compiler run.
// The ordinary graph authorization and signed-build verifier still run.
async function serviceBuild(authority, bytes) {
  const files = new Map(), cache = new Map(), builder = await pair();
  function file(label, data) {
    const bytes = typeof data === "string" ? encode(data) : data;
    const value = { kind: "file", format: label.endsWith(".roc") ? "text" : "bytes",
      label, hash: digest(bytes), size: bytes.length, sources: [] };
    const id = descriptor(value);
    files.set(id, { file: value, bytes, dependencies: [], evidence: digest(encode(label)), library: null,
      expires: Date.now() + 60000, allowed: true });
    return id;
  }
  const source = file("apps/garden/web/main.roc",
    'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc" }');
  const service = {
    app: "garden", publisher: "author", scope: digest(encode("scope")), compiler: tag(7), isolate: tag(8),
    platform: file("examples/roc-web-wasm/platform.roc", "platform"),
    host: file("examples/roc-web-wasm/targets/wasm32/host.wasm", Uint8Array.of(0,97,115,109,1,0,0,0)),
    authorizedFile: ({ id }) => files.get(id),
    builder: hex(await crypto.subtle.exportKey("raw", builder.publicKey)), admissionKey: authority.privateKey,
    budget: { timeMs: 1000, work: 500, memoryBytes: 131072, outputBytes: 65536 },
    status: () => "active",
    archive: {
      get(key) {
        const bytes = cache.get(key);
        return bytes && { size: bytes.length, arrayBuffer: () => bytes.slice().buffer };
      },
      put(key, data) { cache.set(key, data.slice()); },
    },
  };
  const { recipe } = await prepareRocBuild(source, service);
  const record = await buildStatement(recipe, bytes, Date.now(), {
    timeMs: 2, work: 42, memoryBytes: 65536, outputBytes: bytes.length,
  });
  const signature = hex(await crypto.subtle.sign("Ed25519", builder.privateKey, encode(record)));
  await admitRocBuild(source, service, { bytes, record, signature });
  return { source, artifact: () => admitRocBuild(source, service) };
}

export function worker() {
  const thread = new Worker(new URL("../isolation-worker.mjs", import.meta.url), { workerData: {} });
  const adapter = { terminate: () => thread.terminate(), postMessage: (...args) => thread.postMessage(...args) };
  thread.on("message", data => adapter.onmessage({ data }));
  thread.on("error", err => adapter.onerror(err));
  return adapter;
}

export async function publisher(t, { roc = false, clock = false, bytes, fuel = 2000000 } = {}) {
  const { ctx: { storage }, db } = makeSuperWorldCtx();
  t.after(() => db.close());
  const authority = await pair();
  const module = bytes ?? buildSyntheticRocWasmBytes({}, { wants: clock ? '{"subscribe":["time.tick:50"]}' : "{}" });
  const service = roc ? await serviceBuild(authority, module) : null;
  const artifact = sha(module), source = service?.source ?? digest(encode("source"));
  const record = JSON.stringify({ schema: "id.roc.admission/v1", app: "garden", publisher: "author",
    expires: Date.now() + 60000, buildSha256: artifact, abi: "id.roc-web-wasm/v1",
    route: "reviewed", approval: tag(77), libraries: [],
    priv: { askedFor: clock ? [{ op: "time.tick" }] : [], canAskFor: [], noAdditional: true } });
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", authority.privateKey, encode(record)));
  const identity = { actor: tag(1), active: true, at: 0, role: "publisher", started: 0 };
  const config = policy();
  config.capacity = all(100000000);
  for (const budget of config.budgets) Object.assign(budget, { hard: all(80000000), base: all(40000000) });
  for (const slot of config.slots) slot.ceiling = all(5000000);
  const now = () => identity.at;
  const pool = backendCapacity({ storage, policy: config, now, allowed: () => true });
  const host = {
    principal: () => identity.actor,
    allowed: (actor, action) => (["upload", "publish"].includes(action) ? "publisher" : "operator") === identity.role,
    license: name => name === "MIT",
    artifact: service?.artifact ?? (() => ({ bytes: module, record, signature })),
    sandbox: () => ({ authority: authority.publicKey, status: () => identity.active ? "active" : "hidden",
      grants: new Set(["time.tick"]), createWorker() { identity.started++; return worker(); } }),
    owns: (publisher, backend, author, application) => publisher === tag(1) && author === "author" &&
      backend === application && application === "garden",
    source: (publisher, id, hash) => id === source && hash === artifact,
    budget: () => cost(fuel, 65536, 131072, 3000),
    current: () => identity.active,
  };
  const form = { backend: "garden", route: roc ? "roc" : "wasm", abi: "id.backend/v1", artifact,
    source, license: "MIT", sourceLicense: "MIT", ownership: "owned", proof: [],
    whyWasm: "Toolchain portability", clients: [tag(91)], callers: [], stepMs: 100,
    maxSteps: 3, idle: "pure", intervalMs: null };
  const server = backendAdmissions({ storage, pool, host });
  const world = hostedWorld({ storage, pool, instance: "a1", now, executor: server.executor, authority: {
    admitted: server.admitted, allowed: () => true, interval: () => true, caller: () => player(17),
  } });
  const operator = () => Object.assign(identity, { role: "operator", actor: tag(2) });
  return { pool, server, world, form, host, identity, operator, storage };
}
