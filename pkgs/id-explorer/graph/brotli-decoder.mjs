// Host library only. The trusted application release supplies both the
// decoder artifact and its independent SHA-256 pin. No URL or guest import.
const maxInput = 40 << 20, maxOutput = 24 << 20;
const maxPages = 2048; // 128 MiB of linear memory per invocation

function check(condition, code = "decoder") {
  if (!condition) throw Object.assign(Error("Brotli decoder refused " + code), { code });
}

// The engine has already validated the module. Inspect its memory type
// before instantiation because Memory.buffer only reveals the current size.
function checkMemory(bytes) {
  let at = 8;
  function u32() {
    let n = 0;
    for (let shift = 0; shift <= 28; shift += 7) {
      check(at < bytes.length);
      const byte = bytes[at++];
      n += (byte & 127) * 2 ** shift;
      if (!(byte & 128)) return n;
    }
    check(false);
  }
  while (at < bytes.length) {
    const id = bytes[at++], length = u32();
    const end = at + length;
    check(end <= bytes.length);
    if (id === 5) {
      // Exactly one defined, unshared 32-bit memory with a declared max.
      check(u32() === 1 && u32() === 1);
      const min = u32(), max = u32();
      check(min <= max && max <= maxPages && at === end);
      return;
    }
    at = end;
  }
  check(false);
}

/** Prepare the trusted web decoder once, then pass it to extractBundle.
 * Never take the module, expected hash or callback from a bundle or app.
 */
export async function createBrotliDecoder(wasmBytes, sha256Hex) {
  check(wasmBytes instanceof Uint8Array && wasmBytes.byteLength > 0 && wasmBytes.byteLength <= maxInput);
  check(typeof sha256Hex === "string" && /^[a-f0-9]{64}$/.test(sha256Hex), "decoder_pin");
  const bytes = new Uint8Array(wasmBytes);
  const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  check(Array.from(hash, b => b.toString(16).padStart(2, "0")).join("") === sha256Hex, "decoder_pin");
  const module = await WebAssembly.compile(bytes);
  check(WebAssembly.Module.imports(module).length === 0);
  checkMemory(bytes);
  const exports = new Map(WebAssembly.Module.exports(module).map(e => [e.name, e.kind]));
  check(exports.get("memory") === "memory" && exports.get("id_brotli_prepare") === "function" &&
    exports.get("id_brotli_decode") === "function");

  return async function decodeBrotli(input, size) {
    check(input instanceof Uint8Array && input.byteLength > 0 && input.byteLength <= maxInput &&
      Number.isSafeInteger(size) && size >= 0 && size <= maxOutput, "size");
    // The module is reusable. Each item gets fresh private linear memory
    // and decoder state. No pointer, instance or buffer escapes.
    const instance = new WebAssembly.Instance(module);
    const { memory, id_brotli_prepare: prepare, id_brotli_decode: decode } = instance.exports;
    const start = prepare(input.byteLength, size);
    check(start > 0 && start + input.byteLength <= memory.buffer.byteLength);
    new Uint8Array(memory.buffer, start, input.byteLength).set(input);
    const result = decode();
    // Reacquire the buffer after potential memory growth.
    check(result > 0 && result + size <= memory.buffer.byteLength, "bad_content");
    return new Uint8Array(memory.buffer, result, size).slice();
  };
}
