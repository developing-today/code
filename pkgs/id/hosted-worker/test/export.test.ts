// §6 export production at the Durable Object boundary (slice 4b,
// #13157): a seeded per-user DO — signed events pushed through the
// bridge, blobs uploaded through the slice-A routes — produces the
// §6 object/blob sets through GET /v1/bridge/export. The produced
// sets are pinned to a committed fixture
// (test/fixtures/hosted-export-sets.json) that the Rust suite in
// pkgs/id/src/hosted_export.rs feeds through build_export +
// verify_import: the two suites pin the same mapping from both
// ends. The whole two-source body (sets, watermarks, kv state) is
// pinned to test/fixtures/hosted-export-two-source.json, which the
// Rust ingest suite replays into a fresh node. Regenerate both
// fixtures with UPDATE_EXPORT_FIXTURE=1.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readFileSync, writeFileSync } from "node:fs";
import { HDR_BINDING, HDR_IROH, HDR_JURISDICTION, HDR_ROUTED, UserDO } from "../src/user-do.ts";
import { HDR_MIGRATION } from "../src/migration-fence.ts";
import { authTranscript, bodyHashHex, type AuthContext } from "../src/bridge-auth.ts";
import { blake3 } from "../../../hosted-primitives/src/blake3.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { bytesToHex, importIdKey, type IdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";
import { encodeBatch } from "../src/bridge-session.ts";
import { ExportProductionError, produceExportSets, produceTwoSourceExport } from "../src/export.ts";
import type { CborValue } from "../../../hosted-primitives/src/canonical-cbor.ts";
import { installEmptyB02Snapshot } from "./b02-fixture.ts";

const BINDING = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const FIXTURE_PATH = new URL("./fixtures/hosted-export-sets.json", import.meta.url);

/** The fixture author's seed: the Rust fixture test rebuilds the
 * binding with this same seed as its root key. */
const AUTHOR_SEED = new Uint8Array(32).fill(7);

const BLOB_ALPHA = new TextEncoder().encode("export fixture blob alpha");
const BLOB_BETA = new TextEncoder().encode("export fixture blob beta — second content");

function fakeD1Binding(): D1Binding {
  const db = new DatabaseSync(":memory:");
  const prepare = (query: string): D1BoundStatement => {
    let values: unknown[] = [];
    const statement: D1BoundStatement = {
      bind(...bound: Array<string | number | null | Uint8Array | ArrayBuffer>) {
        values = bound;
        return statement;
      },
      async run() {
        db.prepare(query).run(...(values as never[]));
      },
      async all<T extends Record<string, unknown>>() {
        return { results: db.prepare(query).all(...(values as never[])) as T[] };
      },
      async first<T extends Record<string, unknown>>() {
        return (db.prepare(query).get(...(values as never[])) as T | undefined) ?? null;
      },
    };
    return statement;
  };
  return {
    prepare,
    async batch<T>(statements: D1BoundStatement[]) {
      db.exec("BEGIN");
      try {
        for (const statement of statements) await statement.run();
        db.exec("COMMIT");
      } catch (error) {
        db.exec("ROLLBACK");
        throw error;
      }
      return [] as T[];
    },
  };
}

