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
import { verifyReadCapability, type ObjectReadCapability } from "../src/object-plane.ts";
import type { TenancyDatabase } from "../src/tenancy-registry.ts";

const PUBLISHER = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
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
    list: (prefix: string) => backend.list(prefix),
  };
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
      plane = new PublicPlaneDO(
        {
          id: { name: jurisdiction },
          storage: { sql: fakeSql(db) },
          blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
        } as never,
        env as never,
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
  return { ns: scoped("us"), backends, dbs, backendFor, planeFor };
}

function workerEnv(world: ReturnType<typeof publicPlaneWorld>, withPlane = true) {
  return {
    USERS: deadNs(),
    TENANT_OPS: deadNs(),
    TENANCY_DB: registryDb(),
    ...(withPlane ? { PUBLIC_PLANE: world.ns } : {}),
  } as never;
}

function call(env: never, path: string, init: { method?: string; body?: unknown } = {}): Promise<Response> {
  return worker.fetch(
    new Request(`https://hosted.test${path}`, {
      method: init.method ?? "POST",
      headers: {
        "content-type": "application/json",
        "x-binding-id": PUBLISHER,
        "x-jurisdiction": "us",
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
  // reference alone.
  const readRes = await call(env, `/v1/publications/read/${contentId}`, { method: "GET" });
  assert.equal(readRes.status, 200);
  assert.deepEqual(new Uint8Array(await readRes.arrayBuffer()), PAYLOAD);

  // CDN path through the route, verified through the route.
  const cdnRes = await call(env, "/v1/publications/cdn-path", { body: { content_id: contentId } });
  assert.equal(cdnRes.status, 200, await cdnRes.clone().text());
  const cdn = (await cdnRes.json()) as { url: string; epoch: number };
  assert.equal(cdn.epoch, 0);
  const verifyRes = await call(env, "/v1/publications/verify-cdn", { body: { url: cdn.url } });
  assert.equal(verifyRes.status, 200, await verifyRes.clone().text());

  // Unpublish through the route: new minting stops at once.
  const unpublishRes = await call(env, "/v1/publications/unpublish", {
    body: { publication_id: published.publication_id },
  });
  assert.equal(unpublishRes.status, 200, await unpublishRes.clone().text());
  assert.equal(((await unpublishRes.json()) as { removed: boolean }).removed, true);
  const remintRes = await call(env, "/v1/publications/mint", { body: { content_id: contentId } });
  assert.equal(remintRes.status, 403);
  assert.equal(((await remintRes.json()) as { error: string }).error, "not_published");

  // The GC sweep schedule advances the CDN epoch; the path minted
  // in epoch 0 is now stale.
  await worker.scheduled({ cron: "23 */6 * * *" }, env);
  const epochRow = world
    .dbs.get("us")!
    .prepare("SELECT epoch FROM publication_cdn_epoch WHERE id = 1")
    .get() as { epoch: number };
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

  const unconfigured = await call(workerEnv(world, false), "/v1/publications/mint", { body: { content_id: "ab".repeat(32) } });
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
