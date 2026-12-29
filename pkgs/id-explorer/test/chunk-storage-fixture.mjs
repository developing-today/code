export async function chunkFixture(size) {
  const { storeChunkedObject } = await import("../graph/chunks.mjs");
  const bytes = new Uint8Array(size);
  for (let i = 0; i < size; i++) bytes[i] = (i * 13 + (i >>> 18)) & 255;
  const nodes = new Map();
  const parts = function* () {
    for (let i = 0; i < size; i += 65536) yield bytes.subarray(i, i + 65536);
  };
  const { id, file } = await storeChunkedObject(parts(), {
    putChunk: (hash, data) => nodes.set(hash, data),
    putNode: (hash, _, data) => nodes.set(hash, data),
    getNode: hash => nodes.get(hash), getChunk: hash => nodes.get(hash),
  }, { maxBytes: size });
  return { id, file, parts, bytes };
}
