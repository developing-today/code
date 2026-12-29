// Issue #12807 (component F slice 5 of #9084), wiring remainder:
// PublicationService served through the Worker entry point, and
// advanceCdnEpoch() called from the GC sweep schedule.
//
// Oracle: the issue's acceptance criteria (publish/unpublish flow
// with tests through the entry point — published content readable
// via the publication reference alone, unpublished content refused
// new capabilities, no byte copy at publish time) plus PR #15688's
// recorded remainder (wire PublicationService into a worker route;
// call advanceCdnEpoch() from the GC sweep schedule).
//
// Harness style follows test/tenancy-entry.test.ts (through the
// worker default export with namespace fakes) and
// test/gc-revocation-conformance.test.ts (the real
// R2ObjectPlaneAdapter over an in-memory bucket). The public plane
// namespace fake is backed by real PublicPlaneDO instances over
// node:sqlite, so the routes run against the real public DB,
// index, sweeper and publication service.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import worker from "../src/worker.ts";
import { PublicPlaneDO, HDR_PUBLICATION_PUBLISHER } from "../src/public-plane-do.ts";
import { BLOBS_BINDING_FOR_JURISDICTION, publicPlaneStub, type Jurisdiction } from "../src/routing.ts";
import { ReferenceStore, type Partition } from "../src/references.ts";
import { R2ObjectPlaneAdapter, type R2ListableBucket } from "../src/object-plane-r2.ts";
import {
  sha256Hex,
  verifyReadCapability,
  type AdapterCapabilityMatrix,
  type DeleteFence,
  type ObjectHead,
  type ObjectPlaneAdapter,
  type ObjectReadCapability,
  type ReadResult,
  type StagingReceipt,
  type VerifyExpectation,
} from "../src/object-plane.ts";
import type { TenancyDatabase } from "../src/tenancy-registry.ts";

const PUBLISHER = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CALLER_TOKEN = "publication-entry-caller-token";
/** The front-door caller directory (#15479): the test caller
 * authenticates with CALLER_TOKEN and resolves to the PUBLISHER
 * binding in the us jurisdiction. */
const CALLERS = JSON.stringify([{ token: CALLER_TOKEN, bindingId: PUBLISHER, jurisdiction: "us" }]);
const KEY_STR = "publication-entry-test-key";
const KEY = new TextEncoder().encode(KEY_STR);
const US_PUBLIC: Partition = { jurisdiction: "us", tier: "public" };
const T0 = "2026-11-29T00:00:00.000Z";
const PAYLOAD = new TextEncoder().encode("publication entry point payload");

function streamOf(bytes: Uint8Array): ReadableStream {
  return new ReadableStream({
    start(controller) {
      controller.enqueue(bytes);
      controller.close();
    },
  });
}

class MapBackend {
  objects = new Map<string, Uint8Array>();
  async head(key: string) {
    const found = this.objects.get(key);
    return found === undefined ? null : { size: found.length };
  }
  async get(key: string) {
    const found = this.objects.get(key);
    return found === undefined ? null : { bytes: found.slice(), size: found.length };
  }
  async put(key: string, bytes: Uint8Array) {
    this.objects.set(key, bytes.slice());
  }
  async delete(key: string) {
    this.objects.delete(key);
  }
  async list(prefix: string) {
    return [...this.objects.keys()].filter((k) => k.startsWith(prefix)).sort();
  }
}

function asR2Bucket(backend: MapBackend): R2ListableBucket {
  return {
    head: async (key: string) => {
      const found = await backend.head(key);
      return found === null ? null : { size: found.size };
    },
    get: async (key: string) => {
      const found = await backend.get(key);
      return found === null ? null : { body: streamOf(found.bytes), size: found.size };
    },
    put: async (key: string, value: ArrayBuffer | Uint8Array) => {
      await backend.put(key, value instanceof Uint8Array ? value : new Uint8Array(value));
    },
    delete: (key: string) => backend.delete(key),
    list: async ({ prefix }) => ({
      objects: (await backend.list(prefix)).map((key) => ({ key })),
      truncated: false,
    }),
  };
}

