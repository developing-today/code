import assert from "node:assert/strict";
import { test } from "node:test";
import {
  MEDIA_ATTACHMENT_RELATION,
  createMediaAttachmentDescriptor,
  mediaGraphPlan,
  resolveMediaAttachment,
} from "./graph.mjs";

test("binary media attachment descriptors pin PNG/SVG/GIF/tileset bytes by SHA-256 and optional BLAKE3", async () => {
  const pngBytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4]);
  const blake3Hex = "b".repeat(64);
  const plan = await mediaGraphPlan("hero-tileset", pngBytes, {
    mimeType: "image/png",
    kind: "tileset",
    tileSize: { width: 16, height: 16 },
    blake3: blake3Hex,
  });

  assert.equal(plan.digest, `blake3:${blake3Hex}`);
  assert.equal(plan.descriptor.schema, MEDIA_ATTACHMENT_RELATION);
  assert.equal(plan.descriptor.kind, "tileset");
  assert.deepEqual(plan.descriptor.tileSize, { width: 16, height: 16 });
  assert.equal(plan.operations.length, 3);
  assert.equal(plan.operations[2].relation, MEDIA_ATTACHMENT_RELATION);

  const resolved = await resolveMediaAttachment(plan.descriptor, `blake3:${blake3Hex}`);
  assert.deepEqual(resolved.bytes, pngBytes);
  assert.equal(resolved.mimeType, "image/png");
  assert.equal(resolved.blake3, `blake3:${blake3Hex}`);

  const resolvedSha = await resolveMediaAttachment(plan.descriptor, plan.descriptor.sha256);
  assert.deepEqual(resolvedSha.bytes, pngBytes);

  // Tampered payload or mismatched digest pin must fail closed.
  const tampered = { ...plan.descriptor, data: btoa("tampered-bytes") };
  await assert.rejects(() => resolveMediaAttachment(tampered), /mismatch/i);
  await assert.rejects(
    () => resolveMediaAttachment(plan.descriptor, `blake3:${"c".repeat(64)}`),
    /pin mismatch/i,
  );
  await assert.rejects(
    () => createMediaAttachmentDescriptor("bad", pngBytes, { mimeType: "application/javascript" }),
    /Unsupported media MIME type/i,
  );
  await assert.rejects(
    () => createMediaAttachmentDescriptor("bad-tile", pngBytes, { mimeType: "image/png", tileSize: { width: 0, height: 16 } }),
    /Invalid tileset tileSize/i,
  );
});
