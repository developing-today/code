// #15538: a UserDO serves its event log from the tenant's D1 database
// once the migration principal switches it there after a verified
// rehome (POST /v1/migration/event-log/serve-d1).
//
// Oracle: the #15538 rules "one write path, no dual-write" and "it
// serves identically after the flip". After the switch, pushes land in
// D1 only and heads/pull/custody answer from D1; the switch refuses
// when the log moved on since the rehome; a D1-resident log with no
// binding fails closed instead of serving the stale DO copy.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { HDR_BINDING, HDR_IROH, HDR_JURISDICTION, HDR_ROUTED, UserDO } from "../src/user-do.ts";
import { HDR_MIGRATION } from "../src/migration-fence.ts";
import { authTranscript, bodyHashHex } from "../src/bridge-auth.ts";
import { BridgeStore } from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { decodeBatch, encodeBatch } from "../src/bridge-session.ts";
import { bytesToHex, importIdKey, type IdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";
import { installEmptyB02Snapshot } from "./b02-fixture.ts";

const A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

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

function storage() {
  const sql = fakeSql();
  const bucket = fakeBucket();
  const open = (tenantDb?: D1Binding, extra: Record<string, unknown> = {}) => {
    const state = {
      id: { name: A },
      storage: { sql },
      blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
    };
    const env: Record<string, unknown> = { BLOBS_US: bucket, ...extra };
    if (tenantDb) env.TENANT_DB = tenantDb;
    const doA = new UserDO(state as never, env as never);
    installEmptyB02Snapshot(sql, A);
    return doA;
  };
  return { sql, open };
}

function routed(path: string, init: RequestInit = {}, extra: Record<string, string> = {}): Request {
  const headers = new Headers(init.headers);
  headers.set(HDR_BINDING, A);
  headers.set(HDR_JURISDICTION, "us");
  headers.set(HDR_ROUTED, "restricted");
  for (const [k, v] of Object.entries(extra)) headers.set(k, v);
  return new Request("https://do" + path, { ...init, headers });
}

const migrate = (userDo: UserDO, path: string) =>
  userDo.fetch(routed(path, { method: "POST" }, { [HDR_MIGRATION]: "1" }));

/** A bridge call with a fresh ID-key proof. */
async function bridge(userDo: UserDO, key: IdKey, context: "push" | "pull" | "heads", body: Uint8Array) {
  const iroh = { [HDR_IROH]: key.publicHex };
  const ch = await userDo.fetch(routed("/v1/bridge/challenge", {}, iroh));
  assert.equal(ch.status, 200);
  const { nonce } = (await ch.json()) as { nonce: string };
  const signature = await key.sign(authTranscript(A, nonce, context, bodyHashHex(body)));
  const proof = { ...iroh, "x-id-nonce": nonce, "x-id-proof": bytesToHex(signature) };
  if (context === "heads") return userDo.fetch(routed("/v1/bridge/heads", {}, proof));
  return userDo.fetch(routed(`/v1/bridge/${context}`, { method: "POST", body: body as BodyInit }, proof));
}

async function push(userDo: UserDO, key: IdKey, events: SignedEvent[]): Promise<string[]> {
  const res = await bridge(userDo, key, "push", encodeBatch(events.map((e) => e.bytes)));
  assert.equal(res.status, 200);
  return ((await res.json()) as { outcomes: { kind: string }[] }).outcomes.map((o) => o.kind);
}

async function chainOf(key: IdKey, count: number): Promise<SignedEvent[]> {
  const events: SignedEvent[] = [];
  for (let seq = 0; seq < count; seq++) {
    events.push(
      await signEvent(key, {
        seq,
        backlink: seq === 0 ? null : events[seq - 1].idBytes,
        kind: "message",
        body: new TextEncoder().encode(`body ${seq}`),
      }),
    );
  }
  return events;
}

async function setup() {
  const s = storage();
  const db = fakeD1Binding();
  const userDo = s.open(db);
  const peer = await importIdKey(new Uint8Array(32).fill(91));
  const author = await importIdKey(new Uint8Array(32).fill(92));
  const events = await chainOf(author, 3);
  assert.deepEqual(await push(userDo, peer, events.slice(0, 2)), ["accepted", "accepted"]);
  return { ...s, db, userDo, peer, author, events };
}

test("after the switch the log is written and read in D1 only", async () => {
  const { sql, db, userDo, peer, author, events } = await setup();
  assert.equal((await migrate(userDo, "/v1/migration/rehome-d1")).status, 200);
  const switched = await migrate(userDo, "/v1/migration/event-log/serve-d1");
  assert.equal(switched.status, 200);
  assert.deepEqual(await switched.json(), { residency: "d1", authors: 1, already_serving: false });

  assert.deepEqual(await push(userDo, peer, [events[2]]), ["accepted"]);
  const d1 = new D1BridgeStore(db);
  assert.equal((await d1.syncEntries()).length, 3, "the new event is in D1");
  assert.equal(new BridgeStore(sql as never).syncEntries().length, 2, "and not in this object: no dual write");

  const heads = (await (await bridge(userDo, peer, "heads", new Uint8Array(0))).json()) as {
    heads: { author: string; next_seq: number }[];
  };
  assert.deepEqual(
    heads.heads.map((h) => [h.author, h.next_seq]),
    [[author.publicHex, 3]],
  );
  const pullBody = new TextEncoder().encode(JSON.stringify({ positions: [{ author: author.publicHex, next_seq: 0 }] }));
  const pull = await bridge(userDo, peer, "pull", pullBody);
  assert.equal(pull.status, 200);
  const pulled = decodeBatch(new Uint8Array(await pull.arrayBuffer()), {
    maxEventBytes: 65536,
    maxBatchEvents: 64,
    maxBatchBytes: 1 << 20,
    maxWantIds: 512,
  });
  assert.deepEqual(
    pulled,
    events.map((e) => e.bytes),
    "pull serves the whole log from D1",
  );

  const custody = await userDo.fetch(routed("/v1/custody"));
  assert.equal(custody.status, 200);

  const again = await migrate(userDo, "/v1/migration/event-log/serve-d1");
  assert.deepEqual(await again.json(), { residency: "d1", authors: 1, already_serving: true });
  const rehome = await migrate(userDo, "/v1/migration/rehome-d1");
  assert.equal(rehome.status, 409);
  assert.equal(((await rehome.json()) as { error: string }).error, "event_log_serving_d1");
});

test("the switch refuses when the log moved on since the rehome", async () => {
  const { db, userDo, peer, events } = await setup();
  assert.equal((await migrate(userDo, "/v1/migration/rehome-d1")).status, 200);
  assert.deepEqual(await push(userDo, peer, [events[2]]), ["accepted"], "this object still takes writes");
  const refused = await migrate(userDo, "/v1/migration/event-log/serve-d1");
  assert.equal(refused.status, 409);
  assert.equal(((await refused.json()) as { error: string }).error, "rehome_mismatch");
  assert.equal((await new D1BridgeStore(db).syncEntries()).length, 2, "D1 still holds only the rehomed copy");
  const heads = (await (await bridge(userDo, peer, "heads", new Uint8Array(0))).json()) as {
    heads: { next_seq: number }[];
  };
  assert.equal(heads.heads[0].next_seq, 3, "the log stays served from this object");
});

test("the switch refuses with no tenant database bound", async () => {
  const s = storage();
  const res = await migrate(s.open(), "/v1/migration/event-log/serve-d1");
  assert.equal(res.status, 503);
  assert.equal(((await res.json()) as { error: string }).error, "tenant_db_unbound");
});

test("a D1-resident log with its binding gone fails closed instead of serving the old copy", async () => {
  const { userDo, open, peer } = await setup();
  assert.equal((await migrate(userDo, "/v1/migration/rehome-d1")).status, 200);
  assert.equal((await migrate(userDo, "/v1/migration/event-log/serve-d1")).status, 200);
  const unbound = open();
  const res = await bridge(unbound, peer, "heads", new Uint8Array(0));
  assert.equal(res.status, 503);
  assert.equal(((await res.json()) as { error: string }).error, "tenant_db_unbound");
});

test("after the switch an append is admitted against the D1 plane's ceiling", async () => {
  const { db, userDo, open, peer, events } = await setup();
  assert.equal((await migrate(userDo, "/v1/migration/rehome-d1")).status, 200);
  assert.equal((await migrate(userDo, "/v1/migration/event-log/serve-d1")).status, 200);
  const held = await new D1BridgeStore(db).storedBytes();
  const tight = open(db, { TENANT_D1_CEILING_BYTES: String(held + 1) });
  const res = await bridge(tight, peer, "push", encodeBatch([events[2].bytes]));
  assert.equal(res.status, 413);
  const body = (await res.json()) as { error: string; message: string };
  assert.equal(body.error, "ceiling_exceeded");
  assert.match(body.message, /tenant D1 storage ceiling exceeded/);
  assert.equal((await new D1BridgeStore(db).syncEntries()).length, 2, "nothing was written");

  // A malformed ceiling fails closed. Checked while events[2] is still
  // new: a resent event that is already held writes nothing, so it
  // never reaches the ceiling check.
  const broken = open(db, { TENANT_D1_CEILING_BYTES: "lots" });
  const refused = await bridge(broken, peer, "push", encodeBatch([events[2].bytes]));
  assert.equal(refused.status, 500);
  assert.equal(((await refused.json()) as { error: string }).error, "ceiling_misconfigured");
  assert.equal((await new D1BridgeStore(db).syncEntries()).length, 2, "nothing was written");

  const roomy = open(db, { TENANT_D1_CEILING_BYTES: String(held * 10) });
  assert.deepEqual(await push(roomy, peer, [events[2]]), ["accepted"]);
});

test("D1 usage drives the tenant step, refuses DO growth, and preserves append and export", async () => {
  // Oracle: #15538's dual-plane budget criterion and #5868 decisions 3–5;
  // D1 bytes must drive the tenant step, while its reserve and exit paths survive.
  const { db, userDo, open, peer, author, events } = await setup();
  assert.equal((await userDo.fetch(routed("/v1/kv/recover", { method: "PUT", body: "reclaimable" }))).status, 200);
  const large = await signEvent(author, {
    seq: 2,
    backlink: events[1].idBytes,
    kind: "message",
    body: new Uint8Array(60_000).fill(7),
  });
  assert.deepEqual(await push(userDo, peer, [large]), ["accepted"]);
  assert.equal((await migrate(userDo, "/v1/migration/rehome-d1")).status, 200);
  assert.equal((await migrate(userDo, "/v1/migration/event-log/serve-d1")).status, 200);

  const d1Used = await new D1BridgeStore(db).storedBytes();
  const d1Ceiling = Math.max(d1Used + 1, Math.floor(d1Used / 0.9));
  const metered = open(db, {
    USER_CEILING_BYTES: "100000",
    TENANT_D1_CEILING_BYTES: String(d1Ceiling),
  });

  const usageRes = await metered.fetch(routed("/v1/usage"));
  assert.equal(usageRes.status, 200);
  const usage = (await usageRes.json()) as {
    budget_step: string;
    budget_planes: { do: { step: string }; d1: { step: string; used: number; ceiling: number } };
  };
  assert.equal(usage.budget_step, "refused", "the tenant reports the worse plane");
  assert.equal(usage.budget_planes.do.step, "normal");
  assert.equal(usage.budget_planes.d1.step, "refused");
  assert.equal(usage.budget_planes.d1.used, d1Used);
  assert.equal(usage.budget_planes.d1.ceiling, d1Ceiling);

  const denied = await metered.fetch(routed("/v1/kv/growth", { method: "PUT", body: "x" }));
  assert.equal(denied.status, 413);
  const refusal = (await denied.json()) as { error: string; refusal: { backend: string; step: string } };
  assert.equal(refusal.error, "budget_refused");
  assert.equal(refusal.refusal.backend, "d1", "the refusal names the plane that shed the write");
  assert.equal(refusal.refusal.step, "refused");

  assert.equal((await metered.fetch(routed("/v1/kv/recover", { method: "DELETE" }))).status, 200, "reclaim stays available");
  assert.equal((await metered.fetch(routed("/v1/export"))).status, 200, "the exit path stays available");
  const append = await signEvent(author, {
    seq: 3,
    backlink: large.idBytes,
    kind: "message",
    body: new TextEncoder().encode("reserved append"),
  });
  const appended = await bridge(metered, peer, "push", encodeBatch([append.bytes]));
  assert.equal(appended.status, 200, await appended.clone().text());
  assert.deepEqual(
    ((await appended.json()) as { outcomes: { kind: string }[] }).outcomes.map((o) => o.kind),
    ["accepted"],
    "journal append reserve survives the D1 refused step",
  );
});

test("DO usage independently drives the tenant step while D1 journal append remains available", async () => {
  // Oracle: #15538's dual-plane budget criterion and #5868 decision 3;
  // a refused DO plane must not consume the D1 journal append reserve.
  const { db, userDo, open, peer, author, events } = await setup();
  assert.equal(
    (await userDo.fetch(routed("/v1/kv/large", { method: "PUT", body: "d".repeat(8_192) }))).status,
    200,
  );
  assert.equal((await migrate(userDo, "/v1/migration/rehome-d1")).status, 200);
  assert.equal((await migrate(userDo, "/v1/migration/event-log/serve-d1")).status, 200);

  const measured = open(db, { TENANT_D1_CEILING_BYTES: "1000000" });
  const baseline = (await (await measured.fetch(routed("/v1/usage"))).json()) as { storage_bytes: number };
  const doCeiling = Math.max(baseline.storage_bytes + 1, Math.floor(baseline.storage_bytes / 0.9));
  const metered = open(db, {
    USER_CEILING_BYTES: String(doCeiling),
    TENANT_D1_CEILING_BYTES: "1000000",
  });
  const usage = (await (await metered.fetch(routed("/v1/usage"))).json()) as {
    budget_step: string;
    budget_planes: { do: { step: string }; d1: { step: string } };
  };
  assert.equal(usage.budget_step, "refused");
  assert.equal(usage.budget_planes.do.step, "refused");
  assert.equal(usage.budget_planes.d1.step, "normal");

  const denied = await metered.fetch(routed("/v1/kv/blocked", { method: "PUT", body: "x" }));
  assert.equal(denied.status, 413);
  assert.equal((await metered.fetch(routed("/v1/export"))).status, 200);
  const append = await signEvent(author, {
    seq: 2,
    backlink: events[1].idBytes,
    kind: "message",
    body: new TextEncoder().encode("reserved append"),
  });
  assert.deepEqual(await push(metered, peer, [append]), ["accepted"], "a refused DO plane reserves capacity for D1 journal writes");
});