/** A functional in-memory adapter declaring a CDN-eligible
 * replica class — the class the R2 adapter does not declare, so
 * the CDN-path wiring is exercised through the PublicPlaneDO
 * adapter seam (PublicPlaneOverrides) with this fake while the R2
 * plane's own cdn_not_eligible refusal is pinned separately. */
class CdnFakeAdapter implements ObjectPlaneAdapter {
  readonly partition: Partition;
  readonly objects = new Map<string, Uint8Array>();
  private staged = new Map<string, Uint8Array>();
  constructor(partition: Partition) {
    this.partition = partition;
  }
  capabilities(): AdapterCapabilityMatrix {
    return {
      provider: "fake-cdn",
      conditionalWrite: "if-none-match",
      rangeReads: "client-slice",
      multipart: { supported: false },
      replicaClasses: ["standard", "cdn-edge"],
      cdnEligible: true,
      readAfterWrite: true,
      stagingTtlSeconds: 86400,
      notes: [],
    };
  }
  async putStaged(bytes: Uint8Array, opts?: { now?: string }): Promise<StagingReceipt> {
    const contentId = await sha256Hex(bytes);
    const stagingId = `stg-${contentId}`;
    this.staged.set(stagingId, bytes.slice());
    return { stagingId, contentId, sizeBytes: bytes.length, sha256: contentId, stagedAt: opts?.now ?? T0 };
  }
  async verify(stagingId: string, expected: VerifyExpectation): Promise<StagingReceipt> {
    const bytes = this.staged.get(stagingId);
    if (!bytes || bytes.length !== expected.sizeBytes || (await sha256Hex(bytes)) !== expected.sha256) {
      throw new Error("staged bytes do not match the expectation");
    }
    return { stagingId, contentId: expected.sha256, sizeBytes: bytes.length, sha256: expected.sha256, stagedAt: T0 };
  }
  async publish(stagingId: string, contentId: string): Promise<ObjectHead> {
    const bytes = this.staged.get(stagingId);
    if (!bytes || (await sha256Hex(bytes)) !== contentId) throw new Error("staged bytes do not match the content id");
    this.objects.set(contentId, bytes);
    this.staged.delete(stagingId);
    return { contentId, sizeBytes: bytes.length, servedFromReplica: 0 };
  }
  async head(contentId: string): Promise<ObjectHead | null> {
    const bytes = this.objects.get(contentId);
    return bytes ? { contentId, sizeBytes: bytes.length, servedFromReplica: 0 } : null;
  }
  async read(contentId: string, capability: ObjectReadCapability, opts?: { now?: string }): Promise<ReadResult> {
    await verifyReadCapability(KEY, contentId, this.partition, capability, opts?.now ?? new Date().toISOString());
    const bytes = this.objects.get(contentId);
    if (!bytes) throw new Error("no replica");
    return { bytes: bytes.slice(), head: { contentId, sizeBytes: bytes.length, servedFromReplica: 0 } };
  }
  async deleteReplica(contentId: string, _fence: DeleteFence): Promise<{ deleted: boolean }> {
    return { deleted: this.objects.delete(contentId) };
  }
  async reapStaging(): Promise<{ reaped: number }> {
    const n = this.staged.size;
    this.staged.clear();
    return { reaped: n };
  }
}

