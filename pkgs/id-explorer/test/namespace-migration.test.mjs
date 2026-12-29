// The catalog SQLite API, graph D1 binding and signer run inside workerd.
// Maintenance commands exist only in the disposable test module below.
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { descriptor, digest } from "../graph/pack.mjs";
import { versionRank } from "../src/graph-names.mjs";
import { primaryGenesis, verifyPrimaryClaim } from "../src/namespace-registry.mjs";
import { origin, signIn } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = require("miniflare");
const account = n => "u-" + n.toString(16).padStart(64, "0");
const encode = value => new TextEncoder().encode(value);
const fixture = "https://migration-fixture.invalid";

async function sandbox(t) {
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import launchpad, { PublicLaunchpad } from "./src/public.ts";
      import { primaryMaintenancePath } from "./src/namespace-maintenance.mjs";
      import { Catalog } from "./src/catalog.mjs";
      import { graphResponse } from "./src/graph.mjs";
      import { backfillPrimaryNamespaces, backfillLegacyPrimary, inventoryPrimaryNamespaces } from "./src/namespace-backfill.mjs";

      const account = ${account.toString()};
      export class FixtureCatalog extends PublicLaunchpad {
        constructor(state, env) {
          super(state, env);
          this.catalog = new Catalog(state.storage.sql, []);
        }
        async fetch(request) {
          const { pathname } = new URL(request.url);
          const accounts = this.accounts, { sql } = accounts;
          if (pathname === primaryMaintenancePath) return super.fetch(request);
          if (pathname === "/cursor") return Response.json(
            sql("SELECT phase, at FROM primary_migration WHERE slot=1")[0] ?? null);
          if (pathname === "/try/store/auth") return accounts.handle(request);
          if (pathname === "/session") return Response.json(await accounts.actor(request));
          if (pathname === "/seed") {
            accounts.links.google("subject-a", () => account(1));
            accounts.links.google("subject-b", () => account(2));
            sql("INSERT INTO passkeys(credential,publisher) VALUES('opaque-a',?),('opaque-b',?),('invalid','bad')",
              account(2), account(3));
            accounts.links.join(account(3), account(4));
            this.catalog.createToken({ id: account(5) }, {
              tokenHash: "a".repeat(64), prefix: "idp_aaaaaaaa", label: "synthetic", scopes: ["read"],
            });
            const expires = Date.now() + 3600000;
            sql("INSERT INTO web_sessions VALUES('active',?,?),('expired',?,0),('guest',?,?)",
              account(6), expires, account(9), account(0), expires);
            sql("INSERT INTO id_links VALUES(?,?)", account(7), account(8));
            sql("INSERT INTO active_ids VALUES('active',?)", account(10));
            sql("INSERT INTO google_emails VALUES(?,'metadata@example.invalid',1,0)", account(11));
            sql("INSERT INTO publishers VALUES('g-invitation',?)", account(12));
            return Response.json({ seeded: true });
          }
          if (pathname === "/late-session") {
            sql("INSERT INTO web_sessions VALUES('late',?,?)", account(17), Date.now() + 3600000);
            return Response.json(true);
          }
          if (pathname === "/reconcile") {
            await accounts.namespaces.primary(account(17));
            return Response.json(true);
          }
          if (pathname === "/private-page") return Response.json(await backfillPrimaryNamespaces(accounts, 1));
          if (pathname === "/public-page") {
            try { return Response.json(await backfillLegacyPrimary(accounts, this.env)); }
            catch (error) {
              if (!String(error.message).includes("fixture interruption")) throw error;
              return Response.json({ interrupted: true });
            }
          }
          if (pathname === "/snapshot") {
            const home = sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
            const records = sql("SELECT actor,id,claim_id,claim,genesis FROM primary_namespaces ORDER BY actor")
              .map(({ genesis, ...row }) => ({ ...row, genesis: new TextDecoder().decode(genesis) }));
            return Response.json({ home, records, inventory: await inventoryPrimaryNamespaces(accounts) });
          }
          return new Response(null, { status: 404 });
        }
      }
      export default {
        async fetch(request, env) {
          const url = new URL(request.url);
          if (url.pathname === primaryMaintenancePath) return launchpad.fetch(request, env);
          if (url.origin === "${fixture}" && url.pathname === "/tick") {
            try {
              await launchpad.scheduled({ cron: "*/5 * * * *",
                scheduledTime: Number(request.headers.get("tick")) }, env);
              return Response.json({ accepted: true });
            } catch (error) {
              return Response.json({ error: error.message });
            }
          }
          if (url.origin === "${fixture}" && url.pathname === "/other") {
            const other = env.STORE.get(env.STORE.idFromName("not-catalog"));
            const response = await other.fetch(new Request("https://catalog.internal" + primaryMaintenancePath,
              { method: "POST", headers: { "x-primary-scheduled-at": "123" } }));
            return Response.json({ status: response.status });
          }
          if (url.pathname === "/try/graph/api") return graphResponse(request, env);
          if (url.origin !== "${fixture}" && url.pathname !== "/try/store/auth")
            return new Response(null, { status: 404 });
          return env.STORE.get(env.STORE.idFromName("catalog")).fetch(request);
        },
      };
    ` },
    bundle: true, format: "esm", write: false, external: ["node:*", "cloudflare:*"],
  });
  const path = await mkdtemp(join(tmpdir(), "id-namespace-migration-"));
  let runtime;
  t.after(async () => {
    try { await runtime?.dispose(); }
    finally { await rm(path, { recursive: true, force: true }); }
  });
  async function restart(enabled = false) {
    await runtime?.dispose();
    const options = {
      cf: {}, durableObjectsPersist: path, d1Persist: path,
      resourcePersistencePath: path, isolatedResourcePersistencePath: path,
      workers: [{
        name: "migration-fixture", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
        modules: [{ type: "ESModule", path: "catalog.mjs", contents: outputFiles[0].text }],
        bindings: { PRIMARY_NAMESPACE_MIGRATION: enabled ? "primary-v1" : "off" },
        durableObjects: { STORE: { className: "FixtureCatalog", useSQLite: true } },
        d1Databases: { GRAPH: "namespace-graph" },
      }],
    };
    runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
    await runtime.ready;
    return runtime;
  }
  const json = async (url, options) => {
    const response = await runtime.dispatchFetch(url, options);
    if (!response.ok) assert.fail(response.status + " " + await response.text());
    return response.json();
  };
  const command = (op, headers) => json(fixture + "/" + op, { method: "POST", headers });
  const read = params => json(origin + "/try/graph/api?" + new URLSearchParams(params));
  return { restart, read, command };
}

async function verifySnapshot({ home, records }, actors) {
  assert.deepEqual(records.map(row => row.actor), [...actors].sort());
  assert.equal(new Set(records.map(row => row.id)).size, actors.length);
  for (const { actor, id, genesis, claim_id, claim } of records) {
    const initial = primaryGenesis(home, actor);
    assert.equal(id, initial.id);
    assert.equal(genesis, new TextDecoder().decode(initial.bytes));
    const proof = JSON.parse(claim);
    assert.ok(await verifyPrimaryClaim(proof, home));
    assert.equal(proof.event.namespace, id);
    assert.equal(proof.event.actor, actor);
    const bytes = encode(claim);
    assert.equal(claim_id, descriptor({ kind: "file", format: "record", label: proof.schema,
      hash: digest(bytes), size: bytes.length, sources: [] }));
  }
}

async function seedNames(db) {
  const inserts = [], targets = [];
  for (const [owner, version] of [[1, "1"], [13, "1"], [1, "2"], [1, "1.0.0"]]) {
    const n = targets.length + 1, bytes = encode("legacy-" + n);
    const file = { kind: "file", format: "text", label: "art", size: bytes.length, hash: digest(bytes), sources: [] };
    const target = descriptor(file);
    targets.push(target);
    // An actor on ordinary public graph data alone is not enrollment evidence.
    inserts.push(
      db.prepare("INSERT INTO objects(id,body,hash,actor,created) VALUES(?,?,?,?,?)")
        .bind(target, JSON.stringify(file), file.hash, account(14), n),
      db.prepare("INSERT INTO blobs(hash,size,data) VALUES(?,?,?)").bind(file.hash, bytes.length, bytes.buffer),
      db.prepare("INSERT INTO graph_names(namespace,path,version,rank,target,created) VALUES(?,'art',?,?,?,?)")
        .bind(account(owner), version, versionRank(version), target, n),
    );
  }
  await db.batch(inserts);
  return targets;
}

test("workerd resumes dormant account enrollment and migrates legacy D1 histories transactionally", async t => {
  const { restart, command, read } = await sandbox(t);
  let runtime = await restart();
  const { actor, cookie } = await signIn(runtime);
  const first = await command("snapshot");
  await verifySnapshot(first, [actor]);
  assert.equal((await runtime.dispatchFetch(origin + "/private-page")).status, 404);
  await command("seed");
  const retained = { complete: true, homeAvailable: true, scanned: 13, eligibleRows: 9,
    uniqueAccounts: 7, verified: 1, missing: 6, invalid: 0, unverified: 0 };
  assert.deepEqual((await command("snapshot")).inventory, retained);
  const name = account(1) + "/art";
  assert.equal((await runtime.dispatchFetch(origin + "/try/graph/api?name=" + name)).status, 404);
  let db = await runtime.getD1Database("GRAPH");
  const targets = await seedNames(db);
  const before = await read({ name, history: "1" });
  assert.deepEqual(before.items.map(row => row.target), [targets[3], targets[2], targets[0]]);
  assert.equal((await read({ name })).target, targets[2]);
  assert.equal((await read({ name, version: "1.0" })).target, targets[3]);

  assert.deepEqual(await command("private-page"), { scanned: 1, done: false });
  const checkpoint = await command("snapshot");
  await verifySnapshot(checkpoint, [actor, account(1)]);
  assert.deepEqual(checkpoint.inventory, { ...retained, verified: 2, missing: 5 });
  runtime = await restart();
  db = await runtime.getD1Database("GRAPH");
  assert.deepEqual(await command("snapshot"), checkpoint);
  assert.equal((await command("session", { cookie })).id, actor);
  let scanned = 1;
  for (let i = 0; i < 20; i++) {
    const page = await command("private-page");
    assert.deepEqual(Object.keys(page).sort(), ["done", "scanned"]);
    assert.equal(page.scanned, 1);
    scanned += page.scanned;
    if (page.done) break;
  }
  assert.equal(scanned, 13);
  assert.deepEqual(await command("private-page"), { done: true, scanned: 0 });
  const enrolled = await command("snapshot");
  const eligible = [actor, ...[1, 2, 3, 4, 5, 6].map(account)];
  await verifySnapshot(enrolled, eligible);
  assert.deepEqual(enrolled.inventory, { ...retained, verified: 7, missing: 0 });
  assert.equal(enrolled.home, first.home);
  assert.deepEqual(enrolled.records.find(r => r.actor === actor), first.records[0]);
  const primary = enrolled.records.find(r => r.actor === account(1));
  assert.equal((await db.prepare("SELECT count(*) AS n FROM graph_namespaces").first()).n, 0);

  await db.prepare("CREATE TRIGGER pause_move BEFORE UPDATE ON graph_names BEGIN SELECT RAISE(ABORT,'fixture interruption'); END").run();
  assert.deepEqual(await command("public-page"), { interrupted: true });
  assert.deepEqual(await read({ name, history: "1" }), before);
  assert.equal((await db.prepare("SELECT count(*) AS n FROM graph_namespaces").first()).n, 0);
  assert.equal((await db.prepare("SELECT count(*) AS n FROM objects").first()).n, targets.length);
  await db.prepare("DROP TRIGGER pause_move").run();
  assert.deepEqual(await command("public-page"), { done: false });
  const stable = primary.id + "/art";
  const newest = await read({ name: stable });
  assert.deepEqual(newest, await read({ name }));
  assert.equal(newest.claimId, primary.claim_id);
  assert.equal(newest.target, targets[2]);
  assert.equal((await read({ name: stable, version: "1" })).target, targets[3]);
  assert.equal((await read({ name: account(13) + "/art" })).namespaceId, undefined);
  const page = await read({ name: stable, history: "1", limit: "2" });
  const more = await read({ name, history: "1", before: String(page.next) });
  assert.deepEqual([...page.items, ...more.items], before.items.map(item =>
    ({ ...item, namespaceId: primary.id, claimId: primary.claim_id })));
  assert.deepEqual((await read({ names: targets[2] })).items.map(item => item.namespaceId), [primary.id]);
  assert.deepEqual((await read({ names: targets[0] })).items, []);

  runtime = await restart();
  db = await runtime.getD1Database("GRAPH");
  assert.deepEqual(await read({ name: stable }), newest);
  assert.deepEqual(await command("public-page"), { done: true });
  const final = await command("snapshot");
  await verifySnapshot(final, [...eligible, account(13)]);
  // A projected legacy owner without retained sign-in evidence is outside this inventory.
  assert.deepEqual(final.inventory, enrolled.inventory);
  assert.equal(final.home, first.home);
  assert.deepEqual(final.records.filter(r => r.actor !== account(13)), enrolled.records);
  assert.deepEqual(await command("public-page"), { done: true });
  assert.deepEqual(await command("private-page"), { done: true, scanned: 0 });
  assert.deepEqual(await command("snapshot"), final);
  const { results } = await db.prepare("SELECT owner,id,claim_id,visibility FROM graph_namespaces ORDER BY owner").all();
  assert.deepEqual(results, [account(1), account(13)].map(owner => {
    const { id, claim_id } = final.records.find(r => r.actor === owner);
    return { owner, id, claim_id, visibility: "unlisted" };
  }));
  assert.equal((await db.prepare("SELECT count(*) AS n FROM objects").first()).n, targets.length + 4);
  for (const { owner, id, claim_id } of results) {
    const record = final.records.find(row => row.actor === owner);
    for (const [key, bytes] of [[id, record.genesis], [claim_id, record.claim]]) {
      const stored = await db.prepare(`SELECT o.actor,o.body,CAST(b.data AS TEXT) AS payload
        FROM objects o JOIN blobs b ON b.hash=o.hash WHERE o.id=?`).bind(key).first();
      assert.equal(stored.actor, owner);
      assert.equal(stored.payload, bytes);
      assert.equal(descriptor(JSON.parse(stored.body)), key);
    }
  }
  await assert.rejects(db.prepare("UPDATE graph_namespaces SET owner=? WHERE id=?")
    .bind(account(12), primary.id).run(), /immutable namespace identity/);
  await assert.rejects(db.prepare("DELETE FROM graph_namespaces WHERE id=?")
    .bind(primary.id).run(), /namespace IDs cannot be reused/);
  assert.deepEqual(await read({ name: stable }), newest);
  assert.equal((await db.prepare("SELECT count(*) AS n FROM graph_names WHERE namespace GLOB 'u-*'").first()).n, 0);
  assert.equal((await read({ name: results[1].id + "/art" })).target, targets[1]);
  t.diagnostic(JSON.stringify({ scanned, verifiedAccounts: final.records.length, projected: results.length,
    retainedInventory: final.inventory, preservedHistory: page.items.length + more.items.length, restarts: 2 }));
});

test("scheduled registry work is catalog-only, bounded, restartable and stops touching D1", async t => {
  const { restart, command, read } = await sandbox(t);
  const tick = n => command("tick", { tick: String(n * 300000) });
  const cursor = () => command("cursor");
  const paused = { error: "Namespace maintenance paused" };
  const accepted = { accepted: true };
  let runtime = await restart(true);
  assert.deepEqual(await tick(1), paused); // never creates a new signing authority
  assert.deepEqual(await command("other"), { status: 404 });
  for (const site of [origin, "https://catalog.internal"]) {
    const denial = await runtime.dispatchFetch(site + "/internal/namespace/primary-backfill", {
      method: "POST", headers: { "x-primary-scheduled-at": "300000" },
    });
    assert.equal(denial.status, 404);
  }
  const { actor } = await signIn(runtime);
  await command("seed");
  const name = account(1) + "/art";
  await runtime.dispatchFetch(origin + "/try/graph/api?name=" + name);
  const targets = await seedNames(await runtime.getD1Database("GRAPH"));
  assert.deepEqual(await tick(1), accepted);
  const first = await cursor();
  assert.equal(first.phase, "accounts");
  const snapshot = await command("snapshot");
  assert.ok(snapshot.records.length < 7);
  assert.deepEqual(await tick(1), accepted);
  assert.deepEqual(await command("snapshot"), snapshot);
  await restart();
  assert.deepEqual(await tick(2), accepted);
  assert.deepEqual(await cursor(), first);
  runtime = await restart(true);
  let n = 2;
  while ((await cursor()).phase === "accounts" && n < 12) {
    assert.deepEqual(await tick(n++), accepted);
  }
  const checkpoint = await cursor();
  assert.equal(checkpoint.phase, "names");
  await verifySnapshot(await command("snapshot"), [actor, ...[1, 2, 3, 4, 5, 6].map(account)]);
  const db = await runtime.getD1Database("GRAPH");
  await db.prepare("CREATE TRIGGER pause_work BEFORE UPDATE ON graph_names BEGIN SELECT RAISE(ABORT,'private fault'); END").run();
  assert.deepEqual(await tick(n), paused);
  assert.deepEqual(await cursor(), checkpoint);
  await db.prepare("DROP TRIGGER pause_work").run();
  assert.deepEqual(await tick(n), accepted);
  assert.equal((await cursor()).phase, "names");
  assert.deepEqual(await tick(1), accepted);
  assert.equal((await cursor()).phase, "names");
  // Simulate an older sign-in writer racing enrollment. It left a valid
  // session without its receipt after the private pass had finished.
  await command("late-session");
  assert.deepEqual(await tick(++n), accepted);
  assert.equal((await cursor()).phase, "verify");
  await db.prepare("ALTER TABLE graph_names RENAME TO unavailable_names").run();
  runtime = await restart(true);
  let failed;
  for (let attempt = 0; attempt < 10; attempt++) {
    const before = await cursor();
    const result = await tick(++n);
    if (result.error) {
      assert.deepEqual(result, paused);
      failed = before;
      break;
    }
    assert.deepEqual(result, accepted);
    assert.equal((await cursor()).phase, "verify");
  }
  assert.ok(failed);
  assert.deepEqual(await cursor(), failed);
  assert.equal((await command("snapshot")).inventory.missing, 1);
  await restart(true);
  assert.deepEqual(await tick(n), paused);
  assert.deepEqual(await cursor(), failed);
  await command("reconcile");
  assert.deepEqual(await tick(n), accepted);
  assert.equal((await cursor()).phase, "verify");
  // The final pass also covers dormant legacy owner 13.
  assert.deepEqual(await tick(++n), accepted);
  const final = await cursor();
  assert.equal(final.phase, "done");
  runtime = await restart(true);
  const restored = await runtime.getD1Database("GRAPH");
  await restored.prepare("ALTER TABLE unavailable_names RENAME TO graph_names").run();
  assert.deepEqual((await read({ name, history: "1" })).items.map(item => item.target),
    [targets[3], targets[2], targets[0]]);
  await verifySnapshot(await command("snapshot"), [actor, ...[1, 2, 3, 4, 5, 6, 13, 17].map(account)]);
  await restored.prepare("ALTER TABLE graph_names RENAME TO unavailable_names").run();
  await restart(true);
  assert.deepEqual(await tick(++n), accepted);
  assert.deepEqual(await cursor(), final);
});
