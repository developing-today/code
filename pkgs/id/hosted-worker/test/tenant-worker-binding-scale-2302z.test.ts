// Scale, jurisdiction mapping, and multi-tenant isolation tests for tenant Worker bindings
// (Refs #20353, Refs #29536, Refs #30203, Refs #20785).

import { test } from "node:test";
import assert from "node:assert/strict";
import {
  HDR_TENANT_DATABASE_ID,
  HOSTED_WORKER_SCRIPT_NAME,
  TENANT_D1_BINDING_NAME,
  TENANT_D1_ID_BINDING_NAME,
  tenantWorkerBindings,
  tenantWorkerScriptName,
} from "../src/tenant-worker-binding.ts";

test("tenantWorkerScriptName normalizes uppercase UUIDs and rejects malformed ids", () => {
  const upper = "ABCDEF01-2345-4678-89AB-CDEF01234567";
  assert.equal(tenantWorkerScriptName(upper), `tenant-d1-${upper.toLowerCase()}`);

  const invalid = [
    "",
    "not-a-uuid",
    "abcdef01-2345-4678-89ab-cdef0123456",
    "abcdef01-2345-4678-89ab-cdef012345678",
    "gggggggg-2345-4678-89ab-cdef01234567",
    ` ${upper} `,
  ];
  for (const bad of invalid) {
    assert.throws(() => tenantWorkerScriptName(bad), /Cloudflare D1 database id/);
  }
});

test("tenantWorkerBindings emits exact 6-binding set for us, eu, and fedramp jurisdictions", () => {
  const dbId = "AABBCCDD-1122-4334-8556-77889900AABB";
  const expectedNormalized = dbId.toLowerCase();
  const cases: ReadonlyArray<readonly ["us" | "eu" | "fedramp", string, string]> = [
    ["us", "BLOBS_US", "a1b"],
    ["eu", "BLOBS_EU", `  ${"x".repeat(63)}  `],
    ["fedramp", "BLOBS_FEDRAMP", "tenant-blobs-fedramp-01"],
  ];

  for (const [jurisdiction, expectedBlobBinding, rawBucket] of cases) {
    const bindings = tenantWorkerBindings(dbId, jurisdiction, rawBucket);
    assert.equal(bindings.length, 6);
    assert.deepEqual(bindings, [
      { type: "d1", name: TENANT_D1_BINDING_NAME, database_id: expectedNormalized },
      { type: "plain_text", name: TENANT_D1_ID_BINDING_NAME, text: expectedNormalized },
      { type: "durable_object_namespace", name: "USERS", class_name: "UserDO" },
      { type: "r2_bucket", name: expectedBlobBinding, bucket_name: rawBucket.trim() },
      {
        type: "durable_object_namespace",
        name: "BLOB_HOLDERS",
        class_name: "BlobHolderDO",
        script_name: HOSTED_WORKER_SCRIPT_NAME,
      },
      {
        type: "durable_object_namespace",
        name: "TENANT_OPS",
        class_name: "TenantOpsDO",
        script_name: HOSTED_WORKER_SCRIPT_NAME,
      },
    ]);
  }
  assert.equal(HDR_TENANT_DATABASE_ID, "x-tenant-database-id");
});

test("tenantWorkerBindings rejects invalid bucket names and prototype-property jurisdictions", () => {
  const dbId = "11111111-2222-4333-8444-555555555555";
  const badBuckets = [
    "",
    "  ",
    "ab",
    "a".repeat(64),
    "-leading-hyphen",
    "trailing-hyphen-",
    "UpperCaseBucket",
    "bucket_with_underscore",
    "bucket.with.dot",
  ];
  for (const bucket of badBuckets) {
    assert.throws(
      () => tenantWorkerBindings(dbId, "us", bucket),
      /blob bucket binding/,
      `expected rejection for bucket ${JSON.stringify(bucket)}`,
    );
  }

  for (const badJurisdiction of ["toString", "constructor", "valueOf", "apac", ""]) {
    assert.throws(
      () => tenantWorkerBindings(dbId, badJurisdiction as never, "valid-bucket-name"),
      /blob bucket binding/,
    );
  }
});

test("200-tenant binding generation preserves strict per-tenant D1 and script isolation", () => {
  const seenScripts = new Set<string>();
  const seenDbIds = new Set<string>();
  const jurisdictions: ReadonlyArray<"us" | "eu" | "fedramp"> = ["us", "eu", "fedramp"];

  for (let i = 0; i < 200; i++) {
    const tail = i.toString(16).padStart(12, "0");
    const dbId = `12345678-9abc-4def-8000-${tail}`;
    const jurisdiction = jurisdictions[i % jurisdictions.length]!;
    const scriptName = tenantWorkerScriptName(dbId);
    const bindings = tenantWorkerBindings(dbId, jurisdiction, `id-blobs-${jurisdiction}`);

    assert.equal(seenScripts.has(scriptName), false);
    assert.equal(seenDbIds.has(dbId), false);
    seenScripts.add(scriptName);
    seenDbIds.add(dbId);

    const d1 = bindings.find((b) => b.name === TENANT_D1_BINDING_NAME);
    const plain = bindings.find((b) => b.name === TENANT_D1_ID_BINDING_NAME);
    assert.equal(d1?.database_id, dbId);
    assert.equal(plain?.text, dbId);
  }

  assert.equal(seenScripts.size, 200);
  assert.equal(seenDbIds.size, 200);
});
