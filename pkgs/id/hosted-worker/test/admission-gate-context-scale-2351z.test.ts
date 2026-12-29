// Scale, visible-ASCII context boundary, and StaticSignerDirectory isolation tests for admission-gate
// (Refs #10275, Refs #20785).

import { test } from "node:test";
import assert from "node:assert/strict";
import {
  admissionContext,
  AdmissionRejection,
  MAX_CONTEXT_BYTES,
  StaticSignerDirectory,
} from "../src/admission-gate.ts";

test("admissionContext accepts inclusive visible-ASCII boundaries and rejects malformed fields", () => {
  assert.equal(MAX_CONTEXT_BYTES, 255);
  const maxField = "!".repeat(MAX_CONTEXT_BYTES);
  const ctx = admissionContext(maxField, "~", "tenant:scope/123");
  assert.deepEqual(ctx, {
    principal: maxField,
    tenantScope: "~",
    authorizationScope: "tenant:scope/123",
  });

  const invalidFields = [
    "",
    "a".repeat(MAX_CONTEXT_BYTES + 1),
    "has space",
    "tab\there",
    "newline\nhere",
    "\x7fdel",
    "caf\u00e9",
  ];

  for (const bad of invalidFields) {
    assert.throws(
      () => admissionContext(bad, "ok", "ok"),
      (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
    );
    assert.throws(
      () => admissionContext("ok", bad, "ok"),
      (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
    );
    assert.throws(
      () => admissionContext("ok", "ok", bad),
      (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
    );
  }
});

test("StaticSignerDirectory defensively copies registered keys and handles 200-signer registration churn", () => {
  const dir = new StaticSignerDirectory();
  assert.equal(dir.size(), 0);
  assert.deepEqual(dir.signerIds(), []);

  // Mutating caller's buffer after register() must not mutate stored key material.
  const keyBuf = new Uint8Array(32).fill(0x5a);
  dir.register("signer-copy-check", keyBuf);
  keyBuf.fill(0x00);
  assert.deepEqual(dir.keyFor("signer-copy-check"), new Uint8Array(32).fill(0x5a));
  assert.equal(dir.unregister("signer-copy-check"), true);
  assert.equal(dir.unregister("signer-copy-check"), false);

  for (let i = 0; i < 200; i++) {
    const id = `signer-${String(i).padStart(3, "0")}`;
    const bytes = new Uint8Array(32).fill(i & 0xff);
    dir.register(id, bytes);
  }
  assert.equal(dir.size(), 200);
  assert.equal(dir.has("signer-000"), true);
  assert.equal(dir.has("signer-199"), true);
  assert.equal(dir.has("signer-200"), false);

  // Remove every even-indexed signer and verify sorted snapshot integrity.
  for (let i = 0; i < 200; i += 2) {
    assert.equal(dir.unregister(`signer-${String(i).padStart(3, "0")}`), true);
  }
  assert.equal(dir.size(), 100);
  const ids = dir.signerIds();
  assert.equal(ids.length, 100);
  assert.equal(ids[0], "signer-001");
  assert.equal(ids[99], "signer-199");
  for (let i = 1; i < ids.length; i++) {
    assert.ok(ids[i - 1]! < ids[i]!);
  }
});
