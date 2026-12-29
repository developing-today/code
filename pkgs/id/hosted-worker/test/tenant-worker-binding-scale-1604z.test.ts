import assert from "node:assert/strict";
import { describe, it } from "node:test";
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
  const raw = `12345678-9abc-4def-8012-${hex}`;
  return upper ? raw.toUpperCase() : raw;
}

describe("tenant-worker-binding scale and topology invariants (1604z)", () => {
  it("exposes expected binding and header constants", () => {
    assert.equal(TENANT_D1_BINDING_NAME, "TENANT_DB");
    assert.equal(TENANT_D1_ID_BINDING_NAME, "TENANT_DB_ID");
    assert.equal(HDR_TENANT_DATABASE_ID, "x-tenant-database-id");
    assert.equal(HOSTED_WORKER_SCRIPT_NAME, "id-hosted-worker");
  });

  it("generates unique lowercase script names and full 6-binding topologies across 2,000 tenants", () => {
    const jurisdictions: Array<readonly ["us" | "eu" | "fedramp", string]> = [
      ["us", "BLOBS_US"],
      ["eu", "BLOBS_EU"],
      ["fedramp", "BLOBS_FEDRAMP"],
    ];
    const seen = new Set<string>();

    for (let i = 0; i < 2_000; i++) {
      const uuid = makeUuid(i, i % 2 === 0);
      const lower = uuid.toLowerCase();
      const script = tenantWorkerScriptName(uuid);
      assert.equal(script, `tenant-d1-${lower}`);
      assert.equal(seen.has(script), false);
      seen.add(script);

      const [jurisdiction, expectedBlobBinding] = jurisdictions[i % jurisdictions.length];
      const bucket = `  id-blobs-${jurisdiction}-${i}  `;
      const bindings = tenantWorkerBindings(uuid, jurisdiction, bucket);
      assert.equal(bindings.length, 6);
      assert.deepEqual(bindings[0], { type: "d1", name: "TENANT_DB", database_id: lower });
      assert.deepEqual(bindings[1], { type: "plain_text", name: "TENANT_DB_ID", text: lower });
      assert.deepEqual(bindings[2], { type: "durable_object_namespace", name: "USERS", class_name: "UserDO" });
      assert.deepEqual(bindings[3], {
        type: "r2_bucket",
        name: expectedBlobBinding,
        bucket_name: bucket.trim(),
      });
      assert.deepEqual(bindings[4], {
        type: "durable_object_namespace",
        name: "BLOB_HOLDERS",
        class_name: "BlobHolderDO",
        script_name: HOSTED_WORKER_SCRIPT_NAME,
      });
      assert.deepEqual(bindings[5], {
        type: "durable_object_namespace",
        name: "TENANT_OPS",
        class_name: "TenantOpsDO",
        script_name: HOSTED_WORKER_SCRIPT_NAME,
      });
    }
    assert.equal(seen.size, 2_000);
  });

  it("rejects malformed database ids, invalid bucket names, and unsupported jurisdictions", () => {
    for (const badId of [
      "",
      "not-a-uuid",
      "12345678-9abc-4def-8012-123456789ab",
      "12345678-9abc-4def-8012-123456789abc0",
    ]) {
      assert.throws(() => tenantWorkerScriptName(badId), /Cloudflare D1 database id/);
    }

    const validId = makeUuid(1);
    const minBucket = "a0b";
    const maxBucket = `a${"b".repeat(61)}c`;
    assert.equal(tenantWorkerBindings(validId, "us", minBucket)[3].bucket_name, minBucket);
    assert.equal(tenantWorkerBindings(validId, "eu", maxBucket)[3].bucket_name, maxBucket);

    for (const badBucket of ["", "ab", `a${"b".repeat(62)}c`, "-leading", "trailing-", "UPPER", "under_score"]) {
      assert.throws(() => tenantWorkerBindings(validId, "us", badBucket), /blob bucket binding/);
    }

    for (const badJur of ["toString", "valueOf", "apac"]) {
      assert.throws(() => tenantWorkerBindings(validId, badJur as "us", "valid-bucket"), /blob bucket binding/);
    }
  });
});
