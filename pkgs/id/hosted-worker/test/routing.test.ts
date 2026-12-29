import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  FailClosed,
  blobsBindingFor,
  parseBindingId,
  parseJurisdiction,
  publicPlaneStub,
  tenantOpsStub,
  tenantWorkerStub,
  userStub,
} from "../src/routing.ts";
import {
  mintWorldBlobReadCapability,
  verifyWorldBlobReadCapability,
  worldBlobObjectKey,
  worldBlobsBindingFor,
} from "../src/world-blob-plane.ts";
import { tenantWorkerBindings, tenantWorkerScriptName } from "../src/tenant-worker-binding.ts";
import {
  createHostedAccountRecord,
  HostedAccountDirectory,
  inventoryLegacyHostedAccount,
  updateHostedAccountRecord,
} from "../src/account-directory.ts";
import {
  CAPABILITIES_SCHEMA,
  CF_ERROR_R2_FEDRAMP_ACCESS_DENIED,
  CF_ERROR_WFP_NOT_ENABLED,
  buildCapabilitiesReport,
  classifyCloudflareError,
} from "../src/capabilities.ts";

const BINDING = "0123456789abcdef0123456789abcdef";
const BINDING_OTHER = "fedcba9876543210fedcba9876543210";

test("binding id must be a minted 32-hex id", () => {
  assert.equal(parseBindingId(BINDING), BINDING);
  assert.throws(() => parseBindingId(null), FailClosed);
  assert.throws(() => parseBindingId("google:123"), FailClosed);
  assert.throws(() => parseBindingId("user@example.com"), FailClosed);
  assert.throws(() => parseBindingId(BINDING.toUpperCase()), FailClosed);
});

test("jurisdiction must be present and supported", () => {
  assert.equal(parseJurisdiction("us"), "us");
  assert.equal(parseJurisdiction("eu"), "eu");
  assert.throws(() => parseJurisdiction(null), FailClosed);
  assert.throws(() => parseJurisdiction(""), FailClosed);
  assert.throws(() => parseJurisdiction("apac"), FailClosed);
});

test("hosted account metadata requires an explicit supported jurisdiction", () => {
  const record = createHostedAccountRecord({
    subjectKey: "provider-subject-hash",
    bindingId: BINDING,
    jurisdiction: "eu",
  });
  assert.deepEqual(record, {
    subjectKey: "provider-subject-hash",
    bindingId: BINDING,
    jurisdiction: "eu",
    jurisdictionPending: null,
    migrationId: null,
    phase: "stable",
    routingEpoch: 0,
  });
});

test("hosted account creation fails closed before metadata exists for absent or invalid jurisdiction", () => {
  for (const jurisdiction of [null, "", "apac"]) {
    assert.throws(
      () =>
        createHostedAccountRecord({
          subjectKey: "provider-subject-hash",
          bindingId: BINDING,
          jurisdiction,
        }),
      (error: unknown) => error instanceof FailClosed,
    );
  }
});

test("hosted account metadata rejects invalid identity inputs", () => {
  assert.throws(
    () => createHostedAccountRecord({ subjectKey: "", bindingId: BINDING, jurisdiction: "us" }),
    (error: unknown) => error instanceof FailClosed,
  );
  assert.throws(
    () =>
      createHostedAccountRecord({ subjectKey: "provider-subject-hash", bindingId: "google:sub", jurisdiction: "us" }),
    (error: unknown) => error instanceof FailClosed,
  );
});

test("profile update changing jurisdiction fails closed and leaves the record unchanged", () => {
  const record = createHostedAccountRecord({
    subjectKey: "provider-subject-hash",
    bindingId: BINDING,
    jurisdiction: "us",
  });
  assert.throws(
    () => updateHostedAccountRecord(record, { jurisdiction: "eu" }),
    (error: unknown) => error instanceof FailClosed,
  );
  assert.deepEqual(record, {
    subjectKey: "provider-subject-hash",
    bindingId: BINDING,
    jurisdiction: "us",
    jurisdictionPending: null,
    migrationId: null,
    phase: "stable",
    routingEpoch: 0,
  });
});

test("profile update with the same or no jurisdiction succeeds with routing metadata unchanged", () => {
  const record = createHostedAccountRecord({
    subjectKey: "provider-subject-hash",
    bindingId: BINDING,
    jurisdiction: "us",
  });
  assert.deepEqual(updateHostedAccountRecord(record, { jurisdiction: "us" }), record);
  assert.deepEqual(updateHostedAccountRecord(record, {}), record);
  assert.deepEqual(updateHostedAccountRecord(record, { jurisdiction: null }), record);
});