function fakeSql(db: DatabaseSync) {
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

function registryDb(): TenancyDatabase {
  return {
    prepare(_query: string) {
      return {
        bind(bindingId: string) {
          return {
            async first<T extends Record<string, unknown>>(): Promise<T | null> {
              return { binding_id: bindingId, binding_status: "active", account_state: "active" } as T;
            },
          };
        },
      };
    },
  } as TenancyDatabase;
}

function deadNs() {
  const ns: Record<string, unknown> = {
    jurisdiction(_j: string) {
      return ns;
    },
    idFromName(name: string) {
      return { name };
    },
    get(_id: { name: string }) {
      return {
        fetch: async () => new Response(JSON.stringify({ error: "not_found" }), { status: 404 }),
      };
    },
  };
  return ns;
}

/** A PUBLIC_PLANE namespace fake backed by one real PublicPlaneDO
 * per jurisdiction, each over its own in-memory SQLite store, with
 * the jurisdiction's own in-memory bucket as its blob binding. */
function publicPlaneWorld() {
  const backends = new Map<string, MapBackend>();
  const dbs = new Map<string, DatabaseSync>();
  const planes = new Map<string, PublicPlaneDO>();
  const adapters = new Map<string, ObjectPlaneAdapter>();
  const backendFor = (jurisdiction: string): MapBackend => {
    let backend = backends.get(jurisdiction);
    if (!backend) {
      backend = new MapBackend();
      backends.set(jurisdiction, backend);
    }
    return backend;
  };
  const planeFor = (jurisdiction: string): PublicPlaneDO => {
    let plane = planes.get(jurisdiction);
    if (!plane) {
      const db = new DatabaseSync(":memory:");
      dbs.set(jurisdiction, db);
      const env: Record<string, unknown> = { PUBLICATION_CAPABILITY_KEY: KEY_STR };
      env[BLOBS_BINDING_FOR_JURISDICTION[jurisdiction as Jurisdiction]] = asR2Bucket(backendFor(jurisdiction));
      const adapter = adapters.get(jurisdiction);
      plane = new PublicPlaneDO(
        {
          id: { name: jurisdiction },
          storage: { sql: fakeSql(db) },
          blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
        } as never,
        env as never,
        adapter === undefined ? {} : { adapter },
      );
      planes.set(jurisdiction, plane);
    }
    return plane;
  };
  const scoped = (jurisdiction: string): Record<string, unknown> => ({
    jurisdiction: (j: string) => scoped(j),
    idFromName: (name: string) => ({ name }),
    get: (id: { name: string }) => {
      const plane = planeFor(id.name);
      return { fetch: (r: Request) => plane.fetch(r) };
    },
  });
  return {
    ns: scoped("us"),
    backends,
    dbs,
    backendFor,
    planeFor,
    /** Install a caller-constructed adapter for a jurisdiction's
     * plane (must be called before the plane is constructed). */
    setAdapter: (jurisdiction: string, adapter: ObjectPlaneAdapter) => adapters.set(jurisdiction, adapter),
  };
}

function workerEnv(world: ReturnType<typeof publicPlaneWorld>, withPlane = true) {
  return {
    USERS: deadNs(),
    TENANT_OPS: deadNs(),
    TENANCY_DB: registryDb(),
    FRONT_DOOR_CALLERS: CALLERS,
    ...(withPlane ? { PUBLIC_PLANE: world.ns } : {}),
  } as never;
}

function call(
  env: never,
  path: string,
  init: { method?: string; body?: unknown; headers?: Record<string, string> } = {},
): Promise<Response> {
  return worker.fetch(
    new Request(`https://hosted.test${path}`, {
      method: init.method ?? "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${CALLER_TOKEN}`,
        "x-binding-id": PUBLISHER,
        "x-jurisdiction": "us",
        ...(init.headers ?? {}),
      },
      ...(init.body === undefined ? {} : { body: JSON.stringify(init.body) }),
    }),
    env,
  );
}

/** Seed a verified replica into the US bucket through the adapter
 * contract and the publisher's own reference into the public DB —
 * the two preconditions PublicationService.publish checks. */
