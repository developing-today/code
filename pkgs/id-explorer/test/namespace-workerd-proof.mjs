// Exercise the real account cookie, catalog SQLite and pinned Unicode Wasm
// together. The stamps, reserved holds and activity events below are fixture
// inputs from the trusted host. No Worker route or live data is needed.
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { descriptor, digest } from "../graph/pack.mjs";
import { primaryGenesis } from "../src/namespace-registry.mjs";
import { origin, signIn } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const wasm = new URL("../graph/namespace-unicode/target/wasm32-unknown-unknown/release/id_namespace_unicode.wasm", import.meta.url);
const evidenceID = digest(new TextEncoder().encode("verified project fixture"));

async function fixture(t) {
  const contents = await readFile(wasm);
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import unicode from "./names.wasm";
      import { namespaceNormalizer } from "./graph/namespace-unicode/index.mjs";
      import { PublisherAccounts } from "./src/identity.mjs";
      import { NamedClaims } from "./src/namespace-claims.mjs";
      import { digest } from "./graph/pack.mjs";

      const normalize = namespaceNormalizer(unicode);
      export class CatalogFixture {
        constructor(state) {
          this.accounts = new PublisherAccounts(state.storage);
          this.claims = new NamedClaims(this.accounts.namespaces, {
            normalize,
            evidence(actor, normalized, skeleton) {
              const instance = { actor, normalized, skeleton, issued: Date.now(), expires: Date.now() + 60000 };
              const verified = normalized === "paypa1" && actor === state.storage.sql.exec(
                "SELECT actor FROM primary_namespaces ORDER BY rowid LIMIT 1").toArray()[0].actor;
              return { ...instance, owner: actor, standing: "good", minAgeMs: 0, minActivity: 2,
                classification: normalized === "interne" ? "internal" : "public",
                ceiling: "internal", gate: normalized === "held" ? "auction" : "standard",
                verification: verified ? { ...instance, kind: "project", reference: "${evidenceID}" } : null };
            },
          });
        }
        async fetch(request) {
          if (new URL(request.url).pathname === "/try/store/auth") return this.accounts.handle(request);
          const user = await this.accounts.sessionInfo(request);
          if (!user) return new Response(null, { status: 401 });
          const { op, key } = await request.json();
          try {
            if (op === "publish-primary") {
              const primary = await this.accounts.namespaces.primary(user.id);
              return Response.json([3, 3, 4].map(i => this.claims.recordActivity(primary.genesis.id,
                digest(new Uint8Array([i])))));
            }
            const result = op === "claim" ? await this.claims.claim(user.id, key) :
              await this.claims.resolve(key, op === "internal" ? "internal" : "public");
            const { genesis, proof, claim } = result;
            if (op === "publish" && user.id === claim.event.actor) {
              const deltas = [1,1,2].map(i => this.claims.recordActivity(genesis.id,
                digest(new Uint8Array([i]))));
              return Response.json(deltas);
            }
            return Response.json({ id: genesis.id, receipt: proof.id, claim });
          } catch (error) {
            if (!error.code) throw error;
            return Response.json({ refused: error.code });
          }
        }
      }
      export default {
        fetch(request, env) { return env.STORE.get(env.STORE.idFromName("catalog")).fetch(request); },
      };
    ` },
    bundle: true, format: "esm", write: false, external: ["*.wasm", "node:*", "cloudflare:*"],
  });
  const path = await mkdtemp(join(tmpdir(), "id-claims-"));
  let runtime;
  t.after(async () => {
    try { await runtime?.dispose(); } finally { await rm(path, { recursive: true, force: true }); }
  });
  const restart = async () => {
    await runtime?.dispose();
    const options = { cf: {}, resourcePersistencePath: path, isolatedResourcePersistencePath: path,
      durableObjectsPersist: path, workers: [{
        name: "claim-fixture", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
        modules: [{ type: "ESModule", path: "catalog.mjs", contents: outputFiles[0].text },
          { type: "CompiledWasm", path: "names.wasm", contents }],
        durableObjects: { STORE: { className: "CatalogFixture", useSQLite: true } },
      }] };
    runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
    await runtime.ready;
    return runtime;
  };
  const send = async ({ cookie }, key, op = "claim") => {
    const response = await runtime.dispatchFetch(origin + "/fixture", {
      method: "POST", headers: { cookie }, body: JSON.stringify({ op, key }),
    });
    if (!response.ok) assert.fail(response.status + " " + await response.text());
    return response.json();
  };
  return { restart, send };
}

test("Unicode first-come claims across authenticated workerd sessions and a SQLite restart", async t => {
  const { restart, send } = await fixture(t);
  const runtime = await restart();
  const a = await signIn(runtime), b = await signIn(runtime);
  assert.equal((await runtime.dispatchFetch(origin + "/fixture")).status, 401);
  const attempts = await Promise.all([send(a, "École"), send(b, "Ｅ\u0301ＣＯＬＥ")]);
  const winner = attempts.find(row => row.id);
  assert.equal(attempts.filter(row => row.refused === "taken").length, 1);
  const { event } = winner.claim;
  assert.equal(event.normalized, "école");
  assert.equal(event.raw, winner === attempts[0] ? "École" : "Ｅ\u0301ＣＯＬＥ");
  assert.equal(event.actor, winner === attempts[0] ? a.actor : b.actor);
  assert.equal(event.authority, primaryGenesis(event.home, event.actor).id);
  const bytes = new TextEncoder().encode(JSON.stringify(winner.claim));
  assert.equal(winner.receipt, descriptor({ kind: "file", format: "record", label: winner.claim.schema,
    sources: [], hash: digest(bytes), size: bytes.length }));
  assert.deepEqual(await send(b, "ＱＯＴＤ"), { refused: "reserved" });
  assert.deepEqual(await send(a, "Held"), { refused: "auction" });
  const internal = await send(a, "Interne");
  assert.deepEqual(await send(b, internal.id, "read"), { refused: "not-found" });
  assert.deepEqual(await send(a, "Interne", "internal"), internal);
  const original = await send(b, "PayPal");
  assert.deepEqual(await send(b, original.id, "publish"), [true, false, true]);
  assert.deepEqual(await send(a, null, "publish-primary"), [true, false, true]);
  await restart();
  assert.deepEqual(await send(a, "e\u0301COLE", "read"), winner);
  assert.deepEqual(await send(b, winner.id, "read"), winner);
  assert.deepEqual(await send(b, original.id, "read"), original);
  for (const alias of [a.actor.replace("u-", "u-\u200b"), "pаypal", "pay\u200bpal", "paypa1"]) {
    assert.deepEqual(await send(b, alias), { refused: "verification" });
  }
  const verified = await send(a, "paypa1");
  assert.equal(verified.claim.event.verification, evidenceID);
  assert.equal(verified.claim.event.claimClass, "verified");
  assert.equal(verified.claim.event.skeleton, original.claim.event.skeleton);
  assert.notEqual(verified.id, original.id);
  assert.deepEqual(await send(a, "paypa1"), verified);
  t.diagnostic(JSON.stringify({ signedIn: 2, normalizedWinners: 1, establishedRefusals: 4,
    verifiedExceptions: 1, restarts: 1 }));
});
