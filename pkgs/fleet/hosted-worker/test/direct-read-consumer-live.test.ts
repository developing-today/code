// Live demonstration for the direct-read bulk consumer (#12592
// acceptance; design §3.3). Where direct-read-live.test.ts proves
// sqld enforces the token, this test proves the CONSUMER: the
// collector's query engine (runMetadataQuery over a MetadataStore)
// runs its real query load through the direct path — a
// DirectReadMetadataStore under a minted token — against a faithful
// sqld target seeded with the metadata DB's own schema and rows for
// two tenancies, and every §3.3 refusal is demonstrated in the same
// run, shown in the log, not asserted from unit shapes:
//
//   DEMO-LOAD      the query load runs; only the consumer's
//                  tenancy's rows come back;
//   DEMO-REFUSAL   write attempt (consumer seam + raw sqld),
//                  queue-DB access, cross-tenant access (consumer
//                  seam + another tenant's DB), post-expiry use
//                  (consumer preflight + raw sqld), and the minted
//                  token refused as service authentication on the
//                  stamp path.
//
// Like the sibling live test, a machine without sqld or the
// wildcard loopback DNS skips: the prerequisite is local colour,
// and the executed remote run is the record (see #12592).

import assert from "node:assert/strict";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { lookup } from "node:dns/promises";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { authenticate } from "../src/auth.ts";
import { configFromEnv, type HostedEnv } from "../src/config.ts";
import { METADATA_BINDING_INDEX_DDL, METADATA_TABLE_DDL } from "../src/d1-metadata-stores.ts";
import { mintDirectReadToken } from "../src/direct-read.ts";
import { openDirectReadMetadataStore } from "../src/direct-read-consumer.ts";
import { FailClosed } from "../src/errors.ts";
import { runMetadataQuery } from "../src/query.ts";
import { extractKeys, type MetadataRecord } from "../src/stamping.ts";
import { BINDING_A, BINDING_B, makeHarness } from "./helpers.ts";

const REPO = "developing-today/code";

function b64url(bytes: Uint8Array): string {
  return Buffer.from(bytes).toString("base64url");
}

interface Server {
  port: number;
  adminUrl: string;
  child: ChildProcess;
}

async function waitForServer(port: number, child: ChildProcess): Promise<void> {
  const deadline = Date.now() + 20_000;
  while (Date.now() < deadline) {
    if (child.exitCode !== null) throw new Error("sqld exited during startup");
    try {
      const response = await fetch(`http://127.0.0.1:${port}/v2/pipeline`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ requests: [{ type: "execute", stmt: { sql: "SELECT 1", args: [] } }] }),
      });
      if (response.status !== 503) return;
    } catch {
      // Wait until local sqld is accepting requests.
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error("sqld did not become ready");
}

async function startNamespacedServer(dir: string, keyFile: string, port: number): Promise<Server> {
  const child = spawn(
    "sqld",
    [
      "--db-path",
      join(dir, "data"),
      "--http-listen-addr",
      `127.0.0.1:${port}`,
      "--admin-listen-addr",
      `127.0.0.1:${port + 1}`,
      "--enable-namespaces",
      "--auth-jwt-key-file",
      keyFile,
    ],
    { stdio: "ignore" },
  );
  const server: Server = { port, adminUrl: `http://127.0.0.1:${port + 1}`, child };
  try {
    await waitForServer(port, child);
  } catch (error) {
    child.kill("SIGTERM");
    throw error;
  }
  return server;
}

async function createNamespace(adminUrl: string, name: string): Promise<void> {
  const response = await fetch(`${adminUrl}/v1/namespaces/${name}/create`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: "{}",
  });
  if (!response.ok) throw new Error(`create namespace ${name}: HTTP ${response.status}: ${await response.text()}`);
}

type HranaArg = { type: "text"; value: string } | { type: "integer"; value: string };

function arg(value: string | number): HranaArg {
  return typeof value === "string" ? { type: "text", value } : { type: "integer", value: String(value) };
}

/** Execute one pipeline statement against a namespace, Host-routed
 *  like the sibling live test (`<namespace>.db.sarna.dev`). */
async function execute(
  server: Server,
  namespace: string,
  token: string,
  sql: string,
  args: (string | number)[] = [],
): Promise<Response> {
  return fetch(`http://${namespace}.db.sarna.dev:${server.port}/v2/pipeline`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({ requests: [{ type: "execute", stmt: { sql, args: args.map(arg) } }] }),
  });
}

async function assertRefused(response: Response, reason: string): Promise<void> {
  const body = await response.text();
  assert.ok(
    response.status >= 400 || /"type"\s*:\s*"error"/.test(body),
    `${reason}: expected sqld refusal, received HTTP ${response.status}: ${body}`,
  );
  console.log(`DEMO-REFUSAL ${reason}: HTTP ${response.status}`);
}