async function seed(world: ReturnType<typeof publicPlaneWorld>): Promise<string> {
  const adapter = new R2ObjectPlaneAdapter({
    bucket: asR2Bucket(world.backendFor("us")),
    partition: US_PUBLIC,
    capabilityKey: KEY,
  });
  const receipt = await adapter.putStaged(PAYLOAD, { now: T0 });
  await adapter.publish(receipt.stagingId, receipt.contentId, { now: T0 });
  world.planeFor("us"); // construct the DO so its storage exists
  const seeder = new ReferenceStore(fakeSql(world.dbs.get("us")!), {
    dbId: "public-us",
    partition: US_PUBLIC,
    isPublicDb: true,
  });
  seeder.ensureSchema();
  seeder.createReference({ contentId: receipt.contentId, refClass: "standard", createdBy: PUBLISHER, now: T0 });
  return receipt.contentId;
}

test("publication flow through the Worker entry point (#12807)", async () => {
  const world = publicPlaneWorld();
  const env = workerEnv(world);
  const contentId = await seed(world);

  // Publish through the route: a reference, never a byte copy.
  const bucketKeysBefore = [...world.backendFor("us").objects.keys()].sort();
  const publishRes = await call(env, "/v1/publications/publish", { body: { content_id: contentId } });
  assert.equal(publishRes.status, 201, await publishRes.clone().text());
  const published = (await publishRes.json()) as { publication_id: string; content_id: string; created: boolean };
  assert.equal(published.content_id, contentId);
  assert.equal(published.created, true);
  assert.deepEqual([...world.backendFor("us").objects.keys()].sort(), bucketKeysBefore);

  // Mint through the route; the capability verifies with the real
  // verifier.
  const mintRes = await call(env, "/v1/publications/mint", { body: { content_id: contentId } });
  assert.equal(mintRes.status, 200, await mintRes.clone().text());
  const minted = (await mintRes.json()) as Record<string, string>;
  const capability: ObjectReadCapability = {
    contentId: minted.content_id!,
    jurisdiction: minted.jurisdiction!,
    sensitivityTier: minted.sensitivity_tier!,
    operation: "read",
    expiresAt: minted.expires_at!,
    mac: minted.mac!,
  };
  await verifyReadCapability(KEY, contentId, US_PUBLIC, capability, new Date().toISOString());

  // Read through the route: bytes served via the publication
  // reference alone, with revalidating cache headers and ETag.
  const readRes = await call(env, `/v1/publications/read/${contentId}`, { method: "GET" });
  assert.equal(readRes.status, 200);
  assert.equal(readRes.headers.get("cache-control"), "public, max-age=60, must-revalidate");
  assert.equal(readRes.headers.get("x-content-type-options"), "nosniff");
  const expectedEtag = `"${contentId}"`;
  assert.equal(readRes.headers.get("etag"), expectedEtag);
  assert.deepEqual(new Uint8Array(await readRes.arrayBuffer()), PAYLOAD);

  // Conditional GET returns 304 while the publication is live.
  const notMod = await call(env, `/v1/publications/read/${contentId}`, {
    method: "GET",
    headers: { "if-none-match": expectedEtag },
  });
  assert.equal(notMod.status, 304);
  assert.equal(notMod.headers.get("etag"), expectedEtag);
  assert.equal((await notMod.arrayBuffer()).byteLength, 0);

  // The R2 adapter declares no CDN-eligible replica class, so the
  // CDN-path route on this plane refuses explicitly (409) — the
  // fail-closed contract until a CDN-eligible replica class
  // exists. The eligible-adapter flow is pinned in the next test.
  const cdnRes = await call(env, "/v1/publications/cdn-path", { body: { content_id: contentId } });
  assert.equal(cdnRes.status, 409, await cdnRes.clone().text());
  assert.equal(((await cdnRes.json()) as { error: string }).error, "cdn_not_eligible");

  // Unpublish through the route: new minting and conditional reads stop at once.
  const unpublishRes = await call(env, "/v1/publications/unpublish", {
    body: { publication_id: published.publication_id },
  });
  assert.equal(unpublishRes.status, 200, await unpublishRes.clone().text());
  assert.equal(((await unpublishRes.json()) as { removed: boolean }).removed, true);
  const afterUnpub = await call(env, `/v1/publications/read/${contentId}`, {
    method: "GET",
    headers: { "if-none-match": expectedEtag },
  });
  assert.equal(afterUnpub.status, 403);
  const remintRes = await call(env, "/v1/publications/mint", { body: { content_id: contentId } });
  assert.equal(remintRes.status, 403);
  assert.equal(((await remintRes.json()) as { error: string }).error, "not_published");

  // The GC sweep schedule runs a sweep epoch and advances the CDN
  // epoch with it (the stale-path consequence is pinned in the
  // CDN-eligible test below).
  await worker.scheduled({ cron: "23 */6 * * *" }, env);
  const epochRow = world.dbs.get("us")!.prepare("SELECT epoch FROM publication_cdn_epoch WHERE id = 1").get() as {
    epoch: number;
  };
  assert.equal(epochRow.epoch, 1);
});

