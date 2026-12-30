// #32487 owns this ordered payload index. Resolution, cache negotiation and
// request order belong to the batch envelope, never to a reusable bundle.
import { graphId, natural, requireRead } from "./read-pull.mjs";

export function bundleManifest(entries) {
  requireRead(Array.isArray(entries) && entries.length <= 1000, "manifest");
  const seen = new Set();
  let offset = 0;
  const items = entries.map(({ object, length, codec, chunkManifest }) => {
    requireRead(graphId(object) && !seen.has(object) && natural(length) &&
      natural(offset + length) && ["raw", "zstd", "brotli"].includes(codec) &&
      (chunkManifest === null || graphId(chunkManifest)), "manifest");
    seen.add(object);
    const entry = { object, offset, length, codec, chunkManifest };
    offset += length;
    return entry;
  });
  return { schema: "id.bundle-manifest/v1", items };
}

export function checkBundleManifest(value) {
  const expected = bundleManifest(value?.items);
  requireRead(JSON.stringify(value) === JSON.stringify(expected), "manifest");
  return expected;
}