function seedRecord(bindingId: string, number: number, kind: "issue" | "pr", directParent: unknown): MetadataRecord {
  const metadata: Record<string, unknown> = {
    pm_meta: 1,
    direct_parent: directParent,
    links: [],
    lineage: { design: null, roadmap_item: null, priority: null },
    provenance: { auth_subject: bindingId, session_id: "sess-1", lane: "lane-a", host: "host-1", queue_id: null },
  };
  return {
    repo: REPO,
    kind,
    number,
    url: `https://github.com/${REPO}/issues/${number}`,
    bindingId,
    metadata,
    extracted: extractKeys(metadata),
    insertedAt: "2026-11-29T00:00:00.000Z",
  };
}

async function seed(
  server: Server,
  namespace: string,
  operatorToken: string,
  records: MetadataRecord[],
): Promise<void> {
  for (const ddl of [METADATA_TABLE_DDL, METADATA_BINDING_INDEX_DDL]) {
    const res = await execute(server, namespace, operatorToken, ddl);
    assert.equal(res.status, 200, `seed DDL on ${namespace}: ${await res.text()}`);
  }
  for (const rec of records) {
    const res = await execute(
      server,
      namespace,
      operatorToken,
      "INSERT INTO fleet_metadata (repo, kind, number, binding_id, record_json) VALUES (?, ?, ?, ?, ?)",
      [rec.repo, rec.kind, rec.number, rec.bindingId, JSON.stringify(rec)],
    );
    assert.equal(res.status, 200, `seed row ${rec.number} on ${namespace}: ${await res.text()}`);
  }
}

