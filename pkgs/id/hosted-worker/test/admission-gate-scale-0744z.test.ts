// Context boundary and rejection-class invariants for admission-gate (#5199, #10275).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  admissionContext,
  AdmissionRejection,
  MAX_CONTEXT_BYTES,
} from "../src/admission-gate.ts";

test("admissionContext accepts 1..255 visible ASCII characters and rejects control, whitespace, and oversized fields", () => {
  const maxVisible = "a".repeat(MAX_CONTEXT_BYTES);
  const ctx = admissionContext(maxVisible, "tenant:us:prod", "scope/write");
  assert.equal(ctx.principal.length, MAX_CONTEXT_BYTES);
  assert.equal(ctx.tenantScope, "tenant:us:prod");
  assert.equal(ctx.authorizationScope, "scope/write");

  const overMax = "a".repeat(MAX_CONTEXT_BYTES + 1);
  for (const bad of ["", " ", "has space", "line\nbreak", "tab\there", "\x7fdel", "é", overMax]) {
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

test("admissionContext accepts full printable ASCII range 0x21..0x7e without false rejections", () => {
  let allVisible = "";
  for (let code = 0x21; code <= 0x7e; code++) {
    allVisible += String.fromCharCode(code);
  }
  assert.equal(allVisible.length, 94);
  const ctx = admissionContext(allVisible, allVisible, allVisible);
  assert.equal(ctx.principal, allVisible);
  assert.equal(ctx.tenantScope, allVisible);
  assert.equal(ctx.authorizationScope, allVisible);
});

test("AdmissionRejection preserves typed rejectionClass and message across all seven pipeline stages", () => {
  const classes = [
    "malformed",
    "unsupported",
    "payload",
    "bad_signature",
    "signer_binding",
    "unauthorized",
    "policy",
  ] as const;

  for (const cls of classes) {
    const err = new AdmissionRejection(cls, `rejected at ${cls}`);
    assert.ok(err instanceof Error);
    assert.equal(err.rejectionClass, cls);
    assert.equal(err.message, `rejected at ${cls}`);
  }
});
