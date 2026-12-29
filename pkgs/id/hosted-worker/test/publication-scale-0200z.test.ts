// Lane C (0200z) scale and hardening tests for src/publication.ts (Refs #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { ReferenceStore, type Partition } from "../src/references.ts";
import {
  verifyReadCapability,
  type AdapterCapabilityMatrix,
  type ObjectHead,
  type ObjectPlaneAdapter,
  type ObjectReadCapability,
  type ReadResult,
  type StagingReceipt,
} from "../src/object-plane.ts";
import { PublicationService } from "../src/publication.ts";
import { FailClosed } from "../src/routing.ts";

const PUBLISHER = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const STRANGER = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const ADMIN = "cccccccccccccccccccccccccccccccc";
const T0 = "2026-12-25T02:00:00.000Z";
const at = (seconds: number) => new Date(Date.parse(T0) + seconds * 1000).toISOString();
const KEY = new TextEncoder().encode("publication-scale-0200z-cap-key!");
const CDN_KEY = new TextEncoder().encode("publication-scale-0200z-cdn-key!");

const US_PUBLIC: Partition = { jurisdiction: "us", tier: "public" };
const US_PRIVATE: Partition = { jurisdiction: "us", tier: "tenant-private" };
const EU_PUBLIC: Partition = { jurisdiction: "eu", tier: "public" };