test("duplicate signup reads the preserved record instead of overwriting it", () => {
  const directory = new HostedAccountDirectory();
  const first = directory.signup({
    subjectKey: "provider-subject-hash",
    bindingId: BINDING,
    jurisdiction: "eu",
  });
  const second = directory.signup({
    subjectKey: "provider-subject-hash",
    bindingId: BINDING,
    jurisdiction: "eu",
  });
  assert.deepEqual(second, first);
  assert.equal(directory.size, 1);
});

test("duplicate signup with a conflicting binding id fails closed", () => {
  const directory = new HostedAccountDirectory();
  directory.signup({
    subjectKey: "provider-subject-hash",
    bindingId: BINDING,
    jurisdiction: "eu",
  });
  assert.throws(
    () =>
      directory.signup({
        subjectKey: "provider-subject-hash",
        bindingId: BINDING_OTHER,
        jurisdiction: "eu",
      }),
    (error: unknown) => error instanceof FailClosed && error.code === "duplicate_subject_conflict",
  );
  assert.equal(directory.size, 1);
});

test("legacy inventory records a pre-existing account without assigning a jurisdiction", () => {
  const directory = new HostedAccountDirectory();
  const entry = directory.inventoryLegacy({
    subjectKey: "provider-subject-hash",
    bindingId: BINDING,
  });
  assert.deepEqual(entry, {
    subjectKey: "provider-subject-hash",
    bindingId: BINDING,
    jurisdiction: null,
    classification: "legacy-unrestricted",
  });
  assert.equal(directory.legacySize, 1);
  assert.equal(directory.size, 0);
  assert.deepEqual(directory.legacyInventory("provider-subject-hash"), entry);
  assert.equal(directory.legacyInventory("unknown-subject"), undefined);
});

test("legacy inventory refuses to relabel an account with an asserted jurisdiction", () => {
  for (const jurisdiction of ["us", "eu", "apac"]) {
    assert.throws(
      () => inventoryLegacyHostedAccount({ subjectKey: "provider-subject-hash", bindingId: BINDING, jurisdiction }),
      (error: unknown) => error instanceof FailClosed && error.code === "legacy_jurisdiction_unverifiable",
    );
  }
  const directory = new HostedAccountDirectory();
  assert.throws(
    () => directory.inventoryLegacy({ subjectKey: "provider-subject-hash", bindingId: BINDING, jurisdiction: "us" }),
    (error: unknown) => error instanceof FailClosed && error.code === "legacy_jurisdiction_unverifiable",
  );
  assert.equal(directory.legacySize, 0);
});

test("legacy inventory rejects invalid identity inputs", () => {
  assert.throws(
    () => inventoryLegacyHostedAccount({ subjectKey: "", bindingId: BINDING }),
    (error: unknown) => error instanceof FailClosed,
  );
  assert.throws(
    () => inventoryLegacyHostedAccount({ subjectKey: "provider-subject-hash", bindingId: "google:sub" }),
    (error: unknown) => error instanceof FailClosed,
  );
});

test("duplicate legacy inventory returns the preserved entry; conflicting binding fails closed", () => {
  const directory = new HostedAccountDirectory();
  const first = directory.inventoryLegacy({ subjectKey: "provider-subject-hash", bindingId: BINDING });
  const second = directory.inventoryLegacy({ subjectKey: "provider-subject-hash", bindingId: BINDING });
  assert.deepEqual(second, first);
  assert.equal(directory.legacySize, 1);
  assert.throws(
    () => directory.inventoryLegacy({ subjectKey: "provider-subject-hash", bindingId: BINDING_OTHER }),
    (error: unknown) => error instanceof FailClosed && error.code === "duplicate_subject_conflict",
  );
  assert.throws(
    () => directory.inventoryLegacy({ subjectKey: "provider-subject-hash", bindingId: BINDING, jurisdiction: "us" }),
    (error: unknown) => error instanceof FailClosed && error.code === "legacy_jurisdiction_unverifiable",
  );
  assert.equal(directory.legacySize, 1);
  assert.deepEqual(directory.legacyInventory("provider-subject-hash"), first);
});

test("signup for a legacy-inventoried subject fails closed instead of creating a second store", () => {
  const directory = new HostedAccountDirectory();
  const entry = directory.inventoryLegacy({ subjectKey: "provider-subject-hash", bindingId: BINDING });
  assert.throws(
    () => directory.signup({ subjectKey: "provider-subject-hash", bindingId: BINDING, jurisdiction: "us" }),
    (error: unknown) => error instanceof FailClosed && error.code === "legacy_subject_requires_migration",
  );
  assert.equal(directory.size, 0);
  assert.equal(directory.legacySize, 1);
  assert.deepEqual(directory.legacyInventory("provider-subject-hash"), entry);
});

