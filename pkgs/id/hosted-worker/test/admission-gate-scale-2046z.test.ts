import { test } from "node:test";
import assert from "node:assert/strict";
import {
  AdmissionRejection,
  MAX_CONTEXT_BYTES,
  ScopeBindingAuthorizer,
  StaticSignerDirectory,
  admissionContext,
} from "../src/admission-gate.ts";

test("admissionContext enforces 1..255 visible ASCII boundary on all fields", () => {
  const maxField = "a".repeat(MAX_CONTEXT_BYTES);
  const ctx = admissionContext(maxField, "tenant/us-1", "scope:write");
  assert.equal(ctx.principal, maxField);
  assert.equal(ctx.tenantScope, "tenant/us-1");
  assert.equal(ctx.authorizationScope, "scope:write");

  const invalidValues = [
    "",
    " ".repeat(1),
    "has space",
    "a\tb",
    "a\nb",
    "a\x7fb",
    "café",
    "x".repeat(MAX_CONTEXT_BYTES + 1),
  ];
  for (const bad of invalidValues) {
    assert.throws(
      () => admissionContext(bad, "tenant", "scope"),
      (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
    );
    assert.throws(
      () => admissionContext("principal", bad, "scope"),
      (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
    );
    assert.throws(
      () => admissionContext("principal", "tenant", bad),
      (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
    );
  }
});

test("StaticSignerDirectory copies keys defensively, sorts diagnostics, and scales across 256 signers", () => {
  const dir = new StaticSignerDirectory();
  assert.equal(dir.size(), 0);
  assert.deepEqual(dir.signerIds(), []);
  assert.equal(dir.unregister("missing"), false);

  const mutableKey = new Uint8Array([1, 2, 3, 4]);
  dir.register("signer-z", mutableKey);
  mutableKey[0] = 99;
  assert.deepEqual(dir.keyFor("signer-z"), new Uint8Array([1, 2, 3, 4]));
  assert.equal(dir.has("signer-z"), true);

  for (let i = 255; i >= 0; i--) {
    const id = `signer-${String(i).padStart(3, "0")}`;
    dir.register(id, new Uint8Array([i & 0xff, (i >> 4) & 0xff]));
  }
  assert.equal(dir.size(), 257);
  const ids = dir.signerIds();
  assert.equal(ids[0], "signer-000");
  assert.equal(ids[255], "signer-255");
  assert.equal(ids[256], "signer-z");

  assert.equal(dir.unregister("signer-z"), true);
  assert.equal(dir.unregister("signer-z"), false);
  assert.equal(dir.has("signer-z"), false);
  assert.equal(dir.size(), 256);
});

test("ScopeBindingAuthorizer admits exact tenantScope matches and rejects mismatches as unauthorized", () => {
  const authorizer = new ScopeBindingAuthorizer();
  const ctx = admissionContext("user:1", "tenant-alpha", "write");

  assert.doesNotThrow(() => {
    authorizer.authorize(ctx, { domain: "doc", context: "tenant-alpha", signerId: "s1" });
  });

  assert.throws(
    () => authorizer.authorize(ctx, { domain: "doc", context: "tenant-beta", signerId: "s1" }),
    (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "unauthorized",
  );
});