function fakeSql() {
  const db = new DatabaseSync(":memory:");
  return {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

function fakeBucket() {
  const objects = new Map<string, Uint8Array>();
  return {
    objects,
    async head(key: string) {
      const v = objects.get(key);
      return v ? { size: v.byteLength } : null;
    },
    async get(key: string) {
      const v = objects.get(key);
      if (!v) return null;
      return {
        size: v.byteLength,
        body: new ReadableStream({
          start(c) {
            c.enqueue(v);
            c.close();
          },
        }),
      };
    },
    async put(key: string, value: ArrayBuffer | Uint8Array) {
      objects.set(key, value instanceof Uint8Array ? value : new Uint8Array(value));
    },
    async delete(key: string) {
      objects.delete(key);
    },
  };
}

type Bucket = ReturnType<typeof fakeBucket>;
type Sql = ReturnType<typeof fakeSql>;

function makeDO(sql: Sql, bucket: Bucket, env: Record<string, unknown> = {}) {
  const state = {
    id: { name: BINDING },
    storage: { sql },
    blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
  };
  const doA = new UserDO(state as never, { BLOBS_US: bucket, ...env } as never);
  installEmptyB02Snapshot(sql, BINDING);
  return doA;
}

function routed(path: string, irohHex: string | null, init: RequestInit = {}): Request {
  const headers = new Headers(init.headers);
  headers.set(HDR_BINDING, BINDING);
  headers.set(HDR_JURISDICTION, "us");
  headers.set(HDR_ROUTED, "restricted");
  if (irohHex !== null) headers.set(HDR_IROH, irohHex);
  return new Request("https://do" + path, { ...init, headers });
}

async function challenge(doA: UserDO, irohHex: string): Promise<string> {
  const res = await doA.fetch(routed("/v1/bridge/challenge", irohHex));
  assert.equal(res.status, 200);
  const body = (await res.json()) as { nonce: string };
  return body.nonce;
}

async function proofHeaders(
  key: IdKey,
  nonce: string,
  context: AuthContext,
  body: Uint8Array,
): Promise<Record<string, string>> {
  const transcript = authTranscript(BINDING, nonce, context, bodyHashHex(body));
  const signature = await key.sign(transcript);
  return { "x-id-nonce": nonce, "x-id-proof": bytesToHex(signature) };
}

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return bytesToHex(new Uint8Array(digest));
}

const T = (v: string): CborValue => ({ kind: "text", value: v });
const B = (v: Uint8Array): CborValue => ({ kind: "bytes", value: v });
const U = (v: bigint): CborValue => ({ kind: "uint", value: v });

function documentExtra(content: Uint8Array, size: number): [string, CborValue] {
  return [
    "document",
    {
      kind: "map",
      value: [
        [T("media_type"), T("text/plain")],
        [T("content"), B(blake3(content))],
        [T("size"), U(BigInt(size))],
      ],
    },
  ];
}

interface Seeded {
  doA: UserDO;
  sql: Sql;
  bucket: Bucket;
  key: IdKey;
  events: SignedEvent[];
  blobHashes: { alpha: string; beta: string };
}

/** Seeds the fixture store: two blobs through the slice-A routes,
 * then a four-event chain through the bridge — a plain message, a
 * document citing alpha, a document citing beta, and a second
 * document citing alpha again. */
async function seedStore(): Promise<Seeded> {
  const sql = fakeSql();
  const bucket = fakeBucket();
  const doA = makeDO(sql, bucket);
  const key = await importIdKey(AUTHOR_SEED);

  const putBlob = async (bytes: Uint8Array): Promise<string> => {
    const res = await doA.fetch(routed("/v1/blobs", null, { method: "PUT", body: bytes as BodyInit }));
    assert.equal(res.status, 200);
    const body = (await res.json()) as { hash: string };
    return body.hash;
  };
  const alpha = await putBlob(BLOB_ALPHA);
  const beta = await putBlob(BLOB_BETA);
  assert.equal(alpha, await sha256Hex(BLOB_ALPHA));
  assert.equal(beta, await sha256Hex(BLOB_BETA));

  const drafts: [string, [string, CborValue] | null][] = [
    ["message", null],
    ["document.put", documentExtra(BLOB_ALPHA, BLOB_ALPHA.byteLength)],
    ["document.put", documentExtra(BLOB_BETA, BLOB_BETA.byteLength)],
    ["document.put", documentExtra(BLOB_ALPHA, BLOB_ALPHA.byteLength)],
  ];
  const events: SignedEvent[] = [];
  for (let seq = 0; seq < drafts.length; seq++) {
    const [kind, extra] = drafts[seq];
    events.push(
      await signEvent(key, {
        seq,
        backlink: seq === 0 ? null : events[seq - 1].idBytes,
        kind,
        extra: extra ? [extra] : [],
      }),
    );
  }
  const batch = encodeBatch(events.map((e) => e.bytes));
  const nonce = await challenge(doA, key.publicHex);
  const headers = await proofHeaders(key, nonce, "push", batch);
  const push = await doA.fetch(
    routed("/v1/bridge/push", key.publicHex, { method: "POST", headers, body: batch as BodyInit }),
  );
  assert.equal(push.status, 200);
  const pushBody = (await push.json()) as { outcomes: { kind: string }[] };
  assert.deepEqual(
    pushBody.outcomes.map((o) => o.kind),
    ["accepted", "accepted", "accepted", "accepted"],
  );
  return { doA, sql, bucket, key, events, blobHashes: { alpha, beta } };
}

async function callExport(doA: UserDO, key: IdKey): Promise<Response> {
  const nonce = await challenge(doA, key.publicHex);
  const headers = await proofHeaders(key, nonce, "export", new Uint8Array(0));
  return doA.fetch(routed("/v1/bridge/export", key.publicHex, { headers }));
}

interface WireSets {
  objects: { hash: string; signer: string; signature: string; blob_refs: string[]; bytes: number[] }[];
  blobs: { hash: string; bytes: number[] }[];
  object_count: number;
  blob_count: number;
  objects_digest: string;
}

interface WireState {
  format: string;
  watermark: number;
  kv: { key: string; value: string }[];
}

type ExportBody = WireSets & { watermarks: { state: number }; state: WireState };

async function putKv(doA: UserDO, key: string, value: string): Promise<void> {
  const res = await doA.fetch(routed(`/v1/kv/${key}`, null, { method: "PUT", body: value }));
  assert.equal(res.status, 200);
}

/** The DO's current head and kv rows, through the unsigned export. */
async function currentState(doA: UserDO): Promise<{ watermark: number; kv: Record<string, string> }> {
  const res = await doA.fetch(routed("/v1/export", null));
  assert.equal(res.status, 200);
  return (await res.json()) as { watermark: number; kv: Record<string, string> };
}

test("the state half carries every kv row, sorted by key bytes, at the signed head", async () => {
  const { doA, key } = await seedStore();
  // Inserted out of order; uppercase sorts before lowercase by bytes.
  for (const [k, v] of [
    ["zeta", "last"],
    ["Alpha", "A"],
    ["a-b", ""],
    ["prefs.theme", "dark"],
  ] as const) {
    await putKv(doA, k, v);
  }
  const before = await currentState(doA);
  const res = await callExport(doA, key);
  assert.equal(res.status, 200);
  const body = (await res.json()) as ExportBody;
  assert.equal(body.state.format, "hosted-state/v1");
  assert.equal(body.state.watermark, body.watermarks.state);
  assert.equal(body.state.watermark, before.watermark);
  assert.deepEqual(
    body.state.kv.map((e) => e.key),
    ["Alpha", "a-b", "prefs.theme", "zeta"],
  );
  assert.deepEqual(Object.fromEntries(body.state.kv.map((e) => [e.key, e.value])), before.kv);
  // Only kv travels: no meta key, no bookkeeping column.
  for (const entry of body.state.kv) assert.deepEqual(Object.keys(entry).sort(), ["key", "value"]);
  assert.deepEqual(Object.keys(body.state).sort(), ["format", "kv", "watermark"]);
});

test("a kv write racing the export lands in the state half with its head, or neither does", async () => {
  // Oracle (state-payload design §9): the exported rows match
  // watermarks.state exactly. Both orders of issuing the two requests.
  for (const exportFirst of [true, false]) {
    const { doA, key } = await seedStore();
    await putKv(doA, "existing", "1");
    const start = await currentState(doA);
    const exporting = exportFirst ? callExport(doA, key) : null;
    const writing = putKv(doA, "raced", "2");
    const res = await (exporting ?? callExport(doA, key));
    await writing;
    assert.equal(res.status, 200);
    const body = (await res.json()) as ExportBody;
    const end = await currentState(doA);
    assert.ok(end.watermark > start.watermark, "the racing write advanced the head");
    const rows = Object.fromEntries(body.state.kv.map((e) => [e.key, e.value]));
    assert.equal(body.state.watermark, body.watermarks.state);
    if ("raced" in rows) {
      assert.equal(body.state.watermark, end.watermark, "the write is in the export, so is its head");
      assert.deepEqual(rows, end.kv);
    } else {
      assert.equal(body.state.watermark, start.watermark, "the write is not in the export, nor its head");
      assert.deepEqual(rows, start.kv);
    }
  }
});

test("export production: seeded DO yields the §6 sets, pinned to the fixture", async () => {
  const { doA, key, events, blobHashes } = await seedStore();
  const res = await callExport(doA, key);
  assert.equal(res.status, 200);
  const { watermarks, state, ...wire } = (await res.json()) as WireSets & {
    watermarks: { events: { residency: string; watermark: number }; state: number };
    state: WireState;
  };

  // Two-source export (#15538): the event watermark (a DO-resident
  // log's applied events) and the DO state watermark, stamped beside
  // the sets. The sets alone are the cross-language fixture.
  assert.deepEqual(watermarks.events, { residency: "do", watermark: 4 });
  assert.ok(Number.isSafeInteger(watermarks.state) && watermarks.state >= 1, "the DO head the export read at");
  // The state half (#15538): read at the same head; this store holds
  // no kv rows, so it carries an empty, signed-able table.
  assert.deepEqual(state, { format: "hosted-state/v1", watermark: watermarks.state, kv: [] });

  assert.equal(wire.object_count, 4);
  assert.equal(wire.blob_count, 2);
  assert.equal(wire.objects.length, 4);
  assert.equal(wire.blobs.length, 2);

  // Canonical (hash) order, strictly ascending.
  const hashes = wire.objects.map((o) => o.hash);
  assert.deepEqual(hashes, [...hashes].sort());
  const blobHashList = wire.blobs.map((b) => b.hash);
  assert.deepEqual(blobHashList, [...blobHashList].sort());

  // Every object maps its stored envelope verbatim: bytes are the
  // pushed bytes, signer is the author, signature is the envelope's
  // own — nothing re-encoded, nothing re-signed.
  const byHash = new Map(wire.objects.map((o) => [o.hash, o]));
  for (const event of events) {
    const object = byHash.get(await sha256Hex(event.bytes));
    assert.ok(object, `event ${event.id} is in the export`);
    assert.deepEqual(object.bytes, [...event.bytes]);
    assert.equal(object.signer, event.authorHex);
    assert.equal(object.signature, event.signatureHex);
  }

  // Citations resolved by content to the §6 (SHA-256) blob names:
  // alpha cited by two objects, beta by one; each blob carried once.
  const docRefs = wire.objects.filter((o) => o.blob_refs.length > 0).map((o) => o.blob_refs[0]);
  assert.deepEqual(docRefs.sort(), [blobHashes.alpha, blobHashes.alpha, blobHashes.beta].sort());
  assert.deepEqual(blobHashList, [blobHashes.alpha, blobHashes.beta].sort());
  const blobBytes = new Map(wire.blobs.map((b) => [b.hash, b.bytes]));
  assert.deepEqual(blobBytes.get(blobHashes.alpha), [...BLOB_ALPHA]);
  assert.deepEqual(blobBytes.get(blobHashes.beta), [...BLOB_BETA]);

  // The digest is SHA-256 of the concatenated object hash bytes in
  // canonical order, computed here independently of the producer.
  const concatenated = new Uint8Array(hashes.length * 32);
  hashes.forEach((hash, i) => {
    for (let j = 0; j < 32; j++) {
      concatenated[i * 32 + j] = parseInt(hash.slice(j * 2, j * 2 + 2), 16);
    }
  });
  assert.equal(wire.objects_digest, await sha256Hex(concatenated));

  // The cross-language contract: the Rust suite verifies an export
  // assembled from exactly these sets.
  if (process.env.UPDATE_EXPORT_FIXTURE) {
    writeFileSync(FIXTURE_PATH, JSON.stringify(wire, null, 2) + "\n");
  } else {
    const fixture = JSON.parse(readFileSync(FIXTURE_PATH, "utf8")) as WireSets;
    assert.deepEqual(wire, fixture);
  }
});

const TWO_SOURCE_FIXTURE_PATH = new URL("./fixtures/hosted-export-two-source.json", import.meta.url);

test("the whole two-source export body, state half included, is pinned to its fixture", async () => {
  // The cross-language round trip (#15538): the Rust suite in
  // pkgs/id/src/hosted_ingest.rs assembles this exact body (sets,
  // both watermarks and the kv rows) into a signed export, verifies
  // it and ingests it into a fresh node, events, blobs and state.
  const { doA, key } = await seedStore();
  for (const [k, v] of [
    ["prefs.theme", "dark"],
    ["Alpha", "A"],
    ["counter", "3"],
  ] as const) {
    await putKv(doA, k, v);
  }
  const res = await callExport(doA, key);
  assert.equal(res.status, 200);
  const body = (await res.json()) as ExportBody & {
    watermarks: { events: { residency: string; watermark: number }; state: number };
  };
  assert.deepEqual(body.watermarks.events, { residency: "do", watermark: 4 });
  assert.equal(body.state.watermark, body.watermarks.state);
  assert.deepEqual(
    body.state.kv.map((e) => e.key),
    ["Alpha", "counter", "prefs.theme"],
  );
  if (process.env.UPDATE_EXPORT_FIXTURE) {
    writeFileSync(TWO_SOURCE_FIXTURE_PATH, JSON.stringify(body, null, 2) + "\n");
  } else {
    const fixture = JSON.parse(readFileSync(TWO_SOURCE_FIXTURE_PATH, "utf8")) as unknown;
    assert.deepEqual(body, fixture);
  }
});

test("export stays available from a read-only, at-cap store", async () => {
  const { doA, sql, bucket, key } = await seedStore();
  const usage = (await (await doA.fetch(routed("/v1/usage", null))).json()) as {
    storage_bytes: number;
  };
  // A second DO over the same store, capped at exactly its current
  // usage: writes fail closed there, reads and export remain.
  const capped = makeDO(sql, bucket, { USER_CEILING_BYTES: String(usage.storage_bytes) });
  const res = await callExport(capped, key);
  assert.equal(res.status, 200);
  const wire = (await res.json()) as WireSets;
  assert.equal(wire.object_count, 4);
  assert.equal(wire.blob_count, 2);
});

test("a referenced blob R2 cannot produce fails the export loudly, naming the hash", async () => {
  const { doA, bucket, key, blobHashes } = await seedStore();
  bucket.objects.delete(blobHashes.beta);
  const res = await callExport(doA, key);
  assert.equal(res.status, 502);
  const body = (await res.json()) as { error: string; message: string };
  assert.equal(body.error, "export_production_failed");
  assert.ok(body.message.includes(blobHashes.beta), `failure names the missing blob hash: ${body.message}`);
});

test("an object citing content no referenced blob produces fails loudly, naming the cited hash", async () => {
  const sql = fakeSql();
  const bucket = fakeBucket();
  const doA = makeDO(sql, bucket);
  const key = await importIdKey(AUTHOR_SEED);
  const ghost = new TextEncoder().encode("content that was never uploaded");
  const event = await signEvent(key, {
    seq: 0,
    kind: "document.put",
    extra: [documentExtra(ghost, ghost.byteLength)],
  });
  const batch = encodeBatch([event.bytes]);
  const nonce = await challenge(doA, key.publicHex);
  const headers = await proofHeaders(key, nonce, "push", batch);
  const push = await doA.fetch(
    routed("/v1/bridge/push", key.publicHex, { method: "POST", headers, body: batch as BodyInit }),
  );
  assert.equal(push.status, 200);
  const res = await callExport(doA, key);
  assert.equal(res.status, 502);
  const body = (await res.json()) as { error: string; message: string };
  assert.equal(body.error, "export_production_failed");
  assert.ok(body.message.includes(bytesToHex(blake3(ghost))), `failure names the cited content hash: ${body.message}`);
});

test("the export leg fails closed without a proof, like every bridge leg", async () => {
  const { doA, key } = await seedStore();
  const res = await doA.fetch(routed("/v1/bridge/export", key.publicHex));
  assert.equal(res.status, 401);
});

test("D1 event residency keeps KV, usage detail, and export state on UserDO SQLite", async () => {
  // Oracle: #15482 §§3.2–3.5 place KV, usage detail, and export state
  // in UserDO SQLite; #15538 §6 requires D1 event and DO state watermarks.
  const { sql, bucket, key } = await seedStore();
  const tenantDb = fakeD1Binding();
  const doA = makeDO(sql, bucket, { TENANT_DB: tenantDb });
  const migrate = (path: string) =>
    doA.fetch(
      routed(path, null, {
        method: "POST",
        headers: { [HDR_MIGRATION]: "1" },
      }),
    );

  const rehomed = await migrate("/v1/migration/rehome-d1");
  assert.equal(rehomed.status, 200, await rehomed.clone().text());
  const switched = await migrate("/v1/migration/event-log/serve-d1");
  assert.equal(switched.status, 200, await switched.clone().text());

  const put = await doA.fetch(routed("/v1/kv/prefs.theme", null, { method: "PUT", body: "dark" }));
  assert.equal(put.status, 200);
  const usageRes = await doA.fetch(routed("/v1/usage", null));
  assert.equal(usageRes.status, 200);
  const usage = (await usageRes.json()) as {
    requests: number;
    kv_count: number;
    kv_bytes: number;
    blob_count: number;
  };
  assert.equal(usage.kv_count, 1);
  assert.equal(usage.kv_bytes, new TextEncoder().encode("dark").byteLength);
  assert.equal(usage.blob_count, 2);
  assert.ok(usage.requests > 0, "request metering remains available from the DO");
  const kvRows = sql.exec("SELECT key, value FROM kv ORDER BY key").toArray();
  assert.equal(kvRows.length, 1);
  assert.equal(kvRows[0].key, "prefs.theme");
  assert.equal(kvRows[0].value, "dark");

  const d1Tables = (
    await tenantDb.prepare("SELECT name FROM sqlite_master WHERE type = 'table'").all<{ name: string }>()
  ).results.map((row) => row.name);
  assert.ok(d1Tables.includes("bridge_events"), "the D1 database owns the signed event log");
  for (const table of ["kv", "meta", "usage", "exports"]) {
    assert.equal(d1Tables.includes(table), false, `${table} remains out of tenant D1`);
  }

  const exported = await callExport(doA, key);
  assert.equal(exported.status, 200, await exported.clone().text());
  const body = (await exported.json()) as ExportBody & {
    watermarks: { events: { residency: string; watermark: number }; state: number };
  };
  assert.equal(body.watermarks.events.residency, "d1");
  assert.equal(body.watermarks.events.watermark, (await new D1BridgeStore(tenantDb).appliedEvents()).length);
  assert.equal(body.state.watermark, body.watermarks.state);
  assert.deepEqual(body.state.kv, [{ key: "prefs.theme", value: "dark" }]);
});

test("produceExportSets deduplicates blobRefs and bounds concurrent R2 fetches", async () => {
  const payloads = [BLOB_ALPHA, BLOB_BETA, new TextEncoder().encode("export fixture blob gamma")];
  const byHash = new Map<string, Uint8Array>();
  const refs: { hash: string }[] = [];
  for (const bytes of payloads) {
    const hash = bytesToHex(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)));
    byHash.set(hash, bytes);
    refs.push({ hash }, { hash }); // duplicate entries must fetch once
  }

  let inFlight = 0;
  let maxInFlight = 0;
  const fetchCounts = new Map<string, number>();
  const sets = await produceExportSets(
    [],
    refs,
    async (hash) => {
      inFlight++;
      maxInFlight = Math.max(maxInFlight, inFlight);
      fetchCounts.set(hash, (fetchCounts.get(hash) ?? 0) + 1);
      await new Promise((resolve) => setTimeout(resolve, 5));
      inFlight--;
      return byHash.get(hash) ?? null;
    },
    { concurrency: 2 },
  );

  assert.equal(sets.object_count, 0);
  assert.equal(sets.blob_count, 0);
  assert.ok(maxInFlight <= 2, `expected maxInFlight <= 2, got ${maxInFlight}`);
  for (const [hash, count] of fetchCounts) {
    assert.equal(count, 1, `expected blob ${hash} to be fetched once, got ${count}`);
  }
});