test("inventorying an already-registered subject as legacy fails closed", () => {
  const directory = new HostedAccountDirectory();
  const record = directory.signup({ subjectKey: "provider-subject-hash", bindingId: BINDING, jurisdiction: "eu" });
  assert.throws(
    () => directory.inventoryLegacy({ subjectKey: "provider-subject-hash", bindingId: BINDING }),
    (error: unknown) => error instanceof FailClosed && error.code === "legacy_subject_already_registered",
  );
  assert.equal(directory.size, 1);
  assert.equal(directory.legacySize, 0);
  assert.deepEqual(
    directory.signup({ subjectKey: "provider-subject-hash", bindingId: BINDING, jurisdiction: "eu" }),
    record,
  );
});

test("userStub takes id and stub from the restricted namespace only", () => {
  const calls: string[] = [];
  const restricted = {
    jurisdiction(j: string) {
      calls.push("jurisdiction:" + j);
      return restricted;
    },
    idFromName(name: string) {
      calls.push("idFromName:" + name);
      return { name };
    },
    get(id: unknown) {
      calls.push("get");
      return { fetch: async () => new Response("ok") };
    },
  };
  userStub(restricted, BINDING, "eu");
  assert.deepEqual(calls, ["jurisdiction:eu", "idFromName:" + BINDING, "get"]);
});

test("userStub fails closed when restriction is unavailable", () => {
  const ns = {
    jurisdiction(): never {
      throw new Error("Jurisdiction restrictions are not implemented in workerd.");
    },
    idFromName(name: string) {
      return { name };
    },
    get(id: unknown) {
      return { fetch: async () => new Response("unrestricted") };
    },
  };
  assert.throws(
    () => userStub(ns, BINDING, "us"),
    (e: unknown) => e instanceof FailClosed && e.status === 503,
  );
});

test("a tenant D1 id selects its own Workers for Platforms script and binding", async () => {
  const dbA = "11111111-2222-3333-4444-555555555555";
  const dbB = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
  const calls: string[] = [];
  const workers = {
    get(name: string) {
      calls.push(name);
      return { fetch: async () => new Response(name) };
    },
  };

  const a = await tenantWorkerStub(workers, dbA).fetch(new Request("https://tenant.example/v1/state"));
  const b = await tenantWorkerStub(workers, dbB).fetch(new Request("https://tenant.example/v1/state"));
  assert.equal(await a.text(), tenantWorkerScriptName(dbA));
  assert.equal(await b.text(), tenantWorkerScriptName(dbB));
  assert.deepEqual(calls, [tenantWorkerScriptName(dbA), tenantWorkerScriptName(dbB)]);
  assert.deepEqual(tenantWorkerBindings(dbA, "us", "tenant-us"), [
    { type: "d1", name: "TENANT_DB", database_id: dbA },
    { type: "plain_text", name: "TENANT_DB_ID", text: dbA },
    { type: "durable_object_namespace", name: "USERS", class_name: "UserDO" },
    { type: "r2_bucket", name: "BLOBS_US", bucket_name: "tenant-us" },
    {
      type: "durable_object_namespace",
      name: "BLOB_HOLDERS",
      class_name: "BlobHolderDO",
      script_name: "id-hosted-worker",
    },
    {
      type: "durable_object_namespace",
      name: "TENANT_OPS",
      class_name: "TenantOpsDO",
      script_name: "id-hosted-worker",
    },
  ]);
  assert.deepEqual(tenantWorkerBindings(dbB, "eu", "tenant-eu"), [
    { type: "d1", name: "TENANT_DB", database_id: dbB },
    { type: "plain_text", name: "TENANT_DB_ID", text: dbB },
    { type: "durable_object_namespace", name: "USERS", class_name: "UserDO" },
    { type: "r2_bucket", name: "BLOBS_EU", bucket_name: "tenant-eu" },
    {
      type: "durable_object_namespace",
      name: "BLOB_HOLDERS",
      class_name: "BlobHolderDO",
      script_name: "id-hosted-worker",
    },
    {
      type: "durable_object_namespace",
      name: "TENANT_OPS",
      class_name: "TenantOpsDO",
      script_name: "id-hosted-worker",
    },
  ]);
});

test("tenant D1 dispatch fails closed for a missing namespace or invalid database id", () => {
  assert.throws(
    () => tenantWorkerStub(undefined, "11111111-2222-3333-4444-555555555555"),
    (e: unknown) => e instanceof FailClosed && e.code === "tenant_worker_unavailable",
  );
  assert.throws(
    () => tenantWorkerStub({ get: () => ({ fetch: async () => new Response("wrong") }) }, "not-a-database-id"),
    (e: unknown) => e instanceof FailClosed && e.code === "invalid_tenant_database_id",
  );
  assert.throws(() => tenantWorkerBindings("", "us", "tenant-us"), Error);
  assert.throws(
    () => tenantWorkerBindings("11111111-2222-3333-4444-555555555555", "us", " "),
    /jurisdiction's blob bucket binding/,
  );
});

function fakeBucket() {
  return {
    head: async () => null,
    get: async () => null,
    put: async () => {},
    delete: async () => {},
    list: async () => ({ objects: [], truncated: false }),
  };
}

