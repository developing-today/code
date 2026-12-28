import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import { chunkFixture } from "./chunk-storage-fixture.mjs";
import { sign } from "../src/payments/signing.mjs";
import { signer } from "./payments/conformance.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

test("workerd retains verified chunks in SQLite and reclaims them on a signed publisher's drop", async t => {
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import { NamespaceAuthority } from "./src/namespace-registry.mjs";
      import { storageHost } from "./src/storage-host.mjs";
      import { chunkFixture } from "./test/chunk-storage-fixture.mjs";
      export class Files {
        constructor(ctx) { this.db = ctx.storage; }
        async fetch(req) {
          const { signed, actor, file, id } = await req.json();
          const authority = new NamespaceAuthority(this.db);
          const namespace = (await authority.primary(actor)).genesis.id;
          const host = storageHost(this.db, {
            authority, operator: () => signed.record.actor, actor: () => actor, authorize: () => true,
            access: () => "publisher", ceiling: () => "private", classification: () => "private",
            meter: () => { throw Error("telemetry offline"); },
          });
          const path = new URL(req.url).pathname;
          let delivered = 0;
          if (path === "/upload") {
            await host.allowances.configure(signed);
            const { parts } = await chunkFixture(file.size);
            await host.storeChunks(null, namespace, id, file, parts());
          } else if (path === "/read") {
            for await (const part of host.readChunks(null, namespace, id, { start: 262140, end: 262154 }))
              delivered += part.length;
          } else if (path === "/drop") host.drop(null, namespace, id);
          const { usage, rate } = host.allowances.namespace(null, namespace);
          const chunks = authority.sql("SELECT count(*) AS n FROM graph_holding_chunks")[0].n;
          return Response.json({ usage, rate, chunks, delivered });
        }
      }
      export default { fetch(req, env) {
        return env.FILES.get(env.FILES.idFromName("private")).fetch(req);
      } };` },
    format: "esm", bundle: true, write: false, external: ["cloudflare:*", "node:*"],
  });
  const options = { cf: {}, workers: [{ name: "files",
    modules: [{ type: "ESModule", path: "worker.mjs", contents: outputFiles[0].text }],
    compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
    durableObjects: { FILES: { className: "Files", useSQLite: true } },
  }] };
  const site = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => site.dispose());
  const op = await signer(), actor = "u-" + (await signer()).id;
  const { file, id } = await chunkFixture(530000);
  const record = { actor: op.id, account: null, previous: null, at: Date.now(),
    limits: { storedBytes: file.size, egressBytes: 14, pinRequests: 1, replicaRequests: 1,
      requestsPerMinute: 3, uploadsPerMinute: 1 } };
  const signed = { record, signature: await sign(op.key, "storage-allowance", record) };
  const request = async path => {
    const response = await site.dispatchFetch("https://files.test/" + path, {
      method: "POST", body: JSON.stringify({ signed, actor, file, id }),
    });
    assert.equal(response.status, 200);
    return response.json();
  };
  const put = await request("upload");
  assert.ok(put.chunks > 2);
  assert.equal(put.usage.storedBytes, file.size);
  assert.equal(put.rate.uploads, 1);
  const read = await request("read");
  assert.equal(read.delivered, 14);
  assert.equal(read.usage.egressBytes, read.delivered);
  const drop = await request("drop");
  assert.equal(drop.usage.storedBytes, 0);
  assert.equal(drop.chunks, 0);
  assert.equal(drop.usage.egressBytes, read.delivered);
});
