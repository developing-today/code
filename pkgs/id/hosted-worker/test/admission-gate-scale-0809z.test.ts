import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  AdmissionRejection,
  MAX_CONTEXT_BYTES,
  ScopeBindingAuthorizer,
  StaticSignerDirectory,
  admissionContext,
} from "../src/admission-gate.ts";

describe("admission-gate context, signer directory, and scope authorization", () => {
  it("validates visible-ASCII context fields up to MAX_CONTEXT_BYTES and rejects malformed inputs", () => {
    assert.equal(MAX_CONTEXT_BYTES, 255);

    const maxField = "a".repeat(MAX_CONTEXT_BYTES);
    const ctx = admissionContext("user:1", "tenant:alpha", maxField);
    assert.deepEqual(ctx, {
      principal: "user:1",
      tenantScope: "tenant:alpha",
      authorizationScope: maxField,
    });

    const badValues = ["", " ", "has space", "ctrl\x00char", "del\x7fchar", "x".repeat(MAX_CONTEXT_BYTES + 1)];
    for (const bad of badValues) {
      assert.throws(
        () => admissionContext(bad, "tenant:alpha", "scope:write"),
        (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
      );
      assert.throws(
        () => admissionContext("user:1", bad, "scope:write"),
        (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
      );
      assert.throws(
        () => admissionContext("user:1", "tenant:alpha", bad),
        (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
      );
    }
  });

  it("defensively copies registered keys and maintains sorted signer snapshots", () => {
    const dir = new StaticSignerDirectory();
    assert.equal(dir.size(), 0);
    assert.deepEqual(dir.signerIds(), []);
    assert.equal(dir.has("signer-b"), false);
    assert.equal(dir.keyFor("signer-b"), undefined);

    const keyB = new Uint8Array([1, 2, 3, 4]);
    const keyA = new Uint8Array([9, 8, 7, 6]);
    dir.register("signer-b", keyB);
    dir.register("signer-a", keyA);

    // Mutating caller buffer must not affect stored key
    keyB[0] = 0xff;
    assert.deepEqual(dir.keyFor("signer-b"), new Uint8Array([1, 2, 3, 4]));
    assert.equal(dir.has("signer-a"), true);
    assert.equal(dir.size(), 2);
    assert.deepEqual(dir.signerIds(), ["signer-a", "signer-b"]);

    assert.equal(dir.unregister("signer-a"), true);
    assert.equal(dir.unregister("signer-a"), false);
    assert.equal(dir.size(), 1);
    assert.deepEqual(dir.signerIds(), ["signer-b"]);
  });

  it("enforces exact tenant scope binding in ScopeBindingAuthorizer", () => {
    const authz = new ScopeBindingAuthorizer();
    const ctx = admissionContext("principal:42", "tenant:prod-us", "scope:publish");

    assert.doesNotThrow(() =>
      authz.authorize(ctx, {
        domain: "id.events.v1",
        context: "tenant:prod-us",
        signerId: "signer-1",
      }),
    );

    assert.throws(
      () =>
        authz.authorize(ctx, {
          domain: "id.events.v1",
          context: "tenant:prod-eu",
          signerId: "signer-1",
        }),
      (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "unauthorized",
    );
  });
});