test("blobsBindingFor picks the bucket strictly from the authoritative jurisdiction", () => {
  const us = fakeBucket();
  const eu = fakeBucket();
  const fedramp = fakeBucket();
  assert.equal(blobsBindingFor({ BLOBS_US: us }, "us"), us);
  assert.equal(blobsBindingFor({ BLOBS_US: us, BLOBS_EU: eu }, "eu"), eu);
  assert.equal(blobsBindingFor({ BLOBS_FEDRAMP: fedramp }, "fedramp"), fedramp);
});

test("blobsBindingFor fails closed on a missing binding with no fallback", () => {
  const us = fakeBucket();
  assert.throws(
    () => blobsBindingFor({ BLOBS_US: us }, "eu"),
    (e: unknown) => e instanceof FailClosed && (e as FailClosed).code === "blobs_unavailable",
  );
  assert.throws(
    () => blobsBindingFor({}, "us"),
    (e: unknown) => e instanceof FailClosed && (e as FailClosed).code === "blobs_unavailable",
  );
});

test("world blob binding follows the immutable world jurisdiction", () => {
  const us = fakeBucket();
  const eu = fakeBucket();
  const fedramp = fakeBucket();
  const env = { WORLD_BLOBS_US: us, WORLD_BLOBS_EU: eu, WORLD_BLOBS_FEDRAMP: fedramp };

  assert.equal(worldBlobsBindingFor(env, { jurisdiction: "us", name: "alpha" }), us);
  assert.equal(worldBlobsBindingFor(env, { jurisdiction: "eu", name: "alpha" }), eu);
  assert.equal(worldBlobsBindingFor(env, { jurisdiction: "fedramp", name: "alpha" }), fedramp);
});

test("Wrangler scaffolds declare distinct world blob buckets per jurisdiction", () => {
  for (const [file, bucketPrefix] of [
    ["../wrangler.toml", "id-world-blobs"],
    ["../wrangler.test.toml", "id-world-blobs-test"],
  ] as const) {
    const config = readFileSync(new URL(file, import.meta.url), "utf8");
    for (const jurisdiction of ["us", "eu", "fedramp"]) {
      assert.match(
        config,
        new RegExp(
          `\\[\\[r2_buckets\\]\\]\\s+binding = "WORLD_BLOBS_${jurisdiction.toUpperCase()}"\\s+bucket_name = "${bucketPrefix}-${jurisdiction}"`,
        ),
        `${file} declares its own ${jurisdiction} world bucket`,
      );
    }
  }
});

test("world blob binding fails closed on an unverified jurisdiction before bucket access", () => {
  const calls: string[] = [];
  const bucket = {
    head: async () => {
      calls.push("head");
      return null;
    },
    get: async () => {
      calls.push("get");
      return null;
    },
    put: async () => {
      calls.push("put");
    },
    delete: async () => {
      calls.push("delete");
    },
  };
  const env = { WORLD_BLOBS_US: bucket, WORLD_BLOBS_EU: bucket, WORLD_BLOBS_FEDRAMP: bucket };

  for (const jurisdiction of [null, "", "apac"]) {
    assert.throws(
      () => worldBlobsBindingFor(env, { jurisdiction, name: "alpha" }),
      (e: unknown) => e instanceof FailClosed,
      `unverified jurisdiction ${String(jurisdiction)} refuses`,
    );
  }
  assert.deepEqual(calls, [], "binding selection does not touch an R2 bucket");
});

test("world blob binding has no cross-jurisdiction fallback", () => {
  const us = fakeBucket();
  assert.throws(
    () => worldBlobsBindingFor({ WORLD_BLOBS_US: us }, { jurisdiction: "eu", name: "alpha" }),
    (e: unknown) => e instanceof FailClosed && (e as FailClosed).code === "world_blobs_unavailable",
  );
});

test("world blob keys isolate equal content IDs by jurisdiction and world", () => {
  const contentId = "a".repeat(64);
  assert.equal(worldBlobObjectKey({ jurisdiction: "us", name: "alpha" }, contentId), `worlds/us/alpha/${contentId}`);
  assert.notEqual(
    worldBlobObjectKey({ jurisdiction: "us", name: "alpha" }, contentId),
    worldBlobObjectKey({ jurisdiction: "us", name: "beta" }, contentId),
  );
  assert.notEqual(
    worldBlobObjectKey({ jurisdiction: "us", name: "alpha" }, contentId),
    worldBlobObjectKey({ jurisdiction: "eu", name: "alpha" }, contentId),
  );
  assert.throws(() => worldBlobObjectKey({ jurisdiction: "us", name: "../alpha" }, contentId), FailClosed);
});