test("produceExportSets stops remaining R2 workers after first missing blob", async () => {
  const refs = Array.from({ length: 12 }, (_, i) => ({
    hash: i.toString(16).padStart(64, "0"),
  }));
  let fetched = 0;
  await assert.rejects(
    produceExportSets(
      [],
      refs,
      async (hash) => {
        fetched++;
        if (hash === refs[0]!.hash) return null;
        await new Promise((resolve) => setTimeout(resolve, 10));
        return null;
      },
      { concurrency: 2 },
    ),
    (error: unknown) => error instanceof ExportProductionError && error.hash === refs[0]!.hash,
  );
  assert.ok(fetched <= 3, `expected workers to abort early, fetched ${fetched} blobs`);
});

test("produceTwoSourceExport forwards concurrency options to produceExportSets", async () => {
  const payloads = [BLOB_ALPHA, BLOB_BETA, new TextEncoder().encode("two-source blob gamma")];
  const byHash = new Map<string, Uint8Array>();
  const refs: { hash: string }[] = [];
  for (const bytes of payloads) {
    const hash = bytesToHex(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)));
    byHash.set(hash, bytes);
    refs.push({ hash });
  }
  let inFlight = 0;
  let maxInFlight = 0;
  const result = await produceTwoSourceExport(
    { residency: "d1", appliedEvents: () => [] },
    7,
    refs,
    async (hash) => {
      inFlight++;
      maxInFlight = Math.max(maxInFlight, inFlight);
      await new Promise((resolve) => setTimeout(resolve, 5));
      inFlight--;
      return byHash.get(hash) ?? null;
    },
    { concurrency: 1 },
  );
  assert.equal(maxInFlight, 1);
  assert.deepEqual(result.watermarks, { events: { residency: "d1", watermark: 0 }, state: 7 });
});