test("live consumer: the collector's query load runs direct under a minted token; every refusal shown", async (t) => {
  if (spawnSync("sqld", ["--version"], { stdio: "ignore" }).status !== 0) {
    t.skip("optional local sqld prerequisite unavailable: sqld missing from PATH");
    return;
  }
  try {
    const resolved = await lookup("metadata-db.db.sarna.dev");
    if (resolved.address !== "127.0.0.1") {
      t.skip(`optional local sqld prerequisite unavailable: wildcard loopback DNS resolves to ${resolved.address}`);
      return;
    }
  } catch {
    t.skip("optional local sqld prerequisite unavailable: wildcard loopback DNS does not resolve");
    return;
  }

  const dir = mkdtempSync(join(tmpdir(), "fleet-direct-read-consumer-live-"));
  let server: Server | undefined;
  try {
    const pair = await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"]);
    const pkcs8 = new Uint8Array(await crypto.subtle.exportKey("pkcs8", pair.privateKey));
    const publicKey = new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey));
    const authKey = join(dir, "auth.pub");
    writeFileSync(authKey, b64url(publicKey));

    const env: HostedEnv = {
      METADATA_DB_ID: "metadata-db",
      QUEUE_DB_ID: "queue-db",
      DIRECT_READ_SIGNING_KEY_PKCS8: b64url(pkcs8),
      DIRECT_READ_SIGNING_KEY_ID: "metadata-key",
      DIRECT_READ_VERIFY_KEYS_JSON: JSON.stringify({ "metadata-key": b64url(publicKey) }),
    };
    const config = configFromEnv(env).directRead;
    assert.ok(config, "complete direct-read configuration is required");

    // Operator (rw) tokens for seeding, one per namespace, signed
    // with the same key sqld trusts — the test's own bench, never
    // the consumer's credential.
    const signOperator = async (namespace: string): Promise<string> => {
      const enc = new TextEncoder();
      const now = Math.floor(Date.now() / 1000);
      const head = b64url(enc.encode(JSON.stringify({ alg: "EdDSA", typ: "JWT", kid: "metadata-key" })));
      const body = b64url(enc.encode(JSON.stringify({ a: "rw", id: namespace, iat: now, exp: now + 3600 })));
      const sig = new Uint8Array(
        await crypto.subtle.sign({ name: "Ed25519" }, pair.privateKey, enc.encode(`${head}.${body}`)),
      );
      return `${head}.${body}.${b64url(sig)}`;
    };

    const basePort = 21_000 + (process.pid % 1_000);
    try {
      server = await startNamespacedServer(dir, authKey, basePort);
    } catch (error) {
      t.skip(`optional local sqld prerequisite unavailable: ${error instanceof Error ? error.message : String(error)}`);
      return;
    }
    await createNamespace(server.adminUrl, "metadata-db");
    await createNamespace(server.adminUrl, "queue-db");
    await createNamespace(server.adminUrl, "tenant-b-db");

    const parentRef = { repo: REPO, number: 100 };
    await seed(server, "metadata-db", await signOperator("metadata-db"), [
      seedRecord(BINDING_A, 100, "issue", null),
      seedRecord(BINDING_A, 101, "issue", parentRef),
      seedRecord(BINDING_A, 102, "issue", parentRef),
      seedRecord(BINDING_A, 103, "pr", parentRef),
      seedRecord(BINDING_B, 200, "issue", parentRef),
    ]);
    await seed(server, "tenant-b-db", await signOperator("tenant-b-db"), [
      seedRecord(BINDING_B, 200, "issue", parentRef),
    ]);

    // --- The consumer run: the collector's engine over the direct
    // path, under a token minted for tenancy A.
    const token = await mintDirectReadToken(config, { bindingId: BINDING_A, ttlSeconds: 600 });
    const endpoint = `http://metadata-db.db.sarna.dev:${server.port}`;
    const store = openDirectReadMetadataStore({ config, token, bindingId: BINDING_A, endpoint });

    const page = await runMetadataQuery({ store, verifyKeys: null }, BINDING_A, { repo: REPO });
    assert.deepEqual(
      page.results.map((r) => r.number),
      [100, 101, 102, 103],
    );
    console.log(`DEMO-LOAD query surface over direct path: ${page.count} results, tenancy B's #200 absent`);

    const children = await store.list(BINDING_A, { directParent: parentRef });
    assert.deepEqual(
      children.map((r) => r.number),
      [101, 102, 103],
    );
    // The bulk shape: repeated filtered reads, one genealogy slice
    // each, all through the direct path.
    let queries = 0;
    for (const lane of ["lane-a", "lane-a", "no-such-lane"]) {
      const slice = await store.list(BINDING_A, { lane });
      assert.equal(slice.length, lane === "lane-a" ? 4 : 0);
      queries++;
    }
    console.log(`DEMO-LOAD genealogy walk + ${queries} filtered slices executed under the minted token`);

    // --- Refusals, each shown.
    // Write attempt: the consumer seam refuses before any query…
    await assert.rejects(store.insert(seedRecord(BINDING_A, 300, "issue", null)), (e: unknown) => {
      assert.ok(e instanceof FailClosed && e.code === "direct_read_write_refused");
      console.log("DEMO-REFUSAL write attempt (consumer seam): direct_read_write_refused");
      return true;
    });
    // …and sqld refuses the same token's raw write.
    await assertRefused(
      await execute(server, "metadata-db", token, "CREATE TABLE forbidden_write (id INTEGER)"),
      "write attempt (sqld, ro token)",
    );
    // Queue-DB access.
    await assertRefused(await execute(server, "queue-db", token, "SELECT 1"), "queue-DB access (sqld)");
    // Cross-tenant: the consumer seam refuses a foreign list…
    await assert.rejects(store.list(BINDING_B, {}), (e: unknown) => {
      assert.ok(e instanceof FailClosed && e.code === "direct_read_cross_tenant_refused");
      console.log("DEMO-REFUSAL cross-tenant list (consumer seam): direct_read_cross_tenant_refused");
      return true;
    });
    // …and sqld refuses the token on the other tenant's own DB.
    await assertRefused(await execute(server, "tenant-b-db", token, "SELECT 1"), "cross-tenant DB access (sqld)");
    // Post-expiry: the consumer preflight refuses before any query…
    const expiredToken = await mintDirectReadToken(config, { bindingId: BINDING_A, ttlSeconds: 1, now: 1 });
    const expiredStore = openDirectReadMetadataStore({ config, token: expiredToken, bindingId: BINDING_A, endpoint });
    await assert.rejects(expiredStore.list(BINDING_A, {}), (e: unknown) => {
      assert.ok(e instanceof FailClosed && e.code === "direct_read_token_refused");
      console.log("DEMO-REFUSAL post-expiry use (consumer preflight): direct_read_token_refused (expired)");
      return true;
    });
    // …and sqld refuses the expired token itself.
    await assertRefused(await execute(server, "metadata-db", expiredToken, "SELECT 1"), "post-expiry use (sqld)");
    // The stamp path: a direct-read token is not service auth.
    const harness = await makeHarness();
    const req = new Request("https://fleet-hosted.test/stamp", { headers: { authorization: `Bearer ${token}` } });
    await assert.rejects(authenticate(req, harness.deps), (e: unknown) => {
      assert.ok(e instanceof FailClosed && e.code === "data_plane_credential_refused");
      console.log("DEMO-REFUSAL stamp path (service auth): data_plane_credential_refused");
      return true;
    });
  } finally {
    server?.child.kill("SIGTERM");
    rmSync(dir, { recursive: true, force: true });
  }
});