test("CDN path through the entry point, staled by the GC sweep schedule (#12807)", async () => {
  const world = publicPlaneWorld();
  const adapter = new CdnFakeAdapter(US_PUBLIC);
  world.setAdapter("us", adapter);
  const env = workerEnv(world);

  const receipt = await adapter.putStaged(PAYLOAD, { now: T0 });
  await adapter.publish(receipt.stagingId, receipt.contentId, { now: T0 });
  world.planeFor("us");
  const seeder = new ReferenceStore(fakeSql(world.dbs.get("us")!), {
    dbId: "public-us",
    partition: US_PUBLIC,
    isPublicDb: true,
  });
  seeder.ensureSchema();
  seeder.createReference({ contentId: receipt.contentId, refClass: "standard", createdBy: PUBLISHER, now: T0 });

  const publishRes = await call(env, "/v1/publications/publish", { body: { content_id: receipt.contentId } });
  assert.equal(publishRes.status, 201, await publishRes.clone().text());
  const published = (await publishRes.json()) as { publication_id: string };

  // CDN path minted in epoch 0 and verified through the route.
  const cdnRes = await call(env, "/v1/publications/cdn-path", { body: { content_id: receipt.contentId } });
  assert.equal(cdnRes.status, 200, await cdnRes.clone().text());
  const cdn = (await cdnRes.json()) as { url: string; epoch: number };
  assert.equal(cdn.epoch, 0);
  const verifyRes = await call(env, "/v1/publications/verify-cdn", { body: { url: cdn.url } });
  assert.equal(verifyRes.status, 200, await verifyRes.clone().text());
  assert.equal(((await verifyRes.json()) as { content_id: string }).content_id, receipt.contentId);

  // Unpublish, then the scheduled sweep advances the CDN epoch:
  // the epoch-0 path is refused as stale.
  const unpublishRes = await call(env, "/v1/publications/unpublish", {
    body: { publication_id: published.publication_id },
  });
  assert.equal(unpublishRes.status, 200, await unpublishRes.clone().text());
  await worker.scheduled({ cron: "23 */6 * * *" }, env);
  const epochRow = world.dbs.get("us")!.prepare("SELECT epoch FROM publication_cdn_epoch WHERE id = 1").get() as {
    epoch: number;
  };
  assert.equal(epochRow.epoch, 1);
  const staleRes = await call(env, "/v1/publications/verify-cdn", { body: { url: cdn.url } });
  assert.equal(staleRes.status, 410);
  assert.equal(((await staleRes.json()) as { error: string }).error, "cdn_path_stale_epoch");
});