test("an export reads an uncited blob once, then never again (#29830)", async () => {
  const { doA, bucket, key } = await seedStore();
  // A third blob that no object cites.
  const uncited = new TextEncoder().encode("a blob nobody cites ".repeat(100));
  const put = await doA.fetch(routed("/v1/blobs", null, { method: "PUT", body: uncited as BodyInit }));
  assert.equal(put.status, 200);
  const uncitedHash = ((await put.json()) as { hash: string }).hash;
  const reads: string[] = [];
  const get = bucket.get.bind(bucket);
  bucket.get = async (k: string) => {
    reads.push(k);
    return get(k);
  };
  const first = (await (await callExport(doA, key)).json()) as ExportBody;
  assert.equal(reads.filter((k) => k.includes(uncitedHash)).length, 1, "the first export learns the uncited blob");
  reads.length = 0;
  const second = (await (await callExport(doA, key)).json()) as ExportBody;
  assert.equal(reads.filter((k) => k.includes(uncitedHash)).length, 0, "a later export does not read it");
  assert.equal(reads.length, 2, "only the two cited blobs are read");
  assert.deepEqual(second.objects, first.objects);
  assert.deepEqual(second.blobs, first.blobs);
  assert.equal(second.objects_digest, first.objects_digest);
  assert.ok(!second.blobs.some((b) => b.hash === uncitedHash));
});