test("world blob read capabilities bind world, jurisdiction, content, and expiry", async () => {
  const key = Uint8Array.from({ length: 32 }, (_, index) => index + 1);
  const world = { jurisdiction: "us", name: "alpha" };
  const contentId = "b".repeat(64);
  const cap = await mintWorldBlobReadCapability(key, world, contentId, "2030-01-01T00:00:00.000Z");

  await verifyWorldBlobReadCapability(key, world, contentId, cap, "2029-12-31T23:59:59.000Z");
  await assert.rejects(
    verifyWorldBlobReadCapability(
      key,
      { jurisdiction: "us", name: "beta" },
      contentId,
      cap,
      "2029-12-31T23:59:59.000Z",
    ),
    (error: unknown) => error instanceof FailClosed && error.code === "capability_wrong_world",
  );
  await assert.rejects(
    verifyWorldBlobReadCapability(
      key,
      { jurisdiction: "eu", name: "alpha" },
      contentId,
      cap,
      "2029-12-31T23:59:59.000Z",
    ),
    (error: unknown) => error instanceof FailClosed && error.code === "capability_wrong_world",
  );
  await assert.rejects(
    verifyWorldBlobReadCapability(
      key,
      world,
      contentId,
      { ...cap, contentId: "c".repeat(64) },
      "2029-12-31T23:59:59.000Z",
    ),
    (error: unknown) => error instanceof FailClosed && error.code === "capability_wrong_object",
  );
  await assert.rejects(
    verifyWorldBlobReadCapability(key, world, contentId, cap, "2030-01-01T00:00:00.000Z"),
    (error: unknown) => error instanceof FailClosed && error.code === "capability_expired",
  );
});

test("FailClosed sets a structured error name and parseJurisdiction supports fedramp", () => {
  const err = new FailClosed(503, "jurisdiction_unavailable", "down");
  assert.equal(err.name, "FailClosed");
  assert.equal(parseJurisdiction("fedramp"), "fedramp");
});

test("blobsBindingFor fails closed on unsupported runtime jurisdiction or missing env", () => {
  assert.throws(
    () => blobsBindingFor({}, "apac" as never),
    (error: unknown) =>
      error instanceof FailClosed && error.status === 403 && error.code === "unsupported_jurisdiction",
  );
  assert.throws(
    () => blobsBindingFor(undefined as never, "us"),
    (error: unknown) => error instanceof FailClosed && error.status === 503 && error.code === "blobs_unavailable",
  );
});

test("userStub, publicPlaneStub, and tenantOpsStub fail closed when restricted get/idFromName throws or omits fetch", () => {
  const brokenGetNs = {
    jurisdiction: () => ({
      idFromName: (name: string) => name,
      get: () => ({}) as never,
      jurisdiction: () => {
        throw new Error("nested");
      },
    }),
    idFromName: (name: string) => name,
    get: () => ({ fetch: async () => new Response("ok") }),
  };
  const throwingIdNs = {
    jurisdiction: () => ({
      idFromName: () => {
        throw new Error("idFromName boom");
      },
      get: () => ({ fetch: async () => new Response("ok") }),
      jurisdiction: () => {
        throw new Error("nested");
      },
    }),
    idFromName: (name: string) => name,
    get: () => ({ fetch: async () => new Response("ok") }),
  };

  for (const ns of [brokenGetNs, throwingIdNs]) {
    assert.throws(
      () => userStub(ns as never, BINDING, "us"),
      (error: unknown) =>
        error instanceof FailClosed && error.status === 503 && error.code === "jurisdiction_unavailable",
    );
    assert.throws(
      () => publicPlaneStub(ns as never, "eu"),
      (error: unknown) =>
        error instanceof FailClosed && error.status === 503 && error.code === "jurisdiction_unavailable",
    );
    assert.throws(
      () => tenantOpsStub(ns as never, BINDING, "fedramp"),
      (error: unknown) =>
        error instanceof FailClosed && error.status === 503 && error.code === "jurisdiction_unavailable",
    );
  }
});

