import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { sha256Hex } from "../sha256.mjs";

function checkDigests(hash) {
  for (const length of [0, 1024 * 1024 - 1, 1024 * 1024, 3 * 1024 * 1024 + 7]) {
    const bytes = new Uint8Array(length + 16);
    bytes.fill(0xff);
    const view = bytes.subarray(5, 5 + length);
    for (let i = 0; i < view.length; i++) view[i] = (i * 7 + 13) & 255;
    const expected = createHash("sha256").update(view).digest("hex");
    assert.equal(hash(view), expected);
    assert.equal(hash(view.slice().buffer), expected);
  }
  const text = "雪🙂".repeat(160000);
  assert.equal(hash(text), createHash("sha256").update(text).digest("hex"));
  assert.throws(() => hash({}), TypeError);
}

test("digest byte ranges, ArrayBuffers and UTF-8 agree with streaming SHA-256", () => {
  checkDigests(sha256Hex);
});

test("portable digests match streaming SHA-256 when a host denies the built-in", async (t) => {
  // Import a fresh module with the optional host capability unavailable.
  // Test contexts restore their mocks even when a digest assertion fails.
  if (typeof process.getBuiltinModule === "function") {
    t.mock.method(process, "getBuiltinModule", () => {
      throw new Error("native hashing unavailable");
    });
  }
  const portable = await import("../sha256.mjs?portable");
  checkDigests(portable.sha256Hex);
});