test("a cited blob whose bytes no longer match its recorded BLAKE3 fails the export (#29830)", async () => {
  const { doA, sql, key, blobHashes } = await seedStore();
  assert.equal((await callExport(doA, key)).status, 200);
  // A record that names other content: the citation no longer
  // resolves, and the export fails loudly rather than leave it out.
  sql.exec("UPDATE blob_content SET blake3 = ? WHERE hash = ?", "00".repeat(32), blobHashes.alpha);
  let res = await callExport(doA, key);
  assert.equal(res.status, 502);
  assert.match(((await res.json()) as { message: string }).message, /cites content/);
  // A record that names content an object cites, on the wrong blob:
  // reading it shows the bytes are not that content.
  const betaContent = String(
    sql.exec("SELECT blake3 FROM blob_content WHERE hash = ?", blobHashes.beta).toArray()[0].blake3,
  );
  sql.exec("UPDATE blob_content SET blake3 = ? WHERE hash = ?", betaContent, blobHashes.alpha);
  res = await callExport(doA, key);
  assert.equal(res.status, 502);
  assert.match(((await res.json()) as { message: string }).message, /no longer has the BLAKE3/);
});

async function exportCall(doA: UserDO, key: IdKey, path: string): Promise<Response> {
  const nonce = await challenge(doA, key.publicHex);
  const headers = await proofHeaders(key, nonce, "export", new Uint8Array(0));
  return doA.fetch(routed(path, key.publicHex, { headers }));
}

