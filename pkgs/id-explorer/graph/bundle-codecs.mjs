// A publisher runs the real codecs on its trusted host. The receiver
// supplies no codec options other than a verified, bounded output size.
import { requireRead as check } from "./read-pull.mjs";

async function native(codec, compress, bytes, limit) {
  const zlib = await import("node:zlib");
  const c = zlib.constants;
  const zstd = codec === "zstd";
  const operation = zstd
    ? (compress ? zlib.zstdCompress : zlib.zstdDecompress)
    : (compress ? zlib.brotliCompress : zlib.brotliDecompress);
  check(typeof operation === "function", "unsupported_codec");
  const params = zstd
    ? (compress ? { [c.ZSTD_c_compressionLevel]: 3 } : { [c.ZSTD_d_windowLogMax]: 25 })
    : (compress ? { [c.BROTLI_PARAM_QUALITY]: 5 } : {});
  return new Promise((resolve, reject) => {
    operation(bytes, { params, maxOutputLength: Math.max(1, limit) }, (error, result) => {
      if (error) reject(error);
      else resolve(new Uint8Array(result.buffer, result.byteOffset, result.byteLength));
    });
  });
}

export async function compressItem(codec, bytes, limit) {
  if (codec === "raw") return bytes;
  return native(codec, true, bytes, limit);
}

async function browserBrotli(bytes, size) {
  let decoder;
  for (const format of ["brotli", "br"]) {
    try { decoder = new DecompressionStream(format); break; }
    catch { /* Unsupported by this browser. */ }
  }
  check(decoder, "unsupported_codec");
  const reader = new Blob([bytes]).stream().pipeThrough(decoder).getReader();
  const result = new Uint8Array(size);
  let offset = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      check(value.length <= size - offset, "size");
      result.set(value, offset);
      offset += value.length;
    }
    check(offset === size, "size");
    return result;
  } finally { await reader.cancel().catch(() => {}); }
}

export async function decompressItem(codec, bytes, size, decodeBrotli) {
  let result;
  if (codec === "raw") result = bytes;
  else if (codec === "brotli" && decodeBrotli) result = await decodeBrotli(new Uint8Array(bytes), size);
  else if (globalThis.process?.versions?.node) result = await native(codec, false, bytes, size);
  else {
    check(codec === "brotli", "unsupported_codec");
    result = await browserBrotli(bytes, size);
  }
  check(result instanceof Uint8Array && result.length === size, "size");
  // Do not keep the container alive through a view, even for raw entries.
  return new Uint8Array(result);
}
