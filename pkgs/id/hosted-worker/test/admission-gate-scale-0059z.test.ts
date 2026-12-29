import assert from "node:assert/strict";
import test from "node:test";
import {
  AdmissionRejection,
  MAX_CONTEXT_BYTES,
  StaticSignerDirectory,
  admissionContext,
} from "../src/admission-gate.ts";

test("admissionContext validates visible ASCII bounds and rejects control/space/oversize fields", () => {
  const maxField = "a".repeat(MAX_CONTEXT_BYTES);
  const ok = admissionContext("user-1", maxField, "scope:write");
  assert.equal(ok.principal, "user-1");
  assert.equal(ok.tenantScope.length, MAX_CONTEXT_BYTES);
  assert.equal(ok.authorizationScope, "scope:write");

  const badInputs: [string, string, string][] = [
    ["", "tenant", "scope"],
    ["user", "a".repeat(MAX_CONTEXT_BYTES + 1), "scope"],
    ["user name", "tenant", "scope"],
    ["user", "tenant\n", "scope"],
    ["user", "tenant", "scope\x7f"],
    ["user", "tenant", "scope\u00e9"],
  ];

  for (const [principal, tenantScope, authorizationScope] of badInputs) {
    assert.throws(
      () => admissionContext(principal, tenantScope, authorizationScope),
      (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
    );
  }
});

test("StaticSignerDirectory clones registered keys defensively and scales cleanly across 500 signers", () => {
  const dir = new StaticSignerDirectory();
  assert.equal(dir.size(), 0);
  assert.deepEqual(dir.signerIds(), []);

  const rawKey = new Uint8Array([1, 2, 3, 4]);
  dir.register("signer-alpha", rawKey);
  rawKey[0] = 99;

  assert.equal(dir.has("signer-alpha"), true);
  assert.deepEqual(dir.keyFor("signer-alpha"), new Uint8Array([1, 2, 3, 4]));
  assert.equal(dir.unregister("signer-alpha"), true);
  assert.equal(dir.unregister("signer-alpha"), false);
  assert.equal(dir.has("signer-alpha"), false);
  assert.equal(dir.keyFor("signer-alpha"), undefined);

  for (let i = 499; i >= 0; i--) {
    const id = `signer-${String(i).padStart(4, "0")}`;
    dir.register(id, new Uint8Array([i & 0xff, (i >> 8) & 0xff]));
  }
  assert.equal(dir.size(), 500);
  const ids = dir.signerIds();
  assert.equal(ids.length, 500);
  assert.equal(ids[0], "signer-0000");
  assert.equal(ids[499], "signer-0499");
});