test("classifyCloudflareError separates 10121/10003 unentitlement from transient errors without echoing raw bodies (oracle: #28660)", () => {
  const wfp = classifyCloudflareError({
    status: 403,
    errors: [{ code: CF_ERROR_WFP_NOT_ENABLED, message: "dispatch_namespaces not enabled for account secret-acct" }],
  });
  assert.deepEqual(wfp, {
    kind: "wfp_unentitled",
    retryable: false,
    entitled: false,
    httpStatus: 403,
    cfCode: 10121,
    reason: "wfp_not_enabled",
  });

  const wfpMsg = classifyCloudflareError(new Error("HTTP 403 code 10121: secret-token"));
  assert.equal(wfpMsg.kind, "wfp_unentitled");
  assert.equal(wfpMsg.cfCode, 10121);
  assert.equal(wfpMsg.retryable, false);
  assert.ok(!JSON.stringify(wfpMsg).includes("secret-token"));

  const fedramp = classifyCloudflareError({
    success: false,
    status: 403,
    errors: [{ code: CF_ERROR_R2_FEDRAMP_ACCESS_DENIED, message: "Access Denied" }],
  });
  assert.deepEqual(fedramp, {
    kind: "fedramp_unentitled",
    retryable: false,
    entitled: false,
    httpStatus: 403,
    cfCode: 10003,
    reason: "r2_fedramp_access_denied",
  });

  // A 503 carrying code 10003 stays retryable transient_http, never permanent unentitlement.
  const outage503 = classifyCloudflareError({ status: 503, code: 10003, message: "temporary failure" });
  assert.equal(outage503.kind, "transient_http");
  assert.equal(outage503.retryable, true);
  assert.equal(outage503.entitled, true);
  assert.equal(outage503.reason, "upstream_5xx");
  assert.equal(outage503.cfCode, 10003);

  const limited = classifyCloudflareError({ status: 429 });
  assert.equal(limited.kind, "transient_http");
  assert.equal(limited.retryable, true);
  assert.equal(limited.reason, "rate_limited");

  const net = classifyCloudflareError(new TypeError("fetch failed"));
  assert.equal(net.kind, "transient_network");
  assert.equal(net.retryable, true);
  assert.equal(net.reason, "network_error");

  const wrapped = classifyCloudflareError(new Error("request failed", { cause: new TypeError("socket hang up") }));
  assert.equal(wrapped.kind, "transient_network");
  assert.equal(wrapped.retryable, true);

  const forbidden = classifyCloudflareError({ status: 403, code: 99999, message: "raw provider detail" });
  assert.equal(forbidden.kind, "auth_or_permission");
  assert.equal(forbidden.retryable, false);
  assert.equal(forbidden.reason, "forbidden");
  assert.ok(!JSON.stringify(forbidden).includes("raw provider detail"));

  const fc = classifyCloudflareError(new FailClosed(503, "blobs_unavailable", "missing bucket"));
  assert.equal(fc.kind, "configuration");
  assert.equal(fc.retryable, false);
  assert.equal(fc.reason, "blobs_unavailable");

  const unknown = classifyCloudflareError({ weird: "leak-me" });
  assert.equal(unknown.kind, "unknown");
  assert.equal(unknown.retryable, false);
  assert.ok(!JSON.stringify(unknown).includes("leak-me"));
});

