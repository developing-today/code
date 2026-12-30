// Internal host dependency. Only a release-pinned, trusted compiled module
// belongs here. A namespace claim supplies exactly one string.
const MAX_NAME = 256, MAX_SKELETON = 2048;
const utf8 = new TextEncoder();
const decode = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export function namespaceNormalizer(module) {
  if (!(module instanceof WebAssembly.Module) || WebAssembly.Module.imports(module).length)
    throw new TypeError("Expected the trusted namespace module");
  const { memory, id_namespace_v1_buffer: buffer, id_namespace_v1_normalize: normalize } =
    new WebAssembly.Instance(module).exports;
  if (!(memory instanceof WebAssembly.Memory) || typeof buffer !== "function" || typeof normalize !== "function")
    throw new TypeError("Invalid namespace module");
  const start = buffer();
  if (!Number.isInteger(start) || start <= 0 || start + MAX_NAME + MAX_SKELETON > memory.buffer.byteLength)
    throw new TypeError("Invalid namespace buffer");

  return raw => {
    // TextEncoder otherwise silently converts unpaired surrogates to U+FFFD.
    if (typeof raw !== "string" || !raw.length || raw.length > MAX_NAME || /[\ud800-\udfff]/u.test(raw))
      throw new TypeError("Invalid namespace");
    const bytes = utf8.encode(raw);
    if (bytes.length > MAX_NAME) throw new RangeError("Namespace too long");
    new Uint8Array(memory.buffer, start, bytes.length).set(bytes);
    const lengths = normalize(bytes.length);
    const n = lengths >>> 16, s = lengths & 0xffff;
    if (!n || n > MAX_NAME || !s || s > MAX_SKELETON) throw new TypeError("Invalid namespace");
    // Reacquire memory after potential growth. Only immutable strings leave.
    const normalized = decode.decode(new Uint8Array(memory.buffer, start, n));
    const skeleton = decode.decode(new Uint8Array(memory.buffer, start + n, s));
    return Object.freeze({ raw, normalized, skeleton });
  };
}
