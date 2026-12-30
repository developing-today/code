import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { gzipSync } from "node:zlib";
import { checkedReleaseSizes, measureReleaseSizes } from "../player/release-sizes.mjs";

const bytes = Uint8Array.from({ length: 32768 }, (_, i) => i % 17);
const buildSha256 = createHash("sha256").update(bytes).digest("hex");
const appId = "test.app";

test("release size accounting pins immutable bytes, omits raw data and reports missing source honestly", async () => {
  const module = bytes.slice(), lengths = [100, 205];
  const running = measureReleaseSizes({ appId, buildSha256, bytes: module, sourceLengths: lengths,
    privatePath: "not public" });
  module.fill(0);
  lengths[0] = 1;
  const result = await running;
  assert.deepEqual(result, { appId, buildSha256, compiledBytes: bytes.length,
    sourceBytes: 305, sourceFiles: 2, gzipBytes: gzipSync(bytes).byteLength });
  assert.ok(Object.isFrozen(result));
  assert.equal(checkedReleaseSizes(result, appId, buildSha256), result);
  assert.throws(() => checkedReleaseSizes({ ...result }, appId, buildSha256));
  assert.throws(() => checkedReleaseSizes(result, "other", buildSha256));
  assert.throws(() => checkedReleaseSizes(result, appId, "0".repeat(64)));
  const hidden = await measureReleaseSizes({ appId, buildSha256, bytes });
  assert.equal(hidden.sourceBytes, null);
  assert.equal(hidden.sourceFiles, null);
});

test("release sizes reject mismatched bytes, unsafe totals and invalid lengths", async () => {
  for (const change of [{ bytes: bytes.slice(1) }, { buildSha256: "0".repeat(64) }, { sourceLengths: [] },
    { sourceLengths: [Number.MAX_SAFE_INTEGER, 1] }, { sourceLengths: [1, -1] }, { sourceLengths: [2.5] }])
    await assert.rejects(measureReleaseSizes({ appId, buildSha256, bytes, ...change }));
});