test("buildCapabilitiesReport distinguishes ready, degraded, unentitled, transient, and misconfigured states (oracle: #28660)", () => {
  const worldBucket = () => ({
    ...fakeBucket(),
    async list() {
      return { objects: [], truncated: false };
    },
  });
  const doNs = {
    jurisdiction() {
      return this;
    },
    idFromName(n: string) {
      return n;
    },
    get() {
      return { fetch: async () => new Response("ok") };
    },
  };
  const d1 = {
    prepare() {
      return {
        bind() {
          return this;
        },
        async first() {
          return null;
        },
        async all() {
          return [];
        },
      };
    },
  };
  const callers = JSON.stringify([{ token: "tok", bindingId: BINDING, jurisdiction: "us" }]);

  // Ready when every binding, jurisdiction, auth gate, and optional secret/URL is validly configured.
  const ready = buildCapabilitiesReport(
    {
      BLOBS_US: fakeBucket(),
      BLOBS_EU: fakeBucket(),
      BLOBS_FEDRAMP: fakeBucket(),
      WORLD_BLOBS_US: worldBucket(),
      WORLD_BLOBS_EU: worldBucket(),
      WORLD_BLOBS_FEDRAMP: worldBucket(),
      TENANT_OPS: doNs,
      PUBLIC_PLANE: doNs,
      TENANCY_DB: d1,
      HOSTED_DIRECTORY: d1,
      TENANT_WORKERS: {
        get() {
          return { fetch: async () => new Response("ok") };
        },
      },
      WORLD_SESSION_SERVICE: { fetch: async () => new Response("ok") },
      GRAPH_SESSION_SERVICE: { fetch: async () => new Response("ok") },
      GRAPH_CALLER_CONTEXT_SECRET: "g".repeat(32),
      GRAPH_CALLER_CONTEXT_ISSUER: "hosted",
      GRAPH_CALLER_CONTEXT_AUDIENCE: "graph",
      QUEUES: { send: async () => {} },
      FRONT_DOOR_CALLERS: callers,
      MIGRATION_OPERATOR_TOKEN: "op-token",
      TENANCY_REGISTRY_WRITE_TOKEN: "write-token",
      REBIND_SERVICE_PUBLIC_KEY: "a".repeat(64),
      WORLD_CALLER_CONTEXT_SECRET: "x".repeat(32),
      WORLD_CALLER_CONTEXT_ISSUER: "hosted",
      WORLD_CALLER_CONTEXT_AUDIENCE: "world",
      ASSET_CDN_BASE_URL: "https://cdn.example.invalid",
      R2_SIGNED_URL_SECRET: "r2-secret",
      PUBLICATION_CAPABILITY_KEY: "pub-cap",
      PUBLICATION_CDN_KEY: "pub-cdn",
    },
    { hasPrimaryUserNamespace: true },
  );
  assert.equal(ready.schema, CAPABILITIES_SCHEMA);
  assert.equal(ready.overall, "ready");
  assert.equal(ready.bindings.graph_session_service.status, "available");
  assert.equal(ready.auth.graph_caller_context.status, "available");
  assert.equal(ready.fail_closed, false);
  assert.deepEqual(ready.available_jurisdictions, ["us", "eu", "fedramp"]);
  assert.deepEqual(ready.unavailable_jurisdictions, []);

  // Degraded + observed errors: core is live, WFP returns 10121, FedRAMP returns 10003, EU hits transient 503.
  const degraded = buildCapabilitiesReport(
    {
      BLOBS_US: fakeBucket(),
      WORLD_BLOBS_US: worldBucket(),
      BLOBS_EU: fakeBucket(),
      WORLD_BLOBS_EU: worldBucket(),
      TENANCY_DB: d1,
      FRONT_DOOR_CALLERS: callers,
      ASSET_CDN_BASE_URL: "http://insecure.example.invalid",
      R2_SIGNED_URL_SECRET: "has whitespace",
      REBIND_SERVICE_PUBLIC_KEY: "not-hex",
      WORLD_CALLER_CONTEXT_SECRET: "short",
    },
    {
      hasPrimaryUserNamespace: true,
      observedErrors: {
        tenant_workers: { status: 403, errors: [{ code: 10121 }] },
        blobs_fedramp: { status: 403, errors: [{ code: 10003 }] },
        blobs_eu: { status: 503 },
      },
    },
  );
  assert.equal(degraded.overall, "degraded");
  assert.equal(degraded.fail_closed, false);
  assert.deepEqual(degraded.available_jurisdictions, ["us"]);
  assert.equal(degraded.bindings.tenant_workers.status, "unentitled");
  assert.equal(degraded.bindings.tenant_workers.cf_error_code, 10121);
  assert.equal(degraded.bindings.tenant_workers.retryable, false);
  assert.equal(degraded.jurisdictions.fedramp.user_blobs.status, "unentitled");
  assert.equal(degraded.jurisdictions.fedramp.user_blobs.cf_error_code, 10003);
  assert.equal(degraded.jurisdictions.eu.user_blobs.status, "transient_error");
  assert.equal(degraded.jurisdictions.eu.user_blobs.retryable, true);
  assert.equal(degraded.secrets_and_urls.asset_cdn_base_url.status, "misconfigured");
  assert.equal(degraded.secrets_and_urls.r2_signed_url_secret.status, "misconfigured");
  assert.equal(degraded.auth.rebind_service_key.status, "misconfigured");
  assert.equal(degraded.auth.world_caller_context.status, "misconfigured");
  assert.equal(degraded.bindings.graph_session_service.status, "unconfigured");
  assert.equal(degraded.auth.graph_caller_context.status, "unconfigured");

  // Malformed FRONT_DOOR_CALLERS fails closed as misconfigured without leaking input.
  const badAuth = buildCapabilitiesReport(
    { FRONT_DOOR_CALLERS: "{broken-secret-payload" },
    { hasPrimaryUserNamespace: false },
  );
  assert.equal(badAuth.overall, "fail_closed");
  assert.equal(badAuth.fail_closed, true);
  assert.equal(badAuth.auth.front_door_callers.status, "misconfigured");
  assert.equal(badAuth.auth.front_door_callers.reason, "front_door_auth_misconfigured");
  assert.ok(!JSON.stringify(badAuth).includes("broken-secret-payload"));
});

