// Scale, jurisdiction mapping, UUID normalization, and R2 bucket validation
// tests for tenant-worker-binding (Refs #29536, Refs #30203, Refs #5199).

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  HDR_TENANT_DATABASE_ID,
  HOSTED_WORKER_SCRIPT_NAME,
  TENANT_D1_BINDING_NAME,
  TENANT_D1_ID_BINDING_NAME,
  tenantWorkerBindings,
  tenantWorkerScriptName,
} from "../src/tenant-worker-binding.ts";

function makeUuid(index: number, upper = false): string {
  const hex = index.toString(16).padStart(12, "0");
  const base = `12345678-9abc-4def-8012-${hex}`;
  return upper ? base.toUpperCase() : base;
}

test("tenant-worker-binding constants match hosted-worker dispatch contract", () => {
  assert.equal(TENANT_D1_BINDING_NAME, "TENANT_DB");
  assert.equal(TENANT_D1_ID_BINDING_NAME, "TENANT_DB_ID");
  assert.equal(HDR_TENANT_DATABASE_ID, "x-tenant-database-id");
  assert.equal(HOSTED_WORKER_SCRIPT_NAME, "id-hosted-worker");
});

test("tenantWorkerScriptName normalizes valid UUIDs to lowercase and rejects malformed ids", () => {
  const mixed = "ABCDEF12-3456-7890-ABCD-EF1234567890";
  assert.equal(tenantWorkerScriptName(mixed), `tenant-d1-${mixed.toLowerCase()}`);
  // Database IDs are case-normalized, but whitespace is not part of a UUID.
  for (const invalid of [
    `  ${mixed}  `,
    "",
    "   ",
    "not-a-uuid",
    "12345678-9abc-4def-8012-1234567890ab-extra",
    "12345678-9abc-4def-8012-1234567890a",
    "12345678-9abc-4def-8012-1234567890ag",
    "../12345678-9abc-4def-8012-1234567890ab",
    "12345678_9abc_4def_8012_1234567890ab",
  ]) {
    assert.throws(
      () => tenantWorkerScriptName(invalid),
      /requires a Cloudflare D1 database id/,
      `expected rejection for ${JSON.stringify(invalid)}`,
    );
  }
});

test("tenantWorkerBindings emits exact 6-binding layout for us, eu, and fedramp jurisdictions", () => {
  const dbId = "A1B2C3D4-E5F6-4789-8ABC-DEF012345678";
  const cases: ReadonlyArray<{ jurisdiction: "us" | "eu" | "fedramp"; blobBinding: string; bucket: string }> = [
    { jurisdiction: "us", blobBinding: "BLOBS_US", bucket: "id-blobs-us-prod" },
    { jurisdiction: "eu", blobBinding: "BLOBS_EU", bucket: "id-blobs-eu-prod" },
    { jurisdiction: "fedramp", blobBinding: "BLOBS_FEDRAMP", bucket: "id-blobs-fedramp-01" },
  ];

  for (const c of cases) {
    const bindings = tenantWorkerBindings(dbId, c.jurisdiction, `  ${c.bucket}  `);
    assert.equal(bindings.length, 6);

    const byName = new Map(bindings.map((b) => [b.name, b]));
    assert.deepEqual(byName.get(TENANT_D1_BINDING_NAME), {
      type: "d1",
      name: "TENANT_DB",
      database_id: dbId.toLowerCase(),
    });
    assert.deepEqual(byName.get(TENANT_D1_ID_BINDING_NAME), {
      type: "plain_text",
      name: "TENANT_DB_ID",
      text: dbId.toLowerCase(),
    });
    assert.deepEqual(byName.get("USERS"), {
      type: "durable_object_namespace",
      name: "USERS",
      class_name: "UserDO",
    });
    assert.deepEqual(byName.get(c.blobBinding), {
      type: "r2_bucket",
      name: c.blobBinding,
      bucket_name: c.bucket,
    });
    assert.deepEqual(byName.get("BLOB_HOLDERS"), {
      type: "durable_object_namespace",
      name: "BLOB_HOLDERS",
      class_name: "BlobHolderDO",
      script_name: HOSTED_WORKER_SCRIPT_NAME,
    });
    assert.deepEqual(byName.get("TENANT_OPS"), {
      type: "durable_object_namespace",
      name: "TENANT_OPS",
      class_name: "TenantOpsDO",
      script_name: HOSTED_WORKER_SCRIPT_NAME,
    });
  }
});

test("tenantWorkerBindings enforces R2 bucket name boundaries (3..63 lowercase alphanumeric/hyphen)", () => {
  const dbId = makeUuid(1);
  // Boundary valid lengths: 3 chars and 63 chars.
  const minBucket = "a0b";
  const maxBucket = `a${"b".repeat(61)}c`;
  assert.equal(maxBucket.length, 63);

  assert.equal(tenantWorkerBindings(dbId, "us", minBucket).length, 6);
  assert.equal(tenantWorkerBindings(dbId, "eu", maxBucket).length, 6);

  const tooLong = `a${"b".repeat(62)}c`;
  assert.equal(tooLong.length, 64);

  for (const badBucket of [
    "",
    "  ",
    "ab",
    tooLong,
    "-leading-hyphen",
    "trailing-hyphen-",
    "UpperCase-Bucket",
    "has_underscore",
    "has.dot",
    "has space",
  ]) {
    assert.throws(
      () => tenantWorkerBindings(dbId, "us", badBucket),
      /requires its jurisdiction's blob bucket binding/,
      `expected rejection for bucket ${JSON.stringify(badBucket)}`,
    );
  }
});

test("high-fanout 2000-tenant script name and binding synthesis produces unique isolated outputs", () => {
  const jurisdictions: ReadonlyArray<"us" | "eu" | "fedramp"> = ["us", "eu", "fedramp"];
  const seenScripts = new Set<string>();

  for (let i = 0; i < 2000; i += 1) {
    const uuid = makeUuid(i, i % 2 === 1);
    const jurisdiction = jurisdictions[i % jurisdictions.length];
    const bucket = `id-blobs-${jurisdiction}-${i % 10}`;
    const scriptName = tenantWorkerScriptName(uuid);
    assert.equal(seenScripts.has(scriptName), false);
    seenScripts.add(scriptName);

    const bindings = tenantWorkerBindings(uuid, jurisdiction, bucket);
    assert.equal(bindings.length, 6);
    assert.equal(scriptName, `tenant-d1-${uuid.toLowerCase()}`);
    assert.equal(bindings[0]!.database_id, uuid.toLowerCase());
    assert.equal(bindings[1]!.text, uuid.toLowerCase());
    assert.equal(bindings[3]!.name, `BLOBS_${jurisdiction.toUpperCase()}`);
    assert.equal(bindings[3]!.bucket_name, bucket);
  }

  assert.equal(seenScripts.size, 2000);
});
