// Scale, concurrency, and edge-case hardening tests for
// src/provisioning-surface.ts (#20785).
// Exercises API client config validation, parallel multi-bucket evidence
// gathering across jurisdictions, idempotent 409 handling, canary filtering,
// and fail-closed refusal behavior at scale.
import { test } from "node:test";
import assert from "node:assert/strict";
import { FailClosed, type Jurisdiction } from "../src/routing.ts";
import type { EnablementConfig } from "../src/provisioning.ts";
import {
  ProvisioningError,
  captureCanaryEvidence,
  createCloudflareApiClient,
  gatherAccountEvidence,
  provisionAndValidate,
  provisionBucket,
  readBucketEvidence,
  type CloudflareApiClient,
  type FetchFn,
} from "../src/provisioning-surface.ts";

class ScaleFakeCloudflare implements CloudflareApiClient {
  buckets = new Map<string, string | null>();
  createCalls = 0;
  getCalls = 0;
  forcedCreateStatus: number | null = null;
  throwOnCreate = false;

  async createR2Bucket(bucketName: string, jurisdiction: Jurisdiction) {
    this.createCalls++;
    if (this.throwOnCreate) throw new Error("socket reset");
    if (this.forcedCreateStatus !== null) return { status: this.forcedCreateStatus };
    if (this.buckets.has(bucketName)) return { status: 409 };
    this.buckets.set(bucketName, jurisdiction);
    return { status: 200 };
  }

  async getR2Bucket(bucketName: string, jurisdiction?: Jurisdiction) {
    this.getCalls++;
    if (!this.buckets.has(bucketName)) return { status: 404, jurisdiction: null };
    const actual = this.buckets.get(bucketName) ?? null;
    if (jurisdiction === undefined) {
      return actual === null ? { status: 200, jurisdiction: null } : { status: 404, jurisdiction: null };
    }
    return actual === jurisdiction ? { status: 200, jurisdiction: actual } : { status: 404, jurisdiction: null };
  }
}

test("createCloudflareApiClient rejects malformed accountIds and blank tokens, and handles malformed JSON responses", async () => {
  const badConfigs: Array<[string, string]> = [
    ["", "tok"],
    ["   ", "tok"],
    ["acct/inject", "tok"],
    ["acct?foo=1", "tok"],
    ["acct#frag", "tok"],
    ["acct%20id", "tok"],
    ["acct-ok", ""],
    ["acct-ok", "   "],
  ];
  for (const [accountId, apiToken] of badConfigs) {
    assert.throws(
      () => createCloudflareApiClient({ accountId, apiToken }),
      (err: unknown) => err instanceof ProvisioningError && err.code === "invalid_client_config",
    );
  }

  const seenHeaders: Array<{ url: string; method: string; jurisdiction: string | null }> = [];
  const fakeFetch: FetchFn = async (input, init) => {
    const headers = new Headers(init?.headers);
    seenHeaders.push({
      url: String(input),
      method: init?.method ?? "GET",
      jurisdiction: headers.get("cf-r2-jurisdiction"),
    });
    if (init?.method === "POST") {
      return new Response(JSON.stringify({ success: true }), { status: 200 });
    }
    return new Response("not-valid-json{{{", { status: 200 });
  };

  const client = createCloudflareApiClient({
    accountId: "acct-scale-01",
    apiToken: "tok-scale-01",
    fetchImpl: fakeFetch,
  });

  const created = await client.createR2Bucket("blobs-eu-01", "eu");
  assert.equal(created.status, 200);
  assert.equal(seenHeaders[0].method, "POST");
  assert.equal(seenHeaders[0].jurisdiction, "eu");

  // Malformed JSON on 200 GET must safely return jurisdiction: null rather than throwing.
  const fetched = await client.getR2Bucket("blobs-eu-01", "eu");
  assert.deepEqual(fetched, { status: 200, jurisdiction: null });
});