test("classifyCloudflareError and buildCapabilitiesReport prioritize 401/403, parse JSON-quoted codes, and guard hostile inputs (oracle: #28660)", () => {
  // HTTP 403/401 with network/timeout wording must remain non-retryable auth_or_permission.
  const forbiddenNet = classifyCloudflareError({
    status: 403,
    code: 99999,
    message: "Denied by network access policy",
  });
  assert.deepEqual(forbiddenNet, {
    kind: "auth_or_permission",
    retryable: false,
    entitled: false,
    httpStatus: 403,
    cfCode: 99999,
    reason: "forbidden",
  });

  const unauthTimeout = classifyCloudflareError({
    status: 401,
    message: "Token validation timeout",
  });
  assert.deepEqual(unauthTimeout, {
    kind: "auth_or_permission",
    retryable: false,
    entitled: false,
    httpStatus: 401,
    cfCode: null,
    reason: "unauthorized",
  });

  // Fallback regex parses JSON-quoted `"code": 10121` and `"code": "10003"`.
  const jsonWfp = classifyCloudflareError(new Error('Cloudflare API error: {"errors":[{"code": 10121}]}'));
  assert.equal(jsonWfp.kind, "wfp_unentitled");
  assert.equal(jsonWfp.cfCode, 10121);
  assert.equal(jsonWfp.retryable, false);

  const jsonFedramp = classifyCloudflareError(new Error('Cloudflare API error: {"errors":[{"code": "10003"}]}'));
  assert.equal(jsonFedramp.kind, "fedramp_unentitled");
  assert.equal(jsonFedramp.cfCode, 10003);
  assert.equal(jsonFedramp.retryable, false);

  // Throwing getters on error.cause or other fields must not escape classifyCloudflareError().
  const hostile: Record<string, unknown> = { status: 403 };
  Object.defineProperty(hostile, "cause", {
    get() {
      throw new Error("getter boom");
    },
  });
  const hostileResult = classifyCloudflareError(hostile);
  assert.equal(hostileResult.kind, "auth_or_permission");
  assert.equal(hostileResult.httpStatus, 403);
  assert.equal(hostileResult.retryable, false);

  // applyObservedError marks non-10121/10003 403/auth_or_permission as fail_closed (never "available").
  const observedForbidden = buildCapabilitiesReport(
    {
      BLOBS_US: fakeBucket(),
      WORLD_BLOBS_US: {
        ...fakeBucket(),
        async list() {
          return { objects: [], truncated: false };
        },
      },
      FRONT_DOOR_CALLERS: JSON.stringify([{ token: "tok", bindingId: BINDING, jurisdiction: "us" }]),
    },
    {
      hasPrimaryUserNamespace: true,
      observedErrors: {
        blobs_us: { status: 403, code: 99999, message: "Denied by network access policy" },
      },
    },
  );
  assert.equal(observedForbidden.jurisdictions.us.user_blobs.status, "misconfigured");
  assert.equal(observedForbidden.jurisdictions.us.user_blobs.fail_closed, true);
  assert.equal(observedForbidden.jurisdictions.us.user_blobs.retryable, false);
  assert.equal(observedForbidden.jurisdictions.us.user_blobs.reason, "forbidden");
  assert.equal(observedForbidden.jurisdictions.us.user_blobs.cf_error_code, 99999);
  assert.equal(observedForbidden.jurisdictions.us.available, false);

  // Non-string WORLD_CALLER_CONTEXT_* env fields report misconfigured instead of throwing TypeError.
  for (const field of [
    "WORLD_CALLER_CONTEXT_SECRET",
    "WORLD_CALLER_CONTEXT_ISSUER",
    "WORLD_CALLER_CONTEXT_AUDIENCE",
  ] as const) {
    const report = buildCapabilitiesReport({ [field]: 12345 as unknown as string }, { hasPrimaryUserNamespace: false });
    assert.equal(report.auth.world_caller_context.status, "misconfigured");
    assert.equal(report.auth.world_caller_context.reason, "world_caller_context_misconfigured");
  }
});

test("userStub, tenantOpsStub, and publicPlaneStub fail closed on invalid bindingId or jurisdiction before touching namespace", () => {
  let touched = false;
  const spyNs = {
    jurisdiction() {
      touched = true;
      return spyNs;
    },
    idFromName(name: string) {
      touched = true;
      return name;
    },
    get() {
      touched = true;
      return { fetch: async () => new Response("ok") };
    },
  };

  assert.throws(
    () => userStub(spyNs, "user@example.com", "us"),
    (error: unknown) => error instanceof FailClosed && error.status === 401 && error.code === "invalid_binding",
  );
  assert.throws(
    () => userStub(spyNs, "", "us"),
    (error: unknown) => error instanceof FailClosed && error.status === 401 && error.code === "missing_binding",
  );
  assert.throws(
    () => tenantOpsStub(spyNs, "google:123", "eu"),
    (error: unknown) => error instanceof FailClosed && error.status === 401 && error.code === "invalid_binding",
  );
  assert.throws(
    () => userStub(spyNs, BINDING, "apac" as never),
    (error: unknown) =>
      error instanceof FailClosed && error.status === 403 && error.code === "unsupported_jurisdiction",
  );
  assert.throws(
    () => publicPlaneStub(spyNs, "" as never),
    (error: unknown) => error instanceof FailClosed && error.status === 403 && error.code === "missing_jurisdiction",
  );
  assert.throws(
    () => tenantOpsStub(spyNs, BINDING, "apac" as never),
    (error: unknown) =>
      error instanceof FailClosed && error.status === 403 && error.code === "unsupported_jurisdiction",
  );
  assert.equal(
    touched,
    false,
    "invalid routing inputs must fail closed before invoking Durable Object namespace methods",
  );
});