test("publication routes fail closed: unknown route, missing binding, missing publisher, missing key", async () => {
  const world = publicPlaneWorld();
  const env = workerEnv(world);
  await seed(world);

  const bogus = await call(env, "/v1/publications/bogus", { body: {} });
  assert.equal(bogus.status, 404);
  assert.equal(((await bogus.json()) as { error: string }).error, "not_found");

  // No caller credential: the front door refuses before any
  // publication routing (#15479).
  const unauthenticated = await worker.fetch(
    new Request("https://hosted.test/v1/publications/mint", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ content_id: "ab".repeat(32) }),
    }),
    env,
  );
  assert.equal(unauthenticated.status, 401);
  assert.equal(((await unauthenticated.json()) as { error: string }).error, "unauthenticated_caller");

  const unconfigured = await call(workerEnv(world, false), "/v1/publications/mint", {
    body: { content_id: "ab".repeat(32) },
  });
  assert.equal(unconfigured.status, 503);
  assert.equal(((await unconfigured.json()) as { error: string }).error, "publication_unavailable");

  // Direct DO call without the front door's minted publisher
  // header: publish fails closed.
  const stub = publicPlaneStub(world.ns as never, "us");
  const direct = await stub.fetch(
    new Request("https://hosted.internal/v1/publications/publish", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ content_id: "ab".repeat(32) }),
    }),
  );
  assert.equal(direct.status, 401);
  assert.equal(((await direct.json()) as { error: string }).error, "publisher_required");

  // The sweep route without the sweep header is not there.
  const sweep = await stub.fetch(
    new Request("https://hosted.internal/v1/internal/publications/gc-sweep", {
      method: "POST",
      headers: { "content-type": "application/json", [HDR_PUBLICATION_PUBLISHER]: PUBLISHER },
      body: "{}",
    }),
  );
  assert.equal(sweep.status, 404);

  // A plane without a provisioned capability key serves nothing.
  const keylessDb = new DatabaseSync(":memory:");
  const keyless = new PublicPlaneDO(
    {
      id: { name: "us" },
      storage: { sql: fakeSql(keylessDb) },
      blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
    } as never,
    { BLOBS_US: asR2Bucket(new MapBackend()) } as never,
  );
  const keylessRes = await keyless.fetch(
    new Request("https://hosted.internal/v1/publications/mint", {
      method: "POST",
      headers: { "content-type": "application/json", [HDR_PUBLICATION_PUBLISHER]: PUBLISHER },
      body: JSON.stringify({ content_id: "ab".repeat(32) }),
    }),
  );
  assert.equal(keylessRes.status, 503);
  assert.equal(((await keylessRes.json()) as { error: string }).error, "publication_unavailable");
});

test("public plane fails closed on malformed read contentId, non-numeric content-length, and oversized bodies", async () => {
  const world = publicPlaneWorld();
  await seed(world);
  const stub = publicPlaneStub(world.ns as never, "us");

  // Malformed contentId on GET /v1/publications/read/<bad> fails closed 400 before ETag/If-None-Match handling.
  const badRead = await stub.fetch(
    new Request("https://hosted.internal/v1/publications/read/not-a-sha256", {
      method: "GET",
      headers: { [HDR_PUBLICATION_PUBLISHER]: PUBLISHER, "if-none-match": "*" },
    }),
  );
  assert.equal(badRead.status, 400);

  // Non-numeric content-length fails closed with 400 invalid_body (not 413).
  const badLen = await stub.fetch(
    new Request("https://hosted.internal/v1/publications/mint", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "content-length": "abc",
        [HDR_PUBLICATION_PUBLISHER]: PUBLISHER,
      },
      body: JSON.stringify({ content_id: "ab".repeat(32) }),
    }),
  );
  assert.equal(badLen.status, 400);
  assert.equal(((await badLen.json()) as { error: string }).error, "invalid_body");

  // Declared content-length above 4096 bytes fails closed with 413 body_too_large.
  const overLen = await stub.fetch(
    new Request("https://hosted.internal/v1/publications/mint", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "content-length": "4097",
        [HDR_PUBLICATION_PUBLISHER]: PUBLISHER,
      },
      body: "{}",
    }),
  );
  assert.equal(overLen.status, 413);
  assert.equal(((await overLen.json()) as { error: string }).error, "body_too_large");
});