test("gatherAccountEvidence probes 60 buckets in parallel across default, eu, us, and missing states", async () => {
  const fake = new ScaleFakeCloudflare();
  const bucketNames: string[] = [];
  for (let i = 0; i < 60; i++) {
    const name = `scale-bucket-${String(i).padStart(3, "0")}`;
    bucketNames.push(name);
    if (i % 4 === 0) fake.buckets.set(name, null);
    else if (i % 4 === 1) fake.buckets.set(name, "eu");
    else if (i % 4 === 2) fake.buckets.set(name, "us");
    // i % 4 === 3 intentionally absent
  }

  const evidence = await gatherAccountEvidence(fake, {
    bucketNames,
    canaryResults: [
      { jurisdiction: "eu", durableObjects: "supported", runtimeTypes: "supported" },
      { jurisdiction: "us", durableObjects: "supported" },
      { jurisdiction: "ap-unsupported", durableObjects: "supported", runtimeTypes: "supported" },
    ],
  });

  assert.equal(evidence.buckets.length, 60);
  for (let i = 0; i < 60; i++) {
    const row = evidence.buckets[i];
    assert.equal(row.bucketName, bucketNames[i]);
    if (i % 4 === 0) assert.equal(row.actualJurisdiction, "default");
    else if (i % 4 === 1) assert.equal(row.actualJurisdiction, "eu");
    else if (i % 4 === 2) assert.equal(row.actualJurisdiction, "us");
    else assert.equal(row.actualJurisdiction, null);
  }

  // Unsupported canary jurisdiction is ignored; omitted runtimeTypes defaults to "unverified".
  assert.equal(evidence.jurisdictions.eu?.durableObjects, "supported");
  assert.equal(evidence.jurisdictions.eu?.runtimeTypes, "supported");
  assert.equal(evidence.jurisdictions.us?.durableObjects, "supported");
  assert.equal(evidence.jurisdictions.us?.runtimeTypes, "unverified");
  assert.equal("ap-unsupported" in evidence.jurisdictions, false);
});

test("provisionBucket handles concurrent 409 idempotency and fails closed on 5xx or network error", async () => {
  const fake = new ScaleFakeCloudflare();
  const results = await Promise.all(
    Array.from({ length: 20 }, () => provisionBucket(fake, "idempotent-blobs-eu", "eu")),
  );
  for (const res of results) {
    assert.deepEqual(res, { bucketName: "idempotent-blobs-eu", actualJurisdiction: "eu" });
  }
  assert.equal(fake.createCalls, 20);

  fake.forcedCreateStatus = 503;
  await assert.rejects(
    () => provisionBucket(fake, "failing-bucket", "eu"),
    (err: unknown) => err instanceof ProvisioningError && err.code === "bucket_provision_failed",
  );

  fake.forcedCreateStatus = null;
  fake.throwOnCreate = true;
  await assert.rejects(
    () => provisionBucket(fake, "network-fail-bucket", "eu"),
    (err: unknown) => err instanceof ProvisioningError && err.code === "bucket_provision_failed",
  );
});

test("captureCanaryEvidence and provisionAndValidate skip createR2Bucket for unsupported jurisdiction", async () => {
  const canary = captureCanaryEvidence([
    { jurisdiction: "eu" },
    { jurisdiction: "unknown-region", durableObjects: "supported", runtimeTypes: "supported" },
  ]);
  assert.deepEqual(canary, {
    eu: { durableObjects: "unverified", runtimeTypes: "unverified" },
  });

  const fake = new ScaleFakeCloudflare();
  const badConfig = {
    jurisdiction: "mars" as Jurisdiction,
    restrictedNamespace: true,
    durableObjectBinding: "USERS",
    bucket: { binding: "BLOBS_MARS", bucketName: "blobs-mars", declaredJurisdiction: "mars" as Jurisdiction },
  } satisfies EnablementConfig;

  await assert.rejects(
    () =>
      provisionAndValidate(fake, badConfig, [
        { jurisdiction: "eu", durableObjects: "supported", runtimeTypes: "supported" },
      ]),
    FailClosed,
  );
  assert.equal(fake.createCalls, 0, "must not call createR2Bucket for an unsupported jurisdiction");

  const missingEvidence = await readBucketEvidence(fake, "never-created-bucket");
  assert.deepEqual(missingEvidence, { bucketName: "never-created-bucket", actualJurisdiction: null });
});