function contentHex(n: number): string {
  return n.toString(16).padStart(64, "0");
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

function makeStore(dbId: string, partition: Partition, isPublicDb = false) {
  let n = 0;
  const store = new ReferenceStore(fakeSql(), {
    dbId,
    partition,
    isPublicDb,
    newId: () => `${dbId.slice(0, 4)}${(++n).toString(16).padStart(28, "0")}`,
  });
  store.ensureSchema();
  return store;
}

class FakeAdapter implements ObjectPlaneAdapter {
  readonly partition: Partition;
  readonly objects = new Map<string, Uint8Array>();
  cdnEligible = true;
  writeCalls = 0;
  reads = 0;

  constructor(partition: Partition) {
    this.partition = partition;
  }

  capabilities(): AdapterCapabilityMatrix {
    return {
      provider: "fake",
      conditionalWrite: "if-none-match",
      rangeReads: "client-slice",
      multipart: { supported: false },
      replicaClasses: this.cdnEligible ? ["standard", "cdn-edge"] : ["standard"],
      cdnEligible: this.cdnEligible,
      readAfterWrite: true,
      stagingTtlSeconds: 86400,
      notes: [],
    };
  }

  async putStaged(): Promise<StagingReceipt> {
    this.writeCalls++;
    throw new Error("publication must never stage bytes");
  }

  async verify(): Promise<StagingReceipt> {
    this.writeCalls++;
    throw new Error("publication must never verify staged bytes");
  }

  async publish(): Promise<ObjectHead> {
    this.writeCalls++;
    throw new Error("publication must never copy bytes");
  }

  async head(contentId: string): Promise<ObjectHead | null> {
    const bytes = this.objects.get(contentId);
    return bytes ? { contentId, sizeBytes: bytes.length, servedFromReplica: 0 } : null;
  }

  async read(contentId: string, capability: ObjectReadCapability, opts?: { now?: string }): Promise<ReadResult> {
    await verifyReadCapability(KEY, contentId, this.partition, capability, opts?.now ?? new Date().toISOString());
    const bytes = this.objects.get(contentId);
    if (!bytes) throw new FailClosed(404, "not_found", "no replica");
    this.reads++;
    return { bytes, head: { contentId, sizeBytes: bytes.length, servedFromReplica: 0 } };
  }

  async deleteReplica(): Promise<{ deleted: boolean }> {
    this.writeCalls++;
    return { deleted: false };
  }

  async reapStaging(): Promise<{ reaped: number }> {
    return { reaped: 0 };
  }
}

async function assertRejectsCode(fn: () => unknown, code: string, status?: number): Promise<void> {
  await assert.rejects(
    async () => fn(),
    (err: unknown) => {
      if (!(err instanceof FailClosed)) return false;
      if (err.code !== code) return false;
      if (status !== undefined && err.status !== status) return false;
      return true;
    },
  );
}

test("constructor fails closed on non-public DB, partition mismatch, and invalid TTLs", async () => {
  const privateDb = makeStore("prv0", US_PRIVATE, false);
  const publicDb = makeStore("pub0", US_PUBLIC, true);
  const usAdapter = new FakeAdapter(US_PUBLIC);
  const euAdapter = new FakeAdapter(EU_PUBLIC);

  await assertRejectsCode(
    () => new PublicationService(fakeSql(), { publicDb: privateDb, adapter: usAdapter, capabilityKey: KEY }),
    "publication_requires_public_db",
    500,
  );
  await assertRejectsCode(
    () => new PublicationService(fakeSql(), { publicDb, adapter: euAdapter, capabilityKey: KEY }),
    "publication_partition_mismatch",
    500,
  );
  await assertRejectsCode(
    () =>
      new PublicationService(fakeSql(), { publicDb, adapter: usAdapter, capabilityKey: KEY, capabilityTtlSeconds: 0 }),
    "invalid_publication_ttl",
    500,
  );
  await assertRejectsCode(
    () =>
      new PublicationService(fakeSql(), {
        publicDb,
        adapter: usAdapter,
        capabilityKey: KEY,
        cdnPathTtlSeconds: Number.NaN,
      }),
    "invalid_publication_ttl",
    500,
  );
});

test("bulk publish is idempotent, zero-copy, and enforces reference + verified replica preconditions", async () => {
  const publicDb = makeStore("pub1", US_PUBLIC, true);
  const tenantDb = makeStore("ten1", US_PUBLIC);
  const adapter = new FakeAdapter(US_PUBLIC);
  const svc = new PublicationService(fakeSql(), {
    publicDb,
    adapter,
    capabilityKey: KEY,
    cdnKey: CDN_KEY,
    capabilityTtlSeconds: 120,
    cdnPathTtlSeconds: 600,
  });
  svc.ensureSchema();

  const count = 60;
  for (let i = 1; i <= count; i++) {
    const cid = contentHex(i);
    const payload = new TextEncoder().encode(`payload-${i}`);
    adapter.objects.set(cid, payload);
    tenantDb.createReference({ contentId: cid, refClass: "standard", createdBy: PUBLISHER, now: T0 });

    const first = await svc.publish({ contentId: cid, publisher: PUBLISHER, authorizedDbs: [tenantDb], now: T0 });
    assert.equal(first.created, true);
    assert.equal(first.contentId, cid);

    // Repeat publish is idempotent.
    const second = await svc.publish({ contentId: cid, publisher: PUBLISHER, authorizedDbs: [tenantDb], now: at(5) });
    assert.equal(second.created, false);
    assert.equal(second.publicationId, first.publicationId);
  }
  assert.equal(adapter.writeCalls, 0);

  // Content with replica but no authorized reference fails closed.
  const unreferenced = contentHex(9001);
  adapter.objects.set(unreferenced, new Uint8Array([1, 2, 3]));
  await assertRejectsCode(
    () => svc.publish({ contentId: unreferenced, publisher: PUBLISHER, authorizedDbs: [tenantDb], now: T0 }),
    "publication_requires_reference",
    403,
  );

  // Content with reference but no verified replica fails closed.
  const noReplica = contentHex(9002);
  tenantDb.createReference({ contentId: noReplica, refClass: "standard", createdBy: PUBLISHER, now: T0 });
  await assertRejectsCode(
    () => svc.publish({ contentId: noReplica, publisher: PUBLISHER, authorizedDbs: [tenantDb], now: T0 }),
    "publication_requires_verified_replica",
    409,
  );
});

test("CDN paths verify at scale, invalidate on epoch advance/expiry/tamper, and honor adapter eligibility", async () => {
  const publicDb = makeStore("pub2", US_PUBLIC, true);
  const tenantDb = makeStore("ten2", US_PUBLIC);
  const adapter = new FakeAdapter(US_PUBLIC);
  const svc = new PublicationService(fakeSql(), {
    publicDb,
    adapter,
    capabilityKey: KEY,
    cdnKey: CDN_KEY,
    cdnPathTtlSeconds: 300,
  });
  svc.ensureSchema();
  assert.equal(svc.currentEpoch(), 0);

  const minted: { cid: string; url: string; pubId: string }[] = [];
  for (let i = 1; i <= 40; i++) {
    const cid = contentHex(1000 + i);
    adapter.objects.set(cid, new Uint8Array([i & 0xff, 1, 2]));
    tenantDb.createReference({ contentId: cid, refClass: "standard", createdBy: PUBLISHER, now: T0 });
    const pub = await svc.publish({ contentId: cid, publisher: PUBLISHER, authorizedDbs: [tenantDb], now: T0 });
    const cdn = await svc.cdnPath(cid, { now: T0 });
    assert.equal(cdn.epoch, 0);
    assert.equal(cdn.publicationId, pub.publicationId);
    minted.push({ cid, url: cdn.url, pubId: pub.publicationId });
  }

  // All 40 verify concurrently before expiry.
  const verified = await Promise.all(minted.map((m) => svc.verifyCdnPath(m.url, { now: at(299) })));
  for (let i = 0; i < minted.length; i++) {
    assert.equal(verified[i].contentId, minted[i].cid);
    assert.equal(verified[i].publicationId, minted[i].pubId);
  }

  // Exact expiry boundary fails closed (nowMs >= expiresMs).
  await assertRejectsCode(() => svc.verifyCdnPath(minted[0].url, { now: at(300) }), "cdn_path_expired", 401);

  // Tampered signature fails closed.
  const tampered = minted[0].url.replace(/sig=[0-9a-f]+/, `sig=${"0".repeat(64)}`);
  await assertRejectsCode(() => svc.verifyCdnPath(tampered, { now: at(10) }), "cdn_path_bad_signature", 401);

  // Wrong jurisdiction fails closed.
  const wrongJurisdiction = minted[0].url.replace("/cdn/v1/us/", "/cdn/v1/eu/");
  await assertRejectsCode(() => svc.verifyCdnPath(wrongJurisdiction, { now: at(10) }), "cdn_path_wrong_partition", 403);

  // Malformed path fails closed.
  await assertRejectsCode(() => svc.verifyCdnPath("/not-cdn/x", { now: at(10) }), "cdn_path_malformed", 400);

  // Advancing CDN epoch invalidates all previously minted paths.
  assert.equal(svc.advanceCdnEpoch({ now: at(50) }), 1);
  assert.equal(svc.currentEpoch(), 1);
  await assertRejectsCode(() => svc.verifyCdnPath(minted[0].url, { now: at(51) }), "cdn_path_stale_epoch", 410);

  // Freshly minted path at epoch 1 verifies.
  const fresh = await svc.cdnPath(minted[0].cid, { now: at(51) });
  assert.equal(fresh.epoch, 1);
  const okFresh = await svc.verifyCdnPath(fresh.url, { now: at(52) });
  assert.equal(okFresh.contentId, minted[0].cid);

  // Non-CDN-eligible adapter refuses cdnPath minting.
  adapter.cdnEligible = false;
  await assertRejectsCode(() => svc.cdnPath(minted[0].cid, { now: at(55) }), "cdn_not_eligible", 409);
});

test("unpublish enforces actor/admin authorization, stops capability + CDN verification, and readPublishedStream supports fallback + streaming", async () => {
  const publicDb = makeStore("pub3", US_PUBLIC, true);
  const tenantDb = makeStore("ten3", US_PUBLIC);
  const adapter = new FakeAdapter(US_PUBLIC);
  const svc = new PublicationService(fakeSql(), { publicDb, adapter, capabilityKey: KEY });
  svc.ensureSchema();

  const cid1 = contentHex(5001);
  const cid2 = contentHex(5002);
  const bytes1 = new TextEncoder().encode("stream-fallback-bytes");
  const bytes2 = new TextEncoder().encode("admin-unpublish-bytes");
  adapter.objects.set(cid1, bytes1);
  adapter.objects.set(cid2, bytes2);
  tenantDb.createReference({ contentId: cid1, refClass: "standard", createdBy: PUBLISHER, now: T0 });
  tenantDb.createReference({ contentId: cid2, refClass: "standard", createdBy: PUBLISHER, now: T0 });

  const pub1 = await svc.publish({ contentId: cid1, publisher: PUBLISHER, authorizedDbs: [tenantDb], now: T0 });
  const pub2 = await svc.publish({ contentId: cid2, publisher: PUBLISHER, authorizedDbs: [tenantDb], now: T0 });

  // Buffered fallback in readPublishedStream when adapter lacks readStream().
  const buffered = await svc.readPublishedStream(cid1, { now: at(5) });
  assert.ok(buffered.body instanceof Uint8Array);
  assert.deepEqual(buffered.body, bytes1);

  // readPublished works through publication reference alone.
  const direct = await svc.readPublished(cid1, { now: at(6) });
  assert.deepEqual(direct.bytes, bytes1);

  // Streaming path when adapter implements readStream().
  const streamAdapter = Object.assign(new FakeAdapter(US_PUBLIC), {
    async readStream(id: string, cap: ObjectReadCapability, opts?: { now?: string }) {
      const res = await this.read(id, cap, opts);
      return {
        body: new ReadableStream<Uint8Array>({
          start(controller) {
            controller.enqueue(res.bytes);
            controller.close();
          },
        }),
        head: res.head,
      };
    },
  });
  streamAdapter.objects.set(cid1, bytes1);
  const streamSvc = new PublicationService(fakeSql(), { publicDb, adapter: streamAdapter, capabilityKey: KEY });
  streamSvc.ensureSchema();
  const streamed = await streamSvc.readPublishedStream(cid1, { now: at(7) });
  assert.ok(streamed.body instanceof ReadableStream);

  // Stranger cannot unpublish.
  await assertRejectsCode(
    () => svc.unpublish(pub1.publicationId, { actor: STRANGER, now: at(10) }),
    "unpublish_not_authorized",
    403,
  );

  // Publisher can unpublish; second unpublish is a no-op.
  const cdnBefore = await svc.cdnPath(cid1, { now: at(10) });
  const unpub1 = svc.unpublish(pub1.publicationId, { actor: PUBLISHER, now: at(11) });
  assert.equal(unpub1.removed, true);
  assert.equal(unpub1.cdnInvalidAfterEpoch, 0);

  const unpub1Repeat = svc.unpublish(pub1.publicationId, { actor: PUBLISHER, now: at(12) });
  assert.equal(unpub1Repeat.removed, false);

  // New capability minting and CDN verification stop immediately.
  await assertRejectsCode(() => svc.mintPublicCapability({ contentId: cid1, now: at(12) }), "not_published", 403);
  await assertRejectsCode(() => svc.verifyCdnPath(cdnBefore.url, { now: at(12) }), "cdn_path_unpublished", 410);

  // Admin can unpublish another actor's publication.
  const unpub2 = svc.unpublish(pub2.publicationId, { actor: ADMIN, admin: true, now: at(15) });
  assert.equal(unpub2.removed, true);
});