test("a paged export assembles to exactly the one-shot export (#29830)", async () => {
  const { doA, key } = await seedStore();
  const whole = (await (await callExport(doA, key)).json()) as ExportBody;
  for (const limit of [1, 3, 256]) {
    const objects: WireSets["objects"] = [];
    let after: string | null = null;
    let watermark: number | null = null;
    let pages = 0;
    for (;;) {
      const q = `limit=${limit}${after ? `&after=${after}` : ""}`;
      const res = await exportCall(doA, key, `/v1/bridge/export/objects?${q}`);
      assert.equal(res.status, 200);
      const page = (await res.json()) as {
        objects: WireSets["objects"];
        next: string | null;
        watermarks: { events: { watermark: number } };
      };
      pages += 1;
      assert.ok(page.objects.length <= limit);
      watermark ??= page.watermarks.events.watermark;
      assert.equal(page.watermarks.events.watermark, watermark, "one snapshot across pages");
      objects.push(...page.objects);
      if (page.next === null) break;
      after = page.next;
    }
    assert.equal(pages, Math.ceil(4 / limit));
    assert.equal(watermark, objects.length);
    objects.sort((a, b) => (a.hash < b.hash ? -1 : 1));
    assert.deepEqual(objects, whole.objects, `limit ${limit}`);
  }
  // Each cited blob, read apart, is the one-shot export's blob.
  for (const blob of whole.blobs) {
    const res = await exportCall(doA, key, `/v1/bridge/export/blob/${blob.hash}`);
    assert.equal(res.status, 200);
    assert.deepEqual([...new Uint8Array(await res.arrayBuffer())], blob.bytes);
  }
});

test("a paged export refuses a bad cursor, a bad limit and a blob the store does not hold (#29830)", async () => {
  const { doA, key } = await seedStore();
  assert.equal((await exportCall(doA, key, "/v1/bridge/export/objects?after=nope")).status, 400);
  assert.equal((await exportCall(doA, key, "/v1/bridge/export/objects?limit=0")).status, 400);
  assert.equal((await exportCall(doA, key, "/v1/bridge/export/objects?limit=5000")).status, 400);
  assert.equal((await exportCall(doA, key, `/v1/bridge/export/blob/${"ab".repeat(32)}`)).status, 404);
  assert.equal((await exportCall(doA, key, "/v1/bridge/export/blob/xyz")).status, 400);
  // No proof, no page.
  assert.equal((await doA.fetch(routed("/v1/bridge/export/objects", key.publicHex))).status, 401);
});

test("a paged export page reads only the blobs its objects cite, once their BLAKE3 is known (#29950)", async () => {
  const { doA, sql, bucket, key, blobHashes } = await seedStore();
  // Uncited blobs the store holds besides.
  for (let i = 0; i < 5; i++) {
    const bytes = new TextEncoder().encode(`an uncited blob ${i} `.repeat(50));
    assert.equal((await doA.fetch(routed("/v1/blobs", null, { method: "PUT", body: bytes as BodyInit }))).status, 200);
  }
  const unknown = () => Number(sql.exec("SELECT n FROM blob_content_unknown").toArray()[0].n);
  assert.equal(unknown(), 7, "no blob's BLAKE3 is known yet");
  const reads: string[] = [];
  const get = bucket.get.bind(bucket);
  bucket.get = async (k: string) => {
    reads.push(k);
    return get(k);
  };
  // The first page reads every blob whose BLAKE3 it does not know.
  assert.equal((await exportCall(doA, key, "/v1/bridge/export/objects?limit=1")).status, 200);
  assert.equal(reads.length, 7);
  assert.equal(unknown(), 0);
  // Later pages read no blob bytes and no list of every blob.
  reads.length = 0;
  const queries: string[] = [];
  const exec = sql.exec.bind(sql);
  sql.exec = ((query: string, ...params: unknown[]) => {
    queries.push(query);
    return exec(query, ...params);
  }) as typeof sql.exec;
  let after: string | null = null;
  for (;;) {
    const res = await exportCall(doA, key, `/v1/bridge/export/objects?limit=1${after ? `&after=${after}` : ""}`);
    assert.equal(res.status, 200);
    const page = (await res.json()) as { next: string | null };
    if (page.next === null) break;
    after = page.next;
  }
  assert.equal(reads.length, 0);
  assert.ok(!queries.some((q) => /SELECT hash FROM blobs ORDER BY hash/.test(q)), "no page lists every blob");
  assert.ok(
    !queries.some((q) => /NOT EXISTS \(SELECT 1 FROM blob_content c WHERE c\.hash = b\.hash\)\s*$/.test(q.trim())),
    "nor looks for unknown blobs once there are none",
  );
  assert.ok(Object.values(blobHashes).length > 0);
});
